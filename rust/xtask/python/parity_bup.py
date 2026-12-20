"""Runs the SaveState 3.x Saturn backup RAM code (emulator_utils/ymir_manager) as a black-box oracle.

Called by `cargo xtask parity-bup` (rust/xtask/src/bup.rs). The Rust crate
ss-saturn-bup is written from the backup RAM format (Ymir and the Saturn
BIOS), not from this code: this script only records what 3.x does, so the
Rust tests can compare.

Usage:
    python -B parity_bup.py oracle <repo_root> <sandbox> <user_site> <fixtures_dir> <parity_dir> <debug_dir>
    python -B parity_bup.py restore-4x <repo_root> <sandbox> <user_site> <fixtures_dir> <parity_dir> <debug_dir> <zip_4x>

`oracle`, all inside <sandbox>:
1. Builds synthetic backup RAM images with its own writer below (a port of
   Ymir `BackupMemory::Format` and `Import`, not the 3.x writer) and fake
   saves, and writes them, zipped, to <fixtures_dir>/rams/<name>.bin.zip.
   The `.bup` files the restore cases import are written by the same code
   (Ymir's export) to <fixtures_dir>/bups/<name>.bup.
2. For every image: the 3.x listing (`parse_saturn_backup_ram`) and the 3.x
   `.bup` of every save it lists (`extract_saturn_save`), as SHA-256.
3. Restore cases: copies an image, runs the 3.x `import_saturn_save` with
   overwrite (what the 3.x restore does), and records the SHA-256 of the
   image it leaves. The image goes to <debug_dir> (not committed).
4. One SaveState 3.x zip made by `core_logic._perform_ymir_backup`, to
   <parity_dir>/backup_3x.zip, for the ss-engine restore tests.
5. Writes everything to <parity_dir>/bup.json.

`restore-4x`: restores <zip_4x>, a backup made by the 4.0 engine, with the
3.x `core_logic._perform_ymir_restore` into a copy of an image, and writes
the result to <parity_dir>/restore_4x.json (the zip to backup_4x.zip).

Safety: the caller points LOCALAPPDATA, APPDATA, TEMP, HOME and the XDG
folders into <sandbox>; this script checks that again and checks that every
file it writes is inside <sandbox> or one of the three output folders. No
backup RAM outside <sandbox> is ever opened.
"""

import datetime as dt
import hashlib
import json
import os
import shutil
import site
import sys
import types
import zipfile

T_BACKUP = dt.datetime(2026, 12, 20, 10, 30, 0, 123456, tzinfo=dt.timezone.utc)
ZIP_TIME = (2026, 12, 20, 0, 0, 0)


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
            sys.exit(f"parity_bup: refusing to write outside the sandbox: {path!r}")
        return path


def sha256(data):
    return hashlib.sha256(data).hexdigest()


def file_sha256(path):
    with open(path, "rb") as f:
        return sha256(f.read())


def fake_bytes(seed, size):
    """Deterministic data that does not compress (like real save data)."""
    out = bytearray()
    block = hashlib.sha256(seed.encode("utf-8")).digest()
    while len(out) < size:
        out += block
        block = hashlib.sha256(block).digest()
    return bytes(out[:size])


# ------------------------------------------------- Ymir's writer, in Python

SIZES = {"int": (32 * 1024, 64), "4M": (512 * 1024, 512), "8M": (1024 * 1024, 512),
         "16M": (2 * 1024 * 1024, 512), "32M": (4 * 1024 * 1024, 1024)}
HEADER = b"BackUpRam Format"


