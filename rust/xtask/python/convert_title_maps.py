"""Decodes one 3.x title map (emulator_utils/<name>.pkl) for
`cargo xtask convert-title-maps` (rust/xtask/src/titles.rs).

Usage:
    python -I -B convert_title_maps.py <repo_root> <pkl_name>

The maps are pickled dicts {id: XOR-hidden name bytes}; the names are
decoded exactly as 3.x does (emulator_utils/obfuscation_utils.xor_bytes,
then UTF-8) and printed as one JSON object {id: name} on stdout (UTF-8).
Only reads files of the repository.
"""

import json
import os
import pickle
import sys


def main():
    repo, name = sys.argv[1], sys.argv[2]
    sys.path.insert(0, repo)
    from emulator_utils.obfuscation_utils import xor_bytes

    with open(os.path.join(repo, "emulator_utils", name), "rb") as f:
        obf_map = pickle.load(f)
    out = {}
    for tid, ob_name in obf_map.items():
        # Same steps and same skips as 3.x get_yuzu_game_title_map.
        try:
            out[tid.upper()] = xor_bytes(ob_name).decode("utf-8")
        except Exception:
            continue
    sys.stdout.buffer.write(json.dumps(out, ensure_ascii=False).encode("utf-8"))


if __name__ == "__main__":
    main()
