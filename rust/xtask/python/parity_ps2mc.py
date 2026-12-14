"""Runs the SaveState 3.x PS2 memory card code (mymc+) as a black-box oracle.

Called by `cargo xtask parity-ps2mc` (rust/xtask/src/ps2mc.rs). The Rust
crate ss-ps2mc is written from the memory card format, not from this code:
this script only records what 3.x does, so the Rust tests can compare.

Usage:
    python -B parity_ps2mc.py <repo_root> <sandbox> <fixtures_dir> <parity_dir> <debug_dir>

What it does, all inside <sandbox>:
1. Builds synthetic memory cards with fake saves through mymc+ (fixed clock)
   and writes them, zipped, to <fixtures_dir>/cards/<card>.ps2.zip.
2. For every card: the 3.x listing (`find_pcsx2_profiles`) and the 3.x
   extraction of every save folder (`_recursive_extract_ps2_save_dir`, the
   first half of `backup_pcsx2_save`).
3. Restore cases: copies a card, runs the 3.x `restore_pcsx2_save` from a
   folder (what the restore dialog does after extracting the zip), and
   records the SHA-256 of the card it leaves. The folder is also written,
   zipped, to <fixtures_dir>/sources/<case>.zip; the card after the restore
   goes to <debug_dir> (not committed) for comparing bytes by hand.
4. Writes everything to <parity_dir>/ps2mc.json, and the Shift-JIS table
   3.x decodes save titles with to <parity_dir>/shift_jis.json.

Safety: the caller points LOCALAPPDATA, APPDATA, TEMP, HOME and the XDG
folders into <sandbox>; this script checks that again and checks that every
file it writes is inside <sandbox> or one of the three output folders. No
memory card outside <sandbox> is ever opened.
"""

import hashlib
import json
import os
import random
import shutil
import struct
import sys
import time
import zipfile

# Fixed clocks (UTC seconds): T0 builds the cards, T1 runs the restores.
T0 = 1714566896  # 2024-05-01 12:34:56 UTC
T1 = 1797154200  # 2026-12-13 08:50:00 UTC
ZIP_TIME = (2026, 12, 13, 0, 0, 0)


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
            sys.exit(f"parity_ps2mc: refusing to write outside the sandbox: {path!r}")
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


