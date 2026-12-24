#!/usr/bin/env python3
"""Check that two builds of weaft and weaft-lint behave identically.

    compare-binaries.py cases  OLD_DIR NEW_DIR   # examples, fixtures, broken projects
    compare-binaries.py shadow OLD_DIR           # every CLI call the integration tests make

Each directory holds a `weaft` and a `weaft-lint` binary. Exit code, raw stdout and stderr, and
every written path, mode and byte must match. `shadow` builds the working tree itself, in debug.
Compare debug with debug: MiniJinja adds detail to template errors only in debug builds.
"""

import argparse
import contextlib
import hashlib
import json
import os
import shutil
import stat
import subprocess
import sys
import tempfile
from collections.abc import Callable
from pathlib import Path
from typing import NamedTuple, NoReturn, TypedDict

REPO = Path(__file__).resolve().parent.parent
FIXTURES = "crates/weaft-cli/tests/fixtures"
HOSTS = ("claude-code", "cursor", "agents-md", "opencode", "codex", "antigravity", "pi")
PROJECTS = {
    "quickstart": "examples/quickstart",
    "support-toolkit": "examples/support-toolkit",
    "plugin-collection": "examples/plugin-collection",
    "portable-operations": "examples/portable-operations",
    "port-inventory": f"{FIXTURES}/port_inventory/project",
    "codex-roles": f"{FIXTURES}/port_codex_roles/inventory",
    "manifest-metadata": f"{FIXTURES}/port_manifest_metadata",
    "shared-resources": f"{FIXTURES}/shared_resources/shared",
    "sourcemap": f"{FIXTURES}/sourcemap",
    "zip-antigravity": f"{FIXTURES}/zip/antigravity",
}
PARAMS = {
    "portable-operations": ["t3=true"],
    "shared-resources": ["t3=true"],
    "support-toolkit": ["queue=incident", "include_followup=false", "max_checks=2"],
}
SKILL = "---\nname: {name}\ndescription: Check one thing in a small test project.\n---\n{body}\n"


def manifest(*hosts: str, extra: str = "") -> str:
    supported = "".join(f"    - {host}\n" for host in hosts or HOSTS)
    return (
        "name: broken\nversion: 0.1.0\ndescription: A small test project.\n"
        f"targets:\n  supported:\n{supported}{extra}"
    )


def skill(body: str, name: str = "one") -> dict[str, str]:
    return {f"skills/{name}.md": SKILL.format(name=name, body=body)}


# Failure paths, where wording, spans and ordering are easiest to disturb.
BROKEN: dict[str, dict[str, str]] = {
    "no-manifest": {"skills/one.md": "no manifest here\n"},
    "bad-yaml": {"weaft.yaml": "name: [unclosed\n"},
    "unknown-host": {"weaft.yaml": manifest("claude-code", "nope"), **skill("Text.")},
    "undefined-variable": {"weaft.yaml": manifest(), **skill("{{ host.typo }}")},
    "syntax-error": {"weaft.yaml": manifest(), **skill("{% if host.id %}\nopen")},
    "missing-include": {"weaft.yaml": manifest(), **skill('{% include "fragments/gone.md" %}')},
    "escaping-include": {"weaft.yaml": manifest(), **skill('{% include "../../x.md" %}')},
    "unterminated-frontmatter": {"weaft.yaml": manifest(), "skills/one.md": "---\nname: one\n"},
    "mistyped-agent": {
        "weaft.yaml": manifest(),
        "agents/a.md": "---\nname: a\ndescription: Review.\ntools: Read\n---\nBody\n",
    },
    "over-byte-cap": {
        "weaft.yaml": manifest("codex", "agents-md"),
        "instructions/big.md": "---\nname: big\ndescription: Big.\n---\n" + "word " * 8000,
    },
    "unknown-override": {
        "weaft.yaml": manifest(),
        "skills/one.md": "---\nname: one\ndescription: Check.\ntargets:\n  cursor:\n"
        "    nonsense: 1\n  claude-code:\n    allowed_tools: [Read]\n---\nText.\n",
    },
    "duplicate-name": {
        "weaft.yaml": manifest(),
        **skill("First."),
        "skills/one/SKILL.md": SKILL.format(name="one", body="Second."),
    },
    "bad-lint-selector": {
        "weaft.yaml": manifest(extra="lint:\n  allow:\n    - WLC999\n"),
        **skill("Text."),
    },
    "bad-hooks": {
        "weaft.yaml": manifest(),
        "hooks/hooks.json": '{"hooks": {"Nope": [{"hooks": [{"type": "command"}]}]}}',
        **skill("Text."),
    },
    "disabled-artifact": {
        "weaft.yaml": manifest(),
        "skills/one.md": '---\nname: one\ndescription: Off.\nwhen: "false"\n---\n'
        "{{ ask('Which?', ['a', 'b']) }}\n",
    },
    "unused-and-undeclared": {
        "weaft.yaml": manifest(extra="parameters:\n  spare:\n    type: string\n    default: x\n"),
        "fragments/unused.md.j2": "never included\n",
        **skill("Text."),
    },
}


