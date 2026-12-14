"""Runs the SaveState 3.x xemu code (emulator_utils/xemu_lab) as a black-box oracle.

Called by `cargo xtask parity-xemu` (rust/xtask/src/xemu.rs). The Rust crate
ss-xemu is a port of xemu_lab; this script only records what 3.x does on
synthetic disks, so the Rust tests can compare byte for byte.

Usage:
    python -B parity_xemu.py <repo_root> <sandbox> <user_site> <fixtures_dir> <parity_dir> <debug_dir>

What it does, all inside <sandbox>:
1. Builds small synthetic xemu disks (QCOW2 with a FATX E partition and fake
   saves) with its own byte-level builder below, not with the xemu_lab writer.
   They cover: compressed clusters (raw deflate with 4 KiB and 32 KiB windows,
   zlib-wrapped), zero and unallocated clusters, host clusters in random
   order, QCOW2 version 2, refcounts of 4, 8, 16, 32 and 64 bits, a refcount
   table that is full, a dirty image, FATX with 32 KiB clusters. Each disk is
   written gzipped to <fixtures_dir>/<name>.qcow2.gz.
2. For every disk: the 3.x title list and every file of partition E (SHA-256).
3. Backups: the 3.x XBSV backup of a title (fixed clock), its SHA-256 and
   its JSON sidecar.
4. Restores: copies a disk, runs the 3.x `safe_restore_backup_file` exactly
   as SaveState calls it (verify, allow_allocate, xemu closed), and records
   the report or the error and the SHA-256 of the disk it leaves. Some cases
   inject a failure at the last check, or report little free space.
5. One SaveState 3.x zip made by `core_logic._perform_xemu_backup`, to
   <parity_dir>/backup_3x.zip, for the ss-engine restore tests.
6. Writes everything to <parity_dir>/xemu.json; the XBSV files and the disks
   after each restore go to <debug_dir> (not committed) for comparing by hand.

Safety: the caller points LOCALAPPDATA, APPDATA, TEMP, HOME and the XDG
folders into <sandbox>; this script checks that again and checks that every
file it writes is inside <sandbox> or one of the three output folders. It
never opens a disk outside <sandbox>.
"""

import dataclasses
import datetime as dt
import gzip
import hashlib
import json
import os
import random
import shutil
import site
import struct
import sys
import types
import zlib

# Fixed clock for the backups (UTC, with microseconds to check isoformat).
T_BACKUP = dt.datetime(2026, 12, 13, 8, 50, 0, 123456, tzinfo=dt.timezone.utc)

QCOW2_MAGIC = 0x514649FB
COPIED = 1 << 63
COMPRESSED = 1 << 62
ZERO = 1

E_OFFSET = 0xABE80000
E_SIZE = 0x1312D6000
E_END = E_OFFSET + E_SIZE

HALO = "4d530064"
MERC = "4c410015"
BLACK = "45410083"


def inside(path, root):
    path = os.path.normcase(os.path.realpath(path))
    root = os.path.normcase(os.path.realpath(root))
    return path == root or path.startswith(root + os.sep)


class Paths:
    def __init__(self, sandbox, fixtures, parity, debug):
        self.sandbox = os.path.realpath(sandbox)
        self.allowed = [self.sandbox] + [os.path.realpath(p) for p in (fixtures, parity, debug)]

    def check(self, path):
        if not any(inside(path, root) for root in self.allowed):
            sys.exit(f"parity_xemu: refusing to write outside the sandbox: {path!r}")
        return path


def sha256(data):
    return hashlib.sha256(data).hexdigest()


def file_sha256(path):
    with open(path, "rb") as f:
        return sha256(f.read())


# ---------------------------------------------------------------- fake saves

def fake_bytes(seed, size):
    """Deterministic data that does not compress (like real save data)."""
    out = bytearray()
    block = hashlib.sha256(seed.encode("utf-8")).digest()
    while len(out) < size:
        out += block
        block = hashlib.sha256(block).digest()
    return bytes(out[:size])


def pattern(size, step):
    """Data that compresses (period 251)."""
    return bytes((index * step) % 251 for index in range(size))


