#!/usr/bin/env python3
"""Build and replay trusted Mozg Claude and Codex hook packages on synthetic data."""

import argparse
from datetime import datetime, timedelta, timezone
import json
import os
from pathlib import Path
import re
import shlex
import shutil
import subprocess
import tempfile
from typing import TypedDict


class HookInput(TypedDict, total=False):
    source: str
    tool_name: str
    tool_input: dict[str, str | list[dict[str, str]]]
    tool_response: dict[str, str] | str
    tool_use_id: str
    tool_target_is_remote: bool
    prompt: str
    reason: str
    stop_hook_active: bool


class ContextOutput(TypedDict):
    hookEventName: str
    additionalContext: str


class HookOutput(TypedDict, total=False):
    hookSpecificOutput: ContextOutput
    decision: str
    reason: str
    systemMessage: str


PATH = "/usr/bin:/bin"
PLUGINS = ("mz-memory", "mz-handoff", "mz-knowledge", "mz-base")
CODEX_MATCHERS = {
    "mz-memory": {"SessionStart": [None], "UserPromptSubmit": [None]},
    "mz-handoff": {"SessionStart": [None]},
    "mz-knowledge": {"SessionStart": [None], "PostToolUse": ["apply_patch"]},
    "mz-base": {"SessionStart": [None], "PostToolUse": [None]},
}
REPO = Path(__file__).resolve().parents[1]
DEFAULT_PLUGINS = REPO.parent / "mozg-pipelines-weaft/plugins"


def require(condition: bool, message: str) -> None:
    if not condition:
        raise RuntimeError(message)


class Replay:
    def __init__(self, sandbox: Path, plugins: Path, host: str) -> None:
        self.root = sandbox / "project"
        self.root.mkdir(parents=True)
        for name in ("home", "tmp"):
            (sandbox / name).mkdir()
        self.transcript = sandbox / "transcript.jsonl"
        self.session = "replay-session"
        self.env = {
            "PATH": PATH,
            "HOME": str(sandbox / "home"),
            "TMPDIR": str(sandbox / "tmp"),
            "LC_ALL": "C",
            "GIT_CONFIG_NOSYSTEM": "1",
            "GIT_CEILING_DIRECTORIES": str(sandbox),
            "CLAUDE_PROJECT_DIR": str(self.root),
            "MZ_MEMORY_ROOT": str(self.root),
            "MZ_MEMORY_COMPRESS": "0",
            "MZ_HANDOFF_AFTER": "1",
        }
        self.packages = plugins
        self.host = host

    def dispatch(
        self, plugin: str, event: str, fields: HookInput
    ) -> list[HookOutput | None]:
        package = self.packages / plugin
        hooks = json.loads((package / "hooks/hooks.json").read_text())["hooks"]
        payload = {
            "hook_event_name": event,
            "session_id": self.session,
            "cwd": str(self.root),
            "transcript_path": str(self.transcript),
            **fields,
        }
        results: list[HookOutput | None] = []
        for group in hooks.get(event, []):
            matcher = group.get("matcher")
            if matcher and matcher != "*" and not re.fullmatch(
                matcher, fields.get("tool_name") or fields.get("source") or ""
            ):
                continue
            for hook in group["hooks"]:
                command = hook["command"]
                require(hook["type"] == "command", f"Unexpected hook type in {plugin} {event}")
                args = shlex.split(command)
                if self.host == "codex":
                    require(
                        len(args) == 7 and args[:4] == [
                            "python3", "${CLAUDE_PLUGIN_ROOT}/scripts/weaft-adapter.py", "codex", event
                        ] and args[5].startswith("scripts/") and args[6].isdigit(),
                        f"Unexpected adapted registration in {plugin} {event}: {command}",
                    )
                    args[1] = args[1].replace("${CLAUDE_PLUGIN_ROOT}", str(package), 1)
                else:
                    prefix = "${CLAUDE_PLUGIN_ROOT}/scripts/"
                    require(
                        len(args) == 1 and args[0].startswith(prefix)
                        and Path(args[0]).name in {
                            "memory-inject.sh", "memory-prompt-inject.sh", "memory-capture.sh",
                            "journal-capture.sh", "handoff-session.sh", "handoff-stop.sh",
                            "vault-context.sh", "frontmatter-normalize.sh", "worker-budget-hook.sh",
                        } and args[0] == prefix + Path(args[0]).name,
                        f"Unexpected native registration in {plugin} {event}: {command}",
                    )
                    args[0] = args[0].replace("${CLAUDE_PLUGIN_ROOT}", str(package), 1)
                result = subprocess.run(
                    args,
                    input=json.dumps(payload),
                    text=True,
                    capture_output=True,
                    cwd=self.root,
                    env={**self.env, "CLAUDE_PLUGIN_ROOT": str(package)},
                    timeout=10,
                    check=False,
                )
                require(
                    result.returncode == 0 and not result.stderr,
                    f"{plugin} {event} failed ({result.returncode}): {result.stderr.strip()}",
                )
                results.append(json.loads(result.stdout) if result.stdout.strip() else None)
        return results


