#!/usr/bin/env python3
"""Tests of the release: the scripts in scripts/release and the `run:` steps of the workflow.

`make test-release` runs them on a Mac. Nothing reaches GitHub, Apple or Sigstore: tests/stand-ins
takes the place of gh, cosign and Apple's tools, and all secrets are dummies.
"""

import json
import os
import re
import shutil
import subprocess
import sys
import tarfile
import tempfile
import textwrap
import unittest
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
STAND_INS = ROOT / "tests/stand-ins"
WORKFLOW = (ROOT / ".github/workflows/release.yml").read_text(encoding="utf-8")
VERSION = subprocess.run(
    [sys.executable, ROOT / "scripts/release/version.py"],
    capture_output=True,
    text=True,
    check=True,
).stdout.strip()
TAG = f"v{VERSION}"
NEXT = "8.0.0"
REPOSITORY = "devsolux/flipper"
CERTIFICATE = {"APPLE_CERTIFICATE": "ZHVtbXk=", "APPLE_CERTIFICATE_PASSWORD": 'dummy "pass\\word'}
APPLE_ID = {
    "APPLE_ID": "dummy@example.invalid",
    "APPLE_PASSWORD": "dummy-app-password",
    "APPLE_TEAM_ID": "BJN7MCFNM8",
}
API_KEY = {
    "APPLE_API_KEY": "DUMMYKEYID",
    "APPLE_API_ISSUER": "dummy-issuer",
    "APPLE_API_PRIVATE_KEY": "dummy private key",
}
SECRETS = [*CERTIFICATE, *APPLE_ID, *API_KEY]

sys.path.insert(0, str(ROOT / "scripts/release"))
import check_app  # noqa: E402
import check_files  # noqa: E402


def job(name: str) -> str:
    match = re.search(rf"(?ms)^  {name}:\n(.*?)(?=^  \w+:\n|\Z)", WORKFLOW)
    assert match is not None, name
    return match[1]


def step(job_name: str, name: str) -> str:
    """The shell script of a step, as GitHub runs it."""
    match = re.search(
        rf"(?ms)^      - name: {re.escape(name)}\n.*?^        run: \|\n(.*?)(?=^      (?:-|#)|\Z)",
        job(job_name),
    )
    assert match is not None, name
    return textwrap.dedent(match[1])