class Ram:
    """A backup RAM written the way Ymir writes it (`backup_ram.cpp`)."""

    def __init__(self, kind):
        self.size, self.bs = SIZES[kind]
        self.data = bytearray(self.size)
        for i in range(0, self.bs, 16):
            self.data[i:i + 16] = HEADER
        self.files = {}  # name bytes -> list of blocks

    def total(self):
        return self.size // self.bs

    def used(self):
        used = {0, 1}
        for blocks in self.files.values():
            used.update(blocks)
        return used

    def import_file(self, name, comment, language, date, data):
        """Ymir `Import` with overwrite: reuse the old blocks, then free ones."""
        name = name.ljust(11, b"\0")[:11]
        comment = comment.ljust(10, b"\0")[:10]
        old = self.files.get(name, [])
        used = self.used()
        free = [b for b in range(self.total()) if b not in used]
        block_list = list(old)
        index = 0
        remaining = len(data) + 30
        bds = self.bs - 4
        while remaining > 0:
            if index == len(block_list):
                if not free:
                    raise ValueError("no space")
                block_list.append(free.pop(0))
            index += 1
            remaining += 2
            remaining = remaining - bds if remaining >= bds else 0
        block_list = block_list[:index]
        self.files[name] = block_list

        stream = b"".join(b.to_bytes(2, "big") for b in block_list[1:]) + b"\0\0" + data
        for i, block in enumerate(block_list):
            base = block * self.bs
            at = base + 4
            if i == 0:
                self.data[base:base + 4] = b"\x80\0\0\0"
                self.data[base + 4:base + 15] = name
                self.data[base + 0x0F] = language
                self.data[base + 0x10:base + 0x1A] = comment
                self.data[base + 0x1A:base + 0x1E] = date.to_bytes(4, "big")
                self.data[base + 0x1E:base + 0x22] = len(data).to_bytes(4, "big")
                at = base + 0x22
            else:
                # The BIOS writes zeros here (Ymir leaves the old bytes).
                self.data[base:base + 4] = b"\0\0\0\0"
            take = min(len(stream), base + self.bs - at)
            self.data[at:at + take] = stream[:take]
            stream = stream[take:]
            if not stream:
                self.data[at + take:base + self.bs] = bytes(base + self.bs - at - take)
        return block_list

    def delete(self, name):
        """Ymir `Delete`: only the in-use bit of the first block is cleared."""
        name = name.ljust(11, b"\0")[:11]
        blocks = self.files.pop(name)
        self.data[blocks[0] * self.bs] &= 0x7F

    def image(self, interleaved=False):
        if not interleaved:
            return bytes(self.data)
        out = bytearray(len(self.data) * 2)
        out[0::2] = b"\xff" * len(self.data)
        out[1::2] = self.data
        return bytes(out)


def vmem(name, comment, language, date, data, blocks):
    """A `.bup` file as Ymir exports it (`backup_memory_view.cpp`)."""
    out = bytearray(b"Vmem" + bytes(12))
    out += name.ljust(11, b"\0")[:11] + b"\0"
    out += comment.ljust(10, b"\0")[:10] + b"\0"
    out += bytes([language]) + date.to_bytes(4, "big") + len(data).to_bytes(4, "big")
    out += blocks.to_bytes(2, "big") + bytes(2) + date.to_bytes(4, "big") + bytes(8)
    return bytes(out) + data


# Minutes since 1980-01-01: 2025-03-14 15:09 and later.
D1 = 23_694_789
D2 = 23_700_000
KATAKANA = "ｾｰﾌﾞﾃﾞｰﾀ".encode("shift_jis")  # 8 bytes, half-width


