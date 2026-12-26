# AGENTS.md

The generic AGENTS.md target writes one plain-Markdown file with no frontmatter. Its ID is
`agents-md`. It builds by default. `weaft init` does not list it.

## Output layout

```text
dist/agents-md/
└── AGENTS.md
```

Every instruction and every skill becomes a section of that one file, in the order the compiler
emits them. In the [quickstart](../quickstart.md) build the instruction comes first, then the
skills.

## What each kind becomes

| Kind | Output |
| --- | --- |
| instruction | A section of `AGENTS.md`. |
| skill | A section of `AGENTS.md`. Name and description are not emitted, only the body. |
| subagent | Dropped. `agents-md` has no subagent concept. |
| command | Dropped. |
| mcp_server | Dropped. |
| settings | Dropped. |
| plugin | Dropped. |
| hook | Dropped. |
| ignore | Dropped. |

Each dropped artifact prints [`WLC001`](../rules/wlc001.md) and the build continues:

```text
warning[WLC001 dropped]: subagent `code-reviewer` skipped: host `agents-md` cannot represent its kind (code-reviewer)
```

## Skill example

The `safe-deleter` skill from the quickstart has Claude Code and Cursor overrides, which the
`agents-md` output ignores while keeping the body. Its permission step falls back to prose,
because this host has no structured question tool:

```markdown
# Safe Deleter

Delete the files the user asks for. Treat deletion as irreversible.

## Permission step
Ask the user explicitly before any destructive action. List exactly which files you will delete and wait for an explicit "yes".
...
```

`weaft preview --target agents-md` prints the whole merged file.

## Subagent example

There is none. A subagent targeting only `agents-md` builds nothing. Move its instructions into
an instruction or a skill, or accept the warning. See [Subagents](../subagents.md#unsupported-hosts).

## Fields

None. The cells have an empty field map, so frontmatter keys and `targets.agents-md` overrides
are not emitted.

## Template values

| Value | AGENTS.md |
| --- | --- |
| `host.display_name` | `AGENTS.md (generic)` |
| `host.permission_model` | `explicit` |
| `host.ask_user_support` | `none` |
| `host.ask_user_primitive` | `none` |
| `host.ask_user_syntax` | `Ask the user explicitly before any destructive action.` |
| `host.subagent_tool` | `none` |
| `host.supports_subagents` | `false` |
| `host.supports_assets` | `false` |
| `host.max_skill_tokens` | `none` |
| `host.skill_layout` | `agents_md` |
| `host.frontmatter_dialect` | `none` |

`host.supports.instruction` and `host.supports.skill` are the only `true` kinds. Templates
print `none` for an absent value. See the
[template context reference](../reference/template-context.md).

## Operations

Every delegation operation is unsupported, including `delegate`, `parallel`, `wait` and `subagent`.
`ask`, `invoke_skill` and most others render as prose. It adapts `skill_path`, `skill_dir` and
`instructions_path`. `read_asset` and `asset_path` are unsupported.
[`read_companion`](../operations/files-and-paths.md#read_companion) copies the file's text into the
skill.

Run `weaft targets --operations` for the full table. [Operations](../operations/index.md)
covers each operation.

## Budgets and limits

weaft sets no token or byte budget for this host, so the file can grow without a warning.
`codex` writes `AGENTS.md` too and has a real 32 KiB hard limit. See
[`WLB003`](../rules/wlb003.md) if you also build for Codex. A skill with companion files draws
[`WLC015`](../rules/wlc015.md) and weaft skips the companions.

## Plugin packages

This host has no packages. In a [plugin collection](../plugin-packages.md), instructions and
skills stay project-level in the single file, and each plugin's sections sit between fences:

```markdown
<!-- weaft:plugin greeter -->
# Plugin: greeter

# greeter: greet

Greet the user in a friendly tone, then point them to `greeting.txt`.

_Built by weaft for AGENTS.md (generic)._
<!-- weaft:end plugin -->
```

Subagents, MCP servers and settings are dropped. With `--plugin`, the file stays complete and
keeps all fences.

## Checks

| Rule | Catches |
| --- | --- |
| [`WLC006`](../rules/wlc006.md) | The `ask` macro used where the host has no structured question tool |
| [`WLC015`](../rules/wlc015.md) | Skipped skill companions |
| [`WLC019`](../rules/wlc019.md) | Authored skill activation or tool guards lost when bodies merge into plain `AGENTS.md` |
| [`WLX004`](../rules/wlx004.md) | `CLAUDE.md` next to `AGENTS.md`, which OpenCode ignores in favor of `AGENTS.md` |

## Install the output

Copy `dist/agents-md/AGENTS.md` to the repository root. Check it with:

```bash
weaft-lint --emitted agents-md dist/agents-md
```
