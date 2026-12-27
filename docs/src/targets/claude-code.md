# Claude Code

Claude Code is the host with the most native cells in a flat project: instructions, skills,
subagents, MCP servers and settings. Its ID is `claude-code`. It builds by default, and
`weaft init` lists it.

## Output layout

```text
dist/claude-code/
├── .claude/
│   └── settings.json
├── .mcp.json
├── CLAUDE.md
├── agents/
│   └── code-reviewer.md
└── skills/
    ├── hello/SKILL.md
    └── safe-deleter/SKILL.md
```

This is the [quickstart](../quickstart.md) project. `skills/` and `agents/` carry no `.claude/`
prefix, but `settings.json` does. See [Install the output](#install-the-output).

## What each kind becomes

| Kind | Output |
| --- | --- |
| instruction | `CLAUDE.md`. All instructions merge into this one file. |
| skill | `skills/<name>/SKILL.md` with YAML frontmatter. Companion files copy beside it. |
| subagent | `agents/<name>.md` with YAML frontmatter. |
| command | `commands/<name>.md` with YAML frontmatter. In a collection, commands live inside their plugin package. |
| mcp_server | `.mcp.json` at the output root. All servers merge under one `mcpServers` object. |
| settings | `.claude/settings.json`. |
| plugin | Dropped in a flat project. |
| hook | Dropped in a flat project, with one `WLC001` per host. Hooks ship only inside plugin packages. |
| ignore | Dropped. |

A dropped kind never produces a broken file. The build continues and prints
[`WLC001`](../rules/wlc001.md).

## Skill example

Source (`skills/safe-deleter.md`):

```markdown
---
name: safe-deleter
description: Deletes files on request, but never destructively without confirmation.
targets:
  claude-code:
    allowed_tools:
      - Read
      - Bash
    model: claude-sonnet-4-5
---
# Safe Deleter
...
## Permission step
{% if host.permission_model == "explicit" -%}
{{ host.ask_user_syntax }} List exactly which files you will delete and wait for an explicit "yes".
{%- elif host.permission_model == "implicit" -%}
...
```

Output (`skills/safe-deleter/SKILL.md`):

```markdown
---
name: safe-deleter
description: Deletes files on request, but never destructively without confirmation.
allowed-tools:
- Read
- Bash
model: claude-sonnet-4-5
---

# Safe Deleter

Delete the files the user asks for. Treat deletion as irreversible.

## Permission step
Pause and ask the user explicitly in chat before proceeding. List exactly which files you will delete and wait for an explicit "yes".
...
```

The override key is `allowed_tools` and the emitted key is `allowed-tools`. The same skill on
Cursor gets a different permission paragraph and different frontmatter. See
[Cursor](./cursor.md#skill-example).

## Subagent example

Source (`agents/reviewer.md`):

```markdown
---
name: reviewer
description: Reviews code.
tools: [Read, Grep]
model: sonnet
effort: medium
readonly: true
is_background: true
targets:
  claude-code:
    tools: [Read]
    effort: high
    max_turns: 5
    color: blue
---
Review the change.
```

Output (`agents/reviewer.md`):

```markdown
---
name: reviewer
description: Reviews code.
tools:
- Read
model: sonnet
disallowedTools:
- Write
- Edit
- NotebookEdit
background: true
effort: high
maxTurns: 5
color: blue
---

Review the change.
```

`targets.claude-code.tools` and `targets.claude-code.effort` win over the top-level values.
`readonly: true` becomes a denylist of the editor tools, which does not stop a `Bash` grant from
writing files. [`WLC004`](../rules/wlc004.md) flags that gap. See [Subagents](../subagents.md)
for the Cursor comparison.

## Fields

Skill fields. Non-guard fields read from `targets.claude-code`. Guard fields read from
`targets.claude-code` first (with `null` clearing the fallback) and otherwise fall back to the
documented top-level key.

| Source key (`targets.claude-code` / top-level fallback) | Emitted as |
| --- | --- |
| `allowed_tools` (override only) | `allowed-tools` |
| `model` (override only) | `model` |
| `argument_hint` (override only) | `argument-hint` |
| `disable_model_invocation` / `disable-model-invocation` | `disable-model-invocation` |
| `user_invocable` / `user-invocable` | `user-invocable` |
| `disallowed_tools` / `disallowed-tools` | `disallowed-tools` |
| `paths` / `paths` | `paths` |
| `hooks` / `hooks` | `hooks` |
| `context` / `context` | `context` |
| `agent` / `agent` | `agent` |

Subagent fields.

| Source | Emitted as |
| --- | --- |
| `name`, `description` | same |
| `tools` (or `targets.claude-code.tools`, which wins) | `tools` |
| `model` | `model`, passed through unchanged |
| `readonly: true` and `disallowed_tools` / `disallowedTools` | combined under one deduplicated `disallowedTools` list |
| `hooks` / `targets.claude-code.hooks` | `hooks` (project scope only; omitted in plugin packages) |
| `permission_mode` / `permissionMode` | `permissionMode` (project scope only; omitted in plugin packages) |
| `is_background: true` | `background: true`. `false` emits nothing. |
| `effort` (or `targets.claude-code.effort`, which wins) | `effort` |
| `targets.claude-code.max_turns` | `maxTurns` |
| `targets.claude-code.color` | `color` |
| `targets.claude-code.omit_claude_md` | `omitClaudeMd` |
| `targets.claude-code.memory` | `memory` |
| `targets.claude-code.isolation` | `isolation` |

Emitted key casing is deliberate and follows the host. The [frontmatter
reference](../reference/frontmatter.md) lists the source keys.

## Template values

| Value | Claude Code |
| --- | --- |
| `host.permission_model` | `explicit` |
| `host.ask_user_support` | `structured` |
| `host.ask_user_primitive` | `AskUserQuestion` |
| `host.ask_user_in_subagents` | `false` |
| `host.subagent_tool` | `Task` |
| `host.supports_tool_allowlist` | `true` |
| `host.agent_supports_tools` | `true` |
| `host.agent_supports_readonly` | `false` |
| `host.supports_assets` | `true` |
| `host.max_skill_tokens` | `8000` |
| `host.skill_layout` | `claude_style` |

`host.agent_supports_readonly` stays `false` because the editor denylist covers only part of a
read-only restriction. Templates keep their prose fallback. In a flat project,
`host.supports.hook`, `host.supports.command` and `host.supports.plugin` are `false`. The full
list is in the [template context reference](../reference/template-context.md).

## Operations

Claude Code renders these top-level operations natively: `ask`, `delegate`, `delegate_worktree`,
`invoke_skill`, `read_file`, `search_text`, `edit_file`, `shell`, `web_search`, `web_fetch`,
`ask_user`, `tool_search`, `subagent` and `model`. It adapts `choose`, `ask_many`, the path helpers
(`read_asset`, `asset_path`, `skill_path`, `skill_dir`, `instructions_path`, `rules_dir`,
`skills_dir`, `memory_dir`) and `plugin_manifest`.
[`read_companion`](../operations/files-and-paths.md#read_companion) refers to the companion file the
skill ships, in projects and plugin packages.

Inside a subagent, `ask` and `ask_user` fall back to prose, because Claude Code's question tool
is not available there. `restrict_tools` and `reasoning_effort` are native in that context.

Everything else renders as prose or reports `unverified`. Run `weaft targets --operations`
for the full table, and see [Operations](../operations/index.md) for each operation's behavior.

## Budgets and limits

Skills have a soft budget of 8,000 tokens. [`WLB002`](../rules/wlb002.md) warns at 80 percent
and [`WLB001`](../rules/wlb001.md) warns above the budget. The budget is a weaft heuristic.
It is not a Claude Code limit, and counts use `cl100k_base` as an approximation. Instructions,
subagents and settings have no weaft budget.

## Plugin packages

A [plugin collection](../plugin-packages.md) builds one package per plugin:

```text
dist/claude-code/
├── .claude-plugin/
│   └── marketplace.json
├── .claude/
│   └── settings.json
├── CLAUDE.md
└── plugins/
    ├── greeter/
    │   ├── .claude-plugin/plugin.json
    │   ├── .mcp.json
    │   └── skills/greet/
    │       ├── SKILL.md
    │       └── greeting.txt
    └── reviewer-kit/
        ├── .claude-plugin/plugin.json
        ├── agents/code-reviewer.md
        └── skills/review-checklist/SKILL.md
```

Skills, subagents, MCP servers and hooks go inside the package, and the package namespaces
them. Instructions and settings stay at project scope, outside every package. That draws
[`WLP001`](../rules/wlp001.md), because a marketplace install of the package alone lacks those
files. The build needs a `marketplace:` block. Claude Code also writes an optional
`.claude-plugin/icon.<ext>`, `dependencies` and `hooks/hooks.json`. The
[plugin packages](../plugin-packages.md) page covers these.

## Checks

`weaft lint` checks the source project. `weaft-lint` checks emitted or hand-written host files.

| Rule | Catches |
| --- | --- |
| [`WLC003`](../rules/wlc003.md), [`WLC004`](../rules/wlc004.md) | A field the host does not take, or a `readonly` that only partly holds |
| [`WLC019`](../rules/wlc019.md) | Unenforced or invalid guards (plugin-agent `hooks`/`permissionMode`, partial `readonly`, `memory` tools outside `tools`, empty `tools: []`) |
| [`WLC008`](../rules/wlc008.md) | `readonly` on a Claude Code subagent |
| [`WLC012`](../rules/wlc012.md), [`WLC013`](../rules/wlc013.md), [`WLC014`](../rules/wlc014.md) | Tool typos, tools the subagent does not hold, broad `Bash` grants |
| [`WLS006`](../rules/wls006.md) to [`WLS009`](../rules/wls009.md) | Native subagent and skill frontmatter, enum values, the 1,536-character description cap |
| [`WLX007`](../rules/wlx007.md) | A dispatch to a missing agent in a known plugin namespace |

Running `weaft-lint --emitted` on the quickstart output reports `WLC014` for its `Bash`
grants and `WLS008` for its `claude-sonnet-4-5` model value. Both are warnings.

## Install the output

weaft does not copy files into your repository. Claude Code reads project skills from
`.claude/skills/<name>/SKILL.md` and subagents from `.claude/agents/<name>.md`, so move the
output's `skills/` and `agents/` under `.claude/`. `CLAUDE.md` and `.mcp.json` belong at the
repository root, and `.claude/settings.json` is already in place.

To lint what you built, run:

```bash
weaft-lint --emitted claude-code dist/claude-code
```

`weaft build --zip` writes `dist/claude-code.zip` with the same relative paths.
