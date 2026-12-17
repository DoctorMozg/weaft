"""Exercise compiler-written companion trees with standalone emitted lint."""

import json
import os
import stat
import subprocess
import sys
import tempfile
from pathlib import Path
from zipfile import ZipFile

SKILL = "skills/review/SKILL.md"
COMPANION = "skills/review/references/conditional.md"
SIDECAR = ".weaft/claude-code.sourcemap.json"


def run(binary: Path, *args: str | Path) -> bytes:
    return subprocess.run(
        [binary, *args], check=True, capture_output=True, timeout=30
    ).stdout


def read_map(output: Path) -> dict[str, object]:
    return json.loads((output / SIDECAR).read_text(encoding="utf-8"))


def members(sidecar: dict[str, object]) -> set[str]:
    files = sidecar["files"]
    assert isinstance(files, list), sidecar
    return {entry["path"] for entry in files}


def verify(weaft: Path, lint: Path, scratch: Path) -> None:
    project = scratch / "project"
    output = scratch / "out"
    companion = project / COMPANION
    companion.parent.mkdir(parents=True)
    (project / "weaft.yaml").write_text(
        "name: companion-rebuild\nversion: 0.1.0\n"
        "targets: {supported: [claude-code]}\n"
        "parameters:\n  flag: {type: bool, default: false}\n",
        encoding="utf-8",
        newline="\n",
    )
    (project / SKILL).write_text(
        "---\nname: review\ndescription: Reviews files.\n---\nReview files.\n",
        encoding="utf-8",
        newline="\n",
    )
    companion.write_text(
        "---\nwhen: params.flag\n---\nStandalone reference for {{ host.id }}.\n",
        encoding="utf-8",
        newline="\n",
    )

    build = ["build", "--target", "claude-code", "--manifest-path", project]
    run(weaft, *build, "--sourcemap", "--param", "flag=true", "--out", output)
    first = read_map(output)
    assert first["version"] == 1 and members(first) == {SKILL, COMPANION}, first
    assert "omitted" not in first, first
    installed = output / "claude-code"
    original = (installed / COMPANION).read_bytes()
    assert original == b"Standalone reference for claude-code.\n", original

    run(weaft, *build, "--sourcemap", "--param", "flag=false", "--out", output)
    assert (installed / COMPANION).read_bytes() == original
    latest = read_map(output)
    assert latest["version"] == 1 and members(latest) == {SKILL}, latest
    assert latest["omitted"] == [
        {"path": COMPANION, "source_path": COMPANION, "when": "params.flag"}
    ], latest

    scan = json.loads(run(
        lint, "--root", scratch, "--profile", "authoring", "--format", "json",
        "--emitted", "claude-code", installed, "--sourcemap", output / SIDECAR,
    ))
    stale = [
        finding for finding in scan["findings"]
        if finding["rule"] == "WLG005" and finding["path"] == COMPANION
    ]
    assert len(stale) == 1 and "unreferenced" in stale[0]["message"], scan
    assert "sources" not in stale[0], stale
    assert scan["summary"]["sourcemap"] == "used", scan

    fresh = scratch / "fresh"
    run(weaft, *build, "--param", "flag=false", "--out", fresh)
    assert (fresh / "claude-code" / SKILL).is_file()
    assert not (fresh / "claude-code" / COMPANION).exists()

    archives = scratch / "zip"
    run(weaft, *build, "--param", "flag=false", "--zip", "--out", archives)
    with ZipFile(archives / "claude-code.zip") as archive:
        assert SKILL in archive.namelist(), archive.namelist()
        assert COMPANION not in archive.namelist(), archive.namelist()
        assert archive.read(SKILL) == (installed / SKILL).read_bytes()


def verify_compiled_hooks(weaft: Path, lint: Path, scratch: Path) -> None:
    settings = ".claude/settings.json"
    script = b"#!/bin/sh\nexit 0\n"
    for relative, expected_mode in (("scripts/check", 0o755), ("helpers/check", 0o644)):
        project = scratch / relative / "project"
        output = scratch / relative / "out"
        authored = f"skills/authored/{relative}"
        emitted = f"skills/review/{relative}"
        installed = output / "claude-code"
        command = f'"${{CLAUDE_PROJECT_DIR}}/{emitted}"'
        source = project / authored
        source.parent.mkdir(parents=True)
        source.write_bytes(script)
        (project / "skills/authored/SKILL.md").write_text(
            "---\nname: review\ndescription: Reviews files.\n---\nReview files.\n",
            encoding="utf-8",
            newline="\n",
        )
        (project / "weaft.yaml").write_text(
            "name: companion-hooks\nversion: 0.1.0\n"
            "targets: {supported: [claude-code]}\n"
            "settings:\n  hooks:\n    PreToolUse:\n      - matcher: Bash\n"
            "        hooks:\n          - type: command\n            shell: bash\n"
            f"            command: '{command}'\n",
            encoding="utf-8",
            newline="\n",
        )

        run(
            weaft, "build", "--target", "claude-code", "--manifest-path", project,
            "--out", output, "--sourcemap",
        )
        assert (installed / emitted).read_bytes() == script, emitted
        assert not (installed / authored).exists(), authored
        if os.name == "posix":
            assert stat.S_IMODE((installed / emitted).stat().st_mode) == expected_mode, emitted
        config = json.loads((installed / settings).read_bytes())
        handler = config["hooks"]["PreToolUse"][0]["hooks"][0]
        assert handler["command"] == command and handler["shell"] == "bash", config
        mapped = {entry["path"]: entry["sources"] for entry in read_map(output)["files"]}
        assert mapped[emitted] == [
            {"artifact": "review", "kind": "companion", "source_path": authored}
        ], mapped
        assert mapped[settings] == [
            {"artifact": "settings", "kind": "settings", "source_path": "weaft.yaml"}
        ], mapped

        (installed / ".git").mkdir()
        scan = json.loads(run(
            lint, "--root", scratch, "--profile", "authoring", "--format", "json",
            "--emitted", "claude-code", installed, "--sourcemap", output / SIDECAR,
        ))
        assert scan["summary"]["sourcemap"] == "used", scan
        warnings = [finding for finding in scan["findings"] if finding["rule"] == "WLH002"]
        if expected_mode == 0o755 or os.name != "posix":
            assert not warnings, scan
            continue
        assert len(warnings) == 1, scan
        warning = warnings[0]
        assert warning["path"] == settings, warning
        assert warning["sources"] == [
            {"artifact": "settings", "source_path": "weaft.yaml"}
        ], warning
        assert warning["message"].endswith(
            f"direct hook script `{emitted}` has no Unix execute bit"
        ), warning
        assert authored not in warning["message"], warning
        assert emitted in warning["help"] and authored in warning["help"], warning


if __name__ == "__main__":
    with tempfile.TemporaryDirectory(prefix="weaft-cf-") as directory:
        weaft = Path(sys.argv[1]).resolve()
        lint = Path(sys.argv[2]).resolve()
        scratch = Path(directory)
        verify(weaft, lint, scratch)
        verify_compiled_hooks(weaft, lint, scratch / "hooks")
