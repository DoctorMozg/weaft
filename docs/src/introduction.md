# Introduction

**weaft** is a capability-aware compiler for agent skills and subagents. You maintain one
source project; weaft compiles it into host-specific files for multiple coding agents
(Claude Code, Cursor, generic `AGENTS.md`), adapting each artifact to what the target
host can actually do.

The core idea is the **capability matrix**: each host's traits are exposed to your
Jinja2 templates as `{{ host.* }}`, so one source produces *meaningfully different*
output per target — different instructions and different frontmatter, not just a renamed
file.

## Why a compiler?

Maintaining the "same" skill by hand for three hosts means three files that drift apart.
weaft makes the source single and the differences declarative: you branch on
capabilities (`{% if host.permission_model == "explicit" %}`) instead of forking files.

## What's in a project

```text
my-project/
├── weaft.yaml      # project info, supported targets, parameters
├── skills/         # *.md or <name>/SKILL.md with companion files
├── agents/         # *.md — subagents
├── fragments/      # *.md.j2 — shared partials
└── assets/         # optional files shared across emitted skill directories
```

A directory skill can keep references, scripts, and data next to its `SKILL.md`.
Supported hosts install those files beside the skill. Standalone Markdown companions
can use the skill's templates and a `when:` condition. Other companion files are copied
byte for byte. See [Skill companion files](./plugin-packages.md#skill-companion-files)
for placement and authoring examples.

See [Quickstart](./quickstart.md) to build the bundled example.