class ReleaseTest(unittest.TestCase):
    def setUp(self) -> None:
        self.folder = Path(tempfile.mkdtemp(prefix="flipper-mcp-release-"))
        self.addCleanup(shutil.rmtree, self.folder)
        self.state = self.folder / "state"
        self.tools = self.folder / "tools"
        self.state.mkdir()
        self.tools.mkdir()
        (self.folder / "temp").mkdir()
        for name in ("output", "summary"):
            (self.state / name).touch()
        # An empty PAUSE keeps the retries of the workflow, without waiting.
        self.env = {
            **{key: value for key, value in os.environ.items() if key not in SECRETS},
            "PATH": f"{self.tools}:{os.environ['PATH']}",
            "STATE": str(self.state),
            "RUNNER_TEMP": str(self.folder / "temp"),
            "GITHUB_OUTPUT": str(self.state / "output"),
            "GITHUB_STEP_SUMMARY": str(self.state / "summary"),
            "GITHUB_REPOSITORY": REPOSITORY,
            "GITHUB_SERVER_URL": "https://github.com",
            "GITHUB_WORKFLOW_REF": f"{REPOSITORY}/.github/workflows/release.yml@refs/tags/{TAG}",
            "GITHUB_EVENT_NAME": "push",
            "GITHUB_REF_TYPE": "tag",
            "GITHUB_REF_NAME": TAG,
            "PAUSE": "0",
        }

    def use(self, *names: str) -> None:
        for name in names:
            source = name if name in ("gh", "cosign") else "apple"
            (self.tools / name).symlink_to(STAND_INS / source)

    def run_in(
        self, folder: Path, *command: str | Path, **env: str
    ) -> subprocess.CompletedProcess[str]:
        return subprocess.run(
            command,
            cwd=folder,
            env={**self.env, **env},
            stdin=subprocess.DEVNULL,
            stdout=subprocess.PIPE,
            stderr=subprocess.STDOUT,
            text=True,
            check=False,
        )

    def script(self, name: str, *args: str | Path, **env: str) -> subprocess.CompletedProcess[str]:
        return self.run_in(ROOT, ROOT / "scripts/release" / name, *args, **env)

    def bash(self, folder: Path, script: str, **env: str) -> subprocess.CompletedProcess[str]:
        command = ("bash", "--noprofile", "--norc", "-eo", "pipefail", "-c", script)
        return self.run_in(folder, *command, **env)

    def passes(self, result: subprocess.CompletedProcess[str], text: str = "") -> None:
        self.assertEqual(result.returncode, 0, result.stdout)
        self.assertIn(text, result.stdout)

    def stops(self, result: subprocess.CompletedProcess[str], text: str) -> None:
        self.assertNotEqual(result.returncode, 0, result.stdout)
        self.assertIn(text, result.stdout)

    def log(self, name: str) -> str:
        path = self.state / f"{name}.log"
        return path.read_text() if path.exists() else ""

    def outputs(self) -> dict[str, str]:
        lines = (self.state / "output").read_text().splitlines()
        return dict(line.split("=", 1) for line in lines)

    def releases(self) -> list[dict[str, object]]:
        path = self.state / "releases.json"
        found: list[dict[str, object]] = json.loads(path.read_text()) if path.exists() else []
        return found

    def published(self, *tags: str, **fields: object) -> None:
        releases = self.releases()
        for number, tag in enumerate(tags, len(releases) + 1):
            entry = {"id": number, "tag_name": tag, "draft": False, "prerelease": False}
            releases.append({**entry, "html_url": tag, "assets": [], **fields})
        (self.state / "releases.json").write_text(json.dumps(releases))

    def finished_files(self, folder: Path) -> list[str]:
        folder.mkdir()
        names = check_files.expected(VERSION)
        for name in names:
            (folder / name).write_text(name)
        return names

    def copy_of_repository(self) -> Path:
        copy = self.folder / "repository"
        listed = subprocess.run(
            ["git", "ls-files", "-z", "--cached", "--others", "--exclude-standard"],
            cwd=ROOT,
            capture_output=True,
            text=True,
            check=True,
        ).stdout
        for name in filter(None, listed.split("\0")):
            source = ROOT / name
            if source.is_file():
                (copy / name).parent.mkdir(parents=True, exist_ok=True)
                shutil.copy(source, copy / name)
        self.git(copy, "init", "--quiet", "--initial-branch", "main")
        self.commit(copy, "Start")
        return copy

    def git(self, folder: Path, *args: str) -> str:
        result = self.run_in(folder, "git", *args)
        self.assertEqual(result.returncode, 0, result.stdout)
        return result.stdout.strip()

    def commit(self, folder: Path, message: str) -> str:
        self.git(folder, "config", "user.name", "Test")
        self.git(folder, "config", "user.email", "test@example.invalid")
        self.git(folder, "config", "commit.gpgsign", "false")
        self.git(folder, "config", "tag.gpgsign", "false")
        self.git(folder, "add", "--all")
        self.git(folder, "commit", "--quiet", "--message", message)
        return self.git(folder, "rev-parse", "HEAD")


