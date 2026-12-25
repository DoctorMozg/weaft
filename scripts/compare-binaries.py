#!/usr/bin/env python3
"""Check that two builds of weaft and weaft-lint behave identically.

    compare-binaries.py cases  OLD_DIR NEW_DIR [--external PROJECT]
    compare-binaries.py shadow OLD_DIR

`cases` runs a fixed list of commands on examples, fixtures and broken projects, and optionally on
a checkout of the Mozg pipelines. `shadow` builds the working tree and compares every CLI call its
integration tests make. Each directory holds a debug `weaft` and `weaft-lint`: MiniJinja adds
detail to template errors only in debug builds.

Exit code, raw stdout and stderr, and every written path, mode and byte must match.
"""

import argparse
import contextlib
import hashlib
import json
import os
import re
import shutil
import stat
import subprocess
import sys
import tempfile
from collections.abc import Callable
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path
from typing import NamedTuple, NoReturn, TypedDict

REPO = Path(__file__).resolve().parent.parent
TEST_FILES = "WEAFT_SHADOW_TEST_FILES"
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
    must_fail: bool = False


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
                body = "dir" if os.access(path, os.R_OK | os.X_OK) else "unreadable dir"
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


COMMANDS = (
    "init", "build", "bundle-source", "package-antigravity-hooks", "package-antigravity-handoff",
    "stage-antigravity-back-translator", "stage-antigravity-workspace", "lint", "tokens",
    "preview", "targets",
)  # fmt: skip


class Group(NamedTuple):
    """Cases that share one scratch directory and run in order."""

    name: str
    sources: dict[str, Path]
    files: dict[str, str]
    cases: list[Case]


def supported_hosts(source: Path) -> list[str]:
    text = (source / "weaft.yaml").read_text().split("supported:")[1]
    block = text.split("]")[0] if text.lstrip().startswith("[") else text.split("\n\n")[0]
    names = re.findall(r"[\w-]+", block)
    return [host for host in HOSTS if host in names]


def project_cases(name: str) -> list[Case]:
    at = ["--manifest-path", name]
    cases = [
        Case("weaft", ["build", *at, "--out", "out/all", "--sourcemap"]),
        # A rebuild must clean up after the first one.
        Case("weaft", ["build", *at, "--out", "out/all"]),
        Case("weaft", ["lint", *at]),
        Case("weaft", ["lint", *at, "--strict"]),
        Case("weaft", ["tokens", *at]),
        Case("weaft", ["bundle-source", name, "--out", "out/source.zip"]),
        Case("weaft", ["preview", *at, "--param", "undeclared=1"]),
    ]
    for host in HOSTS:
        one = [*at, "--target", host]
        cases += [
            Case("weaft", ["build", *one, "--out", "out/zip", "--zip"]),
            Case("weaft", ["preview", *one]),
            Case("weaft", ["tokens", *one]),
        ]
    if name in PARAMS:
        flags = [flag for value in PARAMS[name] for flag in ("--param", value)]
        cases += [
            Case("weaft", ["build", *at, *flags, "--out", "out/params", "--sourcemap"]),
            Case("weaft", ["lint", *at, *flags]),
            Case("weaft", ["tokens", *at, *flags]),
        ]
        cases += [Case("weaft", ["preview", *at, "--target", host, *flags]) for host in HOSTS]
    return cases


def healthy_cases(name: str, source: Path) -> list[Case]:
    cases = project_cases(name)
    at = ["--manifest-path", name]
    cases.append(Case("weaft", ["build", *at, "--out", "out/lint", "--sourcemap"]))
    for host in supported_hosts(source):
        emitted = ["--emitted", host, f"out/lint/{host}"]
        sidecar = ["--sourcemap", f"out/lint/.weaft/{host}.sourcemap.json"]
        cases += [
            Case("weaft-lint", emitted),
            Case("weaft-lint", [*emitted, *sidecar, "--format", "json"]),
        ]
    if (source / "plugins").is_dir():
        first = min(path.name for path in (source / "plugins").iterdir() if path.is_dir())
        cases += [
            Case("weaft", ["build", *at, "--plugin", first, "--out", "out/plugin"]),
            Case("weaft", ["lint", *at, "--plugin", first]),
            Case("weaft", ["lint", *at, "--plugin", "no-such-plugin"], must_fail=True),
        ]
    return cases


def maintainer_cases(name: str) -> list[Case]:
    at = ["--manifest-path", name]
    return [
        Case("weaft", ["package-antigravity-hooks", *at, "--out", "out/hooks"]),
        Case("weaft", ["package-antigravity-handoff", *at, "--out", "out/handoff"]),
        *(
            # Success needs one pinned Antigravity release, so only the refusals are compared.
            Case("weaft", [f"stage-antigravity-{role}", *at, *flags, "--out", f"out/{role}"], True)
            for role in ("back-translator", "workspace")
            for flags in (["--agy", f"{name}/weaft.yaml"], ["--agy", "missing", "--t3"])
        ),
    ]


