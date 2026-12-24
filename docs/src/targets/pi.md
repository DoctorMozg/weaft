# Pi

Pi is the host for the Pi coding agent. Its target ID is `pi`. It does not build by default. List
it in `targets.supported`, or pass `--target pi` to a command.

```yaml
targets:
  supported: [claude-code, pi]
```

Without a list, a project builds `claude-code`, `cursor`, `agents-md`, `opencode` and `codex`.
`weaft init` does not add Pi.

Pi has two views under the same ID and the same `dist/pi` root:

- **Base** emits skills only. Everything else is dropped.
- **With `pi-subagents`** also emits subagents, for the unscoped `nicobailon/pi-subagents`
  extension at version 0.90.0. You opt in per project.

## Base and opt-in views

Opt in under `targets.pi` in `weaft.yaml`:

```yaml
targets:
  supported: [pi]
  pi:
    subagents: pi-subagents-0.90.0
```

`pi-subagents-0.90.0` is the only accepted value. Any other value is a manifest error:

```text
weaft::project::manifest

  × invalid weaft.yaml
   ╭─[5:3]
 4 │ targets:
 5 │   supported: [pi]
   ·   ┬
   ·   ╰── targets: targets.pi.subagents expects `pi-subagents-0.90.0`, got String("foo") at line 5 column 3
 6 │   pi:
   ╰────
```

The option declares that the Pi runtime has that extension installed. weaft does not check the
runtime. If `pi` is not in `targets.supported`, the option applies only when a command names the
host, for example `weaft build --target pi`.

The option changes the whole Pi view, so build, preview, lint, tokens and your templates all see
the same host:

| | Base | With `pi-subagents-0.90.0` |
| --- | --- | --- |
| Subagent kind | Dropped with `WLC001` | `.pi/agents/<name>.md` |
| `host.supports_subagents` | `false` | `true` |
| `host.subagent_tool` | `none` | `subagent` |
| `host.agent_supports_tools` | `false` | `true` |
| `supports("delegate")` | `false` | `true` |
| `delegate(...)` | Build error: required subagent unavailable | Renders a `subagent` call |

Skills, instructions and every other kind are the same in both views. `weaft targets` always
prints the base view and says so in its last line.

## Output layout

Base:

```text
dist/pi/
└── .pi/skills/greeter/SKILL.md
```

With the opt-in:

```text
dist/pi/
└── .pi/
    ├── agents/reviewer.md
    └── skills/greeter/SKILL.md
```

## What each kind becomes

| Kind | Result |
| --- | --- |
| instruction | Dropped with `WLC001`. |
| skill | `.pi/skills/<name>/SKILL.md`. A skill directory carries its `assets/` and companion files. |
| subagent | Dropped in the base view. `.pi/agents/<name>.md` with the opt-in. |
| command | Dropped with `WLC001`. |
| mcp_server | Dropped with `WLC001`. |
| settings | Dropped with `WLC001`. |
| plugin | Dropped. |
| hook | Dropped. |
| ignore | Dropped. |

A dropped kind is skipped with a warning that names the artifact and the host. The build
continues. See [WLC001](../rules/wlc001.md).

```text
warning[WLC001 dropped]: instruction `overview` skipped: host `pi` cannot represent its kind (overview)
warning[WLC001 dropped]: subagent `reviewer` skipped: host `pi` cannot represent its kind (reviewer)
built 1 file(s) for 1 target(s) → dist
```

## Skill example

```markdown
---
name: greeter
description: Greets the user by name.
---
# Greeter

Say hello. Running under {{ host.display_name }}.
```

Output at `.pi/skills/greeter/SKILL.md`:

```markdown
---
name: greeter
description: Greets the user by name.
---

# Greeter

Say hello. Running under Pi.
```

## Subagent example

Requires the opt-in. Tools are a closed allowlist of read-only operations.

```markdown
---
name: reviewer
description: Reviews a diff for correctness.
tools:
  - Read
  - Grep
---
Review the diff for {{ project.name }} and report findings by severity.
```

Output at `.pi/agents/reviewer.md`:

```markdown
---
description: |-
  Reviews a diff for correctness.
name: reviewer
tools: read, grep
extensions: ''
subagentOnlyExtensions: ''
---

Review the diff for demo and report findings by severity.
```

The description is always written as a `|-` block scalar. The two empty extension keys close
the ambient extension paths for a restricted agent.

## Fields

| Emitted key | Source | Notes |
| --- | --- | --- |
| `name` | `name` | |
| `description` | `description` | Must be nonempty and free of control characters other than newline, carriage return and tab. |
| `tools` | `tools` or `readonly` | See the table below. |
| `extensions` | Constant | Empty string whenever `tools` is set. |
| `subagentOnlyExtensions` | Constant | Empty string whenever `tools` is set. |

How the tool selection maps:

