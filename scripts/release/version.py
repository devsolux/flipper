#!/usr/bin/env python3
"""The project version. Cargo.toml is its one source; every file in COPIES repeats it.

version.py             print the version
version.py check       fail if a copy is missing or names another version
version.py set X.Y.Z   write a new version to the source and all copies

CHANGELOG.md needs its section for the new version by hand.
"""

import re
import sys
import tomllib
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
SOURCE = "Cargo.toml"
SOURCE_TEXT = '[workspace.package]\nversion = "@"'
# The text around each copy; "@" stands for the version.
COPIES = {
    ".agents/skills/dependency-and-runtime-standards/SKILL.md": ["`@` in every manifest"],
    "AGENTS.md": ["Project version is `@`"],
    "Cargo.lock": [
        'name = "flipper-mcp"\nversion = "@"',
        'name = "flipper-mcp-relay"\nversion = "@"',
    ],
    "README.md": [
        'alt="Version @"',
        "badge/version-@-",
        "Flipper MCP @ is not validated on hardware",
        "`PING|@`",
    ],
    "UPDATE_REPORT.md": ["Version declarations now use **@**"],
    "VALIDATION.md": ["Version **@** identifies the current source"],
    "config/capabilities.json": ['"project_version": "@"'],
    "docs/ARCHITECTURE.md": ["`PING|@`"],
    "docs/BUILD.md": ["Its source version is @;", "session replication protocol in @."],
    "docs/PROTOCOL.md": ["must both use the @ handshake", "PING|@\n", "PONG|@\n"],
    "docs/TOOL_COVERAGE.md": ["| @ status |"],
    "firmware/src/main.rs": ['"PING|@"'],
    "firmware/src/uart/fap.rs": ['"PING|@"', '"PONG|@"'],
    "firmware/tests/core.rs": ['VERSION, "@"', '"version":"@"'],
    "flipper-app/README.md": ["`PING|@`", "`application.fam` records @;"],
    "flipper-app/application.fam": ["Source release is @;", 'fap_version="@"'],
    "flipper-app/flipper_mcp.c": ['"PONG|@"'],
    "flipper-app/wire_codec.h": ['#define FLIPPER_MCP_VERSION "@"'],
    "pyproject.toml": ['name = "flipper-mcp-scripts"\nversion = "@"'],
    "scripts/test-connection.py": ['"name": "flipper-mcp-smoke-test", "version": "@"'],
    "uv.lock": ['name = "flipper-mcp-scripts"\nversion = "@"'],
}
NUMBER = r"(?:0|[1-9][0-9]*)"
VERSION = rf"{NUMBER}\.{NUMBER}\.{NUMBER}"


def current() -> str:
    with (ROOT / SOURCE).open("rb") as manifest:
        version = str(tomllib.load(manifest)["workspace"]["package"]["version"])
    if not re.fullmatch(VERSION, version):
        sys.exit(f"{SOURCE}: {version} is not MAJOR.MINOR.PATCH")
    return version


def pattern(text: str) -> re.Pattern[str]:
    before, after = map(re.escape, text.split("@"))
    return re.compile(rf"({before})([0-9]+(?:\.[0-9]+)+)({after})")


def problems(version: str) -> list[str]:
    found = []
    for name, texts in COPIES.items():
        content = (ROOT / name).read_text(encoding="utf-8")
        for text in texts:
            versions = {match[2] for match in pattern(text).finditer(content)}
            if not versions:
                found.append(f"{name}: no version in {text!r}")
            found.extend(
                f"{name}: {other} instead of {version}" for other in sorted(versions - {version})
            )
    return found


def write(version: str) -> None:
    for name, texts in {SOURCE: [SOURCE_TEXT], **COPIES}.items():
        path = ROOT / name
        content = path.read_text(encoding="utf-8")
        for text in texts:
            content = pattern(text).sub(rf"\g<1>{version}\g<3>", content)
        path.write_text(content, encoding="utf-8")


def main() -> None:
    match sys.argv[1:]:
        case []:
            print(current())
            return
        case ["check"]:
            pass
        case ["set", version] if re.fullmatch(VERSION, version):
            write(version)
        case _:
            sys.exit(__doc__)
    version = current()
    if found := problems(version):
        sys.exit("\n".join(found))
    print(f"Every file has version {version}")


if __name__ == "__main__":
    main()