def all_groups(external: Path | None) -> list[Group]:
    general = [Case("weaft", ["--help"]), Case("weaft", ["--version"])]
    general += [Case("weaft-lint", ["--help"]), Case("weaft-lint", ["--version"])]
    general += [Case("weaft", [command, "--help"]) for command in COMMANDS]
    general += [Case("weaft", ["targets"]), Case("weaft", ["targets", "--operations"])]
    general += [
        Case("weaft", ["init", "full", "--path", "out"]),
        Case("weaft", ["init", "full", "--path", "out"]),
        Case("weaft", ["init", "small", "--path", "out", "--minimal", "--target", "codex"]),
        Case("weaft", ["init", "bad", "--path", "out", "--target", "nope"]),
    ]
    groups = [Group("general", {}, {}, general)]
    for name, relative in PROJECTS.items():
        source = REPO / relative
        cases = healthy_cases(name, source) + maintainer_cases(name)
        groups.append(Group(name, {name: source}, {}, cases))
    if external:
        cases = healthy_cases("external", external) + maintainer_cases("external")
        groups.append(Group("external", {"external": external}, {}, cases))
    for name, files in BROKEN.items():
        placed = {f"{name}/{path}": text for path, text in files.items()}
        groups.append(Group(name, {}, placed, project_cases(name)))
    installed = [
        Case("weaft-lint", ["--root", "installed-config", "--format", style, *extra])
        for style in ("text", "json", "github")
        for extra in ([], ["--strict"], ["--profile", "portable", "--profile", "authoring"])
    ]
    source = REPO / "examples/installed-config"
    groups.append(Group("installed-config", {"installed-config": source}, {}, installed))
    return groups


def run_group(group: Group, binaries: Path, work: Path) -> list[Result]:
    """Run every case in a fresh `work`, recording the files present after each one."""
    ignored = shutil.ignore_patterns("dist", "target", "__pycache__", ".git", ".mz")
    work.mkdir()
    for name, source in group.sources.items():
        shutil.copytree(source, work / name, symlinks=True, ignore=ignored)
    for path, text in group.files.items():
        (work / path).parent.mkdir(parents=True, exist_ok=True)
        (work / path).write_text(text)
    env = {**os.environ, "NO_COLOR": "1", "COLUMNS": "100"}
    results = []
    for tool, args, _ in group.cases:
        done = subprocess.run(
            [binaries / tool, *args], cwd=work, env=env, capture_output=True, check=False
        )
        results.append(Result(done.returncode, done.stdout, done.stderr, tree(work)))
    shutil.rmtree(work)
    return results


def shape(case: Case) -> str:
    """Name what a case exercises: the tool, its command and its flags without values."""
    command = [case.args[0]] if case.args[0] in COMMANDS else []
    return " ".join([case.tool, *command, *(arg for arg in case.args if arg.startswith("--"))])


def worked(case: Case, result: Result) -> bool:
    # weaft-lint exits 1 when it has findings and 2 when it could not run.
    return result.code == 0 or (case.tool == "weaft-lint" and result.code == 1)


def run_cases(old: Path, new: Path, external: Path | None) -> int:
    require_binaries(old)
    require_binaries(new)
    failures, total = 0, 0
    working: dict[str, bool] = {}
    with tempfile.TemporaryDirectory(prefix="weaft-compare-") as scratch:

        def both(group: Group) -> tuple[Group, list[Result], list[Result]]:
            # Both builds use the same path, so output needs no rewriting.
            work = Path(scratch) / group.name
            before = run_group(group, old.resolve(), work)
            return group, before, run_group(group, new.resolve(), work)

        with ThreadPoolExecutor() as pool:
            finished = list(pool.map(both, all_groups(external)))
        for group, before, after in finished:
            for case, old_result, new_result in zip(group.cases, before, after, strict=True):
                total += 1
                title = f"[{group.name}] {case.tool} {' '.join(case.args)}"
                found = differences(old_result, new_result)
                if case.must_fail:
                    found += ["expected a failure"] * (old_result.code == 0)
                else:
                    key = shape(case)
                    working[key] = working.get(key, False) or worked(case, old_result)
                failures += report(title, found)
    # A command that never works would only compare two copies of the same usage error.
    idle = [name for name, worked in working.items() if not worked]
    if not external:
        idle = [name for name in idle if not name.startswith("weaft package-antigravity")]
    for name in idle:
        print(f"NEVER SUCCEEDED {name}")
    print(f"{total} cases, {failures} with differences, {len(idle)} commands never succeeded")
    return 1 if failures or idle else 0


def report(title: str, found: list[str]) -> int:
    if found:
        print(f"DIFF {title}")
        for line in found[:20]:
            print(f"  {line}")
    return int(bool(found))


# --- shadow --------------------------------------------------------------------------------


def require_binaries(directory: Path) -> None:
    for name in ("weaft", "weaft-lint"):
        if not os.access(directory / name, os.X_OK):
            sys.exit(f"no executable {name} in {directory}")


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


