# Cursor

Cursor receives skills as `.mdc` rules and subagents as Markdown agents. Its ID is `cursor`. It
builds by default, and `weaft init` lists it.

## Output layout

```text
dist/cursor/
├── agents/
│   └── code-reviewer.md
└── rules/
    ├── hello.mdc
    └── safe-deleter.mdc
```

This is the [quickstart](../quickstart.md) project. See [Install the output](#install-the-output)
for where Cursor reads these paths.

## What each kind becomes

| Kind | Output |
| --- | --- |
| instruction | Dropped. Instruction text never reaches Cursor. |
| skill | `rules/<name>.mdc`, one file per skill. Companion files are skipped. |
| subagent | `agents/<name>.md` with YAML frontmatter. |
| command | Dropped. |
| mcp_server | Dropped, although `host.supports_mcp` is `true`. weaft writes no Cursor MCP file. |
| settings | Dropped. |
| plugin | Dropped. |
| hook | Dropped. |
| ignore | Dropped. |

Each dropped artifact prints [`WLC001`](../rules/wlc001.md) and the build continues. To send
always-on guidance to Cursor, write it as a skill with `always_apply: true`.

## Skill example

Source (`skills/safe-deleter.md`):

```markdown
---
name: safe-deleter
description: Deletes files on request, but never destructively without confirmation.
targets:
  cursor:
    globs:
      - "**/*"
    always_apply: false
---
```

Output (`rules/safe-deleter.mdc`):

```markdown
---
description: Deletes files on request, but never destructively without confirmation.
globs:
- '**/*'
alwaysApply: false
---

# Safe Deleter

Delete the files the user asks for. Treat deletion as irreversible.

## Permission step
Output a clear question in the chat panel and wait for the user's reply. The host's own approval UI will gate the deletion — surface the full file list so the user can approve.
...
```

The rule has no `name` key. Cursor's permission model is `implicit`, so the source template takes
its second branch. On [Claude Code](./claude-code.md#skill-example) the same source
takes the first.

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
---
Review the change.
```

Output (`agents/reviewer.md`):

```markdown
---
name: reviewer
description: Reviews code.
model: sonnet
readonly: true
is_background: true
---

Review the change.
```

Cursor has no tool allowlist and no `effort` key. `weaft lint` warns for each:

```text
warning[WLC003 field-not-represented]: weaft does not emit the authored `effort` field for `cursor` (reviewer)
warning[WLC003 field-not-represented]: weaft does not emit the authored `tools` field for `cursor` (reviewer)
  help: The host uses its default tools. The authored tool allowlist is not enforced. Read-only mode remains active.
```

weaft emits `readonly`, so a read-only subagent keeps its flag. See
[Subagents](../subagents.md) for the side-by-side with Claude Code.

## Fields

Rule (skill) fields, read from `targets.cursor`:

| Override key | Emitted as |
| --- | --- |
| `globs` | `globs` |
| `always_apply` | `alwaysApply` |

`description` comes from the skill's frontmatter. The camelCase `alwaysApply` is deliberate.

Subagent fields: `name`, `description`, `model`, `readonly` and `is_background`, each emitted
under the same name. `model` passes through unchanged. Unlike Claude Code, an explicit
`is_background: false` is emitted.

## Template values

| Value | Cursor |
| --- | --- |
| `host.permission_model` | `implicit` |
| `host.ask_user_support` | `non_blocking` |
| `host.ask_user_primitive` | `none` |
| `host.ask_user_in_subagents` | `true` |
| `host.subagent_tool` | `Agent` |
| `host.supports_tool_allowlist` | `false` |
| `host.agent_supports_tools` | `false` |
| `host.agent_supports_readonly` | `true` |
| `host.supports_assets` | `false` |
| `host.max_skill_tokens` | `6000` |
| `host.skill_layout` | `cursor_mdc` |

`host.supports.skill` and `host.supports.subagent` are the only `true` kinds in
`host.supports`. `host.supports_mcp` describes the host and stays `true`, but
`host.supports.mcp_server` describes weaft's output and is `false`. Branch on the second to
decide whether weaft will emit a server. A template prints `none` for an absent value. See the
[template context reference](../reference/template-context.md).

## Operations

Cursor renders `delegate` and `subagent` natively at top level. In a subagent it renders `readonly`
and `model` natively and adapts `model_tier`. It adapts the path helpers `skill_path`, `skill_dir`
and `rules_dir`, and `plugin_manifest`. `read_asset` and `asset_path` are unsupported because Cursor
carries no companions. [`read_companion`](../operations/files-and-paths.md#read_companion) copies
the file's text into the rule. `ask` and most other operations render as prose. Lifecycle hooks such
as `session_start` are unsupported.

Run `weaft targets --operations` for the full table. [Operations](../operations/index.md)
covers each operation.

## Budgets and limits

Rules have a soft budget of 6,000 tokens. [`WLB002`](../rules/wlb002.md) warns at 80 percent
and [`WLB001`](../rules/wlb001.md) warns above it:

```text
warning[WLB001 token-budget]: 7001/6000 tokens (117%) — over the cursor budget (big → cursor)
  help: trim the body or move detail into assets/ (Claude) or fragments
```

The budget is a weaft heuristic. It is not a Cursor limit, and counts use `cl100k_base` as an
approximation. Each rule is a single file, so a skill with companion files draws
[`WLC015`](../rules/wlc015.md) and weaft skips the companions.

## Plugin packages

In a [plugin collection](../plugin-packages.md), skills and subagents go inside each package:

```text
dist/cursor/
├── .cursor-plugin/
│   └── marketplace.json
└── plugins/
    ├── greeter/
    │   ├── .cursor-plugin/plugin.json
    │   └── rules/greet.mdc
    └── reviewer-kit/
        ├── .cursor-plugin/plugin.json
        ├── agents/code-reviewer.md
        └── rules/review-checklist.mdc
```

Instructions, MCP servers and settings are dropped, so a collection prints `WLC001` for each.
Cursor packages are not namespaced and have no icon. The manifest omits `author.url`. The build
needs a `marketplace:` block.

## Checks

| Rule | Catches |
| --- | --- |
| [`WLB001`](../rules/wlb001.md), [`WLB002`](../rules/wlb002.md), [`WLB005`](../rules/wlb005.md) | Rule bodies near or over 6,000 tokens |
| [`WLC003`](../rules/wlc003.md) | `tools` and `effort` on a subagent |
| [`WLC008`](../rules/wlc008.md) | `globs` and `description` ignored when `alwaysApply` is true, and `tools` on a subagent |
| [`WLC015`](../rules/wlc015.md) | Skipped skill companions |
| [`WLC019`](../rules/wlc019.md) | Unenforced activation or tool guards (`tools`, `disallowedTools`, `disable-model-invocation`, `context`, `paths`, `hooks`, `permissionMode`) |
| [`WLS012`](../rules/wls012.md) | A subagent `name` that differs from its filename |
| [`WLX003`](../rules/wlx003.md) | Same-name subagents in `.cursor/agents/` and `.claude/agents/` |

## Install the output

weaft does not copy files into your repository. Cursor reads rules from
`.cursor/rules/*.mdc` and subagents from `.cursor/agents/*.md`, so move the output's `rules/`
and `agents/` under `.cursor/`. Check the result with:

```bash
weaft-lint --emitted cursor dist/cursor
```
