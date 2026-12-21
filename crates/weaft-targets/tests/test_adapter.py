import json
import shutil
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

TARGETS = Path(__file__).resolve().parents[1]
ADAPTER = TARGETS / "src/portable_hooks/adapter.py"
FIXTURES = TARGETS / "tests/fixtures/portable_hook"


class AdapterTests(unittest.TestCase):
    def setUp(self) -> None:
        temporary = tempfile.TemporaryDirectory()
        self.addCleanup(temporary.cleanup)
        self.root = Path(temporary.name)
        self.scripts = self.root / "plugin/scripts"
        self.scripts.mkdir(parents=True)
        self.adapter = self.scripts / "weaft-adapter.py"
        if ADAPTER.exists():
            shutil.copyfile(ADAPTER, self.adapter)
        self.cwd = self.root / "workspace"
        shutil.copytree(FIXTURES / "workspace", self.cwd)
        self.event = json.loads((FIXTURES / "codex-0.177.4.json").read_text())
        self.event["cwd"] = str(self.cwd)
        self.script = self.scripts / "hook.sh"
        self.handler("""
import os
payload = json.load(sys.stdin)
context = payload.get("tool_input", {}).get("file_path") or {
    "payload": payload, "project": os.environ["CLAUDE_PROJECT_DIR"],
    "plugin": os.environ["CLAUDE_PLUGIN_ROOT"], "session": os.environ["CLAUDE_CODE_SESSION_ID"],
}
print(json.dumps({"hookSpecificOutput": {
    "hookEventName": payload["hook_event_name"],
    "additionalContext": str(context) if isinstance(context, str) else json.dumps(context),
}}))
""")

    def handler(self, source: str) -> None:
        self.script.write_text("#!/usr/bin/env python3\nimport json, sys\n" + source)
        self.script.chmod(0o755)

    def invoke(
        self,
        matcher: str = "Edit|Write",
        host: str = "codex",
        event: str | None = None,
        script: str = "scripts/hook.sh",
        timeout: int = 3,
    ) -> subprocess.CompletedProcess[str]:
        return subprocess.run(
            [sys.executable, self.adapter, host, event or self.event["hook_event_name"],
             matcher, script, str(timeout)], input=json.dumps(self.event),
            text=True, capture_output=True, timeout=5,
        )

    def context(self, result: subprocess.CompletedProcess[str]) -> str:
        self.assertEqual(result.returncode, 0, result.stderr)
        context: str = json.loads(result.stdout)["hookSpecificOutput"]["additionalContext"]
        return context

    def test_recorded_move_and_added_path_in_patch_order(self) -> None:
        self.assertEqual(self.context(self.invoke()), f"{self.cwd}/a.md\n\n{self.cwd}/b.MD")

    def test_dedup_exclude_deletions_non_markdown_and_external_paths(self) -> None:
        (self.root / "outside.md").touch()
        (self.cwd / "alias.md").symlink_to(self.cwd / "a.md")
        (self.cwd / "outside.md").symlink_to(self.root / "outside.md")
        edits = ["a.md", "./a.md", "alias.md", "notes.txt", "../outside.md", "outside.md"]
        self.event["tool_input"]["command"] = (
            "*** Begin Patch\n" + "".join(f"*** Update File: {name}\n@@\n-old\n+new\n" for name in edits)
            + "*** Delete File: c.md\n*** End Patch"
        )
        self.event["tool_response"] = (
            self.event["tool_response"].split("A b.MD")[0]
            + "D c.md\n" + "".join(f"M {name}\n" for name in reversed(edits))
        )
        self.assertEqual(self.context(self.invoke()), f"{self.cwd}/a.md")

    def test_ambiguous_result_refuses_to_run(self) -> None:
        self.event["tool_response"] = self.event["tool_response"].replace("A b.MD", "A c.md")
        result = self.invoke()
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("response", result.stderr)
        self.assertEqual(result.stdout, "")

    def test_patch_resolves_only_final_destinations(self) -> None:
        (self.cwd / "a.md").unlink()
        self.event["tool_input"]["command"] = (
            "*** Begin Patch\n"
            "*** Update File: a.md\n@@\n-first\n+second\n"
            "*** Update File: ./a.md\n*** Move to: b.MD\n@@\n-second\n+third\n"
            "*** Add File: temporary.md\n+temporary\n"
            "*** Delete File: temporary.md\n"
            "*** Update File: c.md\n@@\n-before\n+after\n"
            "*** End Patch"
        )
        self.event["tool_response"] = (
            self.event["tool_response"].split("A b.MD")[0]
            + "A temporary.md\nD temporary.md\nM a.md\nM b.MD\nM c.md\n"
        )
        self.assertEqual(self.context(self.invoke()), f"{self.cwd}/b.MD\n\n{self.cwd}/c.md")

    def test_update_hunk_accepts_empty_context_lines(self) -> None:
        command = self.event["tool_input"]["command"]
        self.event["tool_input"]["command"] = command.replace("@@\n-Added", "@@\n\n-Added")
        self.assertEqual(self.context(self.invoke()), f"{self.cwd}/a.md\n\n{self.cwd}/b.MD")

    def test_failed_patch_is_noop(self) -> None:
        self.event["tool_response"] = "Exit code: 1\nWall time: 0.2 seconds\nOutput:\nfailure"
        result = self.invoke()
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(result.stdout, "")

    def test_rejects_script_traversal_symlink_escape_and_recursion(self) -> None:
        escape = self.scripts / "escape.sh"
        escape.symlink_to(self.cwd / "a.md")
        for path in ("scripts/../scripts/hook.sh", "scripts/escape.sh", "scripts/weaft-adapter.py"):
            with self.subTest(path=path):
                result = self.invoke(script=path)
                self.assertNotEqual(result.returncode, 0)
                self.assertIn("script", result.stderr)

    def test_handler_cannot_launch_another_adapter(self) -> None:
        self.handler("""
import os
import subprocess
from pathlib import Path
adapter = Path(os.environ["CLAUDE_PLUGIN_ROOT"]) / "scripts/weaft-adapter.py"
result = subprocess.run(
    [sys.executable, adapter, "codex", "PostToolUse", "*", "scripts/hook.sh", "3"],
    input=sys.stdin.read(), text=True,
)
sys.exit(result.returncode)
""")
        result = self.invoke(matcher="*")
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("recursive plugin script invocation", result.stderr)

    def test_reports_handler_failure_without_losing_successive_context(self) -> None:
        self.handler("""
path = json.load(sys.stdin)["tool_input"]["file_path"]
if path.endswith("a.md"):
    print("handler failed", file=sys.stderr)
    sys.exit(2)
print(json.dumps({"hookSpecificOutput": {"hookEventName": "PostToolUse", "additionalContext": path}}))
""")
        result = self.invoke()
        self.assertEqual(result.returncode, 1)
        context = json.loads(result.stdout)["hookSpecificOutput"]["additionalContext"]
        self.assertEqual(context, f"{self.cwd}/b.MD")
        self.assertIn("handler failed", result.stderr)

    def test_timeout(self) -> None:
        self.handler("import time; time.sleep(20)\n")
        result = self.invoke(timeout=1)
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("timed out", result.stderr)

    def test_session_filters_and_omits_missing_transcript(self) -> None:
        self.event.update(hook_event_name="SessionStart", source="startup")
        context = json.loads(self.context(self.invoke(matcher="startup|clear|compact")))
        self.assertEqual(context["payload"]["source"], "startup")
        self.assertNotIn("transcript_path", context["payload"])
        self.assertEqual(context["project"], str(self.cwd))
        self.assertEqual(context["plugin"], str(self.scripts.parent))
        self.assertEqual(context["session"], self.event["session_id"])
        self.event["source"] = "resume"
        result = self.invoke(matcher="startup|clear|compact")
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(result.stdout, "")

    def test_prompt_and_generic_post_tool_inputs(self) -> None:
        self.event.update(hook_event_name="UserPromptSubmit", prompt="My actual prompt")
        payload = json.loads(self.context(self.invoke(matcher="")))["payload"]
        self.assertEqual(payload["prompt"], "My actual prompt")
        self.assertNotIn("tool_response", payload)
        self.event["hook_event_name"] = "PostToolUse"
        payload = json.loads(self.context(self.invoke(matcher="*")))["payload"]
        self.assertEqual(payload["tool_input"], self.event["tool_input"])
        self.assertEqual(payload["tool_response"], self.event["tool_response"])

    def test_unverified_routes_are_rejected(self) -> None:
        for host, event, matcher in (
            ("antigravity", "UserPromptSubmit", ""),
            ("codex", "SessionEnd", ""),
            ("codex", "Stop", ""),
            ("codex", "PostToolUse", "AskUserQuestion"),
        ):
            with self.subTest(host=host, event=event, matcher=matcher):
                result = self.invoke(host=host, event=event, matcher=matcher)
                self.assertNotEqual(result.returncode, 0)
                self.assertIn("unsupported", result.stderr)

    def test_antigravity_new_session_candidate_translates_context(self) -> None:
        self.event = {
            "hookEventName": "SessionStart",
            "conversationId": "local-agy-session",
            "cwd": str(self.cwd),
            "workspacePaths": [str(self.cwd)],
        }
        result = self.invoke(host="antigravity", event="SessionStart", matcher="startup|clear|compact")
        self.assertEqual(result.returncode, 0, result.stderr)
        context = json.loads(result.stdout)["injectSteps"][0]["systemMessage"]["systemMessage"]
        payload = json.loads(context)["payload"]
        self.assertEqual(payload["source"], "startup")
        self.assertEqual(payload["session_id"], "local-agy-session")

    def test_antigravity_appends_context_to_the_current_tool_result(self) -> None:
        for matcher, tool, current in [
            ("Write", "write_file", ""),
            ("Edit", "edit_file", "Edited ✓\n\nEarlier hook\n"),
        ]:
            with self.subTest(tool=tool):
                self.event = {
                    "hookEventName": "PostToolUse",
                    "conversationId": "local-agy-session",
                    "cwd": str(self.cwd),
                    "toolCall": {"name": tool, "id": "call", "args": {"Path": "a.md"}},
                    "result": current,
                }
                result = self.invoke(host="antigravity", matcher=matcher, event="PostToolUse")
                self.assertEqual(result.returncode, 0, result.stderr)
                prefix = current + "\n\n" if current else ""
                self.assertEqual(json.loads(result.stdout), {
                    "overwriteResult": prefix + str(self.cwd / "a.md"),
                })

    def test_antigravity_edit_candidate_success_and_failure(self) -> None:
        self.handler("""
from pathlib import Path
path = Path(json.load(sys.stdin)["tool_input"]["file_path"])
path.write_text("normalized")
""")
        self.event = {
            "hookEventName": "PostToolUse",
            "conversationId": "local-agy-session",
            "cwd": str(self.cwd),
            "workspacePaths": [str(self.cwd)],
            "toolCall": {"name": "edit_file", "id": "test-edit", "args": {"Path": "a.md"}},
            "result": "tool output",
            "error": "edit failed",
        }
        result = self.invoke(host="antigravity", event="PostToolUse", matcher="Edit")
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(json.loads(result.stdout), {})
        self.assertNotEqual((self.cwd / "a.md").read_text(), "normalized")
        self.event["error"] = ""
        self.event["result"] = None
        result = self.invoke(host="antigravity", event="PostToolUse", matcher="Edit")
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("outcome", result.stderr)
        self.assertNotEqual((self.cwd / "a.md").read_text(), "normalized")
        self.event["result"] = "tool output"
        result = self.invoke(host="antigravity", event="PostToolUse", matcher="Edit")
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(json.loads(result.stdout), {})
        self.assertEqual((self.cwd / "a.md").read_text(), "normalized")


if __name__ == "__main__":
    unittest.main()