def far_repeats(seed, size):
    """Random 8 KiB blocks repeated: only a 32 KiB window finds the matches."""
    block = fake_bytes(seed, 0x2000)
    return (block * (size // len(block) + 1))[:size]


def meta(text):
    return text.encode("utf-16-le") + b"\0\0"


DELETED = object()


def merc_files(version):
    return [
        ("SaveMeta.xbx", meta(f"Mercenaries slot {version}")),
        ("SaveImage.xbx", fake_bytes(f"merc-image-{version}", 5000)),
        ("game.sav", pattern(160000, 7 + version)),
        ("empty.dat", b""),
        ("SLOT02", [
            ("slot.dat", far_repeats(f"merc-slot-{version}", 100000)),
        ]),
    ]


def halo_files():
    return [
        ("SaveMeta.xbx", meta("Halo 2")),
        ("old.sav", DELETED),
        ("profile.dat", fake_bytes("halo-profile", 20000)),
    ]


def black_files():
    return [
        ("black.sav", pattern(60000, 3)),
        ("black2.sav", fake_bytes("black-2", 70000)),
    ]


# ---------------------------------------------------------------- guest disk

class Guest:
    """Sparse guest disk: 512-byte sectors, only the written ones exist."""

    def __init__(self):
        self.sectors = {}

    def write(self, offset, data):
        cursor = 0
        while cursor < len(data):
            position = offset + cursor
            sector, inner = divmod(position, 512)
            chunk = min(len(data) - cursor, 512 - inner)
            buf = self.sectors.setdefault(sector, bytearray(512))
            buf[inner:inner + chunk] = data[cursor:cursor + chunk]
            cursor += chunk

    def clusters(self, cluster_size):
        per = cluster_size // 512
        out = {}
        for sector, buf in self.sectors.items():
            cluster, index = divmod(sector, per)
            target = out.setdefault(cluster, bytearray(cluster_size))
            target[index * 512:(index + 1) * 512] = buf
        return {cluster: bytes(data) for cluster, data in out.items()}


def align_up(value, alignment):
    return (value + alignment - 1) // alignment * alignment


def dirent(name, attributes, first_cluster, size, deleted=False):
    raw = name.encode("latin-1")
    entry = bytearray(64)
    entry[0] = 0xE5 if deleted else len(raw)
    entry[1] = attributes
    entry[2:2 + len(raw)] = raw
    stamp = 0x5A8D6B21
    struct.pack_into("<IIIII", entry, 44, first_cluster, size, stamp, stamp + 1, stamp + 2)
    return bytes(entry)


class Fatx:
    """Formats partition E of a guest disk and lays out folders and files."""

    def __init__(self, guest, cluster_size=0x4000, order=None):
        self.guest = guest
        self.cluster_size = cluster_size
        max_clusters = E_SIZE // cluster_size + 1
        self.entry_size = 2 if max_clusters < 0xFFF0 else 4
        self.fat_offset = E_OFFSET + 0x1000
        self.file_area = self.fat_offset + align_up(max_clusters * self.entry_size, 0x1000)
        self.end = 0xFFFF if self.entry_size == 2 else 0xFFFFFFFF
        self.order = iter(order) if order is not None else None
        self.next = 2
        # Guest ranges of folders, per title (to keep them uncompressed).
        self.directory_ranges = []
        self.file_ranges = {}
        guest.write(E_OFFSET, struct.pack("<4sIII", b"FATX", 0xCAFEF00D, cluster_size // 512, 1))
        self.set_fat(0, 0xFFFFFFF8 & self.end)
        self.set_fat(1, self.end)

    def take(self):
        if self.order is not None:
            return next(self.order)
        cluster = self.next
        self.next += 1
        return cluster

    def set_fat(self, cluster, value):
        self.guest.write(
            self.fat_offset + cluster * self.entry_size,
            value.to_bytes(self.entry_size, "little"),
        )

    def offset(self, cluster):
        return self.file_area + (cluster - 1) * self.cluster_size

    def write_file(self, data, owner):
        if not data:
            return 0
        count = (len(data) + self.cluster_size - 1) // self.cluster_size
        clusters = [self.take() for _ in range(count)]
        for index, cluster in enumerate(clusters):
            following = clusters[index + 1] if index + 1 < count else self.end
            self.set_fat(cluster, following)
            chunk = data[index * self.cluster_size:(index + 1) * self.cluster_size]
            self.guest.write(self.offset(cluster), chunk)
            self.file_ranges.setdefault(owner, []).append((self.offset(cluster), len(chunk)))
        return clusters[0]

    def write_directory(self, cluster, entries):
        data = bytearray(self.cluster_size)
        for index, entry in enumerate(entries):
            data[index * 64:(index + 1) * 64] = entry
        if len(entries) * 64 < self.cluster_size:
            data[len(entries) * 64] = 0xFF
        self.guest.write(self.offset(cluster), bytes(data))
        self.directory_ranges.append((self.offset(cluster), self.cluster_size))

    def make_directory(self, children, owner, cluster=None):
        if cluster is None:
            cluster = self.take()
        self.set_fat(cluster, self.end)
        entries = []
        for name, content in children:
            if content is DELETED:
                entries.append(dirent(name, 0x20, 0x1234, 77, deleted=True))
            elif isinstance(content, list):
                sub = self.make_directory(content, owner)
                entries.append(dirent(name, 0x10, sub, 0))
            else:
                first = self.write_file(content, owner)
                entries.append(dirent(name, 0x20, first, len(content)))
        self.write_directory(cluster, entries)
        return cluster

    def layout(self, udata, tdata):
        """udata/tdata: lists of (title_id, files). Root is cluster 1."""
        udata_cluster = self.take()
        tdata_cluster = self.take() if tdata is not None else None
        self.set_fat(udata_cluster, self.end)
        if tdata_cluster:
            self.set_fat(tdata_cluster, self.end)
        areas = [("UDATA", udata_cluster, udata)]
        if tdata is not None:
            areas.append(("TDATA", tdata_cluster, tdata))
        root_entries = []
        for area, area_cluster, titles in areas:
            entries = []
            for title_id, files in titles:
                title_cluster = self.make_directory(files, (area, title_id))
                entries.append(dirent(title_id, 0x10, title_cluster, 0))
            self.write_directory(area_cluster, entries)
            root_entries.append(dirent(area, 0x10, area_cluster, 0))
        self.write_directory(1, root_entries)


# ---------------------------------------------------------------- QCOW2 writer

def compress_cluster(data, mode):
    if mode == "zlib":
        return zlib.compress(data, 9)
    wbits = {"raw12": -12, "raw15": -15}[mode]
    compressor = zlib.compressobj(9, zlib.DEFLATED, wbits)
    return compressor.compress(data) + compressor.flush()


def build_qcow2(guest, *, cluster_bits=16, version=3, refcount_order=4,
                compress=None, zero=(), zero_alloc=(), shuffle_seed=None,
                fill_refcount_table=False, dirty=False):
    cs = 1 << cluster_bits
    data = guest.clusters(cs)
    compress = dict(compress or {})
    zero = set(zero)
    zero_alloc = set(zero_alloc)
    for gc in zero:
        data.pop(gc, None)
    l2_entries = cs // 8
    l1_size = ((E_END + cs - 1) // cs + l2_entries - 1) // l2_entries
    l1_clusters = (l1_size * 8 + cs - 1) // cs
    mapped = sorted(set(data) | zero | zero_alloc)
    l2_tables = sorted({gc // l2_entries for gc in mapped})

    payloads = {gc: compress_cluster(data[gc], mode) for gc, mode in sorted(compress.items())}
    compressed_bytes = 0
    for gc in sorted(payloads):
        compressed_bytes += len(payloads[gc]) + 3
    compressed_clusters = (compressed_bytes + cs - 1) // cs

    items = [("l2", index) for index in l2_tables]
    items += [("data", gc) for gc in sorted(data) if gc not in payloads]
    items += [("data", gc) for gc in sorted(zero_alloc) if gc not in data]
    if shuffle_seed is not None:
        random.Random(shuffle_seed).shuffle(items)

    per_block = cs * 8 // (1 << refcount_order)
    fixed = 1 + l1_clusters + len(items) + compressed_clusters
    table_clusters, blocks, padding = 1, 1, 0
    while True:
        total = fixed + table_clusters + blocks + padding
        need_blocks = (total + per_block - 1) // per_block
        need_table = (need_blocks * 8 + cs - 1) // cs
        if (need_blocks, need_table) == (blocks, table_clusters):
            break
        blocks, table_clusters = need_blocks, need_table
    if fill_refcount_table:
        # Every refcount block the table can hold exists and is almost full:
        # the next few allocations have to grow the table.
        blocks = table_clusters * cs // 8
        padding = blocks * per_block - 2 - (fixed + table_clusters + blocks)
        assert padding >= 0, "image too large for the requested table"
    total = fixed + table_clusters + blocks + padding

    image = bytearray(total * cs)
    cursor = 1
    table_offset = cursor * cs
    cursor += table_clusters
    blocks_offset = cursor * cs
    cursor += blocks
    l1_offset = cursor * cs
    cursor += l1_clusters
    item_host = {}
    for item in items:
        item_host[item] = cursor * cs
        cursor += 1
    compressed_offset = cursor * cs
    cursor += compressed_clusters
    assert cursor + padding == total

    refcounts = [0] * total
    for cluster in range(cursor):
        refcounts[cluster] = 1
    for cluster in range(cursor, total):
        refcounts[cluster] = 1
    for index in range(compressed_clusters):
        refcounts[compressed_offset // cs + index] = 0

    l2_host = {index: item_host[("l2", index)] for index in l2_tables}
    for index in l2_tables:
        struct.pack_into(">Q", image, l1_offset + index * 8, COPIED | l2_host[index])

    def set_l2(gc, entry):
        struct.pack_into(">Q", image, l2_host[gc // l2_entries] + (gc % l2_entries) * 8, entry)

    for gc, content in data.items():
        if gc in payloads:
            continue
        host = item_host[("data", gc)]
        image[host:host + cs] = content
        set_l2(gc, COPIED | host | (ZERO if gc in zero_alloc else 0))
    for gc in zero_alloc:
        if gc not in data:
            host = item_host[("data", gc)]
            image[host:host + cs] = b"\xEE" * cs
            set_l2(gc, COPIED | host | ZERO)
    for gc in zero:
        set_l2(gc, ZERO)

    size_bits = cluster_bits - 8
    csize_shift = 62 - size_bits
    position = compressed_offset
    for gc in sorted(payloads):
        payload = payloads[gc]
        image[position:position + len(payload)] = payload
        additional = ((position + len(payload) - 1) >> 9) - (position >> 9)
        set_l2(gc, COMPRESSED | (additional << csize_shift) | position)
        for host_cluster in range(position // cs, (position + len(payload) - 1) // cs + 1):
            refcounts[host_cluster] += 1
        position += len(payload) + 3

    bits = 1 << refcount_order
    for block in range(blocks):
        struct.pack_into(">Q", image, table_offset + block * 8, blocks_offset + block * cs)
    for cluster, count in enumerate(refcounts):
        block, index = divmod(cluster, per_block)
        base = blocks_offset + block * cs
        if bits >= 8:
            width = bits // 8
            image[base + index * width:base + (index + 1) * width] = count.to_bytes(width, "big")
        else:
            # QEMU packs sub-byte refcounts from the low bits up.
            bit = index * bits
            image[base + bit // 8] |= (count & ((1 << bits) - 1)) << (bit % 8)

    struct.pack_into(">IIQIIQ", image, 0, QCOW2_MAGIC, version, 0, 0, cluster_bits, E_END)
    struct.pack_into(">IIQQIIQ", image, 32, 0, l1_size, l1_offset, table_offset,
                     table_clusters, 0, 0)
    if version >= 3:
        struct.pack_into(">QQQII", image, 72, 1 if dirty else 0, 0, 0, refcount_order, 104)
    return bytes(image)


# ---------------------------------------------------------------- disks

class Disk:
    def __init__(self, guest, fatx, image):
        self.guest = guest
        self.fatx = fatx
        self.image = image


def lay_out(udata, tdata=(), cluster_size=0x4000, order=None):
    guest = Guest()
    fatx = Fatx(guest, cluster_size=cluster_size, order=order)
    fatx.layout(list(udata), list(tdata) if tdata is not None else None)
    return guest, fatx


def qcow2_clusters_of(ranges, cs):
    clusters = set()
    for offset, size in ranges:
        clusters.update(range(offset // cs, (offset + size - 1) // cs + 1))
    return clusters


def data_only_clusters(fatx, owner, cs):
    """QCOW2 clusters with file data of `owner` and no folder or FAT bytes."""
    meta_clusters = qcow2_clusters_of(fatx.directory_ranges, cs)
    meta_clusters |= qcow2_clusters_of([(E_OFFSET, fatx.file_area - E_OFFSET)], cs)
    return sorted(qcow2_clusters_of(fatx.file_ranges.get(owner, []), cs) - meta_clusters)


MODES = ["raw12", "raw15", "zlib"]


def build_disks():
    basic = ([(HALO, halo_files()), (MERC, merc_files(1))], [(HALO, [("tdata.bin", fake_bytes("tdata", 100))])])
    newer = ([(HALO, halo_files()), (MERC, merc_files(2))], basic[1])
    disks = {}

    def add(name, layout, **options):
        guest, fatx = layout
        disks[name] = Disk(guest, fatx, build_qcow2(guest, **options))

    add("basic", lay_out(*basic))
    add("basic-newer", lay_out(*newer))
    add("empty", lay_out([], []))
    add("occupied", lay_out([(HALO, halo_files()), (BLACK, black_files())], []))
    order = list(range(2, 200))
    random.Random(7).shuffle(order)
    add("fragmented", lay_out(*basic, order=order))
    add("shuffled", lay_out(*basic), shuffle_seed=11)

    guest, fatx = lay_out(*newer)
    merc_data = data_only_clusters(fatx, ("UDATA", MERC), 1 << 16)
    add("compressed-newer", (guest, fatx),
        compress={gc: MODES[i % 3] for i, gc in enumerate(merc_data)})
    guest, fatx = lay_out([(HALO, halo_files()), (BLACK, black_files())], [])
    black_data = data_only_clusters(fatx, ("UDATA", BLACK), 1 << 16)
    add("occupied-compressed", (guest, fatx),
        compress={gc: MODES[(i + 1) % 3] for i, gc in enumerate(black_data)})
    guest, fatx = lay_out(*newer)
    merc_data = data_only_clusters(fatx, ("UDATA", MERC), 1 << 16)
    add("zero-newer", (guest, fatx), zero=merc_data[:1], zero_alloc=merc_data[1:])
    add("dirty", lay_out(*newer), dirty=True)
    add("superblock-compressed", lay_out(*newer), compress={E_OFFSET >> 16: "raw12"})
    # Halo 2 alone: Mercenaries goes back in the next UDATA slot, as on the
    # disk it came from (on an empty UDATA 3.x cannot list it, see "empty").
    halo_only = ([(HALO, halo_files())], [])
    add("halo-only", lay_out(*halo_only))
    add("v2-halo", lay_out(*halo_only), version=2)
    add("rc8-halo", lay_out(*halo_only), refcount_order=3)
    add("rc32-halo", lay_out(*halo_only), refcount_order=5)
    add("rc4bit-halo", lay_out(*halo_only), refcount_order=2)
    add("rcb-basic", lay_out(*basic), cluster_bits=9, refcount_order=6)
    add("rcb-halo", lay_out(*halo_only), cluster_bits=9, refcount_order=6, fill_refcount_table=True)
    add("e32k-empty", lay_out([], [], cluster_size=0x8000))
    return disks


# ---------------------------------------------------------------- 3.x calls

def error_of(exc):
    return {"class": type(exc).__name__, "message": str(exc)}


def listed(lab, path, areas):
    try:
        games = lab.titles.list_games_on_image(path, areas=areas)
    except Exception as exc:
        return {"error": error_of(exc)}
    return {"games": [
        {"title_id": g.title_id, "name": g.name, "area": g.area, "first_cluster": g.first_cluster}
        for g in games
    ]}


def tree(lab, path):
    entries = []
    try:
        with lab.qcow2.QCOW2BlockDevice(path) as device:
            volume = lab.fatx.FATXVolume.open_partition(device, "E")
            for item in volume.walk():
                entry = item.entry
                record = {
                    "path": item.path,
                    "directory": entry.is_directory,
                    "size": entry.file_size,
                    "first_cluster": entry.first_cluster,
                    "guest_offset": entry.guest_offset,
                }
                if not entry.is_directory:
                    try:
                        record["sha256"] = sha256(volume.read_file(entry))
                    except Exception as exc:
                        record["error"] = error_of(exc)
                entries.append(record)
    except Exception as exc:
        return {"entries": entries, "error": error_of(exc)}
    return {"entries": entries}


def backup_summary(backup):
    return {
        "directory_entries": len(backup.directory_entries),
        "fat_runs": [[first, offset, len(blob)] for first, offset, blob in backup.fat_runs],
        "data_clusters": [cluster for cluster, _offset, _payload in backup.data_chunks],
        "envelopes": [gc for gc, _payload in backup.qcow2_envelopes],
        "qcow2_cluster_size": backup.qcow2_cluster_size,
    }


def save(lab, paths, backup, folder):
    os.makedirs(paths.check(folder), exist_ok=True)
    bin_path, json_path = lab.backup.save_backup(backup, output_dir=folder)
    paths.check(str(bin_path))
    with open(json_path, encoding="utf-8") as f:
        sidecar = json.load(f)
    return str(bin_path), str(json_path), sidecar


BACKUPS = [
    ("basic-merc", "basic", MERC),
    ("basic-halo", "basic", HALO),
    ("basic-missing", "basic", "0badf00d"),
    ("basic-bad-id", "basic", "123"),
    ("shuffled-merc", "shuffled", MERC),
    ("fragmented-merc", "fragmented", MERC),
    ("rcb-basic-merc", "rcb-basic", MERC),
    ("compressed-newer-merc", "compressed-newer", MERC),
    ("compressed-newer-halo", "compressed-newer", HALO),
    ("dirty-merc", "dirty", MERC),
    ("superblock-compressed-merc", "superblock-compressed", MERC),
    ("occupied-black", "occupied", BLACK),
    ("zero-newer-halo", "zero-newer", HALO),
]

# (case, backup, variant, target disk, free bytes or None, inject failure)
RESTORES = [
    ("same-guest", "basic-merc", "v7", "basic-newer", None, False),
    ("same-guest-low-space", "basic-merc", "v7", "basic-newer", 1000, False),
    ("onto-itself", "basic-halo", "v7", "basic", None, False),
    ("empty", "basic-merc", "v7", "empty", None, False),
    ("halo-only", "basic-merc", "v7", "halo-only", None, False),
    ("halo-only-low-space", "basic-merc", "v7", "halo-only", 1000, False),
    ("halo-only-failure", "basic-merc", "v7", "halo-only", None, True),
    ("remap", "basic-merc", "v7", "occupied", None, False),
    ("remap-failure", "basic-merc", "v7", "occupied", None, True),
    ("same-guest-failure", "basic-merc", "v7", "basic-newer", None, True),
    ("empty-failure", "basic-merc", "v7", "empty", None, True),
    ("compressed", "basic-merc", "v7", "compressed-newer", None, False),
    ("remap-compressed", "basic-merc", "v7", "occupied-compressed", None, False),
    ("zero", "basic-merc", "v7", "zero-newer", None, False),
    ("dirty", "basic-merc", "v7", "dirty", None, False),
    ("superblock-compressed", "basic-merc", "v7", "superblock-compressed", None, False),
    ("v2", "basic-merc", "v7", "v2-halo", None, False),
    ("rc8", "basic-merc", "v7", "rc8-halo", None, False),
    ("rc32", "basic-merc", "v7", "rc32-halo", None, False),
    ("rc4bit", "basic-merc", "v7", "rc4bit-halo", None, False),
    ("rcb", "rcb-basic-merc", "v7", "rcb-halo", None, False),
    ("rcb-cluster-size", "basic-merc", "v7", "rcb-halo", None, False),
    ("shuffled", "shuffled-merc", "v7", "halo-only", None, False),
    ("fragmented-remap", "fragmented-merc", "v7", "occupied", None, False),
    ("fragmented-halo", "fragmented-merc", "v7", "halo-only", None, False),
    ("v6-halo", "basic-merc", "v6", "halo-only", None, False),
    ("v6-same-guest", "basic-merc", "v6", "basic-newer", None, False),
    ("v6-remap", "basic-merc", "v6", "occupied", None, False),
    ("e32k", "basic-merc", "v7", "e32k-empty", None, False),
    ("black-into-basic", "occupied-black", "v7", "basic", None, False),
]


class FixedDatetime(dt.datetime):
    @classmethod
    def now(cls, tz=None):
        return T_BACKUP if tz is not None else T_BACKUP.replace(tzinfo=None)


def import_lab(repo_root):
    sys.path.insert(0, repo_root)
    from emulator_utils.xemu_lab import backup, fatx, qcow2, restore, safety, titles
    backup.datetime = FixedDatetime
    safety.find_xemu_processes = lambda: []
    return types.SimpleNamespace(
        backup=backup, fatx=fatx, qcow2=qcow2, restore=restore, safety=safety, titles=titles,
    )


def run_backups(lab, paths, disks_dir, work, debug):
    results, made = {}, {}
    for case, disk, title_id in BACKUPS:
        path = os.path.join(disks_dir, f"{disk}.qcow2")
        before = file_sha256(path)
        record = {"disk": disk, "title_id": title_id}
        try:
            backup = lab.backup.backup_title_id_from_path(path, title_id)
        except Exception as exc:
            record["error"] = error_of(exc)
        else:
            bin_path, json_path, sidecar = save(lab, paths, backup, os.path.join(work, "backups", case))
            with open(bin_path, "rb") as f:
                payload = f.read()
            shutil.copyfile(bin_path, paths.check(os.path.join(debug, f"backup-{case}.bin")))
            record["xbsv_sha256"] = sha256(payload)
            record["xbsv_size"] = len(payload)
            record["sidecar"] = sidecar
            record["summary"] = backup_summary(backup)
            made[case] = backup
        if file_sha256(path) != before:
            sys.exit(f"parity_xemu: backup {case} changed the disk")
        results[case] = record
    return results, made


def v6_of(backup):
    return dataclasses.replace(backup, qcow2_envelopes=[], qcow2_cluster_size=0, format_version=6)


def run_restores(lab, paths, disks_dir, work, debug, made):
    results = {}
    real_usage = lab.restore.shutil.disk_usage
    real_peer_check = lab.restore._verify_peer_titles
    variants = {}
    for case, source, variant, target_disk, free, fail in RESTORES:
        backup = made[source]
        if variant == "v6":
            backup = v6_of(backup)
        key = (source, variant)
        if key not in variants:
            bin_path, json_path, sidecar = save(lab, paths, backup, os.path.join(work, "xbsv", f"{source}-{variant}"))
            with open(bin_path, "rb") as f:
                variants[key] = (bin_path, json_path, sha256(f.read()))
        bin_path, json_path, xbsv_sha = variants[key]

        target = paths.check(os.path.join(work, "restores", f"{case}.qcow2"))
        os.makedirs(os.path.dirname(target), exist_ok=True)
        shutil.copyfile(os.path.join(disks_dir, f"{target_disk}.qcow2"), target)

        if free is not None:
            lab.restore.shutil.disk_usage = lambda _path, free=free: shutil._ntuple_diskusage(10**12, 10**12 - free, free)
        if fail:
            def failing(*_args, **_kwargs):
                raise lab.restore.RestoreError("injected failure")
            lab.restore._verify_peer_titles = failing
        record = {
            "backup": source,
            "variant": variant,
            "xbsv_sha256": xbsv_sha,
            "target": target_disk,
            "free_space": free,
            "inject_failure": fail,
        }
        try:
            report = lab.restore.safe_restore_backup_file(
                bin_path, target, json_path=json_path,
                verify=True, allow_allocate=True, require_xemu_closed=True,
            )
        except Exception as exc:
            record["error"] = error_of(exc)
        else:
            fields = dataclasses.asdict(report)
            fields.pop("target_path")
            record["report"] = fields
        finally:
            lab.restore.shutil.disk_usage = real_usage
            lab.restore._verify_peer_titles = real_peer_check
        with open(target, "rb") as f:
            after = f.read()
        record["after_sha256"] = sha256(after)
        record["after_size"] = len(after)
        record["titles_after"] = listed(lab, target, ("UDATA", "TDATA"))
        shutil.copyfile(target, paths.check(os.path.join(debug, f"restore-{case}.qcow2")))
        results[case] = record
    return results


def make_3x_zip(repo_root, sandbox, user_site, paths, disks_dir, parity):
    """The zip SaveState 3.x writes for an xemu profile (manifest schema 1)."""
    if user_site and os.path.isdir(user_site):
        site.addsitedir(user_site)
    import config
    config.BACKUP_BASE_DIR = os.path.join(sandbox, "backups")
    from core import settings_manager
    settings_manager._RUNTIME_CONFIG_DIR_OVERRIDE = os.path.join(sandbox, "config")
    fake_icons = types.ModuleType("gui_components.icon_extractor")
    fake_icons.cleanup_orphaned_icons = lambda *args, **kwargs: None
    sys.modules["gui_components.icon_extractor"] = fake_icons
    from core import core_logic
    for label, folder in (
        ("profiles file", core_logic.PROFILES_FILE_PATH),
        ("active config dir", settings_manager.get_active_config_dir()),
        ("AppData folder", config.get_app_data_folder()),
    ):
        if not inside(folder, sandbox):
            sys.exit(f"parity_xemu: {label} is outside the sandbox: {folder!r}")
    core_logic.datetime = FixedDatetime

    # Relative path (the working folder is the sandbox): the manifest keeps it.
    shutil.copyfile(os.path.join(disks_dir, "basic.qcow2"), paths.check(os.path.join(sandbox, "basic.qcow2")))
    archive = paths.check(os.path.join(sandbox, "backup_3x.zip"))
    compression, level = core_logic._get_compression_settings("standard")
    profile = {"emulator": "xemu", "title_id": MERC.upper(), "hdd_path": "basic.qcow2", "paths": ["basic.qcow2"]}
    ok, message = core_logic._perform_xemu_backup("Mercenaries", profile, archive, compression, level)
    if not ok:
        sys.exit(f"parity_xemu: 3.x zip failed: {message}")
    import zipfile
    with zipfile.ZipFile(archive) as zf:
        members = zf.namelist()
        manifest = json.loads(zf.read("savestate/manifest.json"))
        xbsv_sha = sha256(zf.read("xemu_save.bin"))
    shutil.copyfile(archive, paths.check(os.path.join(parity, "backup_3x.zip")))
    for field in ("created_at", "app_version", "platform"):
        manifest[field] = f"<{field}>"
    return {"members": members, "manifest": manifest, "xbsv_sha256": xbsv_sha,
            "profile": profile, "disk": "basic"}


def main():
    repo_root, sandbox, user_site, fixtures, parity, debug = sys.argv[1:7]
    sandbox = os.path.realpath(sandbox)
    for var in ("LOCALAPPDATA", "APPDATA", "TEMP", "TMP", "HOME", "USERPROFILE",
                "XDG_DATA_HOME", "XDG_CONFIG_HOME"):
        if not inside(os.environ.get(var, ""), sandbox):
            sys.exit(f"parity_xemu: environment variable {var} is outside the sandbox")
    paths = Paths(sandbox, fixtures, parity, debug)
    for folder in (fixtures, parity, debug):
        os.makedirs(paths.check(folder), exist_ok=True)

    lab = import_lab(repo_root)
    disks_dir = paths.check(os.path.join(sandbox, "disks"))
    os.makedirs(disks_dir, exist_ok=True)

    disks = build_disks()
    images = {}
    for name, disk in disks.items():
        path = paths.check(os.path.join(disks_dir, f"{name}.qcow2"))
        with open(path, "wb") as f:
            f.write(disk.image)
        with open(paths.check(os.path.join(fixtures, f"{name}.qcow2.gz")), "wb") as f:
            f.write(gzip.compress(disk.image, compresslevel=9, mtime=0))
        images[name] = {
            "sha256": sha256(disk.image),
            "size": len(disk.image),
            "titles_udata": listed(lab, path, ("UDATA",)),
            "titles_all": listed(lab, path, ("UDATA", "TDATA")),
            "tree": tree(lab, path),
        }
        if file_sha256(path) != images[name]["sha256"]:
            sys.exit(f"parity_xemu: reading {name} changed it")

    work = paths.check(os.path.join(sandbox, "work"))
    backups, made = run_backups(lab, paths, disks_dir, work, debug)
    restores = run_restores(lab, paths, disks_dir, work, debug, made)
    zip_3x = make_3x_zip(repo_root, sandbox, user_site, paths, disks_dir, parity)

    result = {
        "about": "Written by `cargo xtask parity-xemu` from the Python 3.x. Do not edit.",
        "created_at": T_BACKUP.isoformat(),
        "images": images,
        "backups": backups,
        "restores": restores,
        "zip_3x": zip_3x,
        "python": {"version": sys.version.split()[0], "platform": sys.platform},
    }
    with open(paths.check(os.path.join(parity, "xemu.json")), "w", encoding="utf-8", newline="\n") as f:
        json.dump(result, f, indent=2, ensure_ascii=False)
        f.write("\n")


if __name__ == "__main__":
    main()