def filler(size):
    """Data that compresses well, for the card that is nearly full."""
    return (b"SaveState filler " * (size // 17 + 1))[:size]


def icon_sys(title, line_offset, magic=b"PS2D", size=964):
    """An icon.sys file: header, colours, lights, title, icon names."""
    head = struct.pack("<4sHHII", magic, 0, line_offset, 0, 0x60)
    colours = struct.pack("<16I", *([0x80] * 16))
    lights = struct.pack("<28f", *([0.5] * 28))
    names = b"".join(n.ljust(64, b"\0") for n in (b"list.ico", b"copy.ico", b"del.ico"))
    data = head + colours + lights + title.ljust(68, b"\0")[:68] + names + b"\0" * 512
    assert len(data) == 964
    return (data + b"\0" * size)[:size]


SJIS = "shift_jis"

# Card recipes. Each step is applied in order with the mymc+ API:
#   ("mkdir", path) | ("file", path, bytes) | ("rmdir", path) | ("remove", path)
CARDS = {}

CARDS["basic"] = (True, [
    ("mkdir", "BASLUS-20001SAVE"),
    ("file", "BASLUS-20001SAVE/icon.sys", icon_sys(b"SaveState Test Slot 1", 15)),
    ("file", "BASLUS-20001SAVE/list.ico", fake_bytes("list", 2500)),
    ("file", "BASLUS-20001SAVE/BASLUS-20001SAVE", fake_bytes("main", 1024)),
    ("file", "BASLUS-20001SAVE/a_b", fake_bytes("a_b", 1)),
    ("file", "BASLUS-20001SAVE/AB", b""),
    ("file", "BASLUS-20001SAVE/Zeta", fake_bytes("zeta", 1023)),
    ("file", "BASLUS-20001SAVE/alpha", fake_bytes("alpha", 1025)),
    ("file", "BASLUS-20001SAVE/_under", fake_bytes("under", 2048)),
    ("mkdir", "BESLES-50002DATA"),
    ("file", "BESLES-50002DATA/icon.sys",
     icon_sys("ＦＩＮＡＬ　ＴＥＳＴ　".encode(SJIS) + "データ〜その１".encode(SJIS),
              len("ＦＩＮＡＬ　ＴＥＳＴ　".encode(SJIS)))),
    ("file", "BESLES-50002DATA/view.ico", fake_bytes("view", 4100)),
    ("file", "BESLES-50002DATA/SYS", fake_bytes("sys", 300)),
    ("mkdir", "BISLPS-25003"),
    ("file", "BISLPS-25003/DATA", fake_bytes("big", 40000)),
    ("mkdir", "BADICON"),
    ("file", "BADICON/icon.sys", icon_sys(b"Too short", 0, size=900)),
    ("mkdir", "BADMAGIC"),
    ("file", "BADMAGIC/icon.sys", icon_sys(b"Wrong magic", 0, magic=b"PS2X")),
    ("mkdir", "WEIRDTITLE"),
    ("file", "WEIRDTITLE/icon.sys",
     icon_sys(b"AB\x80CD\x81\x20EF\xfd\x87\x40\xa5\x81\x60 \x81\x7c\x81\x91\x82", 100)),
    ("mkdir", "LONGTITLE"),
    ("file", "LONGTITLE/icon.sys",
     icon_sys(("  " + "Ａ" * 40).encode(SJIS)[:68], 7, size=2000)),
    ("file", "ROOTFILE", fake_bytes("rootfile", 10)),
])

CARDS["fragmented"] = (True, [
    *[step for n in range(1, 7) for step in (
        ("mkdir", f"S{n}"),
        ("file", f"S{n}/icon.sys", icon_sys(f"Save number {n}".encode(SJIS), 5)),
        ("file", f"S{n}/DATA{n}", fake_bytes(f"s{n}", 1500 * n)),
        ("file", f"S{n}/EXTRA", fake_bytes(f"extra{n}", 700)),
    )],
    ("rmdir", "S2"),
    ("rmdir", "S4"),
    ("remove", "S5/EXTRA"),
    ("mkdir", "S7"),
    *[("file", f"S7/F{i:02}", fake_bytes(f"s7-{i}", 900 + 37 * i)) for i in range(9)],
    ("remove", "S3/DATA3"),
])

CARDS["noecc"] = (False, [
    ("mkdir", "BASCUS-97001"),
    ("file", "BASCUS-97001/icon.sys", icon_sys(b"No ECC card", 3)),
    ("file", "BASCUS-97001/DATA", fake_bytes("noecc", 5000)),
    ("mkdir", "BASCUS-97002"),
    ("file", "BASCUS-97002/DATA", fake_bytes("noecc2", 2000)),
])

CARDS["nested"] = (True, [
    ("mkdir", "NESTSAVE"),
    ("file", "NESTSAVE/icon.sys", icon_sys(b"Nested save", 0)),
    ("file", "NESTSAVE/TOP", fake_bytes("top", 1200)),
    ("mkdir", "NESTSAVE/SUB"),
    ("file", "NESTSAVE/SUB/INNER", fake_bytes("inner", 3000)),
    ("mkdir", "NESTSAVE/SUB/DEEP"),
    ("file", "NESTSAVE/SUB/DEEP/LEAF", fake_bytes("leaf", 10)),
    ("mkdir", "PLAIN"),
    ("file", "PLAIN/DATA", fake_bytes("plain", 100)),
])

CARDS["full"] = (True, [
    ("mkdir", "FILLER"),
    ("file", "FILLER/BIG", filler((8135 - 3 - 2 - 12) * 1024)),
    ("mkdir", "SMALL"),
    ("file", "SMALL/DATA", fake_bytes("small", 1000)),
])

CARDS["empty"] = (True, [])

# A folder tree that 3.x cannot extract from a card (sub-folders), restored
# from disk directly.
NESTED_TREE = [
    ("icon.sys", icon_sys(b"Nested save", 0)),
    ("TOP", fake_bytes("top", 1200)),
    ("SUB/INNER", fake_bytes("inner", 3000)),
    ("SUB/DEEP/LEAF", fake_bytes("leaf", 10)),
    ("SUB/EMPTYFILE", b""),
]

# Restore cases: (name, target card, source, save folder on the card).
# A source is ("export", card, folder) or ("tree", "nested").
RESTORES = [
    ("same-card-replace", "basic", ("export", "basic", "BASLUS-20001SAVE"), "BASLUS-20001SAVE"),
    ("new-save-on-empty-card", "empty", ("export", "basic", "BESLES-50002DATA"), "BESLES-50002DATA"),
    ("replace-in-fragmented", "fragmented", ("export", "basic", "BASLUS-20001SAVE"), "S5"),
    ("new-save-in-fragmented", "fragmented", ("export", "basic", "BISLPS-25003"), "BISLPS-25003"),
    ("grow-in-fragmented", "fragmented", ("export", "fragmented", "S7"), "S1"),
    ("shrink", "basic", ("export", "basic", "BESLES-50002DATA"), "BISLPS-25003"),
    ("no-ecc-card", "noecc", ("export", "basic", "BISLPS-25003"), "BASCUS-97001"),
    ("nested-into-empty-card", "empty", ("tree", "nested"), "NESTSAVE"),
    ("replace-nested-save", "nested", ("export", "basic", "BESLES-50002DATA"), "NESTSAVE"),
    ("card-too-full", "full", ("export", "basic", "BISLPS-25003"), "NEWSAVE"),
]


# ------------------------------------------------------------------ helpers

def write_zip(paths, zip_path, entries):
    """A zip with fixed times, so the same input gives the same bytes."""
    paths.check(zip_path)
    os.makedirs(os.path.dirname(zip_path), exist_ok=True)
    with zipfile.ZipFile(zip_path, "w") as zf:
        for name, data in entries:
            info = zipfile.ZipInfo(name, date_time=ZIP_TIME)
            info.compress_type = zipfile.ZIP_DEFLATED
            info.external_attr = 0o644 << 16
            zf.writestr(info, data, compresslevel=9)


def walk_files(root):
    """Files under root in os.walk order (what 3.x walks), with their data."""
    out = []
    for folder, dirs, files in os.walk(root):
        rel = os.path.relpath(folder, root)
        for name in files:
            path = name if rel == "." else os.path.join(rel, name)
            with open(os.path.join(folder, name), "rb") as f:
                out.append((path.replace(os.sep, "/"), f.read()))
    return out


def inject_order(root):
    """The order in which 3.x creates folders and files on the card: for each
    folder os.walk gives, first its sub-folders, then its files."""
    order = []
    for folder, dirs, files in os.walk(root):
        rel = os.path.relpath(folder, root)
        prefix = "" if rel == "." else rel.replace(os.sep, "/") + "/"
        order += [f"dir:{prefix}{d}" for d in dirs]
        order += [f"file:{prefix}{f}" for f in files]
    return order


def hide(text, sandbox):
    return text.replace(sandbox, "<SANDBOX>") if isinstance(text, str) else text


# --------------------------------------------------------------------- main

def main():
    repo_root, sandbox, fixtures, parity, debug = sys.argv[1:6]
    paths = Paths(sandbox, fixtures, parity, debug)
    sandbox = paths.sandbox

    for var in ("LOCALAPPDATA", "APPDATA", "TEMP", "TMP", "HOME", "USERPROFILE",
                "XDG_DATA_HOME", "XDG_CONFIG_HOME"):
        value = os.environ.get(var)
        if not value or not inside(value, sandbox):
            sys.exit(f"parity_ps2mc: environment variable {var} is outside the sandbox: {value!r}")

    sys.path.insert(0, repo_root)
    from emulator_utils.pcsx2_mymc import ps2mc as mcmod
    from emulator_utils.pcsx2_mymc.ps2mc_dir import time_to_tod
    from emulator_utils import pcsx2_manager

    def set_clock(seconds):
        mcmod.tod_now = lambda: time_to_tod(seconds)

    cards_dir = os.path.join(sandbox, "cards")
    os.makedirs(paths.check(cards_dir))
    result = {
        "about": "Written by `cargo xtask parity-ps2mc` from the Python 3.x (mymc+). Do not edit.",
        "clock_cards_utc": T0,
        "clock_restores_utc": T1,
        "cards": {},
        "restores": [],
    }

    # 1. Cards.
    set_clock(T0)
    for name, (with_ecc, steps) in CARDS.items():
        path = paths.check(os.path.join(cards_dir, name + ".ps2"))
        with open(path, "w+b") as f:
            mc = mcmod.ps2mc(f, params=(with_ecc, 512, 16, 16384))
            for step in steps:
                if step[0] == "mkdir":
                    mc.mkdir(step[1])
                elif step[0] == "file":
                    out = mc.open(step[1], "wb")
                    out.write(step[2])
                    out.close()
                elif step[0] == "rmdir":
                    mc.rmdir(step[1])
                elif step[0] == "remove":
                    mc.remove(step[1])
            mc.close()
        with open(path, "rb") as f:
            data = f.read()
        write_zip(paths, os.path.join(fixtures, "cards", name + ".ps2.zip"), [(name + ".ps2", data)])
        result["cards"][name] = {"ecc": with_ecc, "size": len(data), "sha256": sha256(data)}

    # 2. Listing and extraction, read-only.
    export_root = os.path.join(sandbox, "export")
    for name in CARDS:
        path = os.path.join(cards_dir, name + ".ps2")
        before = file_sha256(path)
        profiles = pcsx2_manager.find_pcsx2_profiles(path) or []
        listing = [{"save_dir": p["save_dir"], "name": p["name"], "id": p["id"]} for p in profiles]
        exports = {}
        with open(path, "rb") as f:
            mc = mcmod.ps2mc(f, ignore_ecc=True)
            try:
                for entry in listing:
                    folder = entry["save_dir"].strip("/")
                    target = paths.check(os.path.join(export_root, name, folder))
                    pcsx2_manager._recursive_extract_ps2_save_dir(mc, entry["save_dir"], target)
                    exports[folder] = [
                        {"path": p, "size": len(d), "sha256": sha256(d)} for p, d in walk_files(target)
                    ]
            finally:
                mc.close()
        card = result["cards"][name]
        card["listing"] = listing
        card["exports"] = exports
        card["unchanged_by_reading"] = file_sha256(path) == before

    # 3. Restores.
    set_clock(T1)
    restore_root = os.path.join(sandbox, "restore")
    for case, target_card, source, save_dir in RESTORES:
        if source[0] == "export":
            folder = os.path.join(export_root, source[1], source[2])
        else:
            folder = paths.check(os.path.join(sandbox, "trees", source[1]))
            for rel, data in NESTED_TREE:
                file_path = paths.check(os.path.join(folder, *rel.split("/")))
                os.makedirs(os.path.dirname(file_path), exist_ok=True)
                with open(file_path, "wb") as f:
                    f.write(data)
        files = walk_files(folder)
        write_zip(paths, os.path.join(fixtures, "sources", case + ".zip"), files)

        card = paths.check(os.path.join(restore_root, case + ".ps2"))
        os.makedirs(os.path.dirname(card), exist_ok=True)
        shutil.copyfile(os.path.join(cards_dir, target_card + ".ps2"), card)
        before = file_sha256(card)
        ok, message = pcsx2_manager.restore_pcsx2_save("Parity " + case, card, folder, save_dir)
        after = file_sha256(card)
        debug_card = paths.check(os.path.join(debug, case + ".ps2"))
        os.makedirs(debug, exist_ok=True)
        shutil.copyfile(card, debug_card)
        listing = pcsx2_manager.find_pcsx2_profiles(card) or []
        result["restores"].append({
            "case": case,
            "target_card": target_card,
            "source": list(source),
            "source_zip": f"sources/{case}.zip",
            "save_dir": save_dir,
            "inject_order": inject_order(folder),
            "ok": ok,
            "message": hide(message, sandbox),
            "card_changed": after != before,
            "card_sha256": after,
            "listing_after": [p["save_dir"] for p in listing],
        })

    result["python"] = {"version": sys.version.split()[0], "platform": sys.platform}
    out = paths.check(os.path.join(parity, "ps2mc.json"))
    os.makedirs(parity, exist_ok=True)
    with open(out, "w", encoding="utf-8", newline="\n") as f:
        json.dump(result, f, indent=2, ensure_ascii=False)
        f.write("\n")

    # 4. The Shift-JIS table 3.x decodes save titles with.
    out = paths.check(os.path.join(parity, "shift_jis.json"))
    with open(out, "w", encoding="utf-8", newline="\n") as f:
        json.dump(shift_jis_table(), f, indent=1, ensure_ascii=False)
        f.write("\n")


def shift_jis_table():
    """How Python's shift_jis codec with errors="replace" decodes every
    single byte and every two-byte sequence starting with a byte >= 0x80.

    "single" has one character per byte value 0..255. "pairs" has, for
    each lead byte that starts at least one character, one character per
    trail byte 0x40..0xFC, U+0000 where the pair is not a character. Every
    other two-byte sequence decodes as U+FFFD followed by the trail byte
    decoded alone; that rule is checked here, so the table can stay small.
    """
    def decode(data):
        return data.decode("shift_jis", errors="replace")

    single = "".join(decode(bytes([b])) for b in range(256))
    assert len(single) == 256
    pairs = {}
    for lead in range(0x80, 0x100):
        if 0xA1 <= lead <= 0xDF:
            continue
        row = []
        for trail in range(0x100):
            text = decode(bytes([lead, trail]))
            if len(text) == 1 and text != "\ufffd":
                assert 0x40 <= trail <= 0xFC, (lead, trail)
                row.append(text)
            else:
                assert text == "\ufffd" + single[trail], (lead, trail, text)
                if 0x40 <= trail <= 0xFC:
                    row.append("\0")
        if any(c != "\0" for c in row):
            pairs[f"{lead:02X}"] = "".join(row)
    # Whole strings too, mostly bytes >= 0x80, to check how decoding goes
    # on after a bad pair.
    rng = random.Random(2412)
    samples = []
    for _ in range(300):
        data = bytes(rng.choice((rng.randrange(0x80, 0x100), rng.randrange(0x40, 0x100)))
                     for _ in range(rng.randrange(1, 24)))
        samples.append({"bytes": data.hex(), "text": decode(data)})
    return {
        "about": "Written by `cargo xtask parity-ps2mc` from Python's shift_jis codec. Do not edit.",
        "python": sys.version.split()[0],
        "single": single,
        "pairs": pairs,
        "samples": samples,
    }


if __name__ == "__main__":
    main()
