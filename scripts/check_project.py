#!/usr/bin/env python3
"""Dependency-free source consistency checks. Does NOT compile or emulate hardware."""

import ast
import collections
import json
import plistlib
import re
import struct
import subprocess
import sys
import tomllib
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
APP_NAME = "Flipper MCP"
APP_ID = "com.devsolux.flipper"
CHANGELOG_INTRODUCTION = """\
# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).
"""
# Generated or third-party trees (virtualenv, build output, caches) are not project files.
SKIP_DIRS = {
    ".git",
    ".venv",
    "build",
    "dist",
    "target",
    ".embuild",
    ".mypy_cache",
    ".ruff_cache",
    "__pycache__",
}


def read(relative: str) -> str:
    return (ROOT / relative).read_text(encoding="utf-8")


VERSION = tomllib.loads(read("Cargo.toml"))["workspace"]["package"]["version"]


def job(workflow: str, name: str) -> str:
    match = re.search(rf"(?ms)^  {name}:\n(.*?)(?=^  \w+:\n|\Z)", workflow)
    if match is None:
        raise AssertionError(f"No job {name}")
    return match[1]


def project_files(suffix: str) -> list[Path]:
    found: list[Path] = []
    for directory, subdirs, files in ROOT.walk():
        subdirs[:] = [name for name in subdirs if name not in SKIP_DIRS]
        found.extend(directory / name for name in files if name.endswith(suffix))
    return found


def names() -> set[str]:
    values = []
    for path in (ROOT / "firmware/src/modules/builtin").glob("*.rs"):
        values.extend(re.findall(r'name:\s*"([a-z0-9_]+)"', path.read_text()))
    if len(values) != len(set(values)):
        raise AssertionError("Duplicate built-in tool names")
    return set(values)


