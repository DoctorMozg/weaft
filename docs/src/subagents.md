# Subagents

Subagents live in `agents/*.md` and compile alongside skills. This example shows how
weaft maps the same source to Claude Code and Cursor frontmatter.

## One source

```markdown
---
name: code-reviewer
description: Expert code reviewer. Use proactively after code changes to catch bugs and security issues.
tools:
  - Read
  - Grep
  - Bash
model: inherit
readonly: true
is_background: false
---
You are an expert code reviewer for {{ project.name }}.

{% if host.agent_supports_tools -%}
Use only these tools: {{ agent.tools | join(", ") }}.
{%- elif host.agent_supports_readonly -%}
You run in read-only mode; report findings without editing files.
{%- endif %}
```

## Two outputs

**Claude Code** (`agents/code-reviewer.md`)

```markdown
---
name: code-reviewer
description: Expert code reviewer. Use proactively after code changes to catch bugs and security issues.
tools:
- Read
- Grep
- Bash
model: inherit
disallowedTools:
- Write
- Edit
- NotebookEdit
---
...
Use only these tools: Read, Grep, Bash.
```

**Cursor** (`agents/code-reviewer.md`)

```markdown
---
name: code-reviewer
description: Expert code reviewer. Use proactively after code changes to catch bugs and security issues.
model: inherit
readonly: true
is_background: false
---
...
You run in read-only mode; report findings without editing files.
```

Each target takes only the fields it understands. `weaft lint` warns when a target
drops a restriction or keeps only part of it.

| Field | Claude Code | Cursor |
| --- | --- | --- |
| `readonly` | `true` emits `disallowedTools: [Write, Edit, NotebookEdit]`. Tools like Bash can still write. | Emits `readonly`. |
| `is_background` | `true` emits `background: true`. An explicit `false` emits no key, so Claude Code may still run the subagent in the background. | Emits `is_background`. An explicit `false` blocks the parent. |

- `WLC003 field-not-represented` flags a dropped field, such as this example's `tools` on Cursor.
- `WLC004 field-partly-represented` flags partial Claude Code `readonly` support and names tools
  that may still write, such as Bash in this example.
- `WLC005 field-unknown` flags an unknown top-level field and suggests a nearby key when available.

These findings stay warnings under `--strict`.

## Unsupported hosts

`agents-md` has no subagent concept. weaft **skips** the subagent and emits a warning.