class Files(ReleaseTest):
    def test_only_the_exact_set_of_files_is_accepted(self) -> None:
        folder = self.folder / "release"
        names = self.finished_files(folder)
        self.assertEqual(len(names), 8)
        self.passes(self.script("check_files.py", folder, VERSION), "exactly the 8 expected")
        self.stops(self.script("check_files.py", folder, NEXT), "missing")
        self.stops(self.script("check_files.py", folder, VERSION, "--sums"), "SHA256SUMS")

        (folder / names[0]).rename(folder / "elsewhere")
        result = self.script("check_files.py", folder, VERSION)
        self.stops(result, f"missing: {names[0]}")
        self.stops(result, "does not belong to the release: elsewhere")
        (folder / "elsewhere").rename(folder / names[0])

        for extra in (
            f"Flipper-MCP-{VERSION}-macos-universal.dmg",
            f"Flipper-MCP-{VERSION}-macos-arm64.app.tar.gz",
            f"flipper-mcp-relay-{VERSION}-aarch64-apple-darwin.zip",
            f"flipper-mcp-relay_{VERSION}_amd64.deb",
            f"Flipper-MCP-{VERSION}-windows-x64.msi",
            "latest.json",
            "._SHA256SUMS",
        ):
            (folder / extra).write_text("x")
            result = self.script("check_files.py", folder, VERSION)
            self.stops(result, f"does not belong to the release: {extra}")
            (folder / extra).unlink()

        (folder / names[1]).write_text("")
        self.stops(self.script("check_files.py", folder, VERSION), f"not a file: {names[1]}")

    def test_a_complete_release_has_a_bundle_for_every_file(self) -> None:
        folder = self.folder / "release"
        names = [*self.finished_files(folder), "SHA256SUMS"]
        (folder / "SHA256SUMS").write_text("x")
        for name in names:
            (folder / f"{name}.sigstore.json").write_text("{}")
        self.passes(self.script("check_files.py", folder, VERSION, "--signed"), "exactly the 18")
        (folder / "SHA256SUMS.sigstore.json").unlink()
        self.stops(self.script("check_files.py", folder, VERSION, "--signed"), "missing")

    def test_the_archive_follows_the_rules_of_soluxhub(self) -> None:
        app = "Flipper MCP.app"

        def archive(*entries: tuple[str, bytes, str]) -> list[str]:
            path = self.folder / "app.tar.gz"
            with tarfile.open(path, "w:gz") as package:
                for name, kind, link in entries:
                    info = tarfile.TarInfo(name)
                    info.type, info.linkname = kind, link
                    package.addfile(info)
            return check_app.problems(path, app)

        folder = (app, tarfile.DIRTYPE, "")
        file = (f"{app}/Contents/a", tarfile.REGTYPE, "")
        self.assertEqual(archive(folder, file, (f"{app}/b", tarfile.SYMTYPE, "Contents/a")), [])
        for entry, text in (
            (("LICENSE", tarfile.REGTYPE, ""), "outside"),
            ((f"{app}/../x", tarfile.REGTYPE, ""), "outside"),
            ((f"{app}/._a", tarfile.REGTYPE, ""), "hidden"),
            ((f"{app}/Contents/A", tarfile.REGTYPE, ""), "upper and lower case"),
            ((f"{app}/link", tarfile.SYMTYPE, "/etc/hosts"), "outside the app"),
            ((f"{app}/link", tarfile.SYMTYPE, "../x"), "outside the app"),
            ((f"{app}/hard", tarfile.LNKTYPE, f"{app}/Contents/a"), "not a folder"),
            ((f"{app}/pipe", tarfile.FIFOTYPE, ""), "not a folder"),
        ):
            self.assertIn(text, "\n".join(archive(folder, file, entry)), entry[0])
        self.assertIn("empty", "\n".join(archive()))

    def test_a_program_becomes_checked_packages_with_the_real_tools(self) -> None:
        """A small program stands for the relay; codesign, tar, ditto and hdiutil are real."""
        source = self.folder / "relay.c"
        output = f"flipper-mcp-relay {VERSION}"
        source.write_text(f'#include <stdio.h>\nint main(void) {{ puts("{output}"); }}\n')
        program = self.folder / "flipper-mcp-relay"
        dist = self.folder / "dist"
        target = "macos-aarch64" if os.uname().machine == "arm64" else "macos-x86_64"
        compiled = self.run_in(ROOT, "cc", "-mmacosx-version-min=11.0", "-o", program, source)
        self.passes(compiled)
        self.passes(self.script("bundle.sh", program, VERSION, self.folder / "app"))
        app = self.folder / "app/Flipper MCP.app"
        packed = self.script("apple.sh", "release", "adhoc", app, program, target, VERSION, dist)
        self.passes(packed)
        self.assertEqual(list((self.folder / "temp").iterdir()), [])
        self.passes(self.script("check-packages.sh", target, VERSION, "adhoc", dist), "passed")

        for plan, text in (
            ("developer-id", "no Developer ID signature"),
            ("notarized", "no Developer ID signature"),
        ):
            self.stops(self.script("check-packages.sh", target, VERSION, plan, dist), text)
        for path in dist.iterdir():
            path.rename(path.with_name(path.name.replace(VERSION, NEXT)))
        result = self.script("check-packages.sh", target, NEXT, "adhoc", dist)
        self.stops(result, f"The app's version is {VERSION}, expected {NEXT}")


