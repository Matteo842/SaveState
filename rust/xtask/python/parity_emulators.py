"""Runs the SaveState 3.x emulator code as a black-box oracle.

Called by `cargo xtask parity-emulators` (rust/xtask/src/emulators.rs). The
Rust crate ss-emulators is a rewrite of that code; this script only records
what 3.x does on synthetic emulator folders, so the Rust tests can compare.

Usage:
    python -B parity_emulators.py <repo_root> <sandbox> <user_site> <cases.json> <worlds_dir> <out_dir>

<worlds_dir>/w01, w02, ... hold the trees of the worlds of cases.json, in
order, already built by the xtask (ss_emulators::fixture::build_world).
Neutral folder names: the recognition looks at every part of the path, so
a world called "eden-and-yuzu" would be taken for Eden. For every world this script
writes <out_dir>/<name>.json with:
- scans: for each dropped target, the real
  `emulator_manager.detect_and_find_profiles` (the emulator key it picked
  and the profiles of the ported finders: yuzu family, shadPS4, KytyPS5, PPSSPP, RPCS3, Vita3K, Ryujinx, Citra/Azahar, Dolphin, Cemu, mGBA, Snes9x, SameBoy, PCSX2, xemu, DuckStation, Xenia, gopher64, Mednafen/Mednaffe, DeSmuME, xbased, ares, RetroArch, Flycast, Ymir, melonDS; the finders of the other
  emulators are replaced by a recorder that returns nothing; PCSX2 games also
  record `save_dir`, the folder on the card; Ymir games record
  `saturn_save_id`, the save in the backup RAM; ares and melonDS scans also
  record `saves_path_not_set`, true when the 3.x finder returned None, which
  the 3.x window turns into "set the Saves path in ares" (melonDS: "pick
  the ROM folder"); RetroArch: the 3.x finder
  lists cores, so every core is opened in turn as the 3.x window does and
  its games are recorded with `label` = the core and `profile` = the name
  3.x gave the profile, `<core> - <name>`);
- recognize: `is_known_emulator` and the key `detect_and_find_profiles`
  picks, with every finder replaced by the recorder.

Each world runs with its own user folders (APPDATA, USERPROFILE, HOME,
XDG_*) inside the world, and `platform.system()` answers the world's OS,
so the Linux rules run on Windows too. While the 3.x Dolphin finder runs,
`winreg` is a fake module that answers only the world's "registry"
values: the real registry is never read. While the 3.x SameBoy finder
runs (it guesses folders on every drive C: to Z:), folder checks outside
the world answer "missing" and SaveState's own settings are empty, so no
real disk or real setting reaches a result. The same while the 3.x melonDS
finder runs (it guesses ROM folders on every drive and walks them): folder
checks outside the world answer "missing" and SaveState's own profiles
(read to skip other emulators' folders) are empty. Every path in a result has the
world's root replaced by <ROOT> and uses "/".

Safety: the caller points LOCALAPPDATA, APPDATA, TEMP, HOME and the XDG
folders into <sandbox>; this script checks that again, and that every
world and every output file is inside <sandbox> or <out_dir>.
"""

import json
import os
import platform
import site
import sys

YUZU_FAMILY = ("yuzu", "lichii", "eglantine", "eden", "citron")
# Emulators whose real 3.x finder runs in the scans.
PORTED = YUZU_FAMILY + ("shadps4", "kyty", "ppsspp", "rpcs3", "vita3k", "ryujinx", "citra", "azahar", "dolphin", "cemu", "mgba", "snes9x", "sameboy", "pcsx2", "xemu", "duckstation", "xenia", "gopher64", "mednafen", "mednaffe", "desmume", "xbased", "ares", "retroarch", "flycast", "ymir", "melonds")
USER_VARS = ("APPDATA", "LOCALAPPDATA", "USERPROFILE", "HOME", "XDG_CONFIG_HOME", "XDG_DATA_HOME", "PROGRAMDATA", "XBASED_CONFIG")


def inside(path, root):
    path = os.path.normcase(os.path.realpath(path))
    root = os.path.normcase(os.path.realpath(root))
    return path == root or path.startswith(root + os.sep)


def native(root, rel):
    return os.path.join(root, *[p for p in rel.split("/") if p])


def rel(root, path):
    path = str(path)
    if path.startswith(root):
        path = "<ROOT>" + path[len(root):]
    return path.replace("\\", "/")


# The root folder of the world being run.
CURRENT_ROOT = [None]
# Registry values of the current world: "HKCU\\<key>\\<value>" -> value.
REGISTRY = {}


