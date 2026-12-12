"""Runs SaveState 3.x code in a sandbox and writes what it computes as JSON.

Called by `cargo xtask parity-export` (rust/xtask/src/main.rs), one process
per case, so every case starts from a fresh import of the 3.x modules.

Usage:
    python -B parity_export.py <part> <repo_root> <sandbox> <user_site> <out.json>
    python -B parity_export.py archive <repo_root> <sandbox> <user_site> <out.json> \
        <cases.json> <case> <rust.zip>

<part> is "config" (settings + profiles of <sandbox>/config), "sanitize"
(sanitize_foldername on a fixed sample of names) or "archive" (one case of
rust/tests/fixtures/archive/cases.json: the caller has already built its save
tree in <sandbox>/saves and backed it up with the Rust code into <rust.zip>).
The archive part also leaves a copy of the 3.x zip in <sandbox>/backup_3x.zip
for the Rust tests.

Safety: the caller points LOCALAPPDATA, APPDATA, TEMP, HOME and the XDG
folders into <sandbox>. This script also sets config.BACKUP_BASE_DIR and
settings_manager._RUNTIME_CONFIG_DIR_OVERRIDE BEFORE importing core_logic
(the profiles path is fixed at import), then checks that every folder the
3.x code would write to is inside <sandbox>. If not, it stops before reading
or writing anything.
"""

import datetime
import hashlib
import json
import os
import random
import site
import sys
import tempfile
import types
import zipfile


def inside(path, root):
    path = os.path.normcase(os.path.realpath(path))
    root = os.path.normcase(os.path.realpath(root))
    return path == root or path.startswith(root + os.sep)


def require_inside(label, path, sandbox):
    if not path or not inside(path, sandbox):
        sys.exit(f"parity_export: {label} is outside the sandbox: {path!r}")


def main():
    part, repo_root, sandbox, user_site, out_path = sys.argv[1:6]
    sandbox = os.path.realpath(sandbox)

    for var in ("LOCALAPPDATA", "APPDATA", "TEMP", "TMP", "HOME", "USERPROFILE",
                "XDG_DATA_HOME", "XDG_CONFIG_HOME"):
        require_inside(f"environment variable {var}", os.environ.get(var), sandbox)

    # Third-party packages (PySide6, thefuzz, ...) are installed in the real
    # user site, which is no longer found once APPDATA points to the sandbox.
    # Only read from there.
    if user_site and os.path.isdir(user_site):
        site.addsitedir(user_site)
    sys.path.insert(0, repo_root)

    import config
    config.BACKUP_BASE_DIR = os.path.join(sandbox, "backups")
    from core import settings_manager
    settings_manager._RUNTIME_CONFIG_DIR_OVERRIDE = os.path.join(sandbox, "config")

    # load_profiles() deletes icon files of deleted profiles. Never let it run
    # here: replace it with a function that does nothing.
    fake_icons = types.ModuleType("gui_components.icon_extractor")
    fake_icons.cleanup_orphaned_icons = lambda *args, **kwargs: None
    sys.modules["gui_components.icon_extractor"] = fake_icons

    from core import core_logic

    require_inside("profiles file", core_logic.PROFILES_FILE_PATH, sandbox)
    require_inside("active config dir", settings_manager.get_active_config_dir(), sandbox)
    require_inside("AppData folder", config.get_app_data_folder(), sandbox)
    require_inside("temp folder", tempfile.gettempdir(), sandbox)
    require_inside("home folder", os.path.expanduser("~"), sandbox)

    if part == "config":
        result = export_config(core_logic, settings_manager, sandbox)
    elif part == "sanitize":
        result = export_sanitize(core_logic)
    elif part == "archive":
        cases_path, case_name, rust_zip = sys.argv[6:9]
        result = export_archive(core_logic, sandbox, cases_path, case_name, rust_zip)
    else:
        sys.exit(f"parity_export: unknown part {part!r}")

    result["python"] = {
        "version": sys.version.split()[0],
        "platform": sys.platform,
        "app_version": getattr(config, "APP_VERSION", "unknown"),
    }
    with open(out_path, "w", encoding="utf-8") as f:
        json.dump(result, f, indent=2, ensure_ascii=False)