def context(outputs: list[HookOutput | None], event: str) -> str:
    if len(outputs) != 1 or outputs[0] is None:
        raise RuntimeError(f"Missing {event} context")
    output = outputs[0]["hookSpecificOutput"]
    require(output["hookEventName"] == event, f"Wrong output event for {event}")
    return output["additionalContext"]


def replay_memory(replay: Replay) -> None:
    memory = replay.root / ".mz/memory/MEMORY.md"
    journal = replay.root / ".mz/journal.md"
    output = replay.dispatch("mz-memory", "SessionStart", {"source": "startup"})
    require("initialized" in context(output, "SessionStart"), "Memory was not initialized")
    seed = memory.read_text().replace(
        "<!-- mz-pinned-start -->", "<!-- mz-pinned-start -->\n- Replay pinned fact"
    )
    memory.write_text(seed)
    task = replay.root / ".mz/task/replay-completed-task"
    task.mkdir(parents=True)
    (task / "state.md").write_text(
        "# Replay task\n\nStatus: complete\n\n## Lessons\n- Replay lesson text\n"
    )
    output = replay.dispatch("mz-memory", "UserPromptSubmit", {"prompt": "Check replay facts"})
    require("Replay pinned fact" in context(output, "UserPromptSubmit"), "Missing pinned fact")
    require(not journal.exists(), "Prompt incorrectly created an answer journal")
    if replay.host == "codex":
        for event in ("PostToolUse", "Stop", "SessionEnd"):
            require(replay.dispatch("mz-memory", event, {"tool_name": "AskUserQuestion"}) == [],
                    f"Dropped memory route was emitted for {event}")
        require(memory.read_text() == seed, "Dropped hooks changed memory")
        require(not journal.exists(), "Dropped answer hook created a journal")
        print("PASS memory startup and prompt inject context without journaling or capture")
        return
    require(
        replay.dispatch("mz-memory", "PostToolUse", {"tool_name": "Read"}) == [],
        "Non-answer tool matched the answer hook",
    )
    require(not journal.exists(), "Non-answer tool created an answer journal")
    require(
        replay.dispatch("mz-memory", "PostToolUse", {
            "tool_name": "AskUserQuestion",
            "tool_input": {"questions": [{"question": "Replay question?"}]},
            "tool_response": {"answer": "Replay answer"},
        }) == [None],
        "Answer hook did not finish silently",
    )
    entry = journal.read_text()
    require(
        all(value in entry for value in ("Replay question?", "Replay answer", replay.session)),
        "Answer journal is missing the question, answer, or session",
    )
    require(memory.read_text() == seed, "Memory changed before session end")
    print("PASS memory prompt injects context; only completed answers create journal entries")


