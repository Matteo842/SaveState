"""Runs the SaveState 3.x drop and launcher code as a black-box oracle.

Called by `cargo xtask parity-sources` (rust/xtask/src/sources.rs). The Rust
crate ss-sources is a port of that code; this script only records what 3.x
does on the fixture trees, so the Rust tests can compare.

Usage:
    python -B parity_sources.py <repo_root> <sandbox> <user_site> <cases.json> <worlds_dir> <out_dir>
    python -B parity_sources.py --real <repo_root> <sandbox> <user_site> <folder> <out_file>

<worlds_dir>/<name> holds one tree per world of cases.json, already built by
the xtask (ss_sources::fixture::build_world). For every world this script
writes <out_dir>/<name>.json with:
- tables: URL rules, profile names, .url files, VDF texts, Steam registry
  lookups, ntpath/posixpath helpers (only where the world has them);
- links: what winshell reads from every .lnk file of the tree;
- steam: libraries, installed games, user folders;
- heroic, playnite, scans, anker: the launcher readers and the folder scan;
- drops: the real `DragDropHandler.dropEvent` on each drop of the world, with
  the windows and the search thread replaced by recorders, and for list
  drops the real `_handle_profile_analysis`.

Every path inside a result has the tree's root replaced by <SANDBOX>.

The emulator rules belong to ss-emulators, so they are replaced here by the
same stub the Rust test uses: a path containing "fakeemu" is a supported
emulator (key "fakeemu"), one containing "oldemu" a known unsupported one.

Safety: the caller points LOCALAPPDATA, APPDATA, TEMP, HOME and the XDG
folders into <sandbox>; this script checks that again, and checks that every
tree it reads and every file it writes is inside <sandbox> or <out_dir>.

--real (local only, results never committed): the same drops on the real
items of <folder> (each item alone, each item of its subfolders, and all
the top-level items together), with the real Steam, Heroic and Playnite of
the user, read only. TEMP and LOCALAPPDATA (where 3.x keeps its own data)
point into <sandbox>; every write that Python or winshell tries outside
<sandbox> is refused and listed in the output. The
xtask also checks that <folder> is byte-for-byte unchanged afterwards.
"""

import json
import os
import site
import sys
import types

SANDBOX_MARK = "<SANDBOX>"


def inside(path, root):
    path = os.path.normcase(os.path.realpath(path))
    root = os.path.normcase(os.path.realpath(root))
    return path == root or path.startswith(root + os.sep)


# ---------------------------------------------------------------------------
# Substitution of the root folder
# ---------------------------------------------------------------------------

class Root:
    def __init__(self, path):
        self.native = path
        self.qt = path.replace("\\", "/")

    def sub(self, text):
        return text.replace("<SANDBOX_ESC>", self.native.replace("\\", "\\\\")).replace(
            SANDBOX_MARK, self.native)

    def sub_value(self, value):
        if isinstance(value, str):
            return self.sub(value)
        if isinstance(value, list):
            return [self.sub_value(v) for v in value]
        if isinstance(value, dict):
            return {self.sub(k): self.sub_value(v) for k, v in value.items()}
        return value

    def unsub(self, value):
        if isinstance(value, str):
            return value.replace(self.native, SANDBOX_MARK).replace(self.qt, SANDBOX_MARK)
        if isinstance(value, (list, tuple)):
            return [self.unsub(v) for v in value]
        if isinstance(value, dict):
            return {self.unsub(k): self.unsub(v) for k, v in value.items()}
        return value

    def path(self, relative):
        return self.native + "\\" + relative.replace("/", "\\")


def error_name(error):
    return type(error).__name__


# ---------------------------------------------------------------------------
# Recorders for the parts of the window that 3.x drives
# ---------------------------------------------------------------------------

EVENTS = []
DETECT_HITS = []


class TrText(str):
    """`tr()` result that remembers its arguments."""
    args = ()


def fake_tr(text, *args):
    try:
        out = TrText(text.format(*args) if args else text)
    except (IndexError, KeyError, ValueError):
        out = TrText(text)
    out.args = tuple(str(a) for a in args)
    return out


def text_args(text):
    return list(getattr(text, "args", ()))


def record_message(title, args):
    EVENTS.append({"kind": "message", "title": str(title), "args": args})


