#!/usr/bin/env python3
"""Compare a folder of finished files with the files a release must have.

check_files.py DIR VERSION                  the files of all targets, before signing
check_files.py DIR VERSION --target TARGET  the files that one build job makes
check_files.py DIR VERSION --sums           the files of all targets and SHA256SUMS
check_files.py DIR VERSION --signed         a complete release: every file has its Sigstore bundle

A missing, an additional, an empty or a wrongly named file is an error.
"""

import argparse
import sys
from pathlib import Path

# {v} is the version. The Mac app is the desktop app; the command line program is an additional
# file. Neither has a Windows version, and the desktop app has no Linux version.
FILES = {
    "linux-x86_64": ["flipper-mcp-relay-{v}-linux-x86_64.tar.gz"],
    "linux-aarch64": ["flipper-mcp-relay-{v}-linux-aarch64.tar.gz"],
    "macos-aarch64": [
        "Flipper-MCP-{v}-macos-aarch64.app.tar.gz",
        "Flipper-MCP-{v}-macos-aarch64.dmg",
        "flipper-mcp-relay-{v}-macos-aarch64.zip",
    ],
    "macos-x86_64": [
        "Flipper-MCP-{v}-macos-x86_64.app.tar.gz",
        "Flipper-MCP-{v}-macos-x86_64.dmg",
        "flipper-mcp-relay-{v}-macos-x86_64.zip",
    ],
}
SUMS = "SHA256SUMS"


def expected(version: str, target: str | None = None) -> list[str]:
    targets = [target] if target else list(FILES)
    return [name.format(v=version) for each in targets for name in FILES[each]]


def problems(folder: Path, names: list[str]) -> list[str]:
    present = {path.name for path in folder.iterdir()}
    found = [f"missing: {name}" for name in names if name not in present]
    found += [f"does not belong to the release: {name}" for name in sorted(present - set(names))]
    for name in sorted(present & set(names)):
        path = folder / name
        if path.is_symlink() or not path.is_file() or path.stat().st_size == 0:
            found.append(f"empty or not a file: {name}")
    return found


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("folder", type=Path)
    parser.add_argument("version")
    group = parser.add_mutually_exclusive_group()
    group.add_argument("--target", choices=FILES)
    group.add_argument("--sums", action="store_true", help=f"also expect {SUMS}")
    group.add_argument("--signed", action="store_true", help=f"also expect {SUMS} and all bundles")
    args = parser.parse_args()

    names = expected(args.version, args.target)
    if args.sums or args.signed:
        names.append(SUMS)
    if args.signed:
        names += [f"{name}.sigstore.json" for name in names]
    if found := problems(args.folder, names):
        sys.exit("\n".join(f"::error::{line}" for line in found))
    print(f"{args.folder} holds exactly the {len(names)} expected files")


if __name__ == "__main__":
    main()
