"""Translate supported native command hooks into the Claude command hook protocol."""

import json
import math
import os
import re
import signal
import subprocess
import sys
import time
from collections import Counter
from pathlib import Path
from typing import NamedTuple, TypedDict, cast


class HookInput(TypedDict, total=False):
    hook_event_name: str
    session_id: str
    cwd: str
    transcript_path: str
    source: str
    prompt: str
    tool_name: str
    tool_use_id: str
    tool_input: object
    tool_response: object


class PatchEdit(NamedTuple):
    action: str
    path: str
    moved_from: str | None = None


def object_input(value: object, field: str) -> dict[str, object]:
    if not isinstance(value, dict):
        raise ValueError(f"{field} must be a JSON object")
    return value


def required_text(value: object, field: str) -> str:
    if not isinstance(value, str) or not value.strip() or "\0" in value:
        raise ValueError(f"{field} must be nonempty text")
    return value


def handler_path(adapter: Path, relative: str) -> Path:
    parts = relative.split("/")
    if len(parts) < 2 or parts[0] != "scripts" or any(part in {"", ".", ".."} for part in parts):
        raise ValueError("script path must be relative to the plugin scripts directory")
    scripts = adapter.parent
    handler = scripts.parent.joinpath(*parts).resolve()
    if scripts not in handler.parents or not handler.is_file() or handler.samefile(adapter):
        raise ValueError(f"invalid plugin script: {relative!r}")
    return handler


def patch_edits(command: str) -> list[PatchEdit]:
    lines = command.splitlines()
    if lines[0] != "*** Begin Patch" or lines[-1] != "*** End Patch":
        raise ValueError("invalid apply_patch markers")
    edits: list[PatchEdit] = []
    can_move = False
    for line in lines[1:-1]:
        header = re.fullmatch(r"\*\*\* (Add File|Update File|Delete File|Move to): (.*)", line)
        if header:
            kind, path = header.groups()
            required_text(path, "patch path")
            if kind == "Move to":
                if not can_move:
                    raise ValueError("unexpected apply_patch move")
                edits[-1] = PatchEdit("M", path, moved_from=edits[-1].path)
            else:
                edits.append(PatchEdit(kind[0] if kind != "Update File" else "M", path))
            can_move = kind == "Update File"
            continue
        can_move = False
        action = edits[-1].action if edits else ""
        if action == "A" and line.startswith("+"):
            continue
        if action == "M" and (
            line.startswith(("+", "-", " ", "@@ ")) or line in {"", "@@", "*** End of File"}
        ):
            continue
        raise ValueError("unexpected apply_patch line")
    if not edits:
        raise ValueError("empty apply_patch edit list")
    return edits


def patch_destinations(native: dict[str, object], cwd: Path) -> list[Path]:
    if native.get("tool_target_is_remote") is not False:
        raise ValueError("apply_patch requires evidence of a local tool target")
    tool = object_input(native.get("tool_input"), "tool_input")
    command = required_text(tool.get("command"), "tool_input.command")
    response = required_text(native.get("tool_response"), "tool_response").splitlines()
    if re.fullmatch(r"Exit code: [1-9][0-9]*", response[0]):
        return []
    if len(response) < 4 or response[0] != "Exit code: 0" or response[2:4] != [
        "Output:", "Success. Updated the following files:"
    ]:
        raise ValueError("unrecognized apply_patch response")
    wall_time = re.fullmatch(r"Wall time: (.+) seconds", response[1])
    seconds = float(wall_time[1]) if wall_time else math.nan
    if not math.isfinite(seconds) or seconds < 0:
        raise ValueError("invalid wall time in apply_patch response")
    edits = patch_edits(command)
    if Counter(response[4:]) != Counter(f"{edit.action} {edit.path}" for edit in edits):
        raise ValueError("apply_patch response does not match the patch edits")

    # Intermediate paths can disappear before the hook sees the completed patch.
    surviving: dict[Path, str] = {}
    for edit in edits:
        if edit.moved_from is not None:
            surviving.pop(Path(os.path.normpath(cwd / edit.moved_from)), None)
        location = Path(os.path.normpath(cwd / edit.path))
        if edit.action == "D":
            surviving.pop(location, None)
        else:
            surviving.setdefault(location, edit.path)

    destinations: dict[Path, None] = {}
    for path in surviving.values():
        resolved = markdown_destination(cwd, path)
        if resolved is not None:
            destinations[resolved] = None
    return list(destinations)


