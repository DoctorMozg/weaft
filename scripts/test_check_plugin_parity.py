"""Run with a built weaft: python3 scripts/test_check_plugin_parity.py target/debug/weaft."""

import json
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path
from typing import ClassVar, TypedDict, cast

CHECKER = Path(__file__).with_name("check-plugin-parity.py")


class RequirementResult(TypedDict):
    component: str
    status: str
    problems: list[str]


class VerificationResult(TypedDict):
    scope: str


class RunResult(TypedDict):
    build_exit: int
    output_bytes: int
    diagnostic_counts: dict[str, int]
    problems: list[str]
    requirements: list[RequirementResult]
    verification: list[VerificationResult]


class ParityTest(unittest.TestCase):
    weaft: ClassVar[Path]

    def setUp(self) -> None:
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.scratch = Path(temp.name)
        self.output = self.scratch / "build/claude-code"
        self.package = self.output / "plugins/demo"
        self.write(
            "project/weaft.yaml",
            "name: demo-market\nversion: 0.1.0\nplugins_dir: plugins\n"
            "marketplace:\n  name: demo-market\n  owner:\n    name: Fixture\n",
        )
        self.write("project/plugins/demo/plugin.yaml", "description: Demo plugin.\nversion: 0.1.0\n")
        skill = "---\nname: sample\ndescription: Sample skill.\n---\nRead ../../scripts/helper.txt.\n"
        self.write("project/plugins/demo/skills/sample/SKILL.md", skill)
        build = subprocess.run(
            [self.weaft, "build", "--target", "claude-code", "--manifest-path", "project",
             "--out", "build"],
            cwd=self.scratch, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, check=False,
        )
        self.assertEqual(build.returncode, 0, build.stdout.decode())
        (self.scratch / "build.log").write_bytes(build.stdout)
        self.assertTrue((self.package / "skills/sample/SKILL.md").is_file())
        for path, content in {
            "commands/ping.md": "---\ndescription: Ping.\n---\nPong.\n",
            "settings.json": '{"agent":"sample"}\n',
            ".claude-plugin/plugin.json": '{"name":"demo","hooks":"./hooks/custom.json"}\n',
            "scripts/helper.txt": "inert helper\n",
            "hooks/custom.json": '{"hooks":{}}\n',
        }.items():
            self.write(f"source/{path}", content)
        prefix = "plugins/demo/"
        self.hook = {"component": "hook", "source": ".claude-plugin/plugin.json",
                     "destination": prefix + ".claude-plugin/plugin.json"}
        self.discovery = {"component": "hook-discovery", "source": "hooks/custom.json",
                          "destination": prefix + "hooks/custom.json"}
        self.run_key = {"plugin": "demo", "target": "claude-code", "revision": "fixture-v1"}
        self.run_manifest = {
            **self.run_key, "source_root": "source", "output_root": "build/claude-code",
            "package_root": "plugins/demo", "build_exit": build.returncode, "diagnostics": "build.log",
            "required": [
                {"component": "command", "source": "commands/ping.md",
                 "destination": prefix + "commands/ping.md"},
                {"component": "settings", "source": "settings.json",
                 "destination": prefix + "settings.json", "bytes": True},
                {**self.hook, "json": [{"pointer": "/hooks", "equals": "./hooks/custom.json"}]},
                {"component": "hook-helper", "source": "scripts/helper.txt",
                 "destination": prefix + "scripts/helper.txt", "bytes": True,
                 "references": [{"base": prefix + "skills/sample", "path": "../../scripts/helper.txt",
                                 "destination": prefix + "scripts/helper.txt"}]},
                {**self.discovery, "discovery": ["installed-inert"]},
            ],
        }

    def write(self, relative: str, text: str) -> None:
        path = self.scratch / relative
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(text, encoding="utf-8")

    def compare(self, status: int, deviations: list[dict[str, str]] | None = None) -> RunResult:
        manifest = {"runs": [self.run_manifest], "deviations": deviations or []}
        self.write("manifest.json", json.dumps(manifest))
        check = subprocess.run(
            [sys.executable, CHECKER, "manifest.json", "--report", "report.json"],
            cwd=self.scratch, capture_output=True, text=True, check=False,
        )
        self.assertEqual(check.returncode, status, check.stdout + check.stderr)
        self.assertIn("demo / claude-code @ fixture-v1", check.stdout)
        return cast(RunResult, json.loads((self.scratch / "report.json").read_text())["runs"][0])

    def complete_output(self) -> None:
        for rel in ("commands/ping.md", "settings.json", ".claude-plugin/plugin.json",
                    "scripts/helper.txt", "hooks/custom.json"):
            self.write(f"build/claude-code/plugins/demo/{rel}", (self.scratch / "source" / rel).read_text())

    def test_successful_build_missing_required_components(self) -> None:
        report = self.compare(1)
        self.assertEqual(report["build_exit"], 0)
        self.assertGreater(report["output_bytes"], 0)
        results = {row["component"]: row for row in report["requirements"]}
        for component, message in {
            "command": "destination file missing",
            "settings": "destination file missing",
            "hook": "JSON pointer /hooks is missing",
            "hook-helper": "reference ../../scripts/helper.txt",
            "hook-discovery": "missing installed-inert discovery evidence",
        }.items():
            with self.subTest(component=component):
                self.assertEqual(results[component]["status"], "fail")
                self.assertIn(message, "\n".join(results[component]["problems"]))

    def test_discovery_requires_the_requested_scope(self) -> None:
        self.complete_output()
        self.write("observation.log", "Fixture observation of registered hooks.\n")
        observation = {"scope": "static-validator", "tool": "fixture", "version": "1",
                       "exit": 0, "evidence": "observation.log", "observed": [self.discovery]}
        self.run_manifest["verification"] = [observation]
        self.assertEqual(self.compare(1)["verification"][0]["scope"], "static-validator")
        observation["scope"] = "installed-inert"
        self.assertEqual(self.compare(0)["verification"][0]["scope"], "installed-inert")
        self.write("build/claude-code/plugins/demo/.claude-plugin/plugin.json",
                   '{"hooks":"./hooks/wrong.json"}\n')
        self.assertIn("JSON pointer /hooks differs from expected",
                      self.compare(1)["requirements"][2]["problems"])

    def test_deviation_is_specific_and_diagnostic_and_byte_losses_fail(self) -> None:
        self.complete_output()
        self.write("build/claude-code/plugins/demo/settings.json", "{}\n")
        self.write("build.log", "warning [WLC019]: fixture guard\n")
        self.run_manifest["blocked_diagnostics"] = ["WLC019"]
        deviation = {**self.run_key, **self.discovery, "reason": "Inert installed trial pending"}
        stale = {**deviation, "revision": "fixture-v0"}
        self.assertEqual(self.compare(1, [stale])["requirements"][-1]["status"], "fail")
        report = self.compare(1, [deviation])
        self.assertEqual(report["requirements"][-1]["status"], "deviation")
        self.assertIn("bytes differ", report["requirements"][1]["problems"])
        self.assertEqual(report["diagnostic_counts"], {"WLC019": 1})
        self.assertIn("blocked diagnostic WLC019", report["problems"])


if __name__ == "__main__":
    ParityTest.weaft = Path(sys.argv.pop(1)).resolve()
    unittest.main()
