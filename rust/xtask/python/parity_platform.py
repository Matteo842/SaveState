"""Runs the SaveState 3.x shortcut, launcher script and autostart code as a
black-box oracle.

Called by `cargo xtask parity-platform` (rust/xtask/src/platform.rs). The
Rust crate ss-platform writes these files from their formats (`.desktop`
specification, PowerShell, batch and shell quoting); this script only
records the text 3.x writes, so the Rust tests can compare.

Usage:
    python -B parity_platform.py <repo_root> <sandbox> <user_site> <out_file>

What it records, for fixed program paths and profile names:
- `sanitize_shortcut_filename` of every name;
- `generate_playnite_script` (Windows program paths);
- `generate_heroic_script`, as on Windows (.bat) and as on Linux (.sh): the
  file name and the text of the file it writes into the sandbox backup folder;
- `create_backup_shortcut` as on Linux: the name and text of the `.desktop`
  file it writes into a sandbox desktop folder, with and without the icon;
- autostart: `build_command` (Windows Run value) and `_desktop_file_content`
  (Linux autostart file).

3.x is run as the packaged program (`is_packaged`, `is_nuitka`, `_is_frozen`
patched to True, the program path given), as users have it. `tr()` returns
the English text. Python runs on Windows here, so the Linux cases patch
`platform.system()` and the module flags, keep program paths as given
(`os.path.abspath` is not applied to a Linux path) and read the written
files back with Linux line ends (Python on Windows writes CRLF in text mode;
on Linux 3.x writes LF).

Safety: the caller points LOCALAPPDATA, APPDATA, TEMP, HOME and the XDG
folders into <sandbox>; this script checks that again, and checks that every
file it writes is inside <sandbox> or is <out_file>. The real desktop,
registry and autostart folder are never touched: only text-building
functions are called, and the two writers (`generate_heroic_script`,
`create_backup_shortcut`) get sandbox folders.
"""

import contextlib
import json
import os
import platform
import site
import sys

WINDOWS_EXES = [
    r"C:\Games\SaveState\SaveState.exe",
    r"C:\Program Files\SaveState\SaveState.exe",
]
LINUX_EXES = [
    "/opt/SaveState/SaveState",
    "/home/me/Apps/Save State.AppImage",
]
LINUX_ICON = "/home/me/.local/share/icons/hicolor/256x256/apps/io.github.matteo842.savestate.png"

NAMES = [
    "Celeste",
    "Hollow Knight",
    "Ori and the Will of the Wisps",
    "Pokémon Rosso",
    "Name: With/Bad*Chars?",
    "  spaced  ",
    "",
    "<>:\"/\\|?*",
    "100% Orange Juice",
    'Say "hi"',
    "Baldur's Gate 3",
    "A & B $HOME",
    "Back`tick",
    "Tab\tName",
]
# The writers run on Windows here, which refuses a tab in a file name (Linux
# would not): names with control characters only go through the cleaning.
FILE_NAMES = [name for name in NAMES if name.isprintable()]


def inside(path, root):
    path = os.path.normcase(os.path.realpath(path))
    root = os.path.normcase(os.path.realpath(root))
    return path == root or path.startswith(root + os.sep)


def fake_tr(text, *args):
    try:
        return text.format(*args) if args else text
    except (IndexError, KeyError, ValueError):
        return text


@contextlib.contextmanager
def patched(target, name, value):
    saved = getattr(target, name)
    setattr(target, name, value)
    try:
        yield
    finally:
        setattr(target, name, saved)


def read_text(path, linux):
    with open(path, "rb") as f:
        data = f.read()
    text = data.decode("utf-8")
    return text.replace("\r\n", "\n") if linux else text