class Prepare(ReleaseTest):
    def test_only_a_correct_tag_starts_a_release(self) -> None:
        self.use("gh")
        copy = self.copy_of_repository()
        commit = self.git(copy, "rev-parse", "HEAD")
        self.git(copy, "update-ref", "refs/remotes/origin/main", commit)

        def preflight(**env: str) -> subprocess.CompletedProcess[str]:
            values = {"GITHUB_SHA": commit, "DEFAULT_BRANCH": "main", **env}
            return self.run_in(copy, copy / "scripts/release/preflight.sh", **values)

        def dry_run(**env: str) -> subprocess.CompletedProcess[str]:
            return preflight(GITHUB_EVENT_NAME="workflow_dispatch", **env)

        self.passes(preflight(), f"\n{VERSION}\n")
        self.published("v0.9.0", "v0.10.0", "desktop-v99.0.0")
        self.published("v99.0.0", prerelease=True)
        self.published("v98.0.0", draft=True)
        self.passes(preflight())
        for name in (f"{TAG}-rc.1", VERSION, "v01.2.3", "v1.0", f"{TAG}.0", "version"):
            self.stops(preflight(GITHUB_REF_NAME=name), "not a tag of the form v1.2.3")
        self.stops(preflight(GITHUB_REF_NAME=f"v{NEXT}"), "does not match version")
        self.stops(preflight(GITHUB_REF_TYPE="branch", GITHUB_REF_NAME="main"), "Only a tag")
        self.stops(preflight(GH_FAULT="down"), "did not list the published releases")

        for newest in (TAG, f"v{NEXT}"):
            self.published(newest)
            self.stops(preflight(), f"not higher than the published {newest}")
            # A manual run may repeat a published version and may select its tag.
            self.passes(dry_run(), "::notice::Dry run: Version")
            self.passes(dry_run(GITHUB_REF_TYPE="branch", GITHUB_REF_NAME="main"), "::notice::")
        (self.state / "releases.json").unlink()

        self.git(copy, "checkout", "--quiet", "-b", "side")
        changelog = copy / "CHANGELOG.md"
        changelog.write_text(changelog.read_text().replace(f"## {VERSION}", "## 0.0.1"))
        side = self.commit(copy, "Side")
        self.stops(preflight(GITHUB_SHA=side), "The commit is not on main")
        self.stops(preflight(), f"no section for {VERSION}")
        self.passes(dry_run(GITHUB_SHA=side), "::notice::Dry run: The commit is not on main")

        header = copy / "flipper-app/wire_codec.h"
        header.write_text(header.read_text().replace(VERSION, "0.0.1"))
        self.stops(preflight(), "do not agree on the version")
        self.stops(dry_run(), "flipper-app/wire_codec.h: 0.0.1 instead of")

    def test_the_version_is_the_same_everywhere_and_can_be_changed(self) -> None:
        copy = self.copy_of_repository()
        tool = copy / "scripts/release/version.py"
        self.passes(self.run_in(copy, tool, "check"), VERSION)
        self.passes(self.run_in(copy, tool, "set", NEXT), NEXT)
        self.assertEqual(self.run_in(copy, tool).stdout, f"{NEXT}\n")
        for wrong in ("1.0", "1.0.0-rc.1", "v1.0.0", "01.0.0"):
            self.stops(self.run_in(copy, tool, "set", wrong), "version.py")
        # What still names the old version is history.
        left = self.run_in(copy, "git", "grep", "--files-with-matches", "--fixed-strings", VERSION)
        history = {"CHANGELOG.md", "VALIDATION.md", "scripts/release/check-previous.sh"}
        history |= {"Cargo.lock"}  # other packages can have the same version
        self.assertLessEqual(set(left.stdout.split()), history)
        readme = copy / "README.md"
        readme.write_text(readme.read_text().replace(f"badge/version-{NEXT}-", "badge/"))
        self.stops(self.run_in(copy, tool, "check"), "README.md: no version in")

    def test_every_case_of_the_signing_plan(self) -> None:
        def choose(*names: str) -> subprocess.CompletedProcess[str]:
            (self.state / "output").write_text("")
            flags = {f"HAS_{name}": str(name in names).lower() for name in SECRETS}
            return self.script("choose-signing.sh", **flags)

        for names, macos, notary, warning in (
            ([], "adhoc", "none", "signed without a name"),
            ([*APPLE_ID], "adhoc", "none", "go unused"),
            ([*API_KEY], "adhoc", "none", "go unused"),
            ([*CERTIFICATE], "developer-id", "none", "not notarized"),
            ([*CERTIFICATE, *APPLE_ID], "notarized", "apple-id", ""),
            ([*CERTIFICATE, *API_KEY], "notarized", "api-key", ""),
            ([*CERTIFICATE, *APPLE_ID, *API_KEY], "notarized", "apple-id", ""),
        ):
            result = choose(*names)
            self.passes(result, warning)
            self.assertEqual("::warning::" in result.stdout, bool(warning), names)
            self.assertEqual(self.outputs(), {"macos": macos, "notary": notary}, names)
        self.assertIn("| Linux | Sigstore |", (self.state / "summary").read_text())

        for group in (CERTIFICATE, APPLE_ID, API_KEY):
            for missing in group:
                result = choose(*(set(group) - {missing}))
                self.stops(result, f"::error::Not set: {missing}. ")
                self.assertEqual(self.outputs(), {})

    def test_a_signature_never_gets_weaker(self) -> None:
        self.use("gh", "codesign", "xcrun")
        package = f"Flipper-MCP-{VERSION}-macos-aarch64.app.tar.gz"
        plans = ["none", "adhoc", "developer-id", "notarized"]

        def compare(plan: str, before: str = "") -> subprocess.CompletedProcess[str]:
            return self.script("check-previous.sh", "macos-aarch64", plan, SIGNED_AS=before)

        self.passes(compare("adhoc"), "no published release")
        self.published("v0.9.0", assets=[{"name": "flipper-mcp-relay-0.9.0-apple.zip"}])
        self.passes(compare("adhoc"), "has no Mac app")
        self.published(TAG, assets=[{"name": package}, {"name": f"{package}.sigstore.json"}])
        (self.folder / "Flipper MCP.app").mkdir()
        with tarfile.open(self.state / package, "w:gz") as archive:
            archive.add(self.folder / "Flipper MCP.app", "Flipper MCP.app")
        for before in plans:
            for plan in plans[1:]:
                result = compare(plan, before)
                if plans.index(plan) < plans.index(before):
                    self.stops(result, f"is signed as {before}, this release only as {plan}")
                else:
                    self.passes(result, f"{before}; planned now: {plan}")
        self.env["GH_FAULT"] = "down"
        self.stops(compare("notarized"), "503")