def build_rams():
    rams = {}

    ram = Ram("int")
    ram.import_file(b"SEGARALLY_0", b"RECORDS", 1, D1, fake_bytes("rally", 120))
    ram.import_file(b"NIGHTS_DATA", b"DREAMS_123", 0, D1 + 1, fake_bytes("nights", 2000))
    ram.import_file(b"SONIC_R_01", b"TIME TRIAL", 1, D1 + 2, fake_bytes("sonic", 28))
    ram.import_file(b"VF2_OPTION", b"", 1, D1 + 3, b"")
    rams["basic"] = (ram, False)

    # A save deleted and a bigger one added: the new chain fills the hole
    # and goes on after the other saves (blocks out of order).
    ram = Ram("int")
    ram.import_file(b"AAAA_SAVE", b"FIRST", 1, D1, fake_bytes("a", 400))
    ram.import_file(b"BBBB_SAVE", b"SECOND", 1, D1, fake_bytes("b", 900))
    ram.import_file(b"CCCC_SAVE", b"THIRD", 1, D1, fake_bytes("c", 300))
    ram.delete(b"AAAA_SAVE")
    ram.import_file(b"DDDD_SAVE", b"FOURTH", 1, D1, fake_bytes("d", 1500))
    rams["fragmented"] = (ram, False)

    # Comments 3.x cannot copy: Japanese text, and trailing spaces.
    ram = Ram("int")
    ram.import_file(b"SAKURA_TAI", KATAKANA, 0, D1, fake_bytes("sakura", 700))
    ram.import_file(b"GRANDIA_01", b"DISC 1    ", 0, D1, fake_bytes("grandia", 260))
    ram.import_file(b"SHINING_3", b"SCENARIO1", 1, D1, fake_bytes("shining", 90))
    rams["japanese"] = (ram, False)

    ram = Ram("int")
    ram.import_file(b"BIG_SAVE_01", b"ALMOSTFULL", 1, D1, fake_bytes("big", 28_000))
    rams["full"] = (ram, False)

    rams["empty"] = (Ram("int"), False)

    # One-block saves before the last one: the only kind of image where
    # the 3.x import does not write over other saves.
    ram = Ram("int")
    ram.import_file(b"ONE_BLOCK_A", b"TEN_CHARS1", 1, D1, fake_bytes("one-a", 10))
    ram.import_file(b"ONE_BLOCK_B", b"TEN_CHARS2", 1, D1, fake_bytes("one-b", 20))
    ram.import_file(b"ONE_BLOCK_C", b"TEN_CHARS3", 1, D1, fake_bytes("one-c", 28))
    ram.import_file(b"LAST_SAVE", b"LAST_SAVE1", 1, D1, fake_bytes("last", 500))
    rams["singles"] = (ram, False)

    ram = Ram("int")
    ram.import_file(b"PANZER_SAGA", b"DISC 2", 0, D1, fake_bytes("panzer", 1000))
    ram.import_file(b"DAYTONA_USA", b"BEST LAPS", 1, D1, fake_bytes("daytona", 50))
    rams["interleaved"] = (ram, True)

    # A 4 Mbit cartridge; one save long enough that its block list goes on
    # in its second block.
    ram = Ram("4M")
    ram.import_file(b"CART_SMALL", b"CARTRIDGE", 1, D1, fake_bytes("cart-small", 3000))
    ram.import_file(b"CART_HUGE", b"HUGE_SAVE", 1, D1, fake_bytes("cart-huge", 130_000))
    ram.import_file(b"CART_LAST", b"AFTER", 1, D1, fake_bytes("cart-last", 10))
    rams["cart-4m"] = (ram, False)

    ram = Ram("32M")
    ram.import_file(b"CART32_SAVE", b"1024BLOCKS", 1, D1, fake_bytes("cart32", 5000))
    rams["cart-32m"] = (ram, False)

    # Two saves that share a block (written by hand).
    ram = Ram("int")
    ram.import_file(b"CROSS_A", b"ONE", 1, D1, fake_bytes("cross-a", 200))
    ram.import_file(b"CROSS_B", b"TWO", 1, D1, fake_bytes("cross-b", 200))
    ram.import_file(b"CLEAN_C", b"THREE", 1, D1, fake_bytes("clean-c", 50))
    b_first = ram.files[b"CROSS_B".ljust(11, b"\0")][0]
    a_second = ram.files[b"CROSS_A".ljust(11, b"\0")][1]
    at = b_first * ram.bs + 0x22
    ram.data[at:at + 2] = a_second.to_bytes(2, "big")
    rams["crosslinked"] = (ram, False)
    return rams