def make_message_box(real):
    class FakeMessageBox:
        Icon = real.Icon
        StandardButton = real.StandardButton

        def __init__(self, *args, **kwargs):
            self.title = ""
            self.args = []
            if len(args) >= 3 and isinstance(args[1], str):
                self.title = str(args[1])
                self.args = text_args(args[2])

        def setWindowTitle(self, title):
            self.title = str(title)

        def setText(self, text):
            self.args = text_args(text)

        def show(self):
            record_message(self.title, self.args)

        def exec(self):
            record_message(self.title, self.args)
            return 0

        def __getattr__(self, name):
            return lambda *a, **k: None

        @staticmethod
        def warning(parent, title, text, *rest, **kwargs):
            record_message(title, text_args(text))
            return real.StandardButton.Ok

        information = warning
        critical = warning

        @staticmethod
        def question(parent, title, text, *rest, **kwargs):
            record_message(title, text_args(text))
            return real.StandardButton.No

    return FakeMessageBox


class FakeSignal:
    def connect(self, *args, **kwargs):
        pass

    def emit(self, *args, **kwargs):
        pass


class FakeDetectionThread:
    def __init__(self, **kwargs):
        self.progress = FakeSignal()
        self.finished = FakeSignal()
        self.cancellation_manager = None
        EVENTS.append({
            "kind": "detect",
            "game_install_dir": kwargs.get("game_install_dir"),
            "profile_name": kwargs.get("profile_name_suggestion"),
            "with_steam_games": kwargs.get("installed_steam_games_dict") is not None,
            "steam_app_id": kwargs.get("steam_app_id"),
            "game_executable": kwargs.get("game_executable"),
        })

    def start(self):
        pass

    def isRunning(self):
        return False


class FakeEmulatorDialog:
    def __init__(self, emulator_key, profiles, parent=None):
        EVENTS.append({
            "kind": "emulator",
            "key": emulator_key,
            "target": DETECT_HITS[-1] if DETECT_HITS else None,
        })

    def exec(self):
        return 0


def stub_is_known_emulator(path):
    lower = str(path).lower()
    if "fakeemu" in lower:
        return "supported", "fakeemu"
    if "oldemu" in lower:
        return "unsupported", "OldEmu"
    return "not_found", None


def stub_detect_emulator(target):
    if target and "fakeemu" in str(target).lower():
        DETECT_HITS.append(target)
        return "fakeemu", [{"id": "save1", "name": "Save 1", "paths": [str(target)]}]
    return None


class FakeStatusLabel:
    def setText(self, text):
        EVENTS.append({"kind": "status", "text": str(text)})


# ---------------------------------------------------------------------------
# 3.x import and patches
# ---------------------------------------------------------------------------

def import_3x(repo_root, user_site):
    if user_site and os.path.isdir(user_site):
        site.addsitedir(user_site)
    sys.path.insert(0, repo_root)
    os.environ.setdefault("QT_QPA_PLATFORM", "offscreen")

    from PySide6.QtWidgets import QApplication, QMessageBox, QWidget
    from PySide6.QtCore import QMimeData, QUrl

    app = QApplication.instance() or QApplication([])

    import pythoncom
    pythoncom.CoInitialize()
    import winshell

    from common import steam_utils, shortcut_utils, launcher_urls
    from launcher_utils import heroic_manager, playnite_manager, launcher_manager
    from emulator_utils import emulator_manager
    from gui_components import drop_event_logic, drag_drop_handler, multi_profile_dialog

    fake_box = make_message_box(QMessageBox)
    for module in (drop_event_logic, drag_drop_handler, multi_profile_dialog):
        module.tr = fake_tr
    drop_event_logic.QMessageBox = fake_box
    drag_drop_handler.QMessageBox = fake_box
    drop_event_logic.DetectionWorkerThread = FakeDetectionThread
    drag_drop_handler.DetectionWorkerThread = FakeDetectionThread
    drop_event_logic.EmulatorGameSelectionDialog = FakeEmulatorDialog
    emulator_manager.is_known_emulator = stub_is_known_emulator
    emulator_manager.detect_and_find_profiles = stub_detect_emulator

    real_dialog = multi_profile_dialog.MultiProfileDialog

    class RecordingDialog(real_dialog):
        def _record(self):
            event = {
                "kind": "dialog",
                "launcher": bool(self.launcher_mode),
                "items": [[name, path] for name, path in self.get_files_to_analyze()],
            }
            if self.launcher_mode:
                event["title"] = self.windowTitle()
            EVENTS.append(event)

        def exec(self):
            self._record()
            return 0

        def show(self):
            self._record()

    multi_profile_dialog.MultiProfileDialog = RecordingDialog

    class FakeMainWindow(QWidget):
        def __init__(self, steam_games):
            super().__init__()
            self.installed_steam_games_dict = steam_games
            self.profiles = {}
            self.status_label = FakeStatusLabel()
            self.current_settings = {"shorten_paths_enabled": False}
            self.overlay_widget = None
            self.fade_in_animation = None
            self.fade_out_animation = None
            self.loading_label = None
            self.cancellation_manager = None
            self.processing_cancelled = False
            self._detection_threads = []
            self.active_threads = {}

        def set_controls_enabled(self, enabled):
            pass

    return types.SimpleNamespace(
        app=app, QMimeData=QMimeData, QUrl=QUrl, winshell=winshell,
        steam_utils=steam_utils, shortcut_utils=shortcut_utils, launcher_urls=launcher_urls,
        heroic_manager=heroic_manager, playnite_manager=playnite_manager,
        launcher_manager=launcher_manager, drag_drop_handler=drag_drop_handler,
        MainWindow=FakeMainWindow,
    )


