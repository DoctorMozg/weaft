# Introduction

**weaft** is a capability-aware compiler for coding-agent configuration. You maintain one
source project of skills, subagents and instructions. weaft compiles it into host-specific
files for seven targets: Claude Code, Cursor, generic `AGENTS.md`, OpenCode, Codex,
Antigravity and Pi. It adapts each artifact to what the target host can actually do.

The core idea is the **capability matrix**: each host's traits are exposed to your
Jinja2 templates as `{{ host.* }}`, so one source produces *meaningfully different*
output per target — different instructions and different frontmatter, not just a renamed
file.

## Why a compiler?

Maintaining the "same" skill by hand for several hosts means several files that drift apart.
weaft makes the source single and the differences declarative: you branch on
capabilities (`{% if host.permission_model == "explicit" %}`) instead of forking files.

## What's in a project

```text
my-project/
├── weaft.yaml      # project info, supported targets, parameters
├── skills/         # *.md or <name>/SKILL.md with companion files
├── agents/         # *.md — subagents
├── instructions/   # *.md — project-wide instructions
├── hooks/          # hook sources, packaged with plugins
├── fragments/      # *.md.j2 — shared partials
└── assets/         # optional files shared across emitted skill directories
```

A directory skill can keep references, scripts, and data next to its `SKILL.md`.
Supported hosts install those files beside the skill. Standalone Markdown companions
can use the skill's templates and a `when:` condition. Other companion files are copied
byte for byte. See [Skill companion files](./plugin-packages.md#skill-companion-files)
for placement and authoring examples.

## Where to look

| You want to | Read |
| --- | --- |
| Build your first project | [Quickstart](./quickstart.md) |
| See what one host gets and what it drops | [Targets](./targets/index.md) |
| Write a step once for every host | [Operations](./operations/index.md) |
| Look up a command or option | [`weaft`](./reference/cli.md), [`weaft-lint`](./reference/weaft-lint-cli.md) |
| Look up a manifest or frontmatter key | [`weaft.yaml`](./reference/weaft-yaml.md), [`plugin.yaml`](./reference/plugin-yaml.md), [frontmatter](./reference/frontmatter.md) |
| Look up a template value | [Template context](./reference/template-context.md) |
| Package several plugins | [Plugin packages](./plugin-packages.md) |
| Understand a diagnostic | [Lint rules](./lint-rules.md) |