class Result(NamedTuple):
    code: int
    stdout: bytes
    stderr: bytes
    files: dict[str, str]


class Record(TypedDict):
    title: str
    found: list[str]
    skipped: str


class Case(NamedTuple):
    tool: str
    args: list[str]


def tree(root: Path) -> dict[str, str]:
    """Map every path under `root` to its type, mode and content hash."""
    entries = {}
    for directory, names, files in os.walk(root):
        for name in sorted(names + files):
            path = os.path.join(directory, name)
            try:
                info = os.lstat(path)
            except PermissionError:
                entries[os.path.relpath(path, root)] = "unreadable"
                continue
            if stat.S_ISLNK(info.st_mode):
                body = f"-> {os.readlink(path)}"
            elif stat.S_ISREG(info.st_mode):
                try:
                    body = hashlib.sha256(Path(path).read_bytes()).hexdigest()
                except PermissionError:
                    body = "unreadable"
            else:
                body = "dir"
            entries[os.path.relpath(path, root)] = f"{stat.S_IMODE(info.st_mode):o} {body}"
    return entries


def differences(old: Result, new: Result) -> list[str]:
    found = []
    if old.code != new.code:
        found.append(f"exit {old.code} -> {new.code}")
    streams = (("stdout", old.stdout, new.stdout), ("stderr", old.stderr, new.stderr))
    for label, before, after in streams:
        if before != after:
            pairs = zip(before.splitlines(), after.splitlines(), strict=False)
            first = next(((a, b) for a, b in pairs if a != b), (b"<length>", b"<length>"))
            found.append(f"{label}: {first[0]!r} -> {first[1]!r}")
    for path in sorted(old.files.keys() | new.files.keys()):
        if old.files.get(path) != new.files.get(path):
            found.append(f"file {path}: {old.files.get(path)} -> {new.files.get(path)}")
    return found


# --- cases ---------------------------------------------------------------------------------


def project_cases(name: str) -> list[Case]:
    at = ["--manifest-path", name]
    out = f"out/{name}"
    cases = [
        Case("weaft", ["build", *at, "--out", f"{out}/all", "--sourcemap"]),
        Case("weaft", ["lint", *at]),
        Case("weaft", ["lint", *at, "--strict"]),
        Case("weaft", ["tokens", *at]),
        Case("weaft", ["targets", *at]),
        Case("weaft", ["targets", *at, "--operations"]),
        Case("weaft", ["bundle-source", *at, "--out", f"{out}/source.zip"]),
    ]
    for host in HOSTS:
        one = [*at, "--target", host]
        cases += [
            Case("weaft", ["build", *one, "--out", f"{out}/zip", "--zip"]),
            Case("weaft", ["preview", *one]),
            Case("weaft", ["tokens", *one]),
        ]
        emitted = ["--emitted", host, f"{out}/all/{host}"]
        sidecar = ["--sourcemap", f"{out}/all/.weaft/{host}.sourcemap.json"]
        cases += [
            Case("weaft-lint", emitted),
            Case("weaft-lint", [*emitted, *sidecar, "--format", "json"]),
        ]
    if name in PARAMS:
        flags = [flag for value in PARAMS[name] for flag in ("--param", value)]
        cases += [
            Case("weaft", ["build", *at, *flags, "--out", f"{out}/params", "--sourcemap"]),
            Case("weaft", ["lint", *at, *flags]),
            Case("weaft", ["tokens", *at, *flags]),
        ]
        cases += [Case("weaft", ["preview", *at, "--target", host, *flags]) for host in HOSTS]
    plugins = REPO / PROJECTS.get(name, "missing") / "plugins"
    if plugins.is_dir():
        first = min(path.name for path in plugins.iterdir() if path.is_dir())
        cases += [
            Case("weaft", ["build", *at, "--plugin", first, "--out", f"{out}/plugin"]),
            Case("weaft", ["lint", *at, "--plugin", first]),
            Case("weaft", ["lint", *at, "--plugin", "no-such-plugin"]),
        ]
    return cases