# ---------------------------------------------------------------------------
# Tables (no tree needed, except the .url files and Steam folders)
# ---------------------------------------------------------------------------

def read_url_3x(path):
    """The way 3.x reads a .url file everywhere (configparser, default encoding)."""
    import configparser
    try:
        config = configparser.ConfigParser()
        config.read(path)
        if "InternetShortcut" in config and "URL" in config["InternetShortcut"]:
            return {"url": config["InternetShortcut"]["URL"]}
        return {"url": None}
    except Exception as e:
        return {"error": error_name(e)}


def registry_lookup(lab, root, case):
    class Key:
        def __init__(self, values):
            self.values = values

        def __enter__(self):
            return self

        def __exit__(self, *exc):
            return False

    hives = {}
    for hive_name, code in (("hkcu", 1), ("hklm", 2)):
        if hive_name in case:
            values = {}
            for name, (kind, value) in case[hive_name].items():
                values[name] = root.sub(value) if kind == "text" else value
            hives[code] = values

    fake = types.ModuleType("winreg")
    fake.HKEY_CURRENT_USER = 1
    fake.HKEY_LOCAL_MACHINE = 2

    def open_key(hive, path):
        if hive not in hives:
            raise FileNotFoundError(path)
        return Key(hives[hive])

    def query_value(key, name):
        if name not in key.values:
            raise FileNotFoundError(name)
        return key.values[name], 1

    fake.OpenKey = open_key
    fake.QueryValueEx = query_value
    saved = sys.modules.get("winreg")
    sys.modules["winreg"] = fake
    try:
        return lab.steam_utils._find_steam_windows()
    finally:
        if saved is not None:
            sys.modules["winreg"] = saved
        else:
            del sys.modules["winreg"]


def run_tables(lab, root, tables):
    import ntpath
    import posixpath
    import vdf

    out = {}
    if "urls" in tables:
        out["urls"] = [
            [lab.launcher_urls.is_steam_url(u), lab.launcher_urls.is_known_launcher_url(u),
             lab.launcher_urls.get_steam_app_id(u)]
            for u in tables["urls"]
        ]
    if "names" in tables:
        out["names"] = [lab.shortcut_utils.sanitize_profile_name(n) for n in tables["names"]]
    if "url_files" in tables:
        out["url_files"] = [read_url_3x(root.path(p)) for p in tables["url_files"]]
    if "vdf_texts" in tables:
        results = []
        for text in tables["vdf_texts"]:
            try:
                results.append({"value": vdf.loads(text)})
            except Exception as e:
                results.append({"error": error_name(e)})
        out["vdf_texts"] = results
    if "registry" in tables:
        out["registry"] = [registry_lookup(lab, root, case) for case in tables["registry"]]
    if "ntpaths" in tables:
        out["ntpaths"] = [
            [ntpath.normpath(p), ntpath.basename(p), ntpath.dirname(p), list(ntpath.splitext(p)),
             ntpath.isabs(p), list(ntpath.splitroot(p))]
            for p in tables["ntpaths"]
        ]
    if "ntjoins" in tables:
        out["ntjoins"] = [ntpath.join(*parts) for parts in tables["ntjoins"]]
    if "posixpaths" in tables:
        saved = {k: os.environ.get(k) for k in ("HOME", "NOPE")}
        os.environ["HOME"] = "/home/tester"
        os.environ.pop("NOPE", None)
        try:
            out["posixpaths"] = [
                [posixpath.normpath(p), posixpath.basename(p), posixpath.dirname(p),
                 list(posixpath.splitext(p)), posixpath.isabs(p), posixpath.expanduser(p),
                 posixpath.expandvars(p)]
                for p in tables["posixpaths"]
            ]
        finally:
            for k, v in saved.items():
                if v is None:
                    os.environ.pop(k, None)
                else:
                    os.environ[k] = v
    return out