# Restore cases: (case, image, bup name, overwrite source).
# Each bup is made by Ymir's export of a save that is not on the image.
BUPS = {
    "last-grow": (b"LAST_SAVE", b"LAST_SAVE2", 1, D2, fake_bytes("last-grow", 900), 16),
    "last-shrink": (b"LAST_SAVE", b"LAST_SAVE3", 1, D2, fake_bytes("last-shrink", 100), 3),
    "rally-new": (b"SEGARALLY_0", b"RECORDS", 1, D2, fake_bytes("rally-new", 150), 4),
    "rally-ten": (b"SEGARALLY_0", b"RECORDS_10", 1, D2, fake_bytes("rally-ten", 150), 4),
    "nights-same": (b"NIGHTS_DATA", b"DREAMS_456", 0, D2, fake_bytes("nights-new", 2000), 35),
    "bbbb-bigger": (b"BBBB_SAVE", b"SECOND_V2", 1, D2, fake_bytes("b-new", 2500), 44),
    "dddd-bigger": (b"DDDD_SAVE", b"FOURTH_V2", 1, D2, fake_bytes("d-new", 1800), 32),
    "too-big": (b"TOO_BIG_SAV", b"NO_ROOM", 1, D2, fake_bytes("too-big", 6000), 104),
    "huge-new": (b"CART_HUGE", b"HUGE_V2", 1, D2, fake_bytes("cart-huge-2", 131_000), 260),
    "panzer-new": (b"PANZER_SAGA", b"DISC 3", 0, D2, fake_bytes("panzer-new", 1100), 20),
    "truncated": (b"SONIC_R_01", b"TIME TRIAL", 1, D2, fake_bytes("sonic-new", 300), 6),
}

RESTORES = [
    ("empty-add", "empty", "rally-ten"),
    ("empty-add-short-comment", "empty", "rally-new"),
    ("singles-grow", "singles", "last-grow"),
    ("singles-shrink", "singles", "last-shrink"),
    ("singles-add", "singles", "rally-ten"),
    ("basic-replace-first", "basic", "rally-ten"),
    ("basic-replace-same-size", "basic", "nights-same"),
    ("fragmented-grow", "fragmented", "bbbb-bigger"),
    ("fragmented-grow-last", "fragmented", "dddd-bigger"),
    ("full-no-room", "full", "too-big"),
    ("cart-4m-grow", "cart-4m", "huge-new"),
    ("interleaved-replace", "interleaved", "panzer-new"),
    ("crosslinked-add", "crosslinked", "rally-ten"),
    ("basic-truncated-bup", "basic", "truncated"),
]


def bup_bytes(name):
    file_name, comment, language, date, data, blocks = BUPS[name]
    raw = vmem(file_name, comment, language, date, data, blocks)
    if name == "truncated":
        raw = raw[:-100]
    return raw


# -------------------------------------------------------------- 3.x oracle

def import_ymir(repo_root):
    sys.path.insert(0, repo_root)
    from emulator_utils import ymir_manager
    return ymir_manager


def listing(ymir, path):
    return [{"filename": s["filename"], "comment": s["comment"], "size": s["size"]}
            for s in ymir.parse_saturn_backup_ram(path)]


def extractions(ymir, paths, path, names, work, label):
    out = {}
    for name in names:
        target = paths.check(os.path.join(work, f"{label}-{len(out)}.bup"))
        result = ymir.extract_saturn_save(path, name, target)
        out[name] = {"ok": False} if result is None else {"ok": True, "sha256": file_sha256(target), "size": os.path.getsize(target)}
    return out