def replay_handoff(replay: Replay) -> None:
    replay.transcript.write_text('{"type":"system","subtype":"compact_boundary"}\n')
    handoff = replay.root / ".mz/handoff"
    due = handoff / ".due" / replay.session
    nudged = handoff / ".nudged" / replay.session
    require(
        replay.dispatch("mz-handoff", "SessionStart", {"source": "compact"}) == [None]
        and due.is_file(),
        "Compaction did not mark the session ready for handoff",
    )
    output = replay.dispatch("mz-handoff", "Stop", {"stop_hook_active": False})
    require(
        len(output) == 1 and output[0] is not None
        and output[0].get("decision") == "block"
        and "compacted 1 times" in output[0].get("reason", "")
        and not due.exists() and nudged.read_text().strip() == "1",
        "First eligible Stop did not record and block for a handoff",
    )
    with replay.transcript.open("a") as transcript:
        transcript.write('{"type":"system","subtype":"compact_boundary"}\n')
    replay.dispatch("mz-handoff", "SessionStart", {"source": "compact"})
    require(
        replay.dispatch("mz-handoff", "Stop", {"stop_hook_active": True}) == [None]
        and due.is_file() and nudged.read_text().strip() == "1",
        "Recursive Stop consumed or changed handoff state",
    )
    output = replay.dispatch("mz-handoff", "Stop", {"stop_hook_active": False})
    require(
        len(output) == 1 and output[0] is not None
        and "compacted 2 times" in output[0].get("systemMessage", "")
        and "decision" not in output[0] and not due.exists()
        and nudged.read_text().strip() == "2",
        "Later eligible Stop did not record and emit exactly one advisory",
    )
    require(
        replay.dispatch("mz-handoff", "Stop", {"stop_hook_active": False}) == [None],
        "Stop repeated an already consumed advisory",
    )
    print("PASS handoff blocks once, skips recursive Stop, and advises once after a later compaction")


def replay_session_end(replay: Replay) -> None:
    memory = replay.root / ".mz/memory"
    log = memory / "MEMORY.md"
    marker = memory / ".last-capture"
    journal = replay.root / ".mz/journal.md"
    entry = journal.read_text()
    require(
        replay.dispatch("mz-memory", "Stop", {"stop_hook_active": False}) == []
        and not marker.exists() and "replay-completed-task" not in log.read_text(),
        "Stop ran session-end memory capture",
    )
    require(
        replay.dispatch("mz-memory", "SessionEnd", {"reason": "logout"}) == [None],
        "Memory SessionEnd did not finish silently",
    )
    require(
        marker.is_file()
        and log.read_text().count("replay-completed-task") == 1
        and "Replay lesson text" in (memory / "lessons.md").read_text()
        and journal.read_text() == entry,
        "SessionEnd did not capture the completed task and lesson independently of the journal",
    )
    require(
        replay.dispatch("mz-memory", "SessionEnd", {"reason": "logout"}) == [None]
        and log.read_text().count("replay-completed-task") == 1,
        "Repeated SessionEnd duplicated the completed task",
    )
    print("PASS SessionEnd captures the task and lesson separately from Stop and answer journaling")


def prepare_collection(project: Path, sources: Path) -> None:
    plugins = project / "plugins"
    plugins.mkdir(parents=True)
    (project / "weaft.yaml").write_text(
        "name: mozg-hook-replay\nversion: 0.1.0\n"
        "targets: {supported: [claude-code, codex]}\nplugins_dir: plugins\n"
        "marketplace: {name: mozg-hook-replay, owner: {name: Replay}}\n"
    )
    for name in PLUGINS:
        destination = plugins / name
        destination.mkdir()
        shutil.copy2(sources / name / "plugin.yaml", destination)
        for directory in ("hooks", "scripts"):
            shutil.copytree(sources / name / directory, destination / directory)
    control = plugins / "unselected"
    (control / "skills").mkdir(parents=True)
    (control / "plugin.yaml").write_text("description: Filter control\nversion: 0.1.0\nauthor: {name: Replay}\n")
    (control / "skills/control.md").write_text(
        "---\nname: control\ndescription: Filter control\n---\nFilter control.\n"
    )


