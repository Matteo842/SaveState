"""Runs the SaveState 3.x save path finders as a black-box oracle.

Called by `cargo xtask parity-detect` (xtask/src/detect.rs). The Rust
crate ss-detect is a 1:1 port of `save_path_finder.py`,
`save_path_finder_linux.py` and the INI scan of
`gui/gui_utils.py:DetectionWorkerThread.run`; this script only records what
3.x does, so the Rust tests can compare paths, scores and order.

Usage:
    python -B parity_detect.py <mode> <repo_root> <sandbox> <user_site> <fixture.json> <worlds_dir> <out_file>

<mode> is `windows` (the Windows finder, fixture windows.json), `ini` (the
real `DetectionWorkerThread.run()` with the engine of this system, fixture
ini.json), `linux-names` (the name functions of the Linux finder, which run
on any system, fixture linux.json) or `linux` (the Linux finder on the
worlds of linux.json; Linux only). The Linux worlds live at the fixed
folder /tmp/ss-detect-parity (3.x scores depend on the path length).

<worlds_dir>/<name> holds one tree per world of the fixture, already built
by the xtask (ss_detect::fixture::build_world). The output has:
- config: the runtime values of the config lists the finder reads (config.py
  defines some of them twice: the second definition wins);
- fuzz: thefuzz ratio, token_sort_ratio and token_set_ratio for every pair of
  the fixture's fuzz strings;
- fnmatch: fnmatch.fnmatch for every name and pattern of the fixture;
- names: the helper functions on every game and folder name, and
  `_are_names_similar` / `_is_game_match` / `matches_game_abbreviation` /
  `_share_core_title` for every (game, folder) pair, one hex digit each;
- cases: `guess_save_path` on every case, with the world root replaced by
  <SANDBOX>.

Two more modes for local checks (Windows, nothing committed, output under
target/detect/real/):
- `fake-games`: <worlds_dir> is the sandbox of the fake games suite
  (`fake_games.py install --sandbox <worlds_dir>`); every game runs the way
  `fake_games.py test` runs it. <fixture.json> is its state file.
- `jobs`: <fixture.json> lists detection inputs recorded from the 3.x drop
  flow and the user folders to use (an empty profile in the sandbox); the
  real `DetectionWorkerThread.run()` runs on each.
Both save the whole `os.environ` they ran with, so Rust uses the same.

Safety: the caller points LOCALAPPDATA, APPDATA, USERPROFILE, HOME and TEMP
into <sandbox>. Each case then sets the user folders of its world (inside
<sandbox>) and replaces `get_steam_install_path` (the registry) with the
case's value. The script checks that every world and the output are inside
<sandbox> or the repository's tests/parity/ folder. The finder only
reads.
"""

import fnmatch
import json
import os
import site
import sys

SANDBOX_MARK = "<SANDBOX>"

# Every variable the Windows finder reads; each case starts from none of them.
WINDOWS_VARS = ("USERPROFILE", "HOMEDRIVE", "HOMEPATH", "HOME", "APPDATA",
                "LOCALAPPDATA", "PUBLIC", "ProgramData", "PROGRAMDATA",
                "ALLUSERSPROFILE")

WINDOWS_ENV = {
    "USERPROFILE": "Users/Player",
    "APPDATA": "Users/Player/AppData/Roaming",
    "LOCALAPPDATA": "Users/Player/AppData/Local",
    "PUBLIC": "Users/Public",
    "ProgramData": "ProgramData",
}


def inside(path, root):
    path = os.path.normcase(os.path.realpath(path))
    root = os.path.normcase(os.path.realpath(root))
    return path == root or path.startswith(root + os.sep)


def windows_path(root, value):
    """Same rule as ss_detect::fixture::windows_path."""
    if value.startswith("="):
        return value[1:].replace("{root}", root)
    if value == "":
        return root
    return root + "\\" + value.replace("/", "\\")


def opt_path(case, key, root):
    value = case.get(key)
    return None if value is None else windows_path(root, value)


