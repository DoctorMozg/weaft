# Quickstart

## Scaffold

```bash
weaft init my-project
cd my-project
```

This creates `weaft.yaml`, a `skills/hello.md`, an `agents/reviewer.md`, and a
`fragments/footer.md.j2`. Pass `--target claude-code --target cursor` to prefill the
supported targets, or `--minimal` for just a manifest and one skill.

## Build

```bash
weaft build --manifest-path .
```

Output lands under `dist/<target-id>/`:

```text
dist/
├── claude-code/
│   ├── skills/hello/SKILL.md
│   └── agents/reviewer.md
├── cursor/
│   ├── rules/hello.mdc
│   └── agents/reviewer.md
└── agents-md/
    └── AGENTS.md
```

## Inspect without writing

```bash
weaft preview --target cursor --manifest-path .
weaft tokens  --manifest-path .
weaft lint    --manifest-path .
weaft targets
```

`weaft lint` checks your `weaft.yaml` source project. Install the standalone
`weaft-lint` from the root of your weaft checkout with
`cargo install --path crates/weaft-lint`. To check the generated Claude Code files,
run these commands from your scaffolded project:

```bash
weaft build --manifest-path . --target claude-code
weaft-lint --emitted claude-code dist/claude-code
```

Run `weaft-lint` without `--emitted` in a repository with installed host-native files
such as `AGENTS.md` or Claude Code skills. See [Lint rules](./lint-rules.md).

## Try the bundled example

From the root of a weaft source checkout, run:

```bash
weaft build --manifest-path examples/quickstart
diff dist/claude-code/skills/safe-deleter/SKILL.md dist/cursor/rules/safe-deleter.mdc
diff dist/claude-code/agents/code-reviewer.md      dist/cursor/agents/code-reviewer.md
```

Both diffs show capability-aware differences from a single source — see
[Subagents](./subagents.md) for the subagent case.