def markdown_destination(cwd: Path, path: str) -> Path | None:
    candidate = cwd / path
    lexical = Path(os.path.normpath(candidate))
    if cwd not in lexical.parents or candidate.suffix.lower() != ".md":
        return None
    resolved = candidate.resolve()
    if cwd not in resolved.parents or resolved.suffix.lower() != ".md":
        return None
    if not resolved.is_file():
        raise ValueError(f"edited Markdown path does not resolve to a file: {path!r}")
    return resolved


def session_sources(matcher: str) -> set[str]:
    allowed = {"startup", "clear", "compact", "resume", "fork"}
    if matcher in {"", "*"}:
        return allowed
    selected = set(matcher.split("|"))
    if selected <= allowed:
        return selected
    raise ValueError(f"unsupported SessionStart matcher {matcher!r}")


def common_input(host: str, event: str, native: dict[str, object]) -> HookInput:
    codex = host == "codex"
    if native.get("hook_event_name" if codex else "hookEventName") != event:
        raise ValueError(f"expected {host} {event} input")
    session_field = "session_id" if codex else "conversationId"
    session = required_text(native.get(session_field), session_field)
    cwd = Path(required_text(native.get("cwd"), "cwd"))
    if not cwd.is_absolute() or not cwd.is_dir():
        raise ValueError("cwd must be an absolute directory")
    cwd = cwd.resolve()
    payload: HookInput = {"hook_event_name": event, "session_id": session, "cwd": str(cwd)}
    transcript = native.get("transcript_path" if codex else "transcriptPath")
    if isinstance(transcript, str) and transcript and "\0" not in transcript:
        path = cwd / transcript
        if path.is_file():
            payload["transcript_path"] = str(path)
    return payload


def codex_inputs(event: str, matcher: str, native: dict[str, object]) -> list[HookInput]:
    payload = common_input("codex", event, native)
    if event == "SessionStart":
        source = required_text(native.get("source"), "source")
        if source not in session_sources(matcher):
            return []
        payload["source"] = source
        return [payload]
    if event == "UserPromptSubmit" and matcher in {"", "*"}:
        prompt = native.get("prompt")
        if not isinstance(prompt, str):
            raise ValueError("prompt must be text")
        payload["prompt"] = prompt
        return [payload]
    if event == "PostToolUse":
        tool = required_text(native.get("tool_name"), "tool_name")
        payload["tool_name"] = tool
        payload["tool_use_id"] = required_text(native.get("tool_use_id"), "tool_use_id")
        payload["tool_input"] = native.get("tool_input")
        payload["tool_response"] = native.get("tool_response")
        if matcher in {"", "*"}:
            return [payload]
        if set(matcher.split("|")) <= {"Edit", "Write", "apply_patch"}:
            if tool != "apply_patch":
                return []
            edits: list[HookInput] = []
            for path in patch_destinations(native, Path(payload["cwd"])):
                edit = payload.copy()
                edit["tool_input"] = {"file_path": str(path)}
                edits.append(edit)
            return edits
    raise ValueError(f"unsupported Codex route {event} {matcher!r}")


def antigravity_inputs(event: str, matcher: str, native: dict[str, object]) -> list[HookInput]:
    # Candidate payload contract from Antigravity's native hooks documentation.
    payload = common_input("antigravity", event, native)
    if event == "SessionStart":
        if "startup" not in session_sources(matcher):
            raise ValueError(f"unsupported Antigravity SessionStart matcher {matcher!r}")
        payload["source"] = "startup"
        return [payload]
    selected = set(matcher.split("|"))
    tools = {"Edit": "edit_file", "Write": "write_file"}
    if event != "PostToolUse" or not selected <= tools.keys():
        raise ValueError(f"unsupported Antigravity route {event} {matcher!r}")
    call = object_input(native.get("toolCall"), "toolCall")
    tool = required_text(call.get("name"), "toolCall.name")
    if tool not in {tools[name] for name in selected}:
        return []
    result = native.get("result")
    error = native.get("error", "")
    if not isinstance(result, str) or not isinstance(error, str):
        raise ValueError("Antigravity tool outcome requires text result and optional text error")
    if error:
        return []
    args = object_input(call.get("args"), "toolCall.args")
    path = markdown_destination(Path(payload["cwd"]), required_text(args.get("Path"), "toolCall.args.Path"))
    if path is None:
        return []
    payload["tool_name"] = tool
    payload["tool_use_id"] = required_text(call.get("id"), "toolCall.id")
    payload["tool_input"] = {"file_path": str(path)}
    payload["tool_response"] = result
    return [payload]