def run_windows(repo, sandbox, fixture_path, worlds_dir, out_file):
    import config
    import save_path_finder as spf
    from common import steam_utils

    with open(fixture_path, encoding="utf-8") as f:
        fixture = json.load(f)

    out = {
        "config": {
            "SIMILARITY_IGNORE_WORDS": sorted(config.SIMILARITY_IGNORE_WORDS),
            "COMMON_SAVE_EXTENSIONS": sorted(config.COMMON_SAVE_EXTENSIONS),
            "COMMON_SAVE_FILENAMES": sorted(config.COMMON_SAVE_FILENAMES),
            "COMMON_SAVE_SUBDIRS": list(config.COMMON_SAVE_SUBDIRS),
            "BANNED_FOLDER_NAMES_LOWER": sorted(config.BANNED_FOLDER_NAMES_LOWER),
            "COMMON_PUBLISHERS": list(config.COMMON_PUBLISHERS),
        },
    }

    # thefuzz scores.
    from thefuzz import fuzz
    strings = fixture["names"]["fuzz"]
    out["fuzz"] = [
        [fuzz.ratio(a, b), fuzz.token_sort_ratio(a, b), fuzz.token_set_ratio(a, b)]
        for a in strings for b in strings
    ]

    # fnmatch as glob uses it on Windows (normcase on both sides).
    patterns = fixture["names"]["fnmatch_patterns"]
    names = fixture["names"]["fnmatch_names"]
    out["fnmatch"] = ["".join("1" if fnmatch.fnmatch(n, p) else "0" for n in names)
                      for p in patterns]

    # Helper functions.
    games = fixture["names"]["games"]
    folders = fixture["names"]["folders"]
    helpers = {}
    for name in sorted(set(games) | set(folders)):
        helpers[name] = {
            "variants": spf._folder_name_variants(name),
            "versions": sorted(spf._title_version_tokens(name)),
            "clean": spf.clean_for_comparison(name),
            "numerals": spf.normalize_numerals(name),
            "has_version": spf.has_version_number(name),
            "compact": spf._compact_title(name),
            "folder_abbreviations": sorted(spf._generate_folder_abbreviations(name)),
            "split_acronym": [list(p) for p in spf._split_acronym_word(name)],
            "numeral_variants": sorted(spf.get_numeral_variants(name)),
        }
    out["helpers"] = helpers

    # Each game against each folder, with a context that has no install dir.
    for var in WINDOWS_VARS:
        os.environ.pop(var, None)
    os.environ["USERPROFILE"] = sandbox
    contexts = {}
    matrix = {}
    for game in games:
        context = spf.GameContext(game_name=game, is_steam_game=False)
        finder = spf.SavePathFinder(context)
        contexts[game] = {
            "sanitized": context.sanitized_name,
            "abbreviations": context.game_abbreviations,
            "sig_words": context.game_title_sig_words,
            "core_words": finder._core_words(game),
        }
        row = []
        for folder in folders:
            similar = finder._are_names_similar(context.sanitized_name, folder)
            match = finder._is_game_match(folder)
            abbrev = context.matches_game_abbreviation(folder)
            core = finder._share_core_title(context.sanitized_name, folder)
            row.append(format(int(similar) + 2 * int(match) + 4 * int(abbrev) + 8 * int(core), "x"))
        matrix[game] = "".join(row)
    out["contexts"] = contexts
    out["matrix"] = matrix

    # The cases.
    results = {}
    for case in fixture["cases"]:
        root = os.path.join(worlds_dir, case["world"])
        if not inside(root, sandbox):
            raise SystemExit(f"world outside the sandbox: {root}")
        for var in WINDOWS_VARS:
            os.environ.pop(var, None)
        env = dict(WINDOWS_ENV)
        env.update(case.get("env", {}))
        for name, value in env.items():
            if value is not None:
                os.environ[name] = windows_path(root, value)
        steam_install = opt_path(case, "steam_install", root)
        steam_utils.get_steam_install_path = lambda value=steam_install: value
        installed = case.get("installed")
        installed_dict = None if installed is None else {
            appid: {"name": name} for appid, name in installed
        }
        try:
            found = spf.guess_save_path(
                game_name=case.get("game_name", ""),
                game_install_dir=opt_path(case, "install_dir", root),
                appid=case.get("appid"),
                steam_userdata_path=opt_path(case, "steam_userdata", root),
                steam_id3_to_use=case.get("steam_id3"),
                is_steam_game=case.get("is_steam_game", False),
                installed_steam_games_dict=installed_dict,
            )
            results[case["name"]] = {"results": [
                [path.replace(root, SANDBOX_MARK), score, bool(has_saves)]
                for path, score, has_saves in found
            ]}
        except Exception as e:  # 3.x lets these out of guess_save_path
            results[case["name"]] = {"raised": True, "error": f"{type(e).__name__}: {e}"}
    out["cases"] = results

    with open(out_file, "w", encoding="utf-8", newline="\n") as f:
        json.dump(out, f, ensure_ascii=False, indent=1)
        f.write("\n")