def run_oracle(ymir, paths, fixtures, parity, debug):
    rams_dir = paths.check(os.path.join(paths.sandbox, "rams"))
    work = paths.check(os.path.join(paths.sandbox, "work"))
    for folder in (rams_dir, work, os.path.join(fixtures, "rams"), os.path.join(fixtures, "bups")):
        os.makedirs(paths.check(folder), exist_ok=True)

    images = {}
    for name, (ram, interleaved) in build_rams().items():
        image = ram.image(interleaved)
        path = paths.check(os.path.join(rams_dir, f"{name}.bin"))
        with open(path, "wb") as f:
            f.write(image)
        with zipfile.ZipFile(paths.check(os.path.join(fixtures, "rams", f"{name}.bin.zip")), "w",
                             zipfile.ZIP_DEFLATED, compresslevel=9) as zf:
            info = zipfile.ZipInfo(f"{name}.bin", ZIP_TIME)
            info.compress_type = zipfile.ZIP_DEFLATED
            zf.writestr(info, image)
        listed = listing(ymir, path)
        images[name] = {
            "sha256": sha256(image),
            "size": len(image),
            "listing": listed,
            "extract": extractions(ymir, paths, path, [s["filename"] for s in listed], work, name),
        }
        if file_sha256(path) != images[name]["sha256"]:
            sys.exit(f"parity_bup: reading {name} changed it")

    for name in BUPS:
        with open(paths.check(os.path.join(fixtures, "bups", f"{name}.bup")), "wb") as f:
            f.write(bup_bytes(name))

    restores = {}
    for case, image, bup in RESTORES:
        target = paths.check(os.path.join(work, f"{case}.bin"))
        shutil.copyfile(os.path.join(rams_dir, f"{image}.bin"), target)
        source = paths.check(os.path.join(work, f"{case}.bup"))
        with open(source, "wb") as f:
            f.write(bup_bytes(bup))
        ok = ymir.import_saturn_save(target, source, overwrite=True)
        listed = listing(ymir, target)
        restores[case] = {
            "image": image,
            "bup": bup,
            "ok": bool(ok),
            "sha256": file_sha256(target),
            "listing": listed,
            "extract": extractions(ymir, paths, target, [s["filename"] for s in listed], work, case),
        }
        shutil.copyfile(target, paths.check(os.path.join(debug, f"{case}.bin")))
    return images, restores


# ------------------------------------------------------------ 3.x core_logic

class FixedDatetime(dt.datetime):
    @classmethod
    def now(cls, tz=None):
        return T_BACKUP if tz is not None else T_BACKUP.replace(tzinfo=None)


def import_core(repo_root, sandbox, user_site):
    if user_site and os.path.isdir(user_site):
        site.addsitedir(user_site)
    sys.path.insert(0, repo_root)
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
            sys.exit(f"parity_bup: {label} is outside the sandbox: {folder!r}")
    core_logic.datetime = FixedDatetime
    return core_logic


def ymir_profile(path, save_id):
    return {"emulator": "Ymir", "saturn_save_id": save_id, "paths": [path]}


def make_3x_zip(core_logic, paths, parity):
    """The zip SaveState 3.x writes for a Ymir profile (manifest schema 1)."""
    folder = paths.check(os.path.join(paths.sandbox, "zip3x"))
    os.makedirs(folder, exist_ok=True)
    ram = paths.check(os.path.join(folder, "bup-int.bin"))
    shutil.copyfile(os.path.join(paths.sandbox, "rams", "basic.bin"), ram)
    archive = paths.check(os.path.join(paths.sandbox, "backup_3x.zip"))
    compression, level = core_logic._get_compression_settings("standard")
    # A relative path (the working folder is the sandbox): the manifest keeps it.
    profile = ymir_profile(os.path.join("zip3x", "bup-int.bin"), "NIGHTS_DATA")
    ok, message = core_logic._perform_ymir_backup("NiGHTS", profile, archive, compression, level)
    if not ok:
        sys.exit(f"parity_bup: 3.x zip failed: {message}")
    with zipfile.ZipFile(archive) as zf:
        members = zf.namelist()
        manifest = json.loads(zf.read("savestate/manifest.json"))
        bup_sha = sha256(zf.read("NIGHTS_DATA.bup"))
    shutil.copyfile(archive, paths.check(os.path.join(parity, "backup_3x.zip")))
    for field in ("created_at", "app_version", "platform"):
        manifest[field] = f"<{field}>"
    return {"members": members, "manifest": manifest, "bup_sha256": bup_sha,
            "profile": profile, "image": "basic"}