class Apple(ReleaseTest):
    def release(self, plan: str, **env: str) -> subprocess.CompletedProcess[str]:
        self.use("codesign", "security", "xcrun", "hdiutil")
        app = self.folder / "Flipper MCP.app"
        app.mkdir()
        (app / "program").write_text("app")
        program = self.folder / "flipper-mcp-relay"
        program.write_text("program")
        dist = self.folder / "dist"
        arguments = ("release", plan, app, program, "macos-aarch64", VERSION, dist)
        result = self.script("apple.sh", *arguments, **env)
        # Whatever happened: no keychain and no key file stays, and no secret was shown.
        self.assertEqual(list((self.folder / "temp").iterdir()), [])
        for secret in ("dummy-app-password", "pass\\word", "ZHVtbXk", "dummy private key"):
            self.assertNotIn(secret, result.stdout + self.log("apple"))
        return result

    def test_without_a_certificate(self) -> None:
        self.passes(self.release("adhoc"))
        calls = self.log("apple")
        self.assertEqual(calls.count("--sign -"), 3)
        for unwanted in ("security", "notarytool", "stapler", "--options runtime", "--timestamp"):
            self.assertNotIn(unwanted, calls)
        self.assertNotRegex(calls, r"--force[^\n]*--deep")
        self.assertEqual(len(list((self.folder / "dist").iterdir())), 3)

    def test_with_only_the_certificate(self) -> None:
        self.passes(self.release("developer-id", **CERTIFICATE))
        calls = self.log("apple")
        self.assertEqual(calls.count("--sign 0123456789ABCDEF"), 3)
        self.assertEqual(calls.count("--options runtime"), 2)
        self.assertEqual(calls.count("--force --timestamp"), 3)
        self.assertNotIn("notarytool", calls)
        self.assertIn('-P "dummy \\"pass\\\\word"', self.log("apple-stdin"))
        self.assertIn("security delete-keychain", calls)

    def test_notarized_in_the_right_order(self) -> None:
        self.passes(self.release("notarized", **CERTIFICATE, **APPLE_ID), "1234 accepted")
        calls = self.log("apple")
        order = [
            "codesign --force --timestamp",
            "notarytool submit",
            "stapler staple",
            "codesign --verify --deep --strict",
            "hdiutil create",
            f"notarytool submit {self.folder}/dist/Flipper-MCP",
            f"stapler staple {self.folder}/dist/Flipper-MCP",
            f"notarytool submit {self.folder}/dist/flipper-mcp-relay",
        ]
        positions = [calls.find(text) for text in order]
        self.assertNotIn(-1, positions)
        self.assertEqual(positions, sorted(positions))
        self.assertEqual(calls.count("--wait --timeout 20m"), 3)
        self.assertIn("xcrun dummy-app-password", self.log("apple-stdin"))

    def test_notarized_with_the_api_key(self) -> None:
        self.passes(self.release("notarized", **CERTIFICATE, **API_KEY), "1234 accepted")
        self.assertEqual(self.log("apple").count("--key-id DUMMYKEYID --issuer dummy-issuer"), 3)
        self.assertNotIn("--apple-id", self.log("apple"))

    def test_a_secret_that_does_not_work_stops_the_release(self) -> None:
        for fault, text in (
            ("password", "cannot be opened with APPLE_CERTIFICATE_PASSWORD"),
            ("expired", "exactly one valid Developer ID"),
            ("two", "exactly one valid Developer ID"),
            ("team", "signed by team AAAAAAAAAA, expected BJN7MCFNM8"),
            ("refused", "did not notarize app.zip: Invalid"),
            ("silent", "did not notarize app.zip: no answer"),
        ):
            with self.subTest(fault):
                self.tearDown()
                self.doCleanups()
                self.setUp()
                env = {**CERTIFICATE, **APPLE_ID, "APPLE_FAULT": fault}
                self.stops(self.release("notarized", **env), text)
                self.assertFalse((self.folder / "dist").exists())
                self.assertNotIn("--sign -", self.log("apple"))
                if fault == "refused":
                    self.assertIn("notarytool log 1234", self.log("apple"))

    def test_cleanup_after_an_interrupted_run(self) -> None:
        self.use("security")
        work = self.folder / "temp/flipper-mcp-apple"
        work.mkdir()
        (work / "signing.keychain-db").touch()
        (work / "key.p8").touch()
        self.passes(self.script("apple.sh", "cleanup"))
        self.assertFalse(work.exists())
        self.assertIn("security delete-keychain", self.log("apple"))
        self.passes(self.script("apple.sh", "cleanup"))