def in_world_only(root):
    """Patches the os.path checks so that paths outside `root` look
    missing; returns a function that undoes it."""
    real = {name: getattr(os.path, name) for name in ("isdir", "isfile", "exists")}

    def guard(check):
        def patched(path):
            try:
                if not inside(path, root):
                    return False
            except (TypeError, ValueError):
                return False
            return check(path)
        return patched

    for name, check in real.items():
        setattr(os.path, name, guard(check))

    def undo():
        for name, check in real.items():
            setattr(os.path, name, check)
    return undo


def fake_winreg():
    """A `winreg` stand-in that serves REGISTRY (HKEY_CURRENT_USER only)."""
    import types

    module = types.ModuleType("winreg")
    module.HKEY_CURRENT_USER = "HKCU"
    module.HKEY_LOCAL_MACHINE = "HKLM"

    class Key:
        def __init__(self, path):
            self.path = path

        def __enter__(self):
            return self

        def __exit__(self, *exc):
            return False

        def Close(self):
            pass

    def open_key(hive, sub_key, *args, **kwargs):
        path = f"{hive}\\{sub_key}"
        if not any(name.startswith(path + "\\") for name in REGISTRY):
            raise OSError(2, "fake registry: no such key", path)
        return Key(path)

    def query_value(key, name):
        full = f"{key.path}\\{name}"
        if full not in REGISTRY:
            raise OSError(2, "fake registry: no such value", full)
        value = REGISTRY[full]
        return value, (4 if isinstance(value, int) else 1)

    module.OpenKey = open_key
    module.QueryValueEx = query_value
    return module


def set_world_env(world, root):
    for name in USER_VARS:
        os.environ.pop(name, None)
    home = os.path.join(root, "home")
    os.environ["HOME"] = home
    os.environ["USERPROFILE"] = home
    if world.get("os", "windows") == "windows":
        os.environ["APPDATA"] = os.path.join(root, "appdata")
    for name, value in (world.get("env") or {}).items():
        os.environ[name] = native(root, value)
    REGISTRY.clear()
    for name, value in (world.get("registry") or {}).items():
        REGISTRY[name] = native(root, value) if isinstance(value, str) else value
    system = "Linux" if world.get("os") == "linux" else "Windows"
    platform.system = lambda: system