# ---------------------------------------------------------------------------
# Per-world checks
# ---------------------------------------------------------------------------

def link_files(root):
    found = []
    for dirpath, dirnames, filenames in os.walk(root.native):
        dirnames.sort()
        for name in filenames:
            if name.lower().endswith(".lnk"):
                full = os.path.join(dirpath, name)
                found.append(os.path.relpath(full, root.native).replace("\\", "/"))
    return sorted(found)


def read_links(lab, root):
    out = []
    for relative in link_files(root):
        try:
            s = lab.winshell.shortcut(root.path(relative))
            icon = s.icon_location
            value = {
                "path": s.path,
                "working_directory": s.working_directory,
                "arguments": s.arguments,
                "icon_location": [icon[0], icon[1]],
            }
        except Exception as e:
            value = {"error": True}
        out.append({"file": relative, "winshell": value})
    return out


def read_steam(lab):
    su = lab.steam_utils
    out = {"libraries": su.find_steam_libraries()}
    games = su.find_installed_steam_games()
    out["games"] = [[app_id, info["name"], info["installdir"]] for app_id, info in games.items()]
    try:
        userdata_path, likely_id, possible_ids, details = su.find_steam_userdata_info()
        out["userdata"] = {
            "userdata_path": userdata_path,
            "likely_id": likely_id,
            "users": [[i, details[i]["display_name"], details[i]["mtime"]] for i in possible_ids],
        }
    except Exception as e:
        out["userdata"] = {"error": error_name(e)}
    return out


def profile_list(profiles):
    return [
        {"id": p.get("id"), "name": p.get("name"), "path": p.get("path"),
         "runner": p.get("runner")}
        for p in profiles
    ]


def read_heroic(lab):
    try:
        return {"games": profile_list(lab.heroic_manager.find_heroic_profiles())}
    except Exception as e:
        return {"error": error_name(e)}


def read_playnite(lab, root, exe):
    try:
        return {"games": profile_list(lab.playnite_manager.find_playnite_profiles(root.sub(exe)))}
    except lab.playnite_manager.PlayniteDatabaseLockedException:
        return {"locked": True}
    except Exception as e:
        return {"error": error_name(e)}


def run_scan(lab, root, relative, steam_games):
    mw = lab.MainWindow(steam_games)
    handler = lab.drag_drop_handler.DragDropHandler(mw)
    try:
        return handler._scan_directory_for_executables(root.path(relative))
    finally:
        mw.deleteLater()


def run_anker(lab, root, case):
    try:
        return {"value": lab.shortcut_utils.resolve_launcher_stub_shortcut(
            root.sub(case["target"]), root.sub(case["icon"]), root.sub(case["arguments"]))}
    except Exception as e:
        return {"error": error_name(e)}


# ---------------------------------------------------------------------------
# Drops
# ---------------------------------------------------------------------------

class FakeDropEvent:
    def __init__(self, mime):
        self._mime = mime

    def mimeData(self):
        return self._mime

    def acceptProposedAction(self):
        pass

    def accept(self):
        pass

    def ignore(self):
        pass


def outcome_of(events):
    significant = [e for e in events if e["kind"] != "status"]
    return significant if significant else events


def run_drop(lab, root, drop, steam_games):
    mime = lab.QMimeData()
    urls = []
    for kind, value in drop.get("items", []):
        value = root.sub(value)
        urls.append(lab.QUrl.fromLocalFile(value) if kind == "local" else lab.QUrl(value))
    if urls:
        mime.setUrls(urls)
    if "text" in drop:
        mime.setText(root.sub(drop["text"]))

    EVENTS.clear()
    DETECT_HITS.clear()
    mw = lab.MainWindow(steam_games)
    handler = lab.drag_drop_handler.DragDropHandler(mw)
    record = {"name": drop["name"]}
    try:
        handler.dropEvent(FakeDropEvent(mime))
    except Exception as e:
        EVENTS.append({"kind": "exception", "type": error_name(e)})
    record["outcome"] = outcome_of(list(EVENTS))

    if drop.get("analyze") and handler.profile_dialog is not None:
        EVENTS.clear()
        try:
            handler._handle_profile_analysis({"action": "start_analysis"})
        except Exception as e:
            EVENTS.append({"kind": "exception", "type": error_name(e)})
        timer = getattr(handler, "check_threads_timer", None)
        if timer is not None:
            timer.stop()
        record["analysis"] = [e for e in EVENTS if e["kind"] != "status"]
        handler.profile_dialog.deleteLater()
    mw.deleteLater()
    lab.app.processEvents()
    return record


