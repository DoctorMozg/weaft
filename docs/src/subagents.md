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

{% if host.id in ["antigravity", "pi"] -%}
Inspect files and report findings without making changes.
{%- elif host.agent_supports_tools -%}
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

## Antigravity and Pi

Antigravity emits subagent definitions with `subagent: true` and `mainAgent`
from the optional Boolean top-level `main_agent`, which defaults to `false`.
Any other value is a `WLS015` error. The compiled skill can reference
`invoke_subagent`. Antigravity reads `description` and `model` from
`targets.antigravity`. A tool restriction or any other key there is a
`WLC018` error that cannot be configured away: the pinned runtime can add
task-management and resource tools to a child, so the compiler withholds the
host and keeps building the others.

Antigravity CLI 1.6.1 supplied `send_message` to the child-only Mozg
`pipeline-back-translator` even with `tools: [read_file]` and
`excludeDefaultComponents: true`. The child used it to return the translation
to its parent. Treat messaging as an effective permission when qualifying this
role. See the [ADR-0029 qualification](https://github.com/DoctorMozg/weaft/blob/master/docs/decisions/0029-antigravity-readonly-restrictions.md#back-translator-parent-reply).

With `targets.pi.subagents: pi-subagents-0.90.0`, Pi emits Markdown definitions
for the unscoped `nicobailon/pi-subagents` extension. Use
`subagent({ agent, task })` when the tool is available. A lazy session may first
need `subagents_enable({})`. Keep a single-agent path for sessions where
dispatch or the intended judge is unavailable.
Names ending in `.chain` are reserved for Pi workflow files. The extension
also reserves `claude-code`, `codex-exec`, and `cursor-agent` for its
external runners.

For restricted Pi subagents, weaft maps `Read`, `Grep`, `Find`, and `Ls` to
native tool names and clears the definition's extension fields. An explicit
empty tool list stays empty. A nonempty list must include `Read` because the
extension can add it when a launch selects lazy skills. An incompatible tool
such as Bash fails the target. In `weaft lint` a Pi restriction is a
configurable `WLC003` error that names the rejected leaf. The runtime can add supervisor messaging,
and the deployment profile can apply agent overrides or required extensions.
Verify the effective profile before installing a judge.

`agent.tools` still contains authored tool names. Describe the operations in
templates targeting Antigravity or Pi. The example above needs a revised tool
list before building it for either host.

## Codex

Flat projects and collection-root roles emit `.codex/agents/<name>.toml`. Codex reads the rendered
body from `developer_instructions`, the description from `description`, and authored model and effort
pins from the effective Codex overrides.

An eligible Codex package carries its own roles plus the local dependency roles reached by rendered
`dispatch(role)` calls. Each prompt is plain Markdown at `roles/<name>.md` under the beneficiary
package. The path uses the role name. The prompt contains the rendered body without frontmatter.
Package dispatch passes the installed prompt in the child's opening `message`. Project dispatch
selects the registered role by `agent_type`. Both routes carry applicable model and effort pins.
Lint reports unread description positions on folded roles, including authored descriptions in
inactive conditional blocks.

Codex 0.173.0 is the package installation floor. C78 in ADR-0033 defines the separate installed
runtime qualification. It checks `fork_context: false` on v1 or `fork_turns: "none"` and `task_name`
on v2, along with pin controls, role prompt origin, child capacity and supported nesting for each
claimed client and route. A missing required launch control stops dispatch.

## Unsupported hosts

`agents-md` has no subagent concept. weaft **skips** the subagent and emits a warning.
