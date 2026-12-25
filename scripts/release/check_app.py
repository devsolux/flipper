#!/usr/bin/env python3
"""Check an .app.tar.gz against SoluxHub's rules for an archive.

check_app.py ARCHIVE "Flipper MCP.app"
"""

import posixpath
import sys
import tarfile
from pathlib import Path

MAX_ENTRIES = 100_000
MAX_BYTES = 2_000_000_000
MAX_RATIO = 10


def problems(archive: Path, app: str) -> list[str]:
    found = []
    names: dict[str, str] = {}
    entries = total = 0
    with tarfile.open(archive, "r:gz") as package:
        for entry in package:
            entries += 1
            total += entry.size
            parts = entry.name.rstrip("/").split("/")
            if parts[0] != app or ".." in parts or "." in parts:
                found.append(f"{entry.name} is outside {app}")
            if parts[-1].startswith("._"):
                found.append(f"{entry.name} is a hidden macOS file")
            if not (entry.isdir() or entry.isreg() or entry.issym()):
                found.append(f"{entry.name} is not a folder, a file or a link")
            if entry.issym():
                target = posixpath.normpath(posixpath.join(*parts[:-1], entry.linkname))
                if entry.linkname.startswith("/") or target.split("/")[0] != app:
                    found.append(f"{entry.name} links to {entry.linkname}, outside the app")
            other = names.setdefault("/".join(parts).casefold(), entry.name)
            if other != entry.name:
                found.append(f"{entry.name} and {other} differ only in upper and lower case")
    if entries == 0:
        found.append("the archive is empty")
    if entries > MAX_ENTRIES:
        found.append(f"{entries} entries, at most {MAX_ENTRIES} are allowed")
    if total > min(MAX_BYTES, MAX_RATIO * archive.stat().st_size):
        found.append(f"{total} bytes unpacked are too many for this package")
    return found


def main() -> None:
    if len(sys.argv) != 3:
        sys.exit(__doc__)
    archive = Path(sys.argv[1])
    if found := problems(archive, sys.argv[2]):
        sys.exit("\n".join(f"::error::{archive.name}: {line}" for line in found))


if __name__ == "__main__":
    main()
