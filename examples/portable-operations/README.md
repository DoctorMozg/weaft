# Portable ticket triage

Build the same support workflow for all seven targets.

```sh
weaft build --manifest-path examples/portable-operations --out /tmp/weaft-triage
weaft build --manifest-path examples/portable-operations --out /tmp/weaft-triage-t3 --param t3=true
```

The default build delegates the assessment to the bundled advisor on Claude Code,
Codex, and Antigravity. The skill uses the inline assessment when delegation or
the role is unavailable. The compiled skill instructs the agent to stop on a
decline, cancellation, ambiguous answer, or silence.

The T3 variant selects a project-authored route on those three hosts when the
advisor is eligible. It asks the agent to discover the separately installed
launcher and verify that it can run a fresh, read-only task and return a complete
result. If the launch cannot meet those requirements, the workflow stops.
The remaining four targets keep the default path.

The CLI tests inspect compiled files, approval instructions, fallback
diagnostics, and reproducibility. Running the workflow requires a compatible
host and, for the T3 route, a compatible launcher.
