#!/usr/bin/env python3
"""Check required plugin components against a fresh, offline build directory."""

from __future__ import annotations

import argparse
import filecmp
import json
import posixpath
import re
import stat
import sys
from collections import Counter
from dataclasses import asdict, dataclass
from pathlib import Path
from typing import NamedTuple

JsonObject = dict[str, object]
SCOPES = {"static-validator", "installed-inert"}
RULE = re.compile(r"\bWL[A-Z]*[0-9]{3}\b")
MISSING = object()
RUN_KEYS = "plugin target revision"
COMPONENT_KEYS = "component source destination"


def check_keys(data: JsonObject, fields: str) -> None:
    if unknown := data.keys() - set(fields.split()):
        raise ValueError(f"unknown field(s): {', '.join(sorted(unknown))}")


def object_rows(data: JsonObject, key: str, *, required: bool = False) -> list[JsonObject]:
    value = data.get(key, [])
    if not isinstance(value, list) or (required and not value):
        raise ValueError(f"{key} must be an array of objects" + (" with entries" if required else ""))
    if any(not isinstance(row, dict) for row in value):
        raise ValueError(f"{key} must contain objects")
    return value


def strings(data: JsonObject, key: str) -> list[str]:
    value = data.get(key, [])
    if not isinstance(value, list) or any(not isinstance(item, str) or not item.strip() for item in value):
        raise ValueError(f"{key} must be an array of nonempty strings")
    return value


def string(data: JsonObject, key: str) -> str:
    value = data.get(key)
    if not isinstance(value, str) or not value.strip():
        raise ValueError(f"{key} must be a nonempty string")
    return value


def exit_status(data: JsonObject, key: str) -> int:
    value = data.get(key)
    if not isinstance(value, int) or isinstance(value, bool):
        raise ValueError(f"{key} must be an integer exit status")
    return value


def relpath(data: JsonObject, key: str, *, allow_root: bool = False) -> str:
    path = string(data, key)
    if allow_root and path == ".":
        return path
    if any(part in {"", ".", ".."} for part in path.split("/")) or any(c in path for c in "\\:\0"):
        raise ValueError(f"{key} must be a normalized root-relative path")
    return path


@dataclass(frozen=True)
class RunKey:
    plugin: str
    target: str
    revision: str

    @classmethod
    def read(cls, data: JsonObject) -> RunKey:
        return cls(string(data, "plugin"), string(data, "target"), string(data, "revision"))


@dataclass(frozen=True)
class Component:
    component: str
    source: str
    destination: str

    @classmethod
    def read(cls, data: JsonObject) -> Component:
        return cls(string(data, "component"), relpath(data, "source"), relpath(data, "destination"))


@dataclass(frozen=True)
class Verification:
    scope: str
    tool: str
    version: str
    evidence: str
    exit: int
    available: bool
    observed: tuple[Component, ...]

    @classmethod
    def read(cls, row: JsonObject, base: Path) -> Verification:
        check_keys(row, "scope tool version exit evidence observed")
        evidence = string(row, "evidence")
        path = base / evidence
        scope = string(row, "scope")
        if scope not in SCOPES:
            raise ValueError(f"unknown verification scope {scope}")
        return cls(
            scope, string(row, "tool"), string(row, "version"), evidence, exit_status(row, "exit"),
            path.is_file() and path.stat().st_size > 0,
            tuple(Component.read(item) for item in object_rows(row, "observed")),
        )


class Trees(NamedTuple):
    source: Path
    output: Path


@dataclass(frozen=True)
class Requirement:
    component: str
    source: str
    destination: str
    status: str
    problems: list[str]
    deviation: str | None


def contained_mode(root: Path, relative: str) -> int:
    """Return a regular file or directory's mode without traversing links below the root."""
    path = root
    try:
        mode = path.lstat().st_mode
        for part in Path(relative).parts:
            if not stat.S_ISDIR(mode):
                return 0
            path /= part
            mode = path.lstat().st_mode
    except (FileNotFoundError, NotADirectoryError):
        return 0
    return mode


def package_size(root: Path, relative: str) -> tuple[int, int]:
    pending = [root / relative] if stat.S_ISDIR(contained_mode(root, relative)) else []
    files = size = 0
    while pending:
        for path in pending.pop().iterdir():
            info = path.lstat()
            if stat.S_ISDIR(info.st_mode):
                pending.append(path)
            elif stat.S_ISREG(info.st_mode):
                files += 1
                size += info.st_size
    return files, size