def checkout_state() -> dict[str, str]:
    """Size and times of everything in the checkout; the CLIs must not write there."""
    state = {}
    for folder, folders, files in os.walk(REPO):
        if Path(folder) == REPO:
            folders[:] = [name for name in folders if name not in (".git", ".mz", "target")]
            files = [name for name in files if name != ".git"]
        # A folder's own time also gives away a file that was created and removed again.
        links = [name for name in folders if os.path.islink(os.path.join(folder, name))]
        for path in (folder, *(os.path.join(folder, name) for name in files + links)):
            info = os.lstat(path)
            state[path] = f"{info.st_mode:o} {info.st_size} {info.st_mtime_ns} {info.st_ctime_ns}"
    return state


def run_shadow(old: Path) -> int:
    require_binaries(old)
    tests, tools = build_tests()
    with (
        tempfile.TemporaryDirectory(prefix="weaft-shadow-") as scratch,
        tempfile.TemporaryDirectory(prefix="weaft-tests-") as test_files,
    ):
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
                env |= {"TMPDIR": test_files, TEST_FILES: test_files}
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
    if len(records) == len(skipped):
        print("NOTHING COMPARED")
        return 1
    return 1 if failures or broken else 0


def scratch_roots(args: list[str]) -> list[Path]:
    """Top-level temporary directories the call can write to."""
    # Roots are cleared and restored, so only ever look inside the directory made for this run.
    base = Path(os.environ[TEST_FILES]).resolve()
    candidates = [Path.cwd(), *(Path(arg) for arg in args if arg.startswith("/"))]
    roots = set()
    # Resolving first keeps `..` and links from naming a directory outside the run.
    for path in (Path(os.path.realpath(candidate)) for candidate in candidates):
        if path.is_relative_to(base) and path != base:
            roots.add(base / path.relative_to(base).parts[0])
    return sorted(roots)


def intercept(old: str, new: str, log: str, args: list[str]) -> NoReturn:
    """Stand in for a CLI binary: run old, restore the inputs, run new, record differences."""
    found, skipped = [], ""
    stdin = b"" if sys.stdin is None or sys.stdin.isatty() else sys.stdin.buffer.read()
    roots = scratch_roots(args)
    # Restoring replaces the directory, so every run must enter it again by path.
    here = os.getcwd()
    checkout = checkout_state()

    def call(binary: str) -> Result:
        done = subprocess.run(
            [binary, *args], cwd=here, input=stdin, capture_output=True, check=False
        )
        files = {f"{i}/{k}": v for i, r in enumerate(roots) for k, v in tree(r).items()}
        return Result(done.returncode, done.stdout, done.stderr, files)

    # Kept beside the log, where no test call can reach it.
    with tempfile.TemporaryDirectory(prefix="restore-", dir=Path(log).parent) as saved:
        try:
            before = with_restored(roots, Path(saved), lambda: call(old))
            found = differences(before, after := call(new))
        except (OSError, subprocess.CalledProcessError) as error:
            found = [f"harness: {error}"]
            after = call(new)
        except InputsUnreadable:
            # The linter never writes, so its two runs can share the original directory.
            if Path(new).name == "weaft-lint":
                before, after = call(old), call(new)
                found = differences(before, after)
            else:
                skipped = "the test makes its inputs unreadable"
                after = call(new)
    # Calls run in parallel, so a write can also show up in the calls next to it.
    touched = checkout_state()
    found += [
        f"checkout: {path} was written"
        for path in sorted(checkout.keys() | touched.keys())
        if checkout.get(path) != touched.get(path)
    ]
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


class InputsUnreadable(Exception):
    """A test denied access to its inputs, so they cannot be copied."""


def denies_reading(root: Path) -> bool:
    """Whether `root` or anything below it refuses access; links are not followed."""
    if not os.access(root, os.R_OK | os.X_OK if root.is_dir() else os.R_OK):
        return True
    return root.is_dir() and any(
        denies_reading(entry) for entry in root.iterdir() if not entry.is_symlink()
    )


def with_restored(roots: list[Path], saved: Path, action: Callable[[], Result]) -> Result:
    """Run `action`, then put every root back exactly as it was."""
    for index, root in enumerate(roots):
        if root.exists():
            copied = subprocess.run(
                ["cp", "-a", root, saved / str(index)],
                capture_output=True,
                check=False,
            )
            if copied.returncode and denies_reading(root):
                raise InputsUnreadable(root)
            copied.check_returncode()
    result = action()
    for index, root in enumerate(roots):
        copy = saved / str(index)
        if root.is_dir():
            # The root itself stays: it is the working directory of the calling test.
            for entry in root.iterdir():
                if entry.is_dir() and not entry.is_symlink():
                    shutil.rmtree(entry)
                else:
                    entry.unlink()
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
    cases.add_argument("--external", type=Path, help="a Mozg pipelines checkout to compile too")
    shadow = modes.add_parser("shadow", help="compare every CLI call made by the test suite")
    shadow.add_argument("old", type=Path)
    options = parser.parse_args()
    if options.mode == "cases":
        return run_cases(options.old, options.new, options.external)
    return run_shadow(options.old)


if __name__ == "__main__":
    sys.exit(main())
