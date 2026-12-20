#!/usr/bin/env python3
"""Build and replay trusted Mozg Claude hook packages on synthetic data."""

import argparse
import json
import os
from pathlib import Path
import shutil
import subprocess
import tempfile
from typing import TypedDict


class HookInput(TypedDict, total=False):
    source: str
    tool_name: str
    tool_input: dict[str, str | list[dict[str, str]]]
    tool_response: dict[str, str]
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
PLUGINS = ("mz-memory", "mz-handoff", "mz-knowledge")
REPO = Path(__file__).resolve().parents[1]
DEFAULT_PLUGINS = REPO.parent / "mozg-pipelines-weaft/plugins"


def require(condition: bool, message: str) -> None:
    if not condition:
        raise RuntimeError(message)


class Replay:
    def __init__(self, sandbox: Path, plugins: Path) -> None:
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
            if matcher and (fields.get("tool_name") or fields.get("source")) not in matcher.split("|"):
                continue
            for hook in group["hooks"]:
                command = hook["command"]
                prefix = '"${CLAUDE_PLUGIN_ROOT}"/scripts/'
                script = command.removeprefix(prefix)
                require(
                    hook["type"] == "command"
                    and command == prefix + script
                    and script in {
                        "memory-inject.sh",
                        "memory-prompt-inject.sh",
                        "memory-capture.sh",
                        "journal-capture.sh",
                        "handoff-session.sh",
                        "handoff-stop.sh",
                        "vault-context.sh",
                        "frontmatter-normalize.sh",
                    },
                    f"Unexpected native registration in {plugin} {event}: {command}",
                )
                result = subprocess.run(
                    [package / "scripts" / script],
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
        "targets: {supported: [claude-code]}\nplugins_dir: plugins\n"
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
    (control / "plugin.yaml").write_text("description: Filter control\nversion: 0.1.0\n")
    (control / "skills/control.md").write_text(
        "---\nname: control\ndescription: Filter control\n---\nFilter control.\n"
    )


def verify_packages(packages: Path, sources: Path, filtered: bool) -> None:
    expected = set(PLUGINS)
    if not filtered:
        expected.add("unselected")
    require({path.name for path in packages.iterdir()} == expected, f"Expected {expected}, found {sorted(path.name for path in packages.iterdir())}")
    for name in PLUGINS:
        source = sources / name
        package = packages / name
        manifest = json.loads((package / ".claude-plugin/plugin.json").read_text())
        require(manifest["name"] == name, f"Wrong plugin manifest for {name}")
        relative = "hooks/hooks.json"
        require(
            json.loads((package / relative).read_text()) == json.loads((source / relative).read_text()),
            f"Native hook registrations changed for {name}",
        )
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
    result = replay.dispatch("mz-knowledge", "PostToolUse", fields)
    require("New note.md" in context(result, "PostToolUse"), "Missing normalization context")
    require(
        note.read_text() == "---\ntype: article\ncreated: 2025-01-02\ntags:\n  - ai-ethics\nsource:\n---\nBody\n",
        "Knowledge hook did not normalize the note",
    )
    fields["tool_name"] = "Edit"
    require(
        replay.dispatch("mz-knowledge", "PostToolUse", fields) == [None],
        "Knowledge hook was not idempotent",
    )
    print("PASS knowledge injects vault context and normalizes a note once")


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "--weaft", type=Path, default=REPO / "target/debug/weaft", help="Path to the built weaft CLI"
    )
    parser.add_argument("--plugins", type=Path, default=DEFAULT_PLUGINS, help="Trusted Mozg plugin sources")
    args = parser.parse_args()
    if not args.weaft.is_file() or not os.access(args.weaft, os.X_OK):
        parser.error(f"Build weaft with cargo build -p weaft-cli or pass its path with --weaft: {args.weaft}")
    for binary in ("bash", "git", "jq", "unzip"):
        if shutil.which(binary, path=PATH) is None:
            parser.error(f"Native handlers require {binary} in {PATH}")
    with tempfile.TemporaryDirectory(prefix="weaft-hook-replay-") as temp:
        sandbox = Path(temp)
        project = sandbox / "collection"
        prepare_collection(project, args.plugins)
        for variant, options in (
            ("directory", []),
            ("filtered", [arg for name in PLUGINS for arg in ("--plugin", name)]),
            ("zip", ["--zip"]),
        ):
            out = sandbox / variant
            command = [
                args.weaft.resolve(), "build", "--manifest-path", project,
                "--out", out, "--target", "claude-code", *options,
            ]
            subprocess.run(command, cwd=project, check=True, timeout=30)
            if variant == "zip":
                installed = sandbox / "extracted"
                subprocess.run(
                    ["unzip", "-q", out / "claude-code.zip", "-d", installed],
                    check=True, timeout=10,
                )
            else:
                installed = out / "claude-code"
            packages = installed / "plugins"
            verify_packages(packages, args.plugins, filtered=variant == "filtered")
            print(f"PASS {variant} package registrations, scripts, and permissions")
            replay = Replay(sandbox / f"replay-{variant}", packages)
            replay_memory(replay)
            replay_handoff(replay)
            replay_session_end(replay)
            replay_knowledge(replay)
            require(not any((replay.root.parent / "home").iterdir()), "Replay wrote to HOME")


if __name__ == "__main__":
    main()
