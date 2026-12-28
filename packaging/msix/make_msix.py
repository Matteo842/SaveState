"""Makes the Microsoft Store package of SaveState: see README.md.

    python packaging/msix/make_msix.py path/to/SaveState.exe
    python packaging/msix/make_msix.py path/to/SaveState.exe --test-sign <thumbprint>

The package for Partner Center must not be signed: the Store signs it.
--test-sign makes a copy signed with a test certificate, to install it here.
"""

import argparse
import re
import shutil
import subprocess
import sys
from pathlib import Path

HERE = Path(__file__).resolve().parent
ROOT = HERE.parent.parent
OUT = ROOT / "dist" / "msix"
KITS = Path(r"C:\Program Files (x86)\Windows Kits\10\bin")


def tool(name: str) -> Path:
    """The newest copy in the Windows SDK."""
    found = sorted(KITS.glob(f"10.*/x64/{name}"), key=lambda p: [int(n) for n in p.parts[-3].split(".")])
    if not found:
        sys.exit(f"{name} not found in {KITS}: install the Windows SDK")
    return found[-1]


def run(*command: object) -> None:
    done = subprocess.run([str(part) for part in command], capture_output=True, text=True, errors="replace")
    if done.returncode != 0:
        sys.exit(f"{Path(str(command[0])).name} failed:\n{done.stdout}{done.stderr}")


def version() -> str:
    """The version of Cargo.toml; the Store wants four numbers, the last 0."""
    text = (ROOT / "Cargo.toml").read_text(encoding="utf-8")
    found = re.search(r'^\[workspace\.package\][^\[]*?^version = "(\d+\.\d+\.\d+)"', text, re.M | re.S)
    if not found:
        sys.exit("no x.y.z version in Cargo.toml")
    return f"{found[1]}.0"


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("exe", type=Path)
    parser.add_argument("--test-sign", metavar="THUMBPRINT")
    args = parser.parse_args()
    if args.exe.name != "SaveState.exe" or not args.exe.is_file():
        sys.exit(f"{args.exe} is not a SaveState.exe")

    number = version()
    content = OUT / "content"
    if content.exists():
        shutil.rmtree(content)
    content.mkdir(parents=True)
    shutil.copy2(args.exe, content / "SaveState.exe")
    shutil.copytree(HERE / "Assets", content / "Assets")
    shutil.copy2(ROOT / "LICENSE", content / "LICENSE.txt")
    manifest = (HERE / "AppxManifest.xml").read_text(encoding="utf-8")
    (content / "AppxManifest.xml").write_text(manifest.replace("@VERSION@", number), encoding="utf-8")

    # The index of the pictures: which one for which size.
    config = OUT / "priconfig.xml"
    run(tool("makepri.exe"), "createconfig", "/cf", config, "/dq", "en-US", "/pv", "10.0.0", "/o")
    # One file for every size, not one more for each screen.
    text = re.sub(r"<packaging>.*?</packaging>", "", config.read_text(encoding="utf-8"), flags=re.S)
    config.write_text(text, encoding="utf-8")
    run(tool("makepri.exe"), "new", "/pr", content, "/cf", config, "/mn", content / "AppxManifest.xml",
        "/of", content / "resources.pri", "/o")

    package = OUT / f"SaveState_{number}_x64.msix"
    run(tool("makeappx.exe"), "pack", "/o", "/h", "SHA256", "/d", content, "/p", package)
    print(f"For Partner Center: {package} ({package.stat().st_size / 1e6:.1f} MB)")

    if args.test_sign:
        signed = OUT / f"SaveState_{number}_x64_TEST.msix"
        shutil.copy2(package, signed)
        run(tool("signtool.exe"), "sign", "/fd", "SHA256", "/sha1", args.test_sign, signed)
        print(f"To install here: {signed}")


if __name__ == "__main__":
    main()