def restore_4x(core_logic, ymir, paths, fixtures, parity, debug, zip_4x):
    """The 3.x restore of a 4.0 backup of NIGHTS_DATA (made from `basic`)
    into `fragmented`, where that save is not, and into `basic` after the
    4.0 import of nights-same changed it."""
    shutil.copyfile(zip_4x, paths.check(os.path.join(parity, "backup_4x.zip")))
    with zipfile.ZipFile(zip_4x) as zf:
        members = zf.namelist()
    out = {"members": members, "cases": {}}
    for case, image in (("into-fragmented", "fragmented"), ("into-basic", "basic")):
        folder = paths.check(os.path.join(paths.sandbox, "restore4x", case))
        os.makedirs(folder, exist_ok=True)
        ram = paths.check(os.path.join(folder, "bup-int.bin"))
        with zipfile.ZipFile(os.path.join(fixtures, "rams", f"{image}.bin.zip")) as zf:
            with open(ram, "wb") as f:
                f.write(zf.read(f"{image}.bin"))
        ok, message = core_logic._perform_ymir_restore("NiGHTS", ymir_profile(ram, "NIGHTS_DATA"), zip_4x)
        listed = listing(ymir, ram)
        out["cases"][case] = {
            "image": image,
            "ok": bool(ok),
            "sha256": file_sha256(ram),
            "listing": listed,
            "extract": extractions(ymir, paths, ram, [s["filename"] for s in listed], folder, case),
        }
        shutil.copyfile(ram, paths.check(os.path.join(debug, f"restore-4x-{case}.bin")))
    return out


def write_json(paths, path, data):
    with open(paths.check(path), "w", encoding="utf-8", newline="\n") as f:
        json.dump(data, f, indent=2, ensure_ascii=False)
        f.write("\n")


def main():
    mode = sys.argv[1]
    repo_root, sandbox, user_site, fixtures, parity, debug = sys.argv[2:8]
    sandbox = os.path.realpath(sandbox)
    for var in ("LOCALAPPDATA", "APPDATA", "TEMP", "TMP", "HOME", "USERPROFILE",
                "XDG_DATA_HOME", "XDG_CONFIG_HOME"):
        if not inside(os.environ.get(var, ""), sandbox):
            sys.exit(f"parity_bup: environment variable {var} is outside the sandbox")
    paths = Paths(sandbox, fixtures, parity, debug)
    for folder in (fixtures, parity, debug):
        os.makedirs(paths.check(folder), exist_ok=True)
    ymir = import_ymir(repo_root)
    python = {"version": sys.version.split()[0], "platform": sys.platform}

    if mode == "oracle":
        images, restores = run_oracle(ymir, paths, fixtures, parity, debug)
        core_logic = import_core(repo_root, sandbox, user_site)
        zip_3x = make_3x_zip(core_logic, paths, parity)
        write_json(paths, os.path.join(parity, "bup.json"), {
            "about": "Written by `cargo xtask parity-bup` from the Python 3.x. Do not edit.",
            "images": images,
            "restores": restores,
            "zip_3x": zip_3x,
            "python": python,
        })
    elif mode == "restore-4x":
        zip_4x = os.path.realpath(sys.argv[8])
        if not inside(zip_4x, sandbox):
            sys.exit("parity_bup: the 4.0 zip is outside the sandbox")
        core_logic = import_core(repo_root, sandbox, user_site)
        result = restore_4x(core_logic, ymir, paths, fixtures, parity, debug, zip_4x)
        result["about"] = "Written by `cargo xtask parity-bup` from the Python 3.x. Do not edit."
        result["python"] = python
        write_json(paths, os.path.join(parity, "restore_4x.json"), result)
    else:
        sys.exit(f"parity_bup: unknown mode {mode!r}")


if __name__ == "__main__":
    main()