class Publish(ReleaseTest):
    """Collect, sign and publish, as the steps of the workflow run them."""

    def setUp(self) -> None:
        super().setUp()
        self.use("gh", "cosign")
        self.release = self.folder / "release"
        self.finished_files(self.release)
        for name in ("scripts", "CHANGELOG.md"):
            (self.folder / name).symlink_to(ROOT / name)

    def collect(self) -> None:
        script = step("collect", "Check the list of files and write SHA256SUMS")
        self.passes(self.bash(self.folder, script, VERSION=VERSION))
        script = step("collect", "Write the release notes")
        self.passes(self.bash(self.folder, script, VERSION=VERSION, MACOS_SIGNING="adhoc"))
        (self.folder / "notes").mkdir()
        (self.folder / "notes.md").rename(self.folder / "notes/notes.md")

    def sign(self, fork: str = "false", **env: str) -> subprocess.CompletedProcess[str]:
        self.passes(self.bash(self.release, step("sign", "Compare the files with SHA256SUMS")))
        script = step("sign", "Sign and verify every file")
        return self.bash(self.release, script, FORK=fork, **env)

    def publish(self, **env: str) -> subprocess.CompletedProcess[str]:
        values = {"TAG": TAG, "VERSION": VERSION, "KEYLESS": "yes", **env}
        script = step("publish", "Upload to a draft, compare and publish")
        return self.bash(self.folder, script, **values)

    def ready(self) -> None:
        self.collect()
        self.passes(self.sign())

    def test_a_complete_release_is_published_in_one_step(self) -> None:
        self.collect()
        sums = (self.release / "SHA256SUMS").read_text().splitlines()
        self.assertEqual(len(sums), 8)
        self.assertRegex(sums[0], r"^[0-9a-f]{64}  \S+$")
        self.passes(self.sign())
        self.assertEqual(self.outputs(), {"keyless": "yes"})
        self.passes(self.script("check_files.py", self.release, VERSION, "--signed"))
        identity = f"https://github.com/{self.env['GITHUB_WORKFLOW_REF']}"
        issuer = "https://token.actions.githubusercontent.com"
        verified = f"--certificate-identity {identity} --certificate-oidc-issuer {issuer}"
        self.assertEqual(self.log("cosign").count(verified), 9)

        self.published("v0.9.0")
        self.published(TAG, draft=True)  # left behind by a failed run
        self.passes(self.publish(), "Published")
        old, new = self.releases()
        self.assertEqual(old["tag_name"], "v0.9.0")
        self.assertEqual((new["draft"], new["prerelease"], new["latest"]), (False, False, True))
        assets = new["assets"]
        assert isinstance(assets, list)
        self.assertEqual(len(assets), 18)

    def test_a_manual_run_publishes_nothing(self) -> None:
        condition = re.search(r"(?m)^    if: (.*)$", job("publish"))
        assert condition is not None
        self.assertEqual(condition[1], "github.event_name == 'push' && github.ref_type == 'tag'")
        self.ready()
        # Even if that condition were gone, a manual run that selects the tag stops.
        self.stops(self.publish(GITHUB_EVENT_NAME="workflow_dispatch"), "Only a pushed tag")
        self.stops(self.publish(GITHUB_REF_TYPE="branch"), "Only a pushed tag")
        self.stops(self.publish(TAG="v0.0.1"), "Only a pushed tag")
        self.assertEqual(self.log("gh"), "")

    def test_files_that_changed_on_the_way_are_not_signed_or_published(self) -> None:
        self.collect()
        compare = step("sign", "Compare the files with SHA256SUMS")
        (self.release / "extra").write_text("x")
        self.stops(self.bash(self.release, compare), "does not list exactly")
        (self.release / "extra").unlink()
        name = check_files.expected(VERSION)[0]
        content = (self.release / name).read_text()
        (self.release / name).write_text("changed")
        self.stops(self.bash(self.release, compare), "FAILED")
        (self.release / name).write_text(content)
        self.passes(self.sign())
        (self.release / f"{name}.sigstore.json").unlink()
        self.stops(self.publish(), "has no Sigstore bundle")
        self.assertEqual(self.log("gh"), "")

    def test_one_missing_file_stops_the_release(self) -> None:
        (self.release / check_files.expected(VERSION)[0]).unlink()
        script = step("collect", "Check the list of files and write SHA256SUMS")
        self.stops(self.bash(self.folder, script, VERSION=VERSION), "missing")
        self.assertFalse((self.release / "SHA256SUMS").exists())

    def test_sigstore_answers_late_or_never(self) -> None:
        self.collect()
        self.passes(self.sign(COSIGN_FAULT="flaky"), "attempt 2 of 4")
        self.assertEqual(self.log("cosign").count("sign-blob"), 27)
        for bundle in self.release.glob("*.sigstore.json"):
            bundle.unlink()
        (self.state / "output").write_text("")
        self.stops(self.sign(COSIGN_FAULT="down"), "::error::Sigstore did not sign")
        self.assertEqual(self.outputs(), {})
        self.stops(self.sign(COSIGN_FAULT="format"), "not a Sigstore bundle v0.3")
        self.assertEqual(self.outputs(), {})

    def test_a_fork_can_publish_without_sigstore(self) -> None:
        with_key = step("sign", "Sign with the fork's own key")
        for key, bundles in (("dummy key", 9), ("", 0)):
            with self.subTest(key):
                self.doCleanups()
                self.setUp()
                self.collect()
                self.passes(self.sign(fork="true", COSIGN_FAULT="down"), "::warning::")
                self.assertEqual(self.outputs(), {"keyless": "no"})
                env = {"COSIGN_PRIVATE_KEY": key, "COSIGN_PASSWORD": ""}
                result = self.bash(self.release, with_key, **env)
                self.passes(result, "" if key else "COSIGN_PRIVATE_KEY is not set")
                self.assertEqual(len(list(self.release.glob("*.cosign.bundle"))), bundles)
                self.assertEqual(list(self.release.glob("*.sigstore.json")), [])
                self.passes(self.publish(KEYLESS="no"), "::warning::")
                self.assertIn("Sigstore did not sign", str(self.releases()[0]["notes"]))

    def test_a_problem_on_github_leaves_a_draft(self) -> None:
        self.ready()
        for fault, text in (
            ("upload", "An upload failed"),
            ("digest", "The uploaded files differ"),
            ("higher", "v9.0.0 is published and higher"),
        ):
            result = self.publish(GH_FAULT=fault)
            self.stops(result, f"::error::{text}")
            draft = self.releases()[0]
            self.assertEqual((draft["tag_name"], draft["draft"]), (TAG, True), fault)
        # A second run still finds the higher version and deletes nothing.
        self.stops(self.publish(), "Nothing was published or deleted")
        self.assertEqual([each["draft"] for each in self.releases()], [True, False])

    def test_a_published_release_is_never_changed(self) -> None:
        self.ready()
        for prerelease in (False, True):
            (self.state / "releases.json").unlink(missing_ok=True)
            self.published(TAG, prerelease=prerelease)
            before = self.releases()
            self.stops(self.publish(), "already published")
            self.assertEqual(self.releases(), before)
        self.stops(self.publish(GH_FAULT="down"), "503")

    def test_the_notes_say_how_files_are_signed_checked_and_updated(self) -> None:
        for signing, text, first_start in (
            ("notarized", "Developer ID and notarized by Apple", False),
            ("developer-id", "but not notarized by Apple", True),
            ("adhoc", "signed without a name", True),
        ):
            env = {"VERSION": VERSION, "MACOS_SIGNING": signing}
            result = self.script("notes.sh", **env)
            self.passes(result, text)
            self.assertEqual("Open Anyway" in result.stdout, first_start)
            for name in check_files.expected(VERSION):
                if not name.endswith(".app.tar.gz"):
                    self.assertIn(f"/{TAG}/{name})", result.stdout)
            self.assertIn("SoluxHub", result.stdout)
            self.assertIn(f"release.yml@refs/tags/{TAG}'", result.stdout)
        self.stops(self.script("notes.sh", VERSION=NEXT, MACOS_SIGNING="adhoc"), "no '## 8.0.0'")