# ---------------------------------------------------------------------------
# INI scan (DetectionWorkerThread.run)
# ---------------------------------------------------------------------------

class CountingManager:
    """A cancellation manager that says yes from its `until`-th check on."""

    def __init__(self, until=None):
        self.calls = 0
        self.until = until

    def check_cancelled(self):
        self.calls += 1
        return self.until is not None and self.calls >= self.until


def run_ini(repo, sandbox, fixture_path, worlds_dir, out_file):
    from PySide6.QtCore import QCoreApplication
    app = QCoreApplication.instance() or QCoreApplication([])
    from gui.gui_utils import DetectionWorkerThread
    from common.i18n import tr
    from common import steam_utils

    class Probe(DetectionWorkerThread):
        """The real thread, run in place, with `is_running` counting its
        reads and turning false from the `running_until`-th read on."""

        def setup(self, running_until):
            self._reads = 0
            self._until = running_until

        @property
        def is_running(self):
            reads = getattr(self, "_reads", None)
            if reads is None:
                return True
            self._reads += 1
            return self._until is None or self._reads < self._until

        @is_running.setter
        def is_running(self, value):
            pass

    with open(fixture_path, encoding="utf-8") as f:
        fixture = json.load(f)

    def outcome(case, root, manager_until=None, running_until=None):
        for var in WINDOWS_VARS:
            os.environ.pop(var, None)
        env = dict(WINDOWS_ENV)
        env.update(case.get("env", {}))
        for name, value in env.items():
            if value is not None:
                os.environ[name] = windows_path(root, value)
        steam_install = opt_path(case, "steam_install", root)
        steam_utils.get_steam_install_path = lambda value=steam_install: value
        installed = case.get("installed")
        installed_dict = None if installed is None else {
            appid: {"name": name} for appid, name in installed
        }
        settings = {
            "ini_whitelist": case.get("whitelist", fixture["whitelist"]),
            "ini_blacklist": case.get("blacklist", fixture["blacklist"]),
        }
        manager = CountingManager(manager_until)
        profile = case.get("profile_name", "")
        thread = Probe(opt_path(case, "install_dir", root), profile, settings,
                       installed_steam_games_dict=installed_dict,
                       steam_app_id=case.get("steam_app_id"),
                       cancellation_manager=manager)
        thread.setup(running_until)
        if case.get("cancellation_requested"):
            thread.request_cancellation()
        progress, finished = [], []
        thread.progress.connect(progress.append)
        thread.finished.connect(lambda ok, data: finished.append((ok, data)))
        thread.run()
        app.processEvents()

        names = {
            tr("Starting search for '{0}'...", profile): "starting:" + profile,
            tr("Scanning INI files..."): "scanning_ini",
            tr("Checking INI files for fallback paths..."): "checking_fallback",
            tr("Performing heuristic search..."): "heuristic",
            tr("Performing additional heuristic search..."): "additional_heuristic",
        }
        result = {"progress": [names.get(p, "other:" + p) for p in progress]}
        if not finished:
            result["emitted"] = False
        else:
            ok, data = finished[0]
            message = data["message"]
            heuristic_prefix = tr("Error during heuristic search: {0}", "")
            if not message:
                kind = None
            elif message == tr("Search interrupted by user."):
                kind = "interrupted"
            elif message.startswith(heuristic_prefix):
                kind = "heuristic"
            else:
                kind = "other:" + message
            result.update({
                "success": bool(ok),
                "status": data["status"],
                "path_data": [
                    [entry[0].replace(root, SANDBOX_MARK), entry[1],
                     bool(entry[2]) if len(entry) > 2 else None]
                    for entry in data["path_data"]
                ],
                "message": kind,
            })
        return result, manager.calls, getattr(thread, "_reads", 0)

    results = {}
    for case in fixture["cases"]:
        root = os.path.join(worlds_dir, case["world"])
        if not inside(root, sandbox):
            raise SystemExit(f"world outside the sandbox: {root}")
        plain, calls, reads = outcome(case, root)
        entry = {"outcome": plain, "manager_calls": calls, "running_reads": reads}
        if case.get("cancel_sweep"):
            table, manager_sweep, running_sweep = [], [], []

            def index(value):
                if value not in table:
                    table.append(value)
                return table.index(value)

            for k in range(1, calls + 2):
                manager_sweep.append(index(outcome(case, root, manager_until=k)[0]))
            for k in range(1, reads + 2):
                running_sweep.append(index(outcome(case, root, running_until=k)[0]))
            entry.update({"outcomes": table, "manager_sweep": manager_sweep,
                          "running_sweep": running_sweep})
        results[case["name"]] = entry

    with open(out_file, "w", encoding="utf-8", newline="\n") as f:
        json.dump({"cases": results}, f, ensure_ascii=False, indent=1)
        f.write("\n")