def verify_packages(packages: Path, sources: Path, filtered: bool, host: str) -> None:
    expected = set(PLUGINS)
    if not filtered:
        expected.add("unselected")
    require({path.name for path in packages.iterdir()} == expected, f"Expected {expected}, found {sorted(path.name for path in packages.iterdir())}")
    for name in PLUGINS:
        source = sources / name
        package = packages / name
        manifest_dir = ".claude-plugin" if host == "claude-code" else ".codex-plugin"
        manifest = json.loads((package / manifest_dir / "plugin.json").read_text())
        require(manifest["name"] == name, f"Wrong plugin manifest for {name}")
        relative = "hooks/hooks.json"
        emitted = json.loads((package / relative).read_text())
        if host == "claude-code":
            native = json.loads((source / relative).read_text())
            for groups in native["hooks"].values():
                for group in groups:
                    for hook in group["hooks"]:
                        hook.pop("targets", None)
            require(emitted == native, f"Native hook registrations changed for {name}")
        else:
            matchers = {
                event: [group.get("matcher") for group in groups for _ in group["hooks"]]
                for event, groups in emitted["hooks"].items()
            }
            require(matchers == CODEX_MATCHERS[name],
                    f"Unexpected Codex routes for {name}: {matchers}")
        for script in (source / "scripts").rglob("*"):
            if script.is_file():
                installed = package / script.relative_to(source)
                require(installed.read_bytes() == script.read_bytes(), f"Script changed: {installed}")
                require(
                    installed.stat().st_mode & 0o777 == 0o755,
                    f"Wrong permissions on {installed}",
                )


def replay_knowledge(replay: Replay) -> None:
    vault = replay.root / "vault"
    (vault / ".obsidian").mkdir(parents=True)
    (vault / ".mz").mkdir()
    (vault / ".mz/vault-schema.yml").write_text(
        "conventions:\n  tag_case: lower\n  key_order: schema\n"
        "note_types:\n  article:\n    required: [type, created, tags, source]\n"
    )
    note = vault / "New note.md"
    note.write_text("---\ntag: '#AI Ethics'\ntype: article\ncreated: 2025/01/02\n---\nBody\n")
    replay.env["OBSIDIAN_VAULT_PATH"] = str(vault)
    result = replay.dispatch("mz-knowledge", "SessionStart", {"source": "startup"})
    require("New note" in context(result, "SessionStart"), "Vault context omitted the note")
    fields: HookInput = {"tool_name": "Write", "tool_input": {"file_path": str(note)}}
    if replay.host == "codex":
        fields = {
            "tool_name": "apply_patch", "tool_use_id": "replay-edit",
            "tool_target_is_remote": False,
            "tool_input": {"command": "*** Begin Patch\n*** Update File: vault/New note.md\n"
                                      "@@\n-Old\n+Body\n*** End Patch"},
            "tool_response": "Exit code: 0\nWall time: 0.0 seconds\nOutput:\n"
                             "Success. Updated the following files:\nM vault/New note.md\n",
        }
    result = replay.dispatch("mz-knowledge", "PostToolUse", fields)
    require("New note.md" in context(result, "PostToolUse"), "Missing normalization context")
    require(
        note.read_text() == "---\ntype: article\ncreated: 2025-01-02\ntags:\n  - ai-ethics\nsource:\n---\nBody\n",
        "Knowledge hook did not normalize the note",
    )
    if replay.host == "claude-code":
        fields["tool_name"] = "Edit"
    require(
        replay.dispatch("mz-knowledge", "PostToolUse", fields) == [None],
        "Knowledge hook was not idempotent",
    )
    print("PASS knowledge injects vault context and normalizes a note once")


def replay_handoff_startup(replay: Replay) -> None:
    handoff = replay.root / ".mz/handoff"
    handoff.mkdir(parents=True)
    (handoff / "replay.md").write_text(
        "---\nstatus: open\nbranch: replay\n---\n\n## Goal\nResume replay work\n"
    )
    output = replay.dispatch("mz-handoff", "SessionStart", {"source": "startup"})
    require("Resume replay work" in context(output, "SessionStart"), "Missing open handoff")
    require(replay.dispatch("mz-handoff", "Stop", {}) == [], "Dropped handoff Stop was emitted")
    print("PASS handoff startup lists an open handoff and Stop is absent")


