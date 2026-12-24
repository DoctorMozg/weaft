# Antigravity

Antigravity is the host for Google's Antigravity workspace customizations. Its target ID is
`antigravity`. It does not build by default. List it in `targets.supported`, or pass
`--target antigravity` to a command.

```yaml
targets:
  supported: [claude-code, antigravity]
```

Without a list, a project builds `claude-code`, `cursor`, `agents-md`, `opencode` and `codex`.
`weaft init` does not add Antigravity. A plugin or an artifact cannot add it either: their own
`targets.supported` lists only narrow the project's hosts.

The opt-in exists because Antigravity rejects subagent restrictions that other hosts accept (see
[Restrictions are rejected](#restrictions-are-rejected)). A project that never asked for the host
should not fail on it.

## Output layout

```text
dist/antigravity/
└── .agents/
    ├── agents/reviewer.md
    ├── rules/overview.md
    └── skills/greeter/SKILL.md
```

## What each kind becomes

| Kind | Result |
| --- | --- |
| instruction | One `.agents/rules/<name>.md` per instruction, always on. |
| skill | `.agents/skills/<name>/SKILL.md`. A skill directory carries its `assets/` and companion files. |
| subagent | `.agents/agents/<name>.md`, unrestricted only. |
| command | Dropped with `WLC001`. |
| mcp_server | Dropped with `WLC001`. |
| settings | Dropped with `WLC001`. |
| plugin | Dropped. |
| hook | Dropped in a flat project. |
| ignore | Dropped. |

A dropped kind is skipped with a warning, and the build continues. See
[WLC001](../rules/wlc001.md).

## Rule example

An instruction compiles to a modular rule that Antigravity always applies.

```markdown
---
name: overview
description: Project-wide guidance.
---
# {{ project.name }} guidance

You are working under **{{ host.display_name }}**. Keep changes scoped.
```

Output at `.agents/rules/overview.md`:

```markdown
---
trigger: always_on
---

# demo guidance

You are working under **Antigravity**. Keep changes scoped.
```

The only frontmatter key is `trigger: always_on`. weaft emits no `name` or `description` in a
rule, and it never writes a merged root file for this host. Each instruction stays its own file,
so author each one to read on its own. Includes in a rule resolve from the emitted rules
directory, and the order of rules across files is not defined.

## Skill example

Skills use the portable fields `name` and `description`.

```markdown
---
name: greeter
description: Greets the user by name.
---
# Greeter

Say hello. Running under {{ host.display_name }}.
```

Output at `.agents/skills/greeter/SKILL.md`:

```markdown
---
name: greeter
description: Greets the user by name.
---

# Greeter

Say hello. Running under Antigravity.
```

## Subagent example

```markdown
---
name: reviewer
description: Reviews a diff for correctness.
model: sonnet
---
Review the diff for {{ project.name }} and report findings by severity.
```

Output at `.agents/agents/reviewer.md`:

```markdown
---
name: reviewer
description: Reviews a diff for correctness.
model: inherit
subagent: true
mainAgent: false
---

Review the diff for demo and report findings by severity.
```

`subagent: true` is always written. `mainAgent` defaults to `false`.

## Fields

| Emitted key | Source | Notes |
| --- | --- | --- |
| `name` | `name` | |
| `description` | `targets.antigravity.description`, else `description` | |
| `model` | `targets.antigravity.model`, else the top-level `model` alias | See the table below. Omitted when neither is set. |
| `subagent` | Constant `true` | |
| `mainAgent` | Top-level `main_agent` | A Boolean. Defaults to `false`. Any other value is a `WLS015` error. |

A top-level model alias maps like this:

| Authored `model` | Emitted `model` |
| --- | --- |
| `opus` | `pro` |
| `fable` | `pro` |
| `sonnet` | `inherit` |
| `haiku` | `flash` |
| `inherit` | `inherit` |

A native override under `targets.antigravity.model` must be `pro`, `flash` or `inherit`. A
value the map does not know, such as a vendor ID, is omitted from the output and reported with
[WLC017](../rules/wlc017.md). The subagent is still emitted.

```text
warning[WLC017 model-value-unmapped]: `model` rejected value `gpt-5`: `antigravity` omits the `model` field (reviewer → antigravity, agents/reviewer.md)
```

Antigravity has no effort field. A top-level `effort` is reported with
[WLC003](../rules/wlc003.md) and not emitted.

## Restrictions are rejected

weaft does not emit tool or permission restrictions for Antigravity. Each of these is a
[WLC018](../rules/wlc018.md) error:

- A top-level `tools` list, including an empty one.
- `readonly: true`, alone or beside a shell grant in `tools`.
- Any key under `targets.antigravity` other than `description` and `model`, including `tools`,
  `inherit_mcp`, `inherit_customizations`, `command_execution_policy` and unknown keys. The check
  covers inactive `when.<param>` branches too.

```markdown
---
name: reviewer
description: Reviews.
readonly: true
tools: [Read, Bash]
---
Body
```

```text
error[WLC018 antigravity-restriction]: `antigravity` cannot represent the authored `tools` restriction; restricted tools require verified Antigravity workspace enforcement (reviewer → antigravity, agents/reviewer.md)
error[WLC018 antigravity-restriction]: `antigravity` cannot keep the authored `readonly` restriction beside the shell grant `Bash` at `tools[1]` (reviewer → antigravity, agents/reviewer.md)
built 0 file(s) for 1 target(s) → dist
```

The build exits nonzero. The rule cannot be turned off with `lint.rules` or `lint.allow`.
weaft withholds the whole host and keeps building the others, because the pinned runtime can add
task-management and resource tools to a child, so a restricted definition would not hold its
boundary. To keep a restricted subagent in the project, exclude Antigravity for it with
`targets.supported`, or describe the limit in the body as prose. See
[Subagents](../subagents.md#antigravity-and-pi).

## Template values

| Value | Antigravity |
| --- | --- |
| `host.id` | `antigravity` |
| `host.display_name` | `Antigravity` |
| `host.supports_subagents` | `true` |
| `host.subagent_tool` | `invoke_subagent` |
| `host.agent_supports_tools` | `false` |
| `host.agent_supports_readonly` | `false` |
| `host.supports_assets` | `true` |
| `host.permission_model` | `explicit` |
| `host.ask_user_support` | `none` |

`agent.tools` still holds the authored tool names. A template that prints it for every host
prints Claude Code tool names into an Antigravity file, so branch on `host.id` or describe the
allowed operations instead.

## Operations

`delegate` and `subagent` are native and render a call to `invoke_subagent`:

```text
Use `invoke_subagent` to start a fresh `reviewer` subagent (.agents/agents/reviewer.md). Verify the launch schema, effective permissions and role before dispatch. Stop if the requested context or selection cannot be honored.
```

`invoke_skill`, `read_file`, `edit_file` and `shell` are native.
[`read_companion`](../operations/files-and-paths.md#read_companion) refers to the skill's companion
file in a project. Plugin skills aren't built here. `parallel`, `background`, `wait`,
`send_message`, `resume_agent` and `cancel_agent` are adapted. `ask`, `choose` and `confirm` fall
back to prose, and the MCP operations are unsupported because the host has no MCP output. In a
subagent body, `model` is native and `model_tier` is adapted. `reasoning_effort` is unsupported. Run
`weaft targets --operations` for the full table. See [Delegation](../operations/delegation.md),
[Models](../operations/models.md) and [Portable operations](../portable-operations.md).

## Budgets and limits

A rule file has a hard limit of 24,000 bytes after includes. weaft checks the framed file,
frontmatter included. A file of 24,000 bytes passes and 24,001 fails with `WLB003`. This is a
documented Antigravity limit ([rules](https://antigravity.google/docs/rules/#size-limits-and-token-budgets)),
unlike weaft's heuristic token budgets.

```text
error[WLB003 hard-bytes]: .agents/rules/big.md is 30028 bytes — 6028 bytes over the 24000-byte limit for host `antigravity`, which truncates silently past 24000 bytes (.agents/rules/big.md)
```

`weaft tokens` reports the rendered body without the frontmatter, so its number is a little
lower than the framed size:

```text
Antigravity (antigravity):
  big (instruction): 30000/24000 bytes (125%)
```

Antigravity can also expand includes and apply an aggregate token budget across rules at
runtime, so host-side totals can differ from weaft's. Token counts for this host use an
approximate Gemini tokenizer. Skills have no weaft token budget.

## Plugin packages

Public Antigravity package output is deferred. In a plugin collection every kind drops for this
host, and weaft writes no manifest or marketplace index. An isolated candidate exists for
approved hook bundles, but it is not part of the public registry. See
[Plugin packages](../plugin-packages.md#per-host-package-output).

## Checks

| Rule | Meaning |
| --- | --- |
| [WLC018](../rules/wlc018.md) | A restriction cannot be represented. Error, not configurable. |
| [WLS015](../rules/wls015.md) | `main_agent` is not a Boolean. Error, not configurable. |
| [WLB003](../rules/wlb003.md) | A rule file exceeds 24,000 bytes. Error. |
| [WLC017](../rules/wlc017.md) | The `model` value is not in the alias map. |
| [WLC003](../rules/wlc003.md) | A field such as `effort` has no Antigravity key. |

`weaft-lint --emitted antigravity dist/antigravity` checks the output. The standalone linter also
recognizes a root `GEMINI.md` in an installed workspace.

## Install the output

Paths under `dist/antigravity/` are relative to the workspace root. Copy the contents of the
directory, including the `.agents` directory, into the root of the workspace:

```bash
cp -a dist/antigravity/. /path/to/workspace/
```

Rules do not merge into one file. If the workspace already has a root `AGENTS.md` with the same
guidance, Antigravity can load both. Codex also writes skills to `.agents/skills/<name>/SKILL.md`,
so install only one of the two builds per workspace.