def all_cases() -> list[Case]:
    commands = [
        "init", "build", "bundle-source", "package-antigravity-hooks",
        "package-antigravity-handoff", "stage-antigravity-back-translator",
        "stage-antigravity-workspace", "lint", "tokens", "preview", "targets",
    ]  # fmt: skip
    cases = [
        Case("weaft", ["--help"]),
        Case("weaft", ["--version"]),
        Case("weaft-lint", ["--help"]),
    ]
    cases += [Case("weaft", [command, "--help"]) for command in commands]
    cases += [
        Case("weaft", ["init", "full", "--path", "out/init"]),
        Case("weaft", ["init", "full", "--path", "out/init"]),
        Case("weaft", ["init", "small", "--path", "out/init", "--minimal", "--target", "codex"]),
        Case("weaft", ["init", "bad", "--path", "out/init", "--target", "nope"]),
    ]
    for name in PROJECTS:
        cases += project_cases(name)
        cases.append(Case("weaft", ["preview", "--manifest-path", name, "--param", "undeclared=1"]))
    for name in BROKEN:
        cases += project_cases(name)
    for root in ("installed-config", "."):
        for style in ("text", "json", "github"):
            for extra in ([], ["--strict"], ["--profile", "portable", "--profile", "authoring"]):
                cases.append(Case("weaft-lint", ["--root", root, "--format", style, *extra]))
    return cases


def populate(work: Path) -> None:
    ignored = shutil.ignore_patterns("dist", "target", "__pycache__")
    for name, source in {**PROJECTS, "installed-config": "examples/installed-config"}.items():
        shutil.copytree(REPO / source, work / name, symlinks=True, ignore=ignored)
    for name, files in BROKEN.items():
        for path, text in files.items():
            (work / name / path).parent.mkdir(parents=True, exist_ok=True)
            (work / name / path).write_text(text)


def execute(binary: Path, args: list[str], work: Path) -> tuple[int, bytes, bytes]:
    env = {**os.environ, "NO_COLOR": "1", "COLUMNS": "100"}
    done = subprocess.run([binary, *args], cwd=work, env=env, capture_output=True, check=False)
    return done.returncode, done.stdout, done.stderr


def run_cases(old: Path, new: Path) -> int:
    with tempfile.TemporaryDirectory(prefix="weaft-compare-") as scratch:
        # Equal-length names keep path-dependent line wrapping the same on both sides.
        sides = [(old.resolve(), Path(scratch) / "old"), (new.resolve(), Path(scratch) / "new")]
        for _, work in sides:
            work.mkdir()
            populate(work)
        failures, succeeded = 0, 0
        cases = all_cases()
        for tool, args in cases:
            results = []
            for binaries, work in sides:
                code, stdout, stderr = execute(binaries / tool, args, work)
                here = os.fsencode(work)
                hidden = (stdout.replace(here, b"<work>"), stderr.replace(here, b"<work>"))
                results.append(Result(code, *hidden, {}))
            succeeded += results[0].code == 0
            failures += report(f"{tool} {' '.join(args)}", differences(*results))
        written = [Result(0, b"", b"", tree(work)) for _, work in sides]
        failures += report("written files", differences(*written))
        print(f"{len(cases)} cases ({succeeded} exit 0), {failures} with differences")
        return 1 if failures else 0


def report(title: str, found: list[str]) -> int:
    if found:
        print(f"DIFF {title}")
        for line in found[:20]:
            print(f"  {line}")
    return int(bool(found))


# --- shadow --------------------------------------------------------------------------------


def build_tests() -> tuple[list[tuple[Path, Path]], dict[str, Path]]:
    """Build integration tests; return (test binary, crate directory) pairs and the CLI paths."""
    command = [
        "cargo", "test", "-p", "weaft-cli", "-p", "weaft-lint", "--no-run",
        "--message-format=json", "-q",
    ]  # fmt: skip
    output = subprocess.run(command, cwd=REPO, check=True, stdout=subprocess.PIPE).stdout
    tests, tools = [], {}
    for line in output.splitlines():
        message = json.loads(line)
        if message.get("reason") != "compiler-artifact" or not message.get("executable"):
            continue
        executable = Path(message["executable"])
        kinds = message["target"]["kind"]
        if "test" in kinds:
            tests.append((executable, Path(message["manifest_path"]).parent))
        elif "bin" in kinds and not message["profile"]["test"]:
            tools[message["target"]["name"]] = executable
    return tests, tools