def replay_budget(replay: Replay) -> None:
    folder = replay.root / ".mz/orchestrate"
    folder.mkdir(parents=True)
    state = folder / "budget-state.json"
    started = datetime.now(timezone.utc) - timedelta(minutes=10, seconds=15)
    state.write_text(json.dumps({"budgets": {"entries": {"replay": {
        "base_target_seconds": 720,
        "started_at_utc": started.isoformat(),
    }}}}))
    config = folder / "budget-context.json"
    config.write_text(json.dumps({
        "budget_id": "replay", "unit": "replay-unit", "state_path": str(state)
    }))
    startup = replay.dispatch("mz-base", "SessionStart", {"source": "startup"})
    require("Worker time budget active for replay-unit" in context(startup, "SessionStart"),
            "Worker budget startup did not announce the budget")
    require(json.loads(config.read_text())["owner_session_id"] == f"sess:{replay.session}",
            "Worker budget did not claim the replay session")
    fields: HookInput = {"tool_name": "Bash", "tool_use_id": "replay-budget", "tool_response": ""}
    output = replay.dispatch("mz-base", "PostToolUse", fields)
    require("warn_80" in json.loads(state.read_text())["budgets"]["entries"]["replay"]["emitted_thresholds"],
            "Worker budget PostToolUse did not consume the reminder")
    require(bool(context(output, "PostToolUse")), "Worker budget reminder context was empty")
    print("PASS worker budget announces on startup and consumes a reminder after tool use")


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "--weaft", type=Path, default=REPO / "target/debug/weaft", help="Path to the built weaft CLI"
    )
    parser.add_argument("--plugins", type=Path, default=DEFAULT_PLUGINS, help="Trusted Mozg plugin sources")
    args = parser.parse_args()
    if not args.weaft.is_file() or not os.access(args.weaft, os.X_OK):
        parser.error(f"Build weaft with cargo build -p weaft-cli or pass its path with --weaft: {args.weaft}")
    for binary in ("bash", "git", "jq", "python3", "unzip"):
        if shutil.which(binary, path=PATH) is None:
            parser.error(f"Native handlers require {binary} in {PATH}")
    with tempfile.TemporaryDirectory(prefix="weaft-hook-replay-") as temp:
        sandbox = Path(temp)
        project = sandbox / "collection"
        prepare_collection(project, args.plugins)
        for host in ("claude-code", "codex"):
            for variant, options in (
                ("directory", []),
                ("filtered", [arg for name in PLUGINS for arg in ("--plugin", name)]),
                ("zip", ["--zip"]),
            ):
                out = sandbox / f"{host}-{variant}"
                command = [
                    args.weaft.resolve(), "build", "--manifest-path", project,
                    "--out", out, "--target", host, *options,
                ]
                subprocess.run(command, cwd=project, check=True, timeout=30)
                if variant == "zip":
                    installed = sandbox / f"{host}-extracted"
                    subprocess.run(
                        ["unzip", "-q", out / f"{host}.zip", "-d", installed],
                        check=True, timeout=10,
                    )
                else:
                    installed = out / host
                packages = installed / "plugins"
                verify_packages(packages, args.plugins, filtered=variant == "filtered", host=host)
                print(f"PASS {host} {variant} package registrations, scripts, and permissions")
                replay = Replay(sandbox / f"replay-{host}-{variant}", packages, host)
                replay_memory(replay)
                if host == "claude-code":
                    replay_handoff(replay)
                    replay_session_end(replay)
                else:
                    replay_handoff_startup(replay)
                replay_budget(replay)
                replay_knowledge(replay)
                require(not any((replay.root.parent / "home").iterdir()), "Replay wrote to HOME")


if __name__ == "__main__":
    main()