def main():
    repo_root, sandbox, user_site, out_file = sys.argv[1:5]
    sandbox = os.path.realpath(sandbox)
    for var in ("LOCALAPPDATA", "APPDATA", "TEMP", "TMP", "HOME", "USERPROFILE",
                "XDG_DATA_HOME", "XDG_CONFIG_HOME"):
        if not inside(os.environ.get(var, ""), sandbox):
            sys.exit(f"parity_platform: environment variable {var} is outside the sandbox")

    if user_site and os.path.isdir(user_site):
        site.addsitedir(user_site)
    sys.path.insert(0, repo_root)
    os.environ.setdefault("QT_QPA_PLATFORM", "offscreen")

    from common import shortcut_utils as su
    from common import autostart_utils as au
    from core import settings_manager
    from managers import update_manager

    backups = os.path.join(sandbox, "backups")
    desktop = os.path.join(sandbox, "desktop")
    for folder in (backups, desktop):
        os.makedirs(folder, exist_ok=True)

    su.tr = fake_tr
    au.tr = fake_tr
    su.is_packaged = lambda: True
    su.is_nuitka = lambda: True
    settings_manager.load_settings = lambda: ({"backup_base_dir": backups}, False)
    update_manager._is_frozen = lambda: True

    result = {
        "names": [],
        "playnite": [],
        "heroic": [],
        "desktop_shortcut": [],
        "autostart": [],
    }

    for name in NAMES:
        result["names"].append({
            "name": name,
            "shortcut_file_name": su.sanitize_shortcut_filename(name),
        })

    real_abspath = os.path.abspath
    real_exists = os.path.exists
    identity = lambda path: path  # noqa: E731

    for exe in WINDOWS_EXES:
        with patched(sys, "argv", [exe]):
            for name in NAMES:
                result["playnite"].append({
                    "exe": exe,
                    "name": name,
                    "script": su.generate_playnite_script(name),
                })

    for os_name, exes in (("windows", WINDOWS_EXES), ("unix", LINUX_EXES)):
        system = "Windows" if os_name == "windows" else "Linux"
        for exe in exes:
            with patched(sys, "argv", [exe]), \
                    patched(platform, "system", lambda s=system: s), \
                    patched(os.path, "abspath", identity):
                for name in FILE_NAMES:
                    ok, path = su.generate_heroic_script(name)
                    os.path.abspath = real_abspath
                    if not ok:
                        sys.exit(f"parity_platform: 3.x Heroic script failed for {name!r}: {path}")
                    if not inside(path, sandbox):
                        sys.exit(f"parity_platform: 3.x wrote outside the sandbox: {path!r}")
                    result["heroic"].append({
                        "os": os_name,
                        "exe": exe,
                        "name": name,
                        "file_name": os.path.basename(path),
                        "text": read_text(path, os_name == "unix"),
                    })
                    os.remove(path)
                    os.path.abspath = identity

    def exists_with_icon(path):
        return path == LINUX_ICON or real_exists(path)

    for exe in LINUX_EXES:
        for icon in (LINUX_ICON, None):
            with patched(sys, "argv", [exe]), \
                    patched(su, "IS_WINDOWS", False), \
                    patched(su, "IS_LINUX", True), \
                    patched(su, "LINUX_DESKTOP_SUPPORT", True), \
                    patched(su, "get_desktop_path", lambda: desktop), \
                    patched(su, "ensure_persistent_icon", lambda i=icon: i), \
                    patched(os.path, "abspath", identity), \
                    patched(os.path, "exists", exists_with_icon):
                for name in FILE_NAMES:
                    before = set(os.listdir(desktop))
                    ok, message = su.create_backup_shortcut(name)
                    written = sorted(set(os.listdir(desktop)) - before)
                    entry = {"exe": exe, "icon": icon, "name": name}
                    if not ok or len(written) != 1:
                        sys.exit(f"parity_platform: 3.x shortcut failed for {name!r}: {message}")
                    path = os.path.join(desktop, written[0])
                    entry["file_name"] = written[0]
                    entry["text"] = read_text(path, True)
                    result["desktop_shortcut"].append(entry)
                    os.remove(path)

    for exe in WINDOWS_EXES + LINUX_EXES:
        linux = exe.startswith("/")
        with patched(update_manager, "_get_executable_path", lambda e=exe: e):
            entry = {"exe": exe}
            if linux:
                entry["desktop_file"] = au._desktop_file_content()
            else:
                entry["windows_command"] = au.build_command()
            result["autostart"].append(entry)

    with open(out_file, "w", encoding="utf-8", newline="\n") as f:
        json.dump(result, f, ensure_ascii=False, indent=2)
        f.write("\n")


if __name__ == "__main__":
    main()