def export_config(core_logic, settings_manager, sandbox):
    settings_path = os.path.join(sandbox, "config", "settings.json")
    if os.path.isfile(settings_path):
        with open(settings_path, encoding="utf-8") as f:
            try:
                written = json.load(f).get("backup_base_dir")
            except ValueError:
                written = None
        # load_settings() creates the backup folder: it must be in the sandbox.
        if written is not None:
            require_inside("backup_base_dir in settings.json", written, sandbox)

    settings, first_launch = settings_manager.load_settings()
    require_inside("backup_base_dir", settings.get("backup_base_dir"), sandbox)

    profiles = core_logic.load_profiles()
    visible = core_logic.get_visible_profiles(profiles)

    exported = {}
    for name, data in profiles.items():
        entry = {
            "data": data,
            "is_group": core_logic.is_group_profile(data),
            "visible": name in visible,
            "is_xemu": core_logic._is_xemu_profile(data),
        }
        if entry["is_group"]:
            entry["group_members"] = core_logic.get_group_member_profiles(name, profiles)
        else:
            entry["backup_folder_name"] = core_logic.get_backup_folder_name(name, data)
            entry["effective"] = core_logic.get_effective_profile_settings(
                name, data, profiles, settings)
        exported[name] = entry

    keys = ("backup_base_dir", "max_backups", "max_source_size_mb", "compression_mode",
            "check_free_space_enabled", "portable_config_only")
    return {
        "settings": {
            "first_launch": first_launch,
            **{key: settings.get(key) for key in keys},
            # save_profiles() reads it as int(settings.get("mirror_rotation_keep", 0)).
            "mirror_rotation_keep": settings.get("mirror_rotation_keep", 0),
        },
        "profiles": exported,
    }


def sanitize_sample():
    """Hand-picked names plus 300 random ones from a fixed seed."""
    names = [
        "Hollow Knight", "  ..Dots and  Spaces..  ", "Odd<Chars>|Name?",
        "Star Courier: Remastered", "Line\nBreak\tTab", "..name..", ". name .",
        "v1.2 Beta.", "Ninja Garden \u30b2\u30fc\u30e0", "***", "", " . . ",
        "A\u3000\u00a0B", "CON", "Name\x7fDel", "\x00\x01\x1f", "trailing dot.",
        ".hidden", "a/b\\c", "\u00dcn\u00efc\u00f6d\u00e9 \u2014 dash",
        "emoji \U0001f3ae game", "zero\u200bwidth", "em\u2003space", "...",
    ]
    # Characters chosen to hit every rule: forbidden, control, whitespace
    # (including Unicode spaces), dots, and non-ASCII letters.
    alphabet = ("abcXYZ09 ._-:<>\"/\\|?*\t\n\x00\x1f\x7f"
                "\u00a0\u3000\u2003\u200b\u00e9\u00dc\u30b2\U0001f3ae")
    rng = random.Random(20261212)
    for _ in range(300):
        names.append("".join(rng.choice(alphabet) for _ in range(rng.randint(0, 12))))
    return names


def export_sanitize(core_logic):
    return {
        "sanitize": [
            {"input": name, "output": core_logic.sanitize_foldername(name)}
            for name in sanitize_sample()
        ],
    }


MANIFEST = "savestate/manifest.json"

# Time of the 3.x backup and of the files in it: with a fixed time the 3.x
# zip is the same at every run.
FIXED_TIME = datetime.datetime(2026, 12, 12, 17, 5, 50)


class FixedClock(datetime.datetime):
    """Replaces `datetime` in core_logic, which names the zip and fills
    `created_at` from `datetime.now()`."""

    @classmethod
    def now(cls, tz=None):
        return cls(2026, 12, 12, 17, 5, 50)


def export_archive(core_logic, sandbox, cases_path, case_name, rust_zip):
    """Backs up the case's save tree with 3.x, then restores the 3.x zip and
    the Rust zip with 3.x, each time after damaging the tree."""
    with open(cases_path, encoding="utf-8") as f:
        case = json.load(f)["cases"][case_name]
    saves = os.path.join(sandbox, "saves")
    backups = os.path.join(sandbox, "backups")
    sources = [os.path.join(saves, *relative.split("/")) for relative in case["sources"]]
    for path in sources:
        require_inside("source path", path, saves)
    require_inside("Rust zip", rust_zip, sandbox)

    name = case["profile_name"]
    stamp = FIXED_TIME.timestamp()
    for folder, _, names in os.walk(saves):
        for file_name in names:
            os.utime(os.path.join(folder, file_name), (stamp, stamp))
    core_logic.datetime = FixedClock
    # A list, as the 3.x GUI passes it; no source size limit; keep 3 backups.
    ok, message = core_logic.perform_backup(name, sources, backups, 3, -1, "standard")
    if not ok:
        sys.exit(f"parity_export: the 3.x backup failed: {message}")
    folder = os.path.join(backups, core_logic.get_backup_folder_name(name))
    zips = [n for n in os.listdir(folder) if n.startswith("Backup_") and n.endswith(".zip")]
    if len(zips) != 1:
        sys.exit(f"parity_export: expected one 3.x zip in {folder}, found {zips}")
    zip_3x = os.path.join(folder, zips[0])
    portable_copy(zip_3x, os.path.join(sandbox, "backup_3x.zip"), sandbox)

    return {
        "case": case_name,
        "backup_3x": describe_zip(core_logic, zip_3x, sandbox),
        "rust_zip_seen_by_3x": describe_zip(core_logic, rust_zip, sandbox),
        "restore_3x_zip": restore(core_logic, name, sources, zip_3x, saves, sandbox),
        "restore_rust_zip": restore(core_logic, name, sources, rust_zip, saves, sandbox),
    }