def run_handler(handler: Path, plugin: Path, payload: HookInput, timeout: float) -> str:
    if timeout <= 0:
        raise ValueError("timed out before starting handler")
    env = os.environ | {
        "CLAUDE_PROJECT_DIR": payload["cwd"],
        "CLAUDE_PLUGIN_ROOT": str(plugin),
        "CLAUDE_CODE_SESSION_ID": payload["session_id"],
        "WEAFT_HOOK_ACTIVE": "1",
    }
    with subprocess.Popen(
        [handler], cwd=payload["cwd"], env=env, stdin=subprocess.PIPE,
        stdout=subprocess.PIPE, text=True, encoding="utf-8", start_new_session=True,
    ) as process:
        try:
            stdout, _ = process.communicate(json.dumps(payload), timeout=timeout)
        except subprocess.TimeoutExpired:
            try:
                os.killpg(process.pid, signal.SIGKILL)
            except ProcessLookupError:
                pass
            process.communicate()
            raise ValueError("handler timed out") from None
        if process.returncode:
            raise ValueError(f"handler exited with status {process.returncode}")
    if not stdout.strip():
        return ""
    output = object_input(json.loads(stdout), "handler output")
    if not output:
        return ""
    if set(output) != {"hookSpecificOutput"}:
        raise ValueError("unsupported handler output fields")
    specific = object_input(output["hookSpecificOutput"], "hookSpecificOutput")
    if set(specific) != {"hookEventName", "additionalContext"}:
        raise ValueError("unsupported hookSpecificOutput fields")
    context = specific["additionalContext"]
    if specific["hookEventName"] != payload["hook_event_name"] or not isinstance(context, str):
        raise ValueError("handler output requires matching event and text additionalContext")
    return context


def main() -> int:
    if os.environ.get("WEAFT_HOOK_ACTIVE") == "1":
        raise ValueError("recursive plugin script invocation")
    if len(sys.argv) != 6:
        raise ValueError("expected host, event, matcher, script path and timeout seconds")
    host, event, matcher, relative_script, seconds = sys.argv[1:]
    input_builders = {"codex": codex_inputs, "antigravity": antigravity_inputs}
    events = {
        "codex": {"PostToolUse", "SessionStart", "UserPromptSubmit"},
        "antigravity": {"PostToolUse", "SessionStart"},
    }
    if event not in events.get(host, set()):
        raise ValueError(f"unsupported route {host} {event}")
    timeout = int(seconds)
    if timeout <= 0:
        raise ValueError("timeout must be a positive number of seconds")
    deadline = time.monotonic() + timeout
    adapter = Path(__file__).resolve()
    handler = handler_path(adapter, relative_script)
    native = object_input(json.load(sys.stdin), "hook input")
    payloads = input_builders[host](event, matcher, native)
    contexts: list[str] = []
    failures = False
    for payload in payloads:
        try:
            context = run_handler(handler, adapter.parent.parent, payload, deadline - time.monotonic())
            if context:
                contexts.append(context)
        except (OSError, ValueError) as error:
            print(f"weaft hook {relative_script}: {error}", file=sys.stderr)
            failures = True
    if host == "antigravity":
        if contexts and event == "SessionStart":
            print(json.dumps({"injectSteps": [
                {"systemMessage": {"systemMessage": context}} for context in contexts
            ]}))
        elif contexts:
            # The incoming result may already include changes from earlier hooks.
            current = cast(str, native["result"])
            parts = [current, *contexts] if current else contexts
            print(json.dumps({"overwriteResult": "\n\n".join(parts)}))
        elif not failures:
            print("{}")
    elif contexts:
        print(json.dumps({"hookSpecificOutput": {
            "hookEventName": event,
            "additionalContext": "\n\n".join(contexts),
        }}))
    return int(failures)


if __name__ == "__main__":
    try:
        sys.exit(main())
    except (OSError, ValueError, RuntimeError) as error:
        print(f"weaft hook: {error}", file=sys.stderr)
        sys.exit(1)