# ---------------------------------------------------------------------------
# One world
# ---------------------------------------------------------------------------

def run_world(lab, world, tree, sandbox):
    root = Root(tree)
    for key, value in world.get("env", {}).items():
        os.environ[key] = root.sub(value)
        if not inside(os.environ[key], sandbox):
            sys.exit(f"parity_sources: {key} for world {world['name']} is outside the sandbox")

    steam_root = root.sub(world["steam_root"]) if "steam_root" in world else None
    lab.steam_utils.clear_steam_cache()
    lab.steam_utils.get_steam_install_path = lambda: steam_root

    # Files held open without sharing, like a running Playnite holds its
    # database.
    import win32file
    locks = [
        win32file.CreateFile(root.path(p), win32file.GENERIC_READ, 0, None,
                             win32file.OPEN_EXISTING, 0, None)
        for p in world.get("lock", [])
    ]
    try:
        return run_checks(lab, world, root, steam_root)
    finally:
        for handle in locks:
            handle.Close()


def run_checks(lab, world, root, steam_root):
    result = {"world": world["name"]}
    if "tables" in world:
        result["tables"] = run_tables(lab, root, world["tables"])
    result["links"] = read_links(lab, root)

    checks = world.get("checks", {})
    if checks.get("steam"):
        result["steam"] = read_steam(lab)
    lab.steam_utils.clear_steam_cache()
    steam_games = lab.steam_utils.find_installed_steam_games()
    if checks.get("heroic"):
        result["heroic"] = read_heroic(lab)
    if "playnite" in checks:
        result["playnite"] = [read_playnite(lab, root, exe) for exe in checks["playnite"]]
    if "scans" in checks:
        result["scans"] = [run_scan(lab, root, rel, steam_games) for rel in checks["scans"]]
    if "anker" in checks:
        result["anker"] = [run_anker(lab, root, case) for case in checks["anker"]]
    result["drops"] = [run_drop(lab, root, drop, steam_games) for drop in world.get("drops", [])]
    return root.unsub(result)


# ---------------------------------------------------------------------------
# Real folder (read only)
# ---------------------------------------------------------------------------

BLOCKED_WRITES = []


def install_write_guard(allowed_root):
    """Refuses every file-system write outside `allowed_root`."""
    import builtins
    import io
    import shutil

    def check(path):
        try:
            text = os.fsdecode(path)
        except TypeError:
            return  # a file descriptor: already opened through the guard
        if not inside(text, allowed_root):
            BLOCKED_WRITES.append(text)
            raise PermissionError(f"parity_sources --real: write refused: {text}")

    real_open = builtins.open

    def guarded_open(file, mode="r", *args, **kwargs):
        if any(flag in mode for flag in "wax+"):
            check(file)
        return real_open(file, mode, *args, **kwargs)

    builtins.open = guarded_open
    io.open = guarded_open

    real_os_open = os.open
    write_flags = os.O_WRONLY | os.O_RDWR | os.O_CREAT | os.O_TRUNC | os.O_APPEND

    def guarded_os_open(path, flags, *args, **kwargs):
        if flags & write_flags:
            check(path)
        return real_os_open(path, flags, *args, **kwargs)

    os.open = guarded_os_open

    def guard_paths(module, name, count):
        real = getattr(module, name)

        def guarded(*args, **kwargs):
            for path in args[:count]:
                check(path)
            return real(*args, **kwargs)

        setattr(module, name, guarded)

    for name in ("remove", "unlink", "rmdir", "mkdir", "makedirs", "removedirs", "utime",
                 "chmod", "truncate"):
        guard_paths(os, name, 1)
    for name in ("rename", "replace", "link", "symlink"):
        guard_paths(os, name, 2)
    guard_paths(shutil, "rmtree", 1)
    guard_paths(shutil, "move", 2)

    def guard_destination(module, name):
        real = getattr(module, name)

        def guarded(src, dst, *args, **kwargs):
            check(dst)
            return real(src, dst, *args, **kwargs)

        setattr(module, name, guarded)

    for name in ("copy", "copy2", "copyfile", "copytree", "copymode", "copystat"):
        guard_destination(shutil, name)