def portable_copy(source, target, sandbox):
    """The 3.x zip, entry by entry, with `<SANDBOX>` in place of the sandbox
    folder in the manifest paths: the repository is public, and the zip
    must not depend on where it is. The manifest entry also gets the fixed
    time (3.x writes it with the time of the system clock)."""
    with zipfile.ZipFile(source) as zin, zipfile.ZipFile(target, "w") as zout:
        for info in zin.infolist():
            data = zin.read(info)
            if info.filename == MANIFEST:
                manifest = json.loads(data.decode("utf-8"))
                manifest["paths"] = [p.replace(sandbox, "<SANDBOX>", 1) for p in manifest["paths"]]
                data = json.dumps(manifest, indent=2, ensure_ascii=False).encode("utf-8")
                info.date_time = FIXED_TIME.timetuple()[:6]
            zout.writestr(info, data)


def describe_zip(core_logic, path, sandbox):
    """What 3.x sees in a zip. The manifest entry is left out of the list:
    its size and checksum change at every backup (it holds the time)."""
    valid, manifest, error = core_logic.validate_backup_zip(path)
    with zipfile.ZipFile(path) as zipf:
        infos = zipf.infolist()
        first_bad_entry = zipf.testzip()
    entries = sorted(
        ({"name": info.filename, "size": info.file_size, "crc32": info.CRC,
          "method": info.compress_type}
         for info in infos if info.filename != MANIFEST),
        key=lambda entry: entry["name"],
    )
    keys = ("schema", "profile_name", "paths", "multiple_paths", "platform")
    return {
        "valid": valid,
        "error": hide(error, sandbox),
        "first_bad_entry": first_bad_entry,
        "has_manifest": any(info.filename == MANIFEST for info in infos),
        "manifest": {key: manifest.get(key) for key in keys} if manifest else None,
        "entries": entries,
    }


def damage(sources):
    """Before each restore: change one save of every source and put a file
    that is not in the backup in every source folder. Doing it twice gives
    the same tree, so both restores start from the same state."""
    for path in sources:
        if os.path.isdir(path):
            files = sorted(
                os.path.join(folder, name)
                for folder, _, names in os.walk(path)
                for name in names
                if name != "stray.tmp"
            )
            with open(files[0], "w", encoding="utf-8") as f:
                f.write("damaged")
            with open(os.path.join(path, "stray.tmp"), "w", encoding="utf-8") as f:
                f.write("not in the backup")
        else:
            with open(path, "w", encoding="utf-8") as f:
                f.write("damaged")


def restore(core_logic, name, sources, archive, saves, sandbox):
    damage(sources)
    with zipfile.ZipFile(archive) as zipf:
        plan, _ = core_logic._preflight_generic_restore(
            zipf, archive, [os.path.normpath(p) for p in sources], True)
    ok, message = core_logic.perform_restore(name, sources, archive)
    return {
        "strategy": plan["strategy"] if plan else None,
        "success": ok,
        "message": hide(message, sandbox),
        "tree": list_tree(saves),
    }


def list_tree(root):
    """Every file (size and SHA-256) and folder below root, with '/'."""
    files, folders = {}, []
    for folder, subfolders, names in os.walk(root):
        subfolders.sort()
        relative = os.path.relpath(folder, root).replace(os.sep, "/")
        if relative != ".":
            folders.append(relative)
        for file_name in sorted(names):
            path = os.path.join(folder, file_name)
            with open(path, "rb") as f:
                data = f.read()
            key = os.path.relpath(path, root).replace(os.sep, "/")
            files[key] = {"size": len(data), "sha256": hashlib.sha256(data).hexdigest()}
    return {"files": files, "folders": folders}


def hide(text, sandbox):
    """Replaces the sandbox path inside a message (the Rust side only
    replaces it at the start of a string) and '\\' with '/', so the result
    is the same on every system."""
    if not text:
        return text
    return text.replace(sandbox, "<SANDBOX>").replace("\\", "/")


if __name__ == "__main__":
    main()