def json_pointer(value: object, pointer: str) -> object:
    for field in pointer.split("/")[1:]:
        field = field.replace("~1", "/").replace("~0", "~")
        if isinstance(value, dict):
            value = value.get(field, MISSING)
        elif isinstance(value, list) and re.fullmatch(r"0|[1-9][0-9]*", field):
            index = int(field)
            value = value[index] if index < len(value) else MISSING
        else:
            return MISSING
    return value


def registration_problems(destination: Path, checks: list[JsonObject]) -> list[str]:
    try:
        with destination.open(encoding="utf-8") as stream:
            document = json.load(stream)
    except (UnicodeError, json.JSONDecodeError):
        return ["destination is not valid JSON"]
    problems = []
    for check in checks:
        check_keys(check, "pointer equals")
        pointer = check.get("pointer")
        if (not isinstance(pointer, str) or (pointer and not pointer.startswith("/"))
                or re.search(r"~(?![01])", pointer) or "equals" not in check):
            raise ValueError("json checks require a JSON pointer and an equals value")
        actual = json_pointer(document, pointer)
        if actual is MISSING:
            problems.append(f"JSON pointer {pointer} is missing")
        elif json.dumps(actual, sort_keys=True) != json.dumps(check["equals"], sort_keys=True):
            problems.append(f"JSON pointer {pointer or '<root>'} differs from expected")
    return problems


def reference_problem(root: Path, row: JsonObject) -> str | None:
    check_keys(row, "base path destination")
    base = relpath(row, "base", allow_root=True)
    reference = string(row, "path")
    expected = relpath(row, "destination")
    if reference.startswith("/") or any(c in reference for c in "\\:\0"):
        raise ValueError("reference path must be relative to its declared base")
    resolved = posixpath.normpath(posixpath.join(base, reference))
    if resolved != expected:
        return f"reference {reference} from {base} resolves to {resolved}, expected {expected}"
    if not stat.S_ISDIR(contained_mode(root, base)):
        return f"reference {reference} cannot use missing or linked directory {base}"
    mode = contained_mode(root, f"{base}/{reference}")
    if not (stat.S_ISDIR(mode) or (stat.S_ISREG(mode) and not reference.endswith("/"))):
        return f"reference {reference} from {base} has no contained destination at {resolved}"
    return None


def check_requirement(
    row: JsonObject, trees: Trees, verification: list[Verification], reason: str | None,
) -> Requirement:
    check_keys(row, f"{COMPONENT_KEYS} bytes executable json references unresolved discovery")
    component = Component.read(row)
    source_found = stat.S_ISREG(contained_mode(trees.source, component.source))
    mode = contained_mode(trees.output, component.destination)
    target_found = stat.S_ISREG(mode)
    problems = []
    if not source_found:
        problems.append("source evidence missing or not a contained regular file")
    if not target_found:
        problems.append("destination file missing or not a contained regular file")

    for option in ("bytes", "executable"):
        if option in row and not isinstance(row[option], bool):
            raise ValueError(f"{option} must be a boolean")
    destination = trees.output / component.destination
    if row.get("bytes") and source_found and target_found:
        if not filecmp.cmp(trees.source / component.source, destination, shallow=False):
            problems.append("bytes differ")
    if "executable" in row and target_found and bool(mode & 0o111) != row["executable"]:
        problems.append("execute permission differs")
    registrations = object_rows(row, "json")
    if registrations and target_found:
        problems.extend(registration_problems(destination, registrations))

    for reference in object_rows(row, "references"):
        if problem := reference_problem(trees.output, reference):
            problems.append(problem)
    problems.extend(f"unresolved reference {reference}" for reference in strings(row, "unresolved"))
    for scope in strings(row, "discovery"):
        if scope not in SCOPES:
            raise ValueError(f"unknown discovery scope {scope}")
        if not any(
            trial.scope == scope and trial.exit == 0 and trial.available and component in trial.observed
            for trial in verification
        ):
            problems.append(f"missing {scope} discovery evidence")

    status = "pass"
    if problems:
        status = "deviation" if reason and source_found else "fail"
    return Requirement(
        component.component, component.source, component.destination, status, problems,
        reason if status == "deviation" else None,
    )


@dataclass(frozen=True)
class RunReport:
    plugin: str
    target: str
    revision: str
    status: str
    build_exit: int
    diagnostics: str
    diagnostic_counts: dict[str, int]
    package_root: str
    output_files: int
    output_bytes: int
    verification: list[Verification]
    problems: list[str]
    requirements: list[Requirement]