| Source | Output |
| --- | --- |
| No `tools` and no `readonly` | No `tools` or extension keys. |
| `readonly: true`, no `tools` | `tools: read, grep, find, ls` |
| `tools: [Read, Grep]` | `tools: read, grep`. `Read`, `Grep`, `Find` and `Ls` map to lowercase names. |
| `tools: []` | `tools: ''`, so the agent has no tools. |

A nonempty list must include `Read`, because the extension can add it when a launch selects lazy
skills, which would widen a list that lacks it. Any other tool name, such as `Bash`, has no
verified read-only mapping. That, a `targets.pi` override on a subagent, a name ending in
`.chain`, and the names `claude-code`, `codex-exec` and `cursor-agent` (reserved for the
extension's external runners) all fail the target. A top-level `model` has no Pi key and draws
[WLC003](../rules/wlc003.md) as a warning.

```text
weaft::target::subagent

  × pi subagent `reviewer`: tool String("Bash") has no verified read-only Pi
  │ mapping
```

`weaft lint` reports the same failures as `WLC003` errors that name the rejected leaf:

```text
error[WLC003 field-not-represented]: pi subagent `reviewer`: tool String("Bash") has no verified read-only Pi mapping (reviewer → pi, agents/reviewer.md)
```

Unlike Antigravity's `WLC018`, this rule is configurable. weaft emits the restriction or fails,
and it never drops a restriction silently. `agent.tools` still holds the authored names, so a template
that prints them describes tool names the host may not use. Describe the allowed operations
instead. See [Subagents](../subagents.md#antigravity-and-pi).

## Template values

| Value | Base | With opt-in |
| --- | --- | --- |
| `host.id` | `pi` | `pi` |
| `host.display_name` | `Pi` | `Pi` |
| `host.supports_subagents` | `false` | `true` |
| `host.subagent_tool` | `none` | `subagent` |
| `host.agent_supports_tools` | `false` | `true` |
| `host.agent_supports_readonly` | `false` | `false` |
| `host.supports_assets` | `true` | `true` |
| `host.permission_model` | `explicit` | `explicit` |
| `host.ask_user_support` | `none` | `none` |

Guard delegation on the view so one skill works in both:

```jinja
{% if host.supports_subagents -%}
{{ delegate("reviewer", task="Review the diff.") }}
{%- else -%}
Review the diff yourself.
{%- endif %}
```

## Operations

`ask`, `choose` and `confirm` render as prose. `invoke_skill`, `read_file`, `edit_file` and `shell`
are native. `read_asset` and `asset_path` are adapted.
[`read_companion`](../operations/files-and-paths.md#read_companion) refers to the skill's companion
file in a project. Plugin skills aren't built here. MCP operations are unsupported.

Delegation depends on the view. In the base view `delegate`, `subagent`, `parallel`,
`background`, `wait` and the other agent operations are unsupported, and a call fails the build.
With the opt-in, `delegate` and `subagent` are native and render a call to the `subagent` tool:

```text
Use `subagent` to start a fresh `reviewer` subagent (.pi/agents/reviewer.md). Verify the launch schema, effective permissions and role before dispatch. Stop if the requested context or selection cannot be honored.

Task: Review the diff.
Require a completed result. Missing or partial results leave this task incomplete.
```

A session can start with dispatch unavailable. The extension may need `subagents_enable({})`
first, and a session without the extension has no `subagent` tool. Keep a single-agent path,
as in the template above, for those sessions. `weaft targets --operations` prints the base
profile only. See [Delegation](../operations/delegation.md) and
[Portable operations](../portable-operations.md).

## Budgets and limits

Pi has no weaft byte or token budget. `weaft tokens` counts with `cl100k_base`, an approximation,
and reports counts for skill and subagent bodies.

## Plugin packages

Pi has no package output. In a plugin collection every kind drops for Pi, and weaft writes no
manifest or marketplace index. See [Plugin packages](../plugin-packages.md).

## Checks

| Rule | Meaning |
| --- | --- |
| [WLC001](../rules/wlc001.md) | A kind Pi cannot represent was skipped. |
| [WLC003](../rules/wlc003.md) | A field has no Pi key, or, as an error, a subagent restriction cannot be represented. |
| [WLS011](../rules/wls011.md) | A documented Pi field has the wrong type. |

`weaft-lint --emitted pi dist/pi` recognizes both the base and the opt-in layout from the output
alone.

## Install the output

Paths under `dist/pi/` are relative to the project root. Copy the contents of the directory,
including `.pi`, into the root of the project Pi runs in:

```bash
cp -a dist/pi/. /path/to/project/
```

Subagent files need the pinned `pi-subagents` extension installed there. A deployment can add
supervisor messaging, per-name agent overrides or required extensions on top of what weaft
emits. Check the effective profile before you rely on a restricted agent.