def guard_shortcut_saves(lab):
    """winshell saves a shortcut on `write()` and when used in `with`."""
    def refused(self, *args, **kwargs):
        BLOCKED_WRITES.append(f"winshell save: {getattr(self, 'lnk_filepath', '?')}")
        raise PermissionError("parity_sources --real: shortcut save refused")

    lab.winshell.Shortcut.write = refused
    lab.winshell.Shortcut.__exit__ = refused


def real_drops(folder):
    """Each item alone, each item of the subfolders, then all top-level items."""
    drops = []
    top = sorted(os.listdir(folder), key=str.lower)
    for name in top:
        drops.append({"name": name, "items": [["local", os.path.join(folder, name)]],
                      "analyze": True})
    for name in top:
        sub = os.path.join(folder, name)
        if os.path.isdir(sub):
            for inner in sorted(os.listdir(sub), key=str.lower):
                drops.append({"name": f"{name}/{inner}",
                              "items": [["local", os.path.join(sub, inner)]], "analyze": True})
    files = [os.path.join(folder, n) for n in top if os.path.isfile(os.path.join(folder, n))]
    drops.append({"name": "(all files together)", "items": [["local", f] for f in files],
                  "analyze": True})
    return drops


def real_main(repo_root, sandbox, user_site, folder, out_file):
    sandbox = os.path.realpath(sandbox)
    for var in ("TEMP", "TMP", "LOCALAPPDATA"):
        if not inside(os.environ.get(var, ""), sandbox):
            sys.exit(f"parity_sources --real: {var} is outside the sandbox")
    if not inside(out_file, sandbox):
        sys.exit("parity_sources --real: the output file is outside the sandbox")
    install_write_guard(sandbox)
    lab = import_3x(repo_root, user_site)
    guard_shortcut_saves(lab)

    root = Root(os.path.realpath(folder))
    lab.steam_utils.clear_steam_cache()
    steam_path = lab.steam_utils.get_steam_install_path()
    steam_games = lab.steam_utils.find_installed_steam_games()
    drops = real_drops(root.native)
    results = [run_drop(lab, root, drop, steam_games) for drop in drops]
    output = {
        "folder": root.native,
        "steam_path": steam_path,
        "steam_games": len(steam_games or {}),
        "drops_spec": drops,
        "drops": results,
        "blocked_writes": BLOCKED_WRITES,
    }
    with open(out_file, "w", encoding="utf-8", newline="\n") as f:
        json.dump(output, f, ensure_ascii=False, indent=1)
        f.write("\n")
    print(f"parity_sources --real: {len(results)} drops, {len(BLOCKED_WRITES)} writes refused")


def main():
    if sys.argv[1] == "--real":
        real_main(*sys.argv[2:7])
        return
    repo_root, sandbox, user_site, cases_path, worlds_dir, out_dir = sys.argv[1:7]
    sandbox = os.path.realpath(sandbox)
    for var in ("LOCALAPPDATA", "APPDATA", "TEMP", "TMP", "HOME", "USERPROFILE",
                "XDG_DATA_HOME", "XDG_CONFIG_HOME"):
        if not inside(os.environ.get(var, ""), sandbox):
            sys.exit(f"parity_sources: environment variable {var} is outside the sandbox")
    if not inside(worlds_dir, sandbox):
        sys.exit("parity_sources: the fixture trees are outside the sandbox")
    os.makedirs(out_dir, exist_ok=True)

    with open(cases_path, encoding="utf-8") as f:
        cases = json.load(f)
    lab = import_3x(repo_root, user_site)

    base_env = dict(os.environ)
    for world in cases["worlds"]:
        os.environ.clear()
        os.environ.update(base_env)
        tree = os.path.realpath(os.path.join(worlds_dir, world["name"]))
        result = run_world(lab, world, tree, sandbox)
        target = os.path.join(out_dir, f"{world['name']}.json")
        with open(target, "w", encoding="utf-8", newline="\n") as f:
            json.dump(result, f, ensure_ascii=False, indent=1)
            f.write("\n")
        print(f"parity_sources: {world['name']}: {len(result['drops'])} drops")


if __name__ == "__main__":
    main()