def compare_run(
    row: JsonObject, key: RunKey, base: Path, deviations: dict[tuple[RunKey, Component], str],
) -> RunReport:
    check_keys(
        row, f"{RUN_KEYS} source_root output_root package_root build_exit diagnostics "
        "blocked_diagnostics verification required",
    )
    trees = Trees(base / string(row, "source_root"), base / string(row, "output_root"))
    package = relpath(row, "package_root", allow_root=True) if "package_root" in row else "."
    count, size = package_size(trees.output, package)
    build_exit = exit_status(row, "build_exit")
    problems = [f"weaft exited {build_exit}"] if build_exit else []
    log = string(row, "diagnostics")
    counts: Counter[str] = Counter()
    if (base / log).is_file():
        with (base / log).open(encoding="utf-8", errors="replace") as stream:
            for line in stream:
                counts.update(RULE.findall(line))
    else:
        problems.append(f"diagnostic log missing at {log}")
    for code in strings(row, "blocked_diagnostics"):
        if not RULE.fullmatch(code):
            raise ValueError(f"invalid blocked diagnostic code {code}")
        if counts[code]:
            problems.append(f"blocked diagnostic {code}")

    verification = [Verification.read(item, base) for item in object_rows(row, "verification")]
    results = []
    seen = set()
    for requirement in object_rows(row, "required", required=True):
        component = Component.read(requirement)
        if component in seen:
            raise ValueError(f"duplicate requirement {component.component} at {component.destination}")
        seen.add(component)
        results.append(check_requirement(requirement, trees, verification, deviations.get((key, component))))
    failed = problems or any(result.status == "fail" for result in results)
    return RunReport(
        key.plugin, key.target, key.revision, "fail" if failed else "pass", build_exit, log,
        dict(sorted(counts.items())), package, count, size, verification, problems, results,
    )


def compare(manifest: Path) -> list[RunReport]:
    with manifest.open(encoding="utf-8") as stream:
        document = json.load(stream)
    if not isinstance(document, dict):
        raise ValueError("manifest must be a JSON object")
    check_keys(document, "runs deviations")
    deviations = {}
    for row in object_rows(document, "deviations"):
        check_keys(row, f"{RUN_KEYS} {COMPONENT_KEYS} reason")
        identity = RunKey.read(row), Component.read(row)
        if identity in deviations:
            raise ValueError(f"duplicate deviation for {identity}")
        deviations[identity] = string(row, "reason")
    reports = []
    seen = set()
    for run in object_rows(document, "runs", required=True):
        key = RunKey.read(run)
        if key in seen:
            raise ValueError(f"duplicate run for {key.plugin} / {key.target} @ {key.revision}")
        seen.add(key)
        reports.append(compare_run(run, key, manifest.parent, deviations))
    return reports


def show(report: RunReport) -> None:
    counts = Counter(row.status for row in report.requirements)
    diagnostics = ", ".join(f"{code}={count}" for code, count in report.diagnostic_counts.items()) or "none"
    print(
        f"{report.status.upper()} {report.plugin} / {report.target} @ {report.revision} "
        f"(build exit {report.build_exit})\n"
        f"  {counts['pass']} passed, {counts['fail']} failed, {counts['deviation']} deviations"
        f" · {report.output_files:,} files, {report.output_bytes:,} bytes\n"
        f"  Diagnostics ({diagnostics})"
    )
    for trial in report.verification:
        availability = "" if trial.available else ", evidence missing"
        print(f"  {trial.scope} ({trial.tool} {trial.version}, exit {trial.exit}{availability})")
    for problem in report.problems:
        print(f"  {problem}")
    flagged = sorted(
        (row for row in report.requirements if row.problems), key=lambda row: row.status != "fail",
    )
    for row in flagged[:5]:
        print(f"  {row.status.upper()} {row.component} {row.source} -> {row.destination}")
        for problem in row.problems[:3]:
            print(f"    {problem}")
        if len(row.problems) > 3:
            print(f"    {len(row.problems) - 3} more differences (use --report for details)")
        if row.deviation:
            print(f"    Accepted deviation ({row.deviation})")
    if len(flagged) > 5:
        print(f"  {len(flagged) - 5} more affected requirements (use --report for all details)")


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("manifest", type=Path, help="JSON evidence and requirements (plugin-parity.md)")
    parser.add_argument("--report", type=Path, help="write the complete comparison as JSON")
    args = parser.parse_args()
    try:
        reports = compare(args.manifest)
        failed = any(report.status == "fail" for report in reports)
        if args.report:
            with args.report.open("w", encoding="utf-8") as stream:
                json.dump({"status": "fail" if failed else "pass", "runs": [asdict(r) for r in reports]},
                          stream, indent=2)
                stream.write("\n")
    except (OSError, ValueError) as error:
        print(f"parity input or report error: {error}", file=sys.stderr)
        return 2
    for report in reports:
        show(report)
    return int(failed)


if __name__ == "__main__":
    raise SystemExit(main())
