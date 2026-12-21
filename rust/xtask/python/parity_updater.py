"""Runs the SaveState 3.x updater's pure functions as a black-box oracle.

Called by `cargo xtask parity-updater` (rust/xtask/src/updater.rs). Records
what 3.x `managers/update_manager.py` answers, so the tests of ss-updater
can compare without running Python:

- `_compare_tags(a, b)` for every pair of a fixed list of tags (the tags
  SaveState used, the docstring examples, pre-releases and broken input);
- `_pick_release_asset(release, "frozen")` on Windows and on Linux
  (`platform.system()` patched) for fixed asset lists.

Usage:
    python -B parity_updater.py <repo_root> <sandbox> <user_site> <out_file>

Nothing is downloaded and no network call is made: only the two pure
functions are called. The caller points the user folders into <sandbox>;
this script checks that again before importing 3.x code.
"""

import json
import os
import platform
import site
import sys

TAGS = [
    "v2.6", "v2.6b", "v2.6c", "v2.6.1", "v2.6.1b", "v2.6.2", "v2.7",
    "v2.6.0", "v2.6.b", "v3.0", "v3.4", "v3.4.1", "3.4", "V3.4", " v3.4 ",
    "v3.9", "v3.10", "v4.0", "v4.0.0", "v4.0b", "v4.0.1", "v10",
    "v4.0.0-alpha.0", "v4.0.0-beta.1", "v4.0.0-beta.2", "v4.0.0-rc.1",
    "4.0-beta", "v4.0.0+build5",
    "", "v", "3..4", "latest", "x.y", "3.4 (hotfix)",
]

ASSET_CASES = [
    ["SaveState_v4.1_Win.zip", "SaveState_v4.1_Win.zip.minisig",
     "SaveState_v4.1.AppImage", "SaveState_v4.1.AppImage.minisig",
     "SaveState_v4.1_Linux.tar.xz", "SHA256SUMS"],
    ["SaveState_v3.4_Win.zip", "SaveState_v3.4.AppImage", "SaveState_v3.4_Linux.tar.xz"],
    ["SaveState.exe", "SaveState_v4.1_Win.zip", "SaveState_v4.1_Win.zip.minisig"],
    ["source.zip", "SaveState_v4.1_Win.zip", "SaveState_v4.1_Win.zip.minisig"],
    ["SaveState_v4.1_Linux.tar.gz", "SaveState_v4.1_Linux.tar.gz.minisig"],
    ["SaveState_v4.1_Win.zip"],
    [],
]


def inside(path, root):
    path = os.path.normcase(os.path.realpath(path))
    root = os.path.normcase(os.path.realpath(root))
    return path == root or path.startswith(root + os.sep)


def main():
    repo_root, sandbox, user_site, out_file = sys.argv[1:5]
    sandbox = os.path.realpath(sandbox)
    for var in ("LOCALAPPDATA", "APPDATA", "TEMP", "TMP", "HOME", "USERPROFILE"):
        if not inside(os.environ.get(var, ""), sandbox):
            sys.exit(f"parity_updater: environment variable {var} is outside the sandbox")

    if user_site and os.path.isdir(user_site):
        site.addsitedir(user_site)
    sys.path.insert(0, repo_root)
    os.environ.setdefault("QT_QPA_PLATFORM", "offscreen")

    from managers import update_manager as um

    compare = []
    for a in TAGS:
        for b in TAGS:
            compare.append([a, b, um._compare_tags(a, b)])

    assets = []
    real_system = platform.system
    for system in ("Windows", "Linux"):
        platform.system = lambda s=system: s
        try:
            for names in ASSET_CASES:
                release = {
                    "tag_name": "v4.1",
                    "assets": [
                        {"name": n, "size": 1, "browser_download_url": "https://example.invalid/" + n}
                        for n in names
                    ],
                }
                picked = um._pick_release_asset(release, um.INSTALL_FROZEN)
                assets.append({
                    "system": system.lower(),
                    "names": names,
                    "picked": picked["name"] if picked else None,
                })
        finally:
            platform.system = real_system

    # One entry per line: [a, b, cmp] (cmp null = "cannot compare").
    def rows(items):
        return ",\n  ".join(json.dumps(item, ensure_ascii=False) for item in items)

    with open(out_file, "w", encoding="utf-8", newline="\n") as f:
        f.write('{\n "tags": ' + json.dumps(TAGS, ensure_ascii=False) + ',\n')
        f.write(' "compare": [\n  ' + rows(compare) + '\n ],\n')
        f.write(' "assets": [\n  ' + rows(assets) + '\n ]\n}\n')


if __name__ == "__main__":
    main()