def main():
    repo, sandbox, user_site, cases_path, worlds_dir, out_dir = sys.argv[1:7]
    for name in ("LOCALAPPDATA", "APPDATA", "TEMP", "HOME", "XDG_CONFIG_HOME", "XDG_DATA_HOME", "PROGRAMDATA"):
        value = os.environ.get(name)
        if not value or not inside(value, sandbox):
            sys.exit(f"{name} must point inside the sandbox, not {value!r}")
    if not inside(worlds_dir, sandbox):
        sys.exit("worlds must be inside the sandbox")
    os.makedirs(out_dir, exist_ok=True)

    sys.path.insert(0, repo)
    if user_site and os.path.isdir(user_site):
        site.addsitedir(user_site)
    from emulator_utils import emulator_manager as em

    recorded = []
    # What the last real finder returned (None and [] both become [] in
    # detect_and_find_profiles).
    RAW = []
    # RetroArch: (core id, profile) of every core the 3.x window lists.
    RA_GAMES = []
    real_finders = {key: cfg["profile_finder"] for key, cfg in em.EMULATORS.items()}
    # The KytyPS5 launcher branch calls the module function directly.
    real_kyty = em.find_kytyps5_profiles

    def recorder(key, call_real):
        def finder(path):
            recorded.append(key)
            if not call_real:
                return []
            if key == "dolphin":
                # 3.x Dolphin imports winreg inside its functions: it gets
                # the fake while it runs (the .lnk reader keeps the real one).
                real_winreg = sys.modules.get("winreg")
                sys.modules["winreg"] = fake_winreg()
                try:
                    return real_finders[key](path)
                finally:
                    if real_winreg is None:
                        sys.modules.pop("winreg", None)
                    else:
                        sys.modules["winreg"] = real_winreg
            if key == "sameboy":
                from emulator_utils import sameboy_manager
                real_settings = sameboy_manager.load_settings
                sameboy_manager.load_settings = lambda: ({}, False)
                undo = in_world_only(CURRENT_ROOT[0])
                try:
                    return real_finders[key](path)
                finally:
                    undo()
                    sameboy_manager.load_settings = real_settings
            if key == "melonds":
                from emulator_utils import melonds_manager
                real_banned = melonds_manager._collect_profile_banned_dirs
                melonds_manager._collect_profile_banned_dirs = lambda: []
                undo = in_world_only(CURRENT_ROOT[0])
                try:
                    result = real_finders[key](path)
                finally:
                    undo()
                    melonds_manager._collect_profile_banned_dirs = real_banned
                RAW[:] = [result]
                return result
            result = real_kyty(path) if key == "kyty-launcher" else real_finders[key](path)
            RAW[:] = [result]
            if key == "retroarch":
                # The 3.x window: every core of the list in turn, then its
                # games (RetroArchSetupDialog, find_retroarch_profiles).
                from emulator_utils import retroarch_manager
                RA_GAMES.clear()
                for core in result or []:
                    for profile in retroarch_manager.find_retroarch_profiles(core["id"], path) or []:
                        RA_GAMES.append((core["id"], profile))
            return result
        return finder

    def use_finders(real_yuzu):
        for key in em.EMULATORS:
            em.EMULATORS[key]["profile_finder"] = recorder(key, real_yuzu and key in PORTED)
        launcher = recorder("kyty-launcher", real_yuzu)

        def kyty_launcher(path):
            result = launcher(path)
            recorded[-1] = "kyty"
            return result
        em.find_kytyps5_profiles = kyty_launcher

    with open(cases_path, encoding="utf-8") as f:
        cases = json.load(f)
    saved_env = dict(os.environ)
    real_system = platform.system
    for index, world in enumerate(cases["worlds"], 1):
        name = world["name"]
        root = os.path.join(worlds_dir, f"w{index:02}")
        if not inside(root, sandbox):
            sys.exit(f"world {name} is outside the sandbox")
        set_world_env(world, root)
        CURRENT_ROOT[:] = [root]
        try:
            scans = []
            use_finders(True)
            for target in world.get("scans", []):
                recorded.clear()
                RAW.clear()
                RA_GAMES.clear()
                result = em.detect_and_find_profiles(native(root, target))
                games = []
                profiles = (result[1] if result else None) or []
                if recorded and recorded[0] == "retroarch":
                    profiles = [dict(p, label=core, profile_prefix=core) for core, p in RA_GAMES]
                for profile in profiles:
                    game = {
                        "id": profile.get("id"),
                        "name": profile.get("name"),
                        "title_id": profile.get("title_id"),
                        "label": profile.get("label"),
                        "paths": [rel(root, p) for p in profile.get("paths", [])],
                    }
                    # PCSX2: the folder on the card (no other finder sets it).
                    if "save_dir" in profile:
                        game["save_dir"] = profile["save_dir"]
                    # Ymir: the save in the backup RAM.
                    if "saturn_save_id" in profile:
                        game["saturn_save_id"] = profile["saturn_save_id"]
                    # RetroArch: the profile name 3.x made (drop_event_logic
                    # `_add_emulator_profiles`, prefix the core id).
                    if "profile_prefix" in profile:
                        from emulator_utils.retroarch_manager import RETROARCH_UNSORTED_CORE_ID
                        prefix = profile["profile_prefix"]
                        if prefix == RETROARCH_UNSORTED_CORE_ID:
                            prefix = "RetroArch"
                        game["profile"] = f"{prefix} - {profile.get('name', profile.get('id'))}"
                    games.append(game)
                scan = {"target": target, "key": recorded[0] if recorded else None, "games": games}
                if scan["key"] in ("ares", "retroarch", "melonds"):
                    scan["saves_path_not_set"] = bool(RAW) and RAW[0] is None
                scans.append(scan)
            recognize = []
            use_finders(False)
            for path in world.get("recognize", []):
                full = native(root, path)
                status, key = em.is_known_emulator(full)
                recorded.clear()
                em.detect_and_find_profiles(full)
                recognize.append({
                    "path": path,
                    "known": [status, key],
                    "detect": recorded[0] if recorded else None,
                })
        finally:
            os.environ.clear()
            os.environ.update(saved_env)
            platform.system = real_system
        out_file = os.path.join(out_dir, name + ".json")
        if not inside(out_file, out_dir):
            sys.exit(f"output {out_file} is outside {out_dir}")
        with open(out_file, "w", encoding="utf-8", newline="\n") as f:
            json.dump({"scans": scans, "recognize": recognize}, f, ensure_ascii=False, indent=1)
            f.write("\n")
        print(f"{name}: {sum(len(s['games']) for s in scans)} games, {len(recognize)} paths")


if __name__ == "__main__":
    main()
