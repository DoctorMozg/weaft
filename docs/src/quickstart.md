# Quickstart

## Scaffold

```bash
weaft init my-project
cd my-project
```

This creates `weaft.yaml`, `skills/hello.md`, `agents/reviewer.md`, and
`fragments/footer.md.j2`. Claude Code and Cursor are the default targets. Use
`--target` to choose the supported hosts or `--minimal` for just a manifest and one skill.
See [Targets](./targets/index.md) for what each host receives.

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
└── cursor/
    ├── rules/hello.mdc
    └── agents/reviewer.md
```

## Inspect without writing

```bash
weaft preview --target cursor --manifest-path .
weaft tokens  --manifest-path .
weaft lint    --manifest-path .
weaft targets
```

The [command reference](./reference/cli.md) lists every option and exit code.

`weaft lint` checks your `weaft.yaml` source project. Install the standalone
`weaft-lint` from the root of your weaft checkout with
`cargo install --path crates/weaft-lint`. To check the Claude Code files from the
build above, run this from your scaffolded project:

```bash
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

## Migrate an existing port

Use fresh output and pin the compiler and source together. The
[port migration guide](./port-migration.md) covers directory and ZIP checks,
conditional files, Codex package layout and installed rollback. To start from an
existing Claude plugin, follow the [Claude import example](https://github.com/DoctorMozg/weaft/blob/master/examples/README.md#import-a-claude-plugin).