class ProjectChecks(unittest.TestCase):
    def setUp(self) -> None:
        self.manifest = json.loads(read("config/capabilities.json"))

    def test_01_toml_parses_and_the_version_is_the_same_everywhere(self) -> None:
        for path in project_files(".toml"):
            tomllib.loads(path.read_text())
        workspace = tomllib.loads(read("Cargo.toml"))
        tool = [sys.executable, str(ROOT / "scripts/release/version.py"), "check"]
        checked = subprocess.run(tool, capture_output=True, text=True, check=False)
        self.assertEqual(checked.returncode, 0, checked.stderr)
        self.assertEqual(workspace["workspace"]["members"], ["firmware", "relay"])
        for member in ("firmware", "relay"):
            package = tomllib.loads(read(f"{member}/Cargo.toml"))["package"]
            self.assertTrue(package["version"]["workspace"])
        self.assertEqual(self.manifest["project_version"], VERSION)

    def test_02_companion_and_uart_versions_match(self) -> None:
        tree = ast.parse(read("flipper-app/application.fam"))
        statement = tree.body[0]
        assert isinstance(statement, ast.Expr) and isinstance(statement.value, ast.Call)
        call = statement.value
        keywords = {keyword.arg: keyword.value for keyword in call.keywords}
        self.assertEqual(ast.literal_eval(keywords["fap_version"]), VERSION)
        self.assertIn(f'#define FLIPPER_MCP_VERSION "{VERSION}"', read("flipper-app/wire_codec.h"))
        self.assertIn(f'"PONG|{VERSION}"', read("firmware/src/uart/fap.rs"))
        self.assertIn(f'"PING|{VERSION}"', read("firmware/src/uart/fap.rs"))

    def test_03_complete_original_inventory_is_partitioned(self) -> None:
        entries = self.manifest["flipper"]
        self.assertEqual(len(entries), 47)
        self.assertEqual(len({entry["name"] for entry in entries}), 47)
        self.assertEqual(
            collections.Counter(e["status"] for e in entries),
            {
                "implemented_source": 34,
                "removed": 12,
                "not_implemented": 1,
            },
        )
        self.assertEqual(
            {e["name"] for e in entries if e["status"] == "implemented_source"}, names()
        )
        self.assertEqual(
            {e["name"] for e in entries if e["status"] == "not_implemented"},
            {"subghz_tx_from_file"},
        )
        self.assertTrue(all(not e["hardware_verified"] for e in entries))

    def test_04_default_permissions_match_source(self) -> None:
        block = (
            read("firmware/src/security.rs").split("pub const READ_ONLY_TOOLS")[1].split("];")[0]
        )
        defaults = set(re.findall(r'"([a-z0-9_]+)"', block))
        self.assertEqual(len(defaults), 9)
        self.assertEqual(
            defaults, {e["name"] for e in self.manifest["flipper"] if e["default_enabled"]}
        )
        self.assertTrue(defaults <= names())
        self.assertFalse(
            any(
                e["default_enabled"]
                for e in self.manifest["flipper"]
                if e["status"] != "implemented_source"
            )
        )

    def test_05_marauder_coverage_is_not_overclaimed(self) -> None:
        entries = self.manifest["marauder"]
        self.assertEqual(len(entries), 62)
        self.assertEqual(len({entry["command"] for entry in entries}), 62)
        implemented = [e for e in entries if e["status"] == "implemented_optional_source"]
        self.assertEqual([e["command"] for e in implemented], ["protocolinfo"])
        self.assertEqual(implemented[0]["mcp_tool"], "marauder_protocol_info")
        self.assertEqual(sum(e["status"] == "not_implemented" for e in entries), 61)
        self.assertTrue(all(not e["hardware_verified"] for e in entries))
        source = read("firmware/src/marauder.rs")
        self.assertIn("protocolinfo --machine {transaction}", source)
        self.assertNotIn("attack --", source)

    def test_06_wire_limits_and_sandbox_match(self) -> None:
        root = "/ext/apps_data/flipper_mcp/files"
        self.assertIn(f'FILE_ROOT: &str = "{root}"', read("firmware/src/security.rs"))
        self.assertIn(f'#define WIRE_FILE_ROOT "{root}"', read("flipper-app/wire_codec.h"))
        self.assertIn("MAX_LINE_BYTES: usize = 2047", read("firmware/src/uart/framing.rs"))
        self.assertIn("#define WIRE_MAX_LINE 2047", read("flipper-app/wire_codec.h"))
        # Both ends hold two whole lines; the default of the board's driver loses long ones.
        transport = read("firmware/src/uart/transport.rs")
        self.assertIn("RX_BUFFER_BYTES: usize = 2 * (MAX_LINE_BYTES + 1)", transport)
        self.assertIn(".rx_fifo_size(RX_BUFFER_BYTES)", transport)
        self.assertIn(
            "rx_stream = furi_stream_buffer_alloc(4096, 1)", read("flipper-app/flipper_mcp.c")
        )

    def test_07_configuration_is_complete_and_contains_no_usable_token(self) -> None:
        fields = dict(
            line.split("=", 1)
            for line in read("config/config.example.txt").splitlines()
            if line and not line.startswith("#")
        )
        self.assertEqual(
            set(fields),
            {
                "wifi_ssid",
                "wifi_password",
                "device_name",
                "relay_url",
                "wifi_auth",
                "api_token",
                "allowed_tools",
            },
        )
        self.assertIsNone(re.fullmatch(r"[0-9a-fA-F]{64}", fields["api_token"]))
        self.assertEqual(fields["allowed_tools"], "")
        self.assertEqual(fields["relay_url"], "")
        self.assertFalse((ROOT / "config/config.txt").exists())
        self.assertFalse((ROOT / "config/relay.env").exists())

    def test_08_legacy_executable_surfaces_are_absent(self) -> None:
        for path in [
            "c2-agent",
            "flipper-c2-client",
            "shared",
            "infra",
            "firmware/src/modules/c_tool.rs",
            "firmware/src/modules/discovery.rs",
            "firmware/src/modules/config.rs",
            "firmware/src/modules/builtin/c2.rs",
            "firmware/src/modules/builtin/building_mgmt.rs",
            "firmware/src/mcp/transport/sse.rs",
            "scripts/release.sh",
            "scripts/setup-toolchain.sh",
        ]:
            self.assertFalse((ROOT / path).exists(), path)
        for source_path in (ROOT / "firmware/src").rglob("*.rs"):
            source = source_path.read_text()
            self.assertNotIn("Delos", source, str(source_path))
            self.assertNotIn('name: "execute_command"', source, str(source_path))
        self.assertNotIn("tx_from_file", read("flipper-app/flipper_mcp.c"))

    def test_09_github_only_releases(self) -> None:
        # Tests and scans run locally: the Makefile and .pre-commit-config.yaml.
        workflows = [path.name for path in (ROOT / ".github/workflows").iterdir()]
        self.assertEqual(workflows, ["release.yml"])
        self.assertFalse((ROOT / ".github/dependabot.yml").exists())
        workflow = read(".github/workflows/release.yml")
        triggers = workflow.split("\non:\n")[1].split("\n\n")[0]
        self.assertEqual(triggers, '  push:\n    tags: ["v*"]\n  workflow_dispatch:')
        self.assertIn("\npermissions:\n  contents: read\n", workflow)
        self.assertIn(
            "\n  group: release-${{ github.ref }}\n  cancel-in-progress: false\n", workflow
        )
        jobs = re.findall(r"(?m)^  (\w+):\n    name:", workflow)
        self.assertEqual(jobs, ["prepare", "build", "collect", "sign", "publish"])
        self.assertEqual(workflow.count("    timeout-minutes: "), len(jobs))
        self.assertIn("      fail-fast: false\n", job(workflow, "build"))
        write = {
            name: re.findall(r"(?m)^ +([a-z-]+): write\b", job(workflow, name)) for name in jobs
        }
        self.assertEqual(
            {name: scopes for name, scopes in write.items() if scopes},
            {"sign": ["id-token", "attestations"], "publish": ["contents"]},
        )
        # The two jobs that can write run no code from the repository.
        for name in ("sign", "publish"):
            for forbidden in ("actions/checkout", "scripts/", "actions/cache"):
                self.assertNotIn(forbidden, job(workflow, name), name)
        self.assertIn(
            "    if: github.event_name == 'push' && github.ref_type == 'tag'\n",
            job(workflow, "publish"),
        )
        self.assertEqual(
            workflow.count("actions/checkout@"), workflow.count("persist-credentials: false")
        )
        uploads = workflow.count("actions/upload-artifact@")
        self.assertEqual(uploads, workflow.count("if-no-files-found: error"))
        self.assertEqual(uploads, workflow.count("retention-days: 5"))
        for ref in re.findall(r"uses:\s*(.*)", workflow):
            self.assertRegex(ref, r"^[\w.-]+/[\w./-]+@[0-9a-f]{40} # v[0-9.]+$")
        for script in re.findall(r"(?m)^        run: \|\n((?:          .*\n|\n)+)", workflow):
            self.assertNotIn("${{", script, "values reach a script through env")

        # The full checks run before a release, not for a commit or a push.
        hooks = read(".pre-commit-config.yaml")
        self.assertIn("default_install_hook_types: [pre-commit]\n", hooks)
        for forbidden in ("pre-push", "make ci", "make security", "make test"):
            self.assertNotIn(forbidden, hooks)
        self.assertTrue(read("CLAUDE.md").startswith("@AGENTS.md\n"))
        for heading in ("Checks and releases", "Installation and updates"):
            self.assertEqual(read("AGENTS.md").count(f"\n## {heading}\n"), 1, heading)
        for script in (
            "scripts/build.sh",
            "scripts/build-relay.sh",
            "Makefile",
            ".pre-commit-config.yaml",
            ".github/workflows/release.yml",
            *(str(p.relative_to(ROOT)) for p in sorted((ROOT / "scripts/release").glob("*.*"))),
        ):
            self.assertNotIn("espflash flash", read(script), script)
        self.assertNotIn(
            "Cargo.lock",
            "\n".join(line for line in read(".gitignore").splitlines() if not line.startswith("#")),
        )

    def test_10_python_helpers_parse(self) -> None:
        for path in (ROOT / "scripts").glob("*.py"):
            ast.parse(path.read_text(), filename=str(path))

    def test_11_document_links_and_coverage_rows_resolve(self) -> None:
        for path in project_files(".md"):
            for target in re.findall(r"\[[^\]]*\]\(([^)]+)\)", path.read_text()):
                if "://" in target or target.startswith(("#", "mailto:")):
                    continue
                target = target.split("#", 1)[0]
                self.assertTrue(
                    (path.parent / target).exists(), f"{path.relative_to(ROOT)}: {target}"
                )
        table = read("docs/TOOL_COVERAGE.md")
        for entry in self.manifest["flipper"]:
            self.assertEqual(table.count(f"| `{entry['name']}` |"), 1)
        for entry in self.manifest["marauder"]:
            self.assertEqual(table.count(f"| `{entry['command']}` |"), 1)

    def test_12_count_summary_matches_entries(self) -> None:
        f, m, c = self.manifest["flipper"], self.manifest["marauder"], self.manifest["counts"]
        self.assertEqual(
            c,
            {
                "flipper_inventory": len(f),
                "flipper_implemented_source": sum(e["status"] == "implemented_source" for e in f),
                "flipper_default_enabled": sum(e["default_enabled"] for e in f),
                "flipper_opt_in": sum(
                    e["status"] == "implemented_source" and not e["default_enabled"] for e in f
                ),
                "flipper_removed": sum(e["status"] == "removed" for e in f),
                "flipper_not_implemented": sum(e["status"] == "not_implemented" for e in f),
                "marauder_inventory": len(m),
                "marauder_implemented_optional_source": sum(
                    e["status"] == "implemented_optional_source" for e in m
                ),
                "marauder_not_implemented": sum(e["status"] == "not_implemented" for e in m),
            },
        )

    def test_13_identity_icon_and_release_runners(self) -> None:
        relay = read("relay/src/lib.rs")
        self.assertIn(f'pub const APP_NAME: &str = "{APP_NAME}";', relay)
        self.assertIn(f'pub const APP_ID: &str = "{APP_ID}";', relay)
        self.assertIn(f'IDENTIFIER="{APP_ID}"', read("scripts/release/apple.sh"))
        makefile = read("Makefile")
        self.assertIn(f"APP_ID   ?= {APP_ID}\n", makefile)
        self.assertIn("AUDIT_LABEL ?= $(APP_ID).audit", makefile)
        readme = read("README.md")
        self.assertIn('<img src="assets/flipper.png"', readme)
        self.assertIn(f'<h1 align="center">{APP_NAME}</h1>', readme)
        icon = (ROOT / "assets/flipper.png").read_bytes()
        self.assertEqual(icon[:8], b"\x89PNG\r\n\x1a\n")
        self.assertFalse((ROOT / "flipper.png").exists(), "the icon lives in assets/")
        # Drawn from the project icon: the Mac app in Apple's size, and one shape for its menu bar.
        for name, side, user in (
            ("app-icon.png", 1024, "scripts/release/bundle.sh"),
            ("menu-bar.png", 36, "relay/src/tray.rs"),
        ):
            image = (ROOT / "assets" / name).read_bytes()
            self.assertEqual(image[:8] + image[16:24], icon[:8] + struct.pack(">II", side, side))
            self.assertIn(f"assets/{name}", read(user))
        self.assertIn('include_bytes!("../../assets/flipper.png")', read("relay/src/tray.rs"))
        workflow = read(".github/workflows/release.yml")
        self.assertEqual(
            set(re.findall(r"(?m)^ +(?:runs-on|runner): (.*)$", workflow)),
            {
                "${{ matrix.runner }}",
                "ubuntu-24.04",
                "ubuntu-24.04-arm",
                "macos-26",
                "macos-26-intel",
            },
        )
        self.assertEqual(workflow.count("            features: tray"), 2)
        # Release notes come from the version's changelog section.
        changelog = read("CHANGELOG.md")
        self.assertTrue(changelog.startswith(CHANGELOG_INTRODUCTION))
        self.assertRegex(changelog, rf"(?m)^## \[{re.escape(VERSION)}\]( - |$)")
        for heading in re.findall(r"(?m)^## .*", changelog):
            self.assertRegex(heading, r"^## \[(Unreleased\]|\d+\.\d+\.\d+\]( - \d{4}-\d\d-\d\d)?)$")
        self.assertIn('/changelog.sh" "$VERSION"', read("scripts/release/notes.sh"))

    def test_14_license_notices_ship_with_every_component(self) -> None:
        text = read("LICENSE")
        self.assertTrue(
            text.startswith("MIT License\n\nCopyright (c) DevSolux (www.devsolux.com)\n")
        )
        # The upstream MIT license requires this notice in every copy; never drop or rename it.
        self.assertIn("\nCopyright (c) 2026 Rooster Coop LLC\n", text)
        for component in ("firmware", "relay", "flipper-app"):
            self.assertEqual(read(f"{component}/LICENSE"), text, f"{component}/LICENSE differs")
        workspace = tomllib.loads(read("Cargo.toml"))["workspace"]
        self.assertEqual(workspace["package"]["license"], "MIT")
        for member in ("firmware", "relay"):
            package = tomllib.loads(read(f"{member}/Cargo.toml"))["package"]
            self.assertTrue(package["license"]["workspace"])
        self.assertEqual(tomllib.loads(read("pyproject.toml"))["project"]["license"], "MIT")
        self.assertIn('"$ROOT/LICENSE"', read("scripts/release/package.sh"))

    def test_15_companion_radio_and_parsing_invariants(self) -> None:
        # No host build covers this file, and breaking any of these crashes or misleads.
        source = read("flipper-app/flipper_mcp.c")
        # The capture callback runs in an interrupt; the decoder allocates memory.
        self.assertRegex(source, r"start_async_rx\(device, subghz_capture_cb, &capture\)")
        self.assertNotRegex(source, r"start_async_rx\([^;]*subghz_receiver_decode")
        # Loading a preset resets the radio and with it the frequency.
        for call in ("subghz_devices_load_preset(", "subghz_devices_set_frequency("):
            self.assertEqual(source.count(call), 1, call)
        self.assertLess(
            source.index("subghz_devices_load_preset("),
            source.index("subghz_devices_set_frequency("),
        )
        # The firmware's newlib-nano scanf has no float support.
        self.assertNotRegex(source, r"scanf\([^;]*%[0-9.]*[aefg]")
        # Keyboard modifiers belong in the report's modifier byte, not among the key codes.
        self.assertNotRegex(source, r"HID_KEYBOARD_[LR]_(CTRL|SHIFT|ALT|GUI)")
        # The firmware crashes when it emulates a tag without a listener, or when it decodes a
        # remote of these makes without the name of its table file.
        self.assertRegex(source, r"!nfc_can_emulate\(proto\)(?s:.*)nfc_listener_alloc\(")
        for remote in ("came_atomo", "alutech_at_4n", "nice_flor_s"):
            call = f"subghz_environment_set_{remote}_rainbow_table_file_name("
            self.assertEqual(source.count(call), 1, call)
        # An address goes to the radio from its last byte to its first.
        self.assertIn("wire_parse_address(", source)

    def test_16_mcp_version_and_header_checks(self) -> None:
        match = re.search(r'PROTOCOL_VERSION: &str = "([0-9-]+)"', read("firmware/src/lib.rs"))
        assert match is not None
        version = match[1]
        self.assertIn(f'PROTOCOL_VERSION = "{version}"', read("scripts/test-connection.py"))
        self.assertIn(f"The server implements MCP `{version}`", read("docs/PROTOCOL.md"))
        self.assertIn(f"badge/MCP-{version.replace('-', '--')}-", read("README.md"))
        # Only the HTTP entry points see the headers, and no host build covers the board's.
        for path in ("firmware/src/mcp/transport/streamable.rs", "relay/src/lib.rs"):
            self.assertRegex(read(path), r"if let Err\(error\) = (protocol::)?check_http\(", path)

    def test_17_mac_app_identity_and_release_signing(self) -> None:
        info = plistlib.loads(read("scripts/release/Info.plist.in").encode())
        self.assertEqual(info["CFBundleIdentifier"], APP_ID)
        self.assertEqual((info["CFBundleName"], info["CFBundleDisplayName"]), (APP_NAME, APP_NAME))
        self.assertEqual(info["CFBundleExecutable"], "flipper-mcp-relay")
        self.assertEqual(info["CFBundleShortVersionString"], "@VERSION@")
        self.assertIs(info["LSUIElement"], True)
        # macOS lets the user choose another language for this app only among these.
        self.assertEqual(info["CFBundleDevelopmentRegion"], "en")
        catalogs = {path.stem for path in (ROOT / "relay/locales").glob("*.json")}
        self.assertEqual(set(info["CFBundleLocalizations"]), catalogs)
        self.assertIn(f'/{APP_NAME}.app"', read("scripts/release/bundle.sh"))
        # SoluxHub finds the package by this name.
        package = read("scripts/release/package.sh")
        self.assertIn('"$out/Flipper-MCP-$version-$target.app.tar.gz"', package)
        # The same names in every DevSolux repository, and no other stored secret.
        workflow = read(".github/workflows/release.yml")
        self.assertEqual(
            set(re.findall(r"secrets\.(\w+)", workflow)),
            {
                "APPLE_ID",
                "APPLE_PASSWORD",
                "APPLE_TEAM_ID",
                "APPLE_CERTIFICATE",
                "APPLE_CERTIFICATE_PASSWORD",
                "APPLE_API_KEY",
                "APPLE_API_ISSUER",
                "APPLE_API_PRIVATE_KEY",
                "COSIGN_PRIVATE_KEY",
                "COSIGN_PASSWORD",
            },
        )
        # SoluxHub installs the updates; the app looks for none.
        for path in (ROOT / "relay").rglob("*.rs"):
            self.assertNotRegex(
                path.read_text(), r"(?i)updater|check_for_update|soluxhub", path.name
            )

    def test_18_device_network_stays_closed(self) -> None:
        # Only the device build compiles this. Without IPv6 no address of the board is public, and
        # without the linker option the WebSocket component follows redirects with the token.
        self.assertIn("\nCONFIG_LWIP_IPV6=n\n", read("firmware/sdkconfig.defaults"))
        self.assertIn("#[cfg(esp_idf_lwip_ipv6)]\ncompile_error!(", read("firmware/src/lib.rs"))
        self.assertIn("-Wl,--wrap=esp_transport_connect", read("firmware/build.rs"))
        client = read("firmware/src/tunnel/client.rs")
        self.assertIn("fn __wrap_esp_transport_connect(", client)
        self.assertRegex(client, r"refuse_redirect\(unsafe \{ __real_esp_transport_connect\(")
        # The transport logs the upgrade request, with the token, when it cannot send it.
        self.assertIn('esp_log_level_set(c"transport_ws"', client)


if __name__ == "__main__":
    unittest.main(verbosity=2)