# ---------------------------------------------------------------------------
# Linux finder (save_path_finder_linux.py)
# ---------------------------------------------------------------------------

LINUX_WORLDS = "/tmp/ss-detect-parity"
LINUX_VARS = ("HOME", "XDG_DATA_HOME", "XDG_CONFIG_HOME")
LINUX_ENV = {"HOME": "home/player"}


def linux_path(root, value):
    """Same rule as ss_detect::fixture::linux_path."""
    if value.startswith("="):
        return value[1:].replace("{root}", root)
    if value == "":
        return root
    return root + "/" + value


def raised(e):
    return f"{type(e).__name__}: {e}"


def run_linux_names(repo, sandbox, fixture_path, worlds_dir, out_file):
    import logging
    import re
    logging.disable(logging.CRITICAL)
    import save_path_finder_linux as L
    from thefuzz import fuzz

    with open(fixture_path, encoding="utf-8") as f:
        fixture = json.load(f)
    games = fixture["names"]["games"]
    folders = fixture["names"]["folders"]

    def attempt(fn):
        try:
            return fn()
        except Exception as e:  # noqa: BLE001 - recorded like 3.x raises it
            return {"raised": raised(e)}

    helpers = {}
    for name in sorted(set(games) | set(folders)):
        unity = re.match(r'^(?P<game>.+?)\s+by\s+(?P<publisher>.+)$', name, flags=re.IGNORECASE)
        helpers[name] = {
            "tokens": L._tokenize_name(name),
            "normalised": L._normalised_name_tokens(name),
            "versions": attempt(lambda: sorted(L._version_tokens(name))),
            "compact": L._compact_name(name),
            "clean": L.clean_for_comparison(name),
            "abbreviations": L.generate_abbreviations(name),
            "acronyms": sorted(L._acronym_variants(L._tokenize_name(name))),
            "exe_suffix": L._strip_executable_suffix(name),
            "unity_game": unity.group("game").strip() if unity else None,
            "renpy": re.sub(r'[-_ ]\d{5,}$', '', name).strip(),
            "numbered_dat": bool(re.match(
                r'^(?:user|profile|slot|save|player)\d*\.(?:dat|bin)$', name)),
        }

    for var in LINUX_VARS:
        os.environ.pop(var, None)
    os.environ["HOME"] = sandbox
    contexts = {}
    matrix = {}
    for game in games:
        state = L._build_search_state(game, None)
        contexts[game] = {
            "cleaned": state.game_name_cleaned,
            "abbreviations": state.game_abbreviations,
            "abbreviations_lower": sorted(state.game_abbreviations_lower),
            "sig_words": state.game_title_original_sig_words_for_seq,
        }
        row = []
        for folder in folders:
            try:
                a = L.are_names_similar(
                    game, folder,
                    game_title_sig_words_for_seq=state.game_title_original_sig_words_for_seq,
                    fuzzy_threshold=85, fuzz_engine=fuzz, thefuzz_available=True)
                b = L._component_matches_game(folder, state)
                c = L.are_names_similar(game, folder, fuzz_engine=fuzz, thefuzz_available=True)
                d = L.matches_initial_sequence(folder, state.game_title_original_sig_words_for_seq)
                row.append(format(int(a) + 2 * int(b) + 4 * int(c) + 8 * int(d), "x"))
            except Exception:  # noqa: BLE001
                row.append("r")
        matrix[game] = "".join(row)

    with open(out_file, "w", encoding="utf-8", newline="\n") as f:
        json.dump({"helpers": helpers, "contexts": contexts, "matrix": matrix},
                  f, ensure_ascii=False, indent=1)
        f.write("\n")