class Gate(ReleaseTest):
    def test_a_tag_needs_passed_checks_for_exactly_this_commit(self) -> None:
        copy = self.copy_of_repository()

        def gate(command: str) -> subprocess.CompletedProcess[str]:
            return self.run_in(copy, copy / "scripts/release/gate.sh", command)

        not_passed = "make release-check has not passed for this commit"
        self.stops(gate("tag"), not_passed)
        self.passes(gate("begin"))
        self.stops(gate("tag"), not_passed)
        self.passes(gate("pass"), "All release checks passed")
        (copy / "new").write_text("x")
        self.stops(gate("tag"), "commit or remove these files first")
        self.stops(gate("begin"), "commit or remove these files first")
        self.commit(copy, "Later")
        self.stops(gate("tag"), not_passed)

        # The commit or a file changes while the checks run.
        self.passes(gate("begin"))
        (copy / "new").write_text("y")
        self.stops(gate("pass"), "commit or remove these files first")
        self.commit(copy, "During the checks")
        self.stops(gate("pass"), "the commit changed during the checks")

        self.git(copy, "checkout", "--quiet", "-b", "side")
        (copy / "new").write_text("z")
        self.commit(copy, "Side")
        self.passes(gate("begin"))
        self.passes(gate("pass"))
        self.stops(gate("tag"), "not on main")
        self.git(copy, "checkout", "--quiet", "main")
        self.passes(gate("begin"))
        self.passes(gate("pass"))
        self.passes(gate("tag"), f"git push origin {TAG}")
        self.assertEqual(self.git(copy, "cat-file", "-t", TAG), "tag")
        self.stops(gate("tag"), "exists already")
        self.assertEqual(self.git(copy, "status", "--porcelain"), "")


def main() -> None:
    """Run the tests side by side. Each has its own folder, and most of the time they wait."""
    names = unittest.defaultTestLoader.getTestCaseNames
    cases = [Files, Prepare, Apple, Publish, Gate]
    tests = [case(name) for case in cases for name in names(case)]

    def run(test: unittest.TestCase) -> list[str]:
        result = unittest.TestResult()
        test.run(result)
        return [f"FAILED {name}\n{text}" for name, text in result.failures + result.errors]

    with ThreadPoolExecutor(max_workers=8) as pool:
        failed = [text for texts in pool.map(run, tests) for text in texts]
    print("\n".join([*failed, f"{len(tests)} release tests, {len(failed)} failures"]))
    sys.exit(bool(failed))


if __name__ == "__main__":
    main()