def run_shadow(old: Path) -> int:
    tests, tools = build_tests()
    with tempfile.TemporaryDirectory(prefix="weaft-shadow-", dir=REPO / "target") as scratch:
        log = Path(scratch) / "log"
        log.mkdir()
        moved: list[tuple[Path, Path]] = []
        broken = []
        try:
            for name, path in tools.items():
                kept = Path(scratch) / name
                shutil.copy2(path, kept)
                moved.append((path, kept))
                path.unlink()
                path.write_text(
                    f"#!{sys.executable} -I\nimport runpy, sys\n"
                    f"sys.argv[1:1] = ['intercept', {str(old.resolve() / name)!r}, "
                    f"{str(kept)!r}, {str(log)!r}]\n"
                    f"runpy.run_path({str(Path(__file__).resolve())!r}, run_name='__main__')\n"
                )
                path.chmod(0o755)
            for test, crate in tests:
                env = {**os.environ, "CARGO_MANIFEST_DIR": str(crate), "INSTA_UPDATE": "no"}
                done = subprocess.run([test, "-q"], cwd=crate, env=env, capture_output=True)
                if done.returncode:
                    broken.append((test.name, done.stdout.decode(errors="replace")))
        finally:
            for path, kept in moved:
                path.unlink()
                shutil.copy2(kept, path)
        records: list[Record] = [json.loads(path.read_text()) for path in sorted(log.iterdir())]
    failures = sum(report(record["title"], record["found"]) for record in records)
    skipped = [record["skipped"] for record in records if record["skipped"]]
    for name, output in broken:
        print(f"TEST FAILED {name}\n{output[-3000:]}")
    print(
        f"{len(records)} calls from {len(tests)} test binaries, {len(skipped)} not compared, "
        f"{failures} with differences, {len(broken)} test binaries failed"
    )
    for reason in sorted(set(skipped)):
        print(f"  not compared: {reason} ({skipped.count(reason)})")
    return 1 if failures or broken or not records else 0


def scratch_roots(args: list[str]) -> list[Path]:
    """Top-level temporary directories the call can write to."""
    base = Path(tempfile.gettempdir()).resolve()
    candidates = [Path.cwd(), *(Path(arg) for arg in args if arg.startswith("/"))]
    roots = set()
    for path in candidates:
        if path.is_relative_to(base) and path != base:
            roots.add(base / path.relative_to(base).parts[0])
    return sorted(roots)


def intercept(old: str, new: str, log: str, args: list[str]) -> NoReturn:
    """Stand in for a CLI binary: run old, restore the inputs, run new, record differences."""
    skipped, before = "", None
    stdin = b"" if sys.stdin is None or sys.stdin.isatty() else sys.stdin.buffer.read()
    roots = scratch_roots(args)
    # Restoring replaces the directory, so every run must enter it again by path.
    here = os.getcwd()

    def call(binary: str) -> Result:
        done = subprocess.run(
            [binary, *args], cwd=here, input=stdin, capture_output=True, check=False
        )
        files = {f"{i}/{k}": v for i, r in enumerate(roots) for k, v in tree(r).items()}
        return Result(done.returncode, done.stdout, done.stderr, files)

    with tempfile.TemporaryDirectory(prefix="weaft-restore-") as saved:
        try:
            before = with_restored(roots, Path(saved), lambda: call(old))
        except (OSError, subprocess.CalledProcessError) as error:
            skipped = f"inputs could not be copied ({type(error).__name__})"
        after = call(new)
    found = differences(before, after) if before else []
    title = " ".join([Path(new).name, *args]).encode(errors="replace").decode()
    record: Record = {"title": title, "found": found, "skipped": skipped}
    handle, _ = tempfile.mkstemp(dir=log)
    with os.fdopen(handle, "w") as file:
        json.dump(record, file)
    for descriptor, data in ((1, after.stdout), (2, after.stderr)):
        # Some tests close the reading end on purpose.
        with contextlib.suppress(BrokenPipeError), open(descriptor, "wb", closefd=False) as stream:
            stream.write(data)
    if after.code < 0:
        os.kill(os.getpid(), -after.code)
    os._exit(after.code)


def with_restored(roots: list[Path], saved: Path, action: Callable[[], Result]) -> Result:
    """Run `action`, then put every root back exactly as it was."""
    for index, root in enumerate(roots):
        if root.exists():
            subprocess.run(["cp", "-a", root, saved / str(index)], check=True, capture_output=True)
    result = action()
    for index, root in enumerate(roots):
        copy = saved / str(index)
        if root.is_dir():
            # The root itself stays: it is the working directory of the calling test.
            for entry in root.iterdir():
                shutil.rmtree(
                    entry
                ) if entry.is_dir() and not entry.is_symlink() else entry.unlink()
        if copy.is_dir():
            subprocess.run(["cp", "-a", f"{copy}/.", root], check=True, capture_output=True)
        elif copy.exists():
            shutil.copy2(copy, root)
    return result


def main() -> int:
    if sys.argv[1:2] == ["intercept"]:
        old, new, log, *args = sys.argv[2:]
        intercept(old, new, log, args)
    parser = argparse.ArgumentParser(
        description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter
    )
    modes = parser.add_subparsers(dest="mode", required=True)
    cases = modes.add_parser("cases", help="run a fixed list of commands on both builds")
    cases.add_argument("old", type=Path)
    cases.add_argument("new", type=Path)
    shadow = modes.add_parser("shadow", help="compare every CLI call made by the test suite")
    shadow.add_argument("old", type=Path)
    options = parser.parse_args()
    if options.mode == "cases":
        return run_cases(options.old, options.new)
    return run_shadow(options.old)


if __name__ == "__main__":
    sys.exit(main())