def run_linux(repo, sandbox, fixture_path, worlds_dir, out_file):
    import logging
    logging.disable(logging.CRITICAL)
    if not sys.platform.startswith("linux"):
        raise SystemExit("the linux mode runs only on Linux")
    import save_path_finder_linux as L

    with open(fixture_path, encoding="utf-8") as f:
        fixture = json.load(f)

    def outcome(case, root, stop_at=None):
        for var in LINUX_VARS:
            os.environ.pop(var, None)
        env = dict(LINUX_ENV)
        env.update(case.get("env", {}))
        for name, value in env.items():
            if value is not None:
                os.environ[name] = linux_path(root, value)
        installed = case.get("installed")
        installed_dict = None if installed is None else {
            appid: {"name": name} for appid, name in installed
        }
        manager = CountingManager(stop_at)

        def opt(key):
            value = case.get(key)
            return None if value is None else linux_path(root, value)

        try:
            found = L.guess_save_path(
                game_name=case.get("game_name", ""),
                game_install_dir=opt("install_dir"),
                appid=case.get("appid"),
                steam_userdata_path=opt("steam_userdata"),
                steam_id3_to_use=case.get("steam_id3"),
                is_steam_game=case.get("is_steam_game", False),
                installed_steam_games_dict=installed_dict,
                cancellation_manager=manager,
            )
            value = {"results": [
                [path.replace(root, SANDBOX_MARK), score, bool(has_saves)]
                for path, score, has_saves in found
            ]}
        except Exception as e:  # 3.x lets these out of guess_save_path
            value = {"raised": raised(e)}
        return value, manager.calls

    results = {}
    for case in fixture["cases"]:
        root = os.path.join(worlds_dir, case["world"])
        if not inside(root, LINUX_WORLDS):
            raise SystemExit(f"world outside {LINUX_WORLDS}: {root}")
        plain, calls = outcome(case, root)
        entry = {"outcome": plain, "manager_calls": calls}
        if case.get("cancel_sweep"):
            step = max(1, -(-calls // 300))
            points = list(range(1, calls + 2, step))
            table, sweep = [], []
            for k in points:
                value = outcome(case, root, stop_at=k)[0]
                if value not in table:
                    table.append(value)
                sweep.append(table.index(value))
            entry.update({"outcomes": table, "sweep_points": points, "sweep": sweep})
        results[case["name"]] = entry

    with open(out_file, "w", encoding="utf-8", newline="\n") as f:
        json.dump({"cases": results}, f, ensure_ascii=False, indent=1)
        f.write("\n")


# ---------------------------------------------------------------------------
# Real runs (local only, nothing committed): the fake games suite in its
# sandbox, and the detection inputs of the Desktop games folder
# ---------------------------------------------------------------------------

def set_windows_env(env):
    """The user folders of a run; the output also saves the whole
    `os.environ` after this, so Rust sees exactly the same variables
    (`%SystemDrive%` in an INI file, for example)."""
    for var in WINDOWS_VARS:
        os.environ.pop(var, None)
    for name, value in env.items():
        os.environ[name] = value


def run_fake_games(repo, fake_root, out_file):
    """The fake games suite (fake_games.py) installed with `--sandbox
    <fake_root>`: every game the way `fake_games.py test` calls the finder
    (shortcut -> install folder and profile name, then `guess_save_path`
    with the user folders of the sandbox)."""
    import winshell
    from common.shortcut_utils import sanitize_profile_name
    import save_path_finder as spf

    fake_root = os.path.realpath(fake_root)
    with open(os.path.join(fake_root, "fake_games_state.json"), encoding="utf-8") as f:
        state = json.load(f)
    if not inside(state["library"], fake_root):
        raise SystemExit("the fake games library is not inside the sandbox")
    # Same values as fake_games.py make_env / apply_sandbox_environment.
    prof = os.path.join(fake_root, "Users", "FakeUser")
    env = {
        "USERPROFILE": prof,
        "APPDATA": os.path.join(prof, "AppData", "Roaming"),
        "LOCALAPPDATA": os.path.join(prof, "AppData", "Local"),
        "PUBLIC": os.path.join(fake_root, "Users", "Public"),
        "PROGRAMDATA": os.path.join(fake_root, "ProgramData"),
        "ALLUSERSPROFILE": os.path.join(fake_root, "ProgramData"),
    }

    jobs = []
    for game in state.get("games", []):
        if game.get("status") != "ok":
            continue
        lnk = game["lnk"]
        if not inside(lnk, fake_root):
            raise SystemExit(f"shortcut outside the sandbox: {lnk}")
        job = {"title": game["title"]}
        try:
            sc = winshell.shortcut(lnk)
            target, wd = sc.path, sc.working_directory
        except Exception as exc:
            job["skipped"] = f"unreadable shortcut: {exc}"
            jobs.append(job)
            continue
        if not target or not os.path.exists(target):
            job["skipped"] = f"missing target: {target}"
            jobs.append(job)
            continue
        # Same as fake_games.py cmd_test (itself the same as drop_event_logic).
        if wd and os.path.isdir(wd):
            install_dir = os.path.normpath(wd)
        elif os.path.isfile(target):
            install_dir = os.path.normpath(os.path.dirname(target))
        else:
            install_dir = os.path.normpath(target)
        stem = os.path.splitext(os.path.basename(lnk))[0]
        profile_name = sanitize_profile_name(stem.replace("™", "").replace("®", "").strip())
        job.update(profile_name=profile_name, install_dir=install_dir)
        if not profile_name:
            job["skipped"] = "empty profile name"
        jobs.append(job)

    set_windows_env(env)
    for job in jobs:
        if "skipped" in job:
            continue
        try:
            found = spf.guess_save_path(
                game_name=job["profile_name"], game_install_dir=job["install_dir"], appid=None,
                steam_userdata_path=None, steam_id3_to_use=None, is_steam_game=False,
                installed_steam_games_dict={}, cancellation_manager=None)
            job["outcome"] = {"results": [[p, s, bool(h)] for p, s, h in found]}
        except Exception as e:
            job["outcome"] = {"raised": True, "error": f"{type(e).__name__}: {e}"}

    with open(out_file, "w", encoding="utf-8", newline="\n") as f:
        json.dump({"env": env, "environ": dict(os.environ), "jobs": jobs}, f,
                  ensure_ascii=False, indent=1)
        f.write("\n")


def default_ini_lists(repo):
    """`ini_whitelist` and `ini_blacklist` of the 3.x default settings, read
    from the source (load_settings would read the user's settings file)."""
    import ast
    path = os.path.join(repo, "core", "settings_manager.py")
    with open(path, encoding="utf-8") as f:
        tree = ast.parse(f.read())
    found = {}
    for node in ast.walk(tree):
        if isinstance(node, ast.Dict):
            for key, value in zip(node.keys, node.values):
                if isinstance(key, ast.Constant) and key.value in ("ini_whitelist", "ini_blacklist"):
                    found[key.value] = ast.literal_eval(value)
    return found["ini_whitelist"], found["ini_blacklist"]


def run_jobs(repo, jobs_file, out_file):
    """`DetectionWorkerThread.run()` on detection inputs recorded from the
    3.x drop flow (`parity_sources.py --real`), with the user folders of
    the jobs file (an empty profile in the sandbox), the default INI lists,
    the user's installed Steam games (read only, as the drop does) and no
    Steam folder for the finder (Steam userdata is never read)."""
    from PySide6.QtCore import QCoreApplication
    app = QCoreApplication.instance() or QCoreApplication([])
    from gui.gui_utils import DetectionWorkerThread
    from common.i18n import tr
    from common import steam_utils

    with open(jobs_file, encoding="utf-8") as f:
        spec = json.load(f)
    whitelist, blacklist = default_ini_lists(repo)
    installed = steam_utils.find_installed_steam_games() or {}
    installed_list = [[appid, info.get("name", "")] for appid, info in installed.items()]
    steam_utils.get_steam_install_path = lambda: None
    set_windows_env(spec["env"])

    names = None
    jobs = []
    for job in spec["jobs"]:
        profile = job["profile_name"] or ""
        names = {
            tr("Starting search for '{0}'...", profile): "starting:" + profile,
            tr("Scanning INI files..."): "scanning_ini",
            tr("Checking INI files for fallback paths..."): "checking_fallback",
            tr("Performing heuristic search..."): "heuristic",
            tr("Performing additional heuristic search..."): "additional_heuristic",
        }
        thread = DetectionWorkerThread(
            game_install_dir=job["game_install_dir"],
            profile_name_suggestion=job["profile_name"],
            current_settings={"ini_whitelist": list(whitelist), "ini_blacklist": list(blacklist)},
            installed_steam_games_dict=dict(installed) if job["with_steam_games"] else None,
            steam_app_id=job["steam_app_id"],
            cancellation_manager=CountingManager(None),
        )
        progress, finished = [], []
        thread.progress.connect(progress.append)
        thread.finished.connect(lambda ok, data, sink=finished: sink.append((ok, data)))
        thread.run()
        app.processEvents()
        result = {"progress": [names.get(p, "other:" + p) for p in progress]}
        if not finished:
            result["emitted"] = False
        else:
            ok, data = finished[0]
            message = data["message"]
            if not message:
                kind = None
            elif message == tr("Search interrupted by user."):
                kind = "interrupted"
            elif message.startswith(tr("Error during heuristic search: {0}", "")):
                kind = "heuristic"
            else:
                kind = "other:" + message
            result.update({
                "success": bool(ok),
                "status": data["status"],
                "path_data": [[e[0], e[1], bool(e[2]) if len(e) > 2 else None]
                              for e in data["path_data"]],
                "message": kind,
            })
        jobs.append(dict(job, outcome=result))

    with open(out_file, "w", encoding="utf-8", newline="\n") as f:
        json.dump({"env": spec["env"], "environ": dict(os.environ),
                   "ini_whitelist": whitelist, "ini_blacklist": blacklist,
                   "installed": installed_list, "jobs": jobs}, f, ensure_ascii=False, indent=1)
        f.write("\n")


def main():
    mode = sys.argv[1]
    repo, sandbox, user_site = sys.argv[2], sys.argv[3], sys.argv[4]
    fixture_path, worlds_dir, out_file = sys.argv[5], sys.argv[6], sys.argv[7]
    # The 3.x code is in legacy/, the results next to xtask/.
    workspace = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
    parity_root = os.path.join(workspace, "tests", "parity")
    for var in ("LOCALAPPDATA", "APPDATA", "USERPROFILE", "TEMP"):
        if var in os.environ and not inside(os.environ[var], sandbox):
            raise SystemExit(f"{var} is not inside the sandbox")
    if not (inside(worlds_dir, sandbox)
            or (mode == "linux" and os.path.normpath(worlds_dir) == LINUX_WORLDS)):
        raise SystemExit("worlds folder outside the sandbox")
    if not (inside(out_file, sandbox) or inside(out_file, parity_root)):
        raise SystemExit("output outside the sandbox and tests/parity")
    site.addsitedir(user_site)
    sys.path.insert(0, repo)
    if mode == "windows":
        run_windows(repo, sandbox, fixture_path, worlds_dir, out_file)
    elif mode == "ini":
        run_ini(repo, sandbox, fixture_path, worlds_dir, out_file)
    elif mode == "linux-names":
        run_linux_names(repo, sandbox, fixture_path, worlds_dir, out_file)
    elif mode == "linux":
        run_linux(repo, sandbox, fixture_path, worlds_dir, out_file)
    elif mode == "fake-games":
        run_fake_games(repo, worlds_dir, out_file)
    elif mode == "jobs":
        run_jobs(repo, fixture_path, out_file)
    else:
        raise SystemExit(f"unknown mode: {mode}")


if __name__ == "__main__":
    main()
