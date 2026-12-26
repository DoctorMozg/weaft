# Codex

Codex is the host for OpenAI Codex. Its target ID is `codex`. It builds by default: a project
without `targets.supported` includes it, and `weaft init` does not list it.

Codex gets one `AGENTS.md`, Agent Skills, and subagents as TOML role files.

## Output layout

```text
dist/codex/
├── AGENTS.md
├── .agents/skills/greeter/SKILL.md
└── .codex/agents/reviewer.toml
```

Skills go to `.agents/skills/`, the Agent Skills location, and not under `.codex/`. A skill
directory also carries its `assets/`, `scripts/` and companion files.

## What each kind becomes

| Kind | Result |
| --- | --- |
| instruction | Merged into one `AGENTS.md`. The merged file has a 32 KiB limit (see below). |
| skill | `.agents/skills/<name>/SKILL.md` with YAML frontmatter. |
| subagent | `.codex/agents/<name>.toml`. |
| command | Dropped with `WLC001`. |
| mcp_server | Dropped with `WLC001`. |
| settings | Dropped with `WLC001`. |
| plugin | Dropped. |
| hook | Dropped in a flat project. A plugin collection packages hooks as `hooks/hooks.json`. |
| ignore | Dropped. |

A dropped kind is skipped with a warning that names the artifact and the host. The build
continues. See [WLC001](../rules/wlc001.md).

## Skill example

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

Say hello. Running under OpenAI Codex.
```

## Subagent example

Codex subagents are TOML files. The rendered body becomes the `developer_instructions`
string. Model and reasoning effort come only from the `targets.codex` block.

```markdown
---
name: reviewer
description: Reviews a diff for correctness.
targets:
  codex:
    model: gpt-6.2-astra
    model_reasoning_effort: high
---
Review the diff for {{ project.name }} and report findings by severity.
```

Output at `.codex/agents/reviewer.toml`:

```toml
description = "Reviews a diff for correctness."
developer_instructions = """
Review the diff for demo and report findings by severity.
"""
model = "gpt-6.2-astra"
model_reasoning_effort = "high"
name = "reviewer"
```

weaft writes the keys in alphabetical order.

## Fields

Subagent TOML keys:

| Emitted key | Source | Notes |
| --- | --- | --- |
| `name` | `name` | |
| `description` | `description` | |
| `developer_instructions` | The rendered body | A `developer_instructions` key in frontmatter is ignored. The body is the only source. |
| `model` | `targets.codex.model` | Any nonempty value without surrounding whitespace. Omitted when unset. |
| `model_reasoning_effort` | `targets.codex.model_reasoning_effort` | `low`, `medium`, `high` or `xhigh`. Omitted when unset. |

Model and effort are independent. Setting only one leaves the other absent, so Codex picks it
through its own defaults.

Top-level `model` and `effort` are not a source for Codex. A tier alias such as `sonnet` or a
top-level `inherit` never becomes a Codex pin, and `weaft lint` reports the field with
[WLC003](../rules/wlc003.md). Pin the model under `targets.codex` instead. The other hosts
keep reading the top-level value, so one source can carry both.

Any other `model_reasoning_effort`, including `max`, `ultra`, a different case, or an empty or
padded value, is held back. weaft omits the field, still emits the role, and warns with
[WLC017](../rules/wlc017.md). The accepted set is the efforts that every model in the bundled
Codex catalogs advertises, from release `rust-v0.173.0` to the pinned `rust-v0.177.4`. It is
weaft's vocabulary and not a Codex limit. The Codex runtime checks the pairing of model and
effort when it spawns the role.

```text
warning[WLC017 model-value-unmapped]: `targets.codex.model_reasoning_effort` rejected value `ultra`: `codex` omits the `model_reasoning_effort` field; `ultra` is outside weaft's accepted Codex effort vocabulary for openai/codex rust-v0.177.4 models.json (sha256 46a084eb), stable tags from rust-v0.173.0 (reviewer → codex, agents/reviewer.md)
```

`tools`, `readonly` and `effort` at the top level of a subagent have no Codex key and draw
`WLC003`. `is_background` is dropped on purpose with no warning, because Codex subagents have
no background key.

Skills use the shared skill field map. Besides `name` and `description`, weaft emits
`targets.codex.allowed_tools` as `allowed-tools` and `targets.codex.model` as `model` when
you set them. The capability matrix reports `supports_tool_allowlist` and
`supports_per_skill_model` as `no` for Codex, so treat both as unenforced.

## Template values

| Value | Codex |
| --- | --- |
| `host.id` | `codex` |
| `host.display_name` | `OpenAI Codex` |
| `host.permission_model` | `sandboxed` |
| `host.supports_subagents` | `true` |
| `host.subagent_tool` | `none`. Codex starts a subagent by naming it, not through a tool. |
| `host.agent_supports_tools` | `false` |
| `host.agent_supports_readonly` | `false` |
| `host.supports_assets` | `true` |
| `host.ask_user_support` | `none` |

Branch on the permission model for Codex wording:

```jinja
{% if host.permission_model == "sandboxed" -%}
You are sandboxed; proceed, but log every deletion you perform.
{%- endif %}
```

## Operations

Codex has no structured question tool, so `ask`, `choose` and `confirm` render as prose. `delegate`,
`parallel`, `background`, `wait`, `send_message` and `cancel_agent` are adapted: the rendered text
tells the agent to build a `spawn_agent` launch that matches the schema it sees, with `agent_type`
selecting the role. Model and effort pins from the role carry into the launch. `read_asset`,
`asset_path` and the skill and path helpers are adapted.
[`read_companion`](../operations/files-and-paths.md#read_companion) refers to the companion file the
skill ships, in projects and plugin packages.

In a subagent body most lifecycle operations are `unverified`, so `supports()` returns false and
a required call fails the build. `model` and `reasoning_effort` are native in a subagent
context. For the full table, run `weaft targets --operations`. See
[Delegation](../operations/delegation.md), [Models](../operations/models.md) and
[Portable operations](../portable-operations.md).

## Budgets and limits

The merged `AGENTS.md` has a hard limit of 32,768 bytes (32 KiB). Codex truncates a file past
that size without an error, so weaft treats it as a build error. It is a real host limit, unlike
the token budgets elsewhere, which are weaft heuristics. weaft checks the final merged bytes,
because several instruction files can each fit and still exceed the cap once joined.

```text
error[WLB003 hard-bytes]: AGENTS.md is 90002 bytes — 57234 bytes over the 32768-byte limit for host `codex`, which truncates silently past 32768 bytes (AGENTS.md)
```

`weaft tokens` reports instruction sizes in bytes for Codex:

```text
OpenAI Codex (codex):
  big (instruction): 30000/32768 bytes (92%)
```

Skills have no token budget on Codex. Token counts use `o200k_base`, an approximation.

The compiler checks only the file it emits. Codex loads a chain of project instruction files
under a cumulative cap, which the standalone `weaft-lint` checks on installed files. See
[WLB004](../rules/wlb004.md).

## Plugin packages

Codex builds packages in a plugin collection. Each package gets `.codex-plugin/plugin.json`, and
the project gets `.agents/plugins/marketplace.json`.

```text
dist/codex/
├── AGENTS.md
├── .agents/plugins/marketplace.json
└── plugins/
    ├── greeter/
    │   ├── .codex-plugin/plugin.json
    │   └── skills/greet/
    │       ├── SKILL.md
    │       └── greeting.txt
    └── reviewer-kit/
        ├── .codex-plugin/plugin.json
        ├── roles/code-reviewer.md
        └── skills/review-checklist/SKILL.md
```

| Kind | Placement in a package |
| --- | --- |
| skill | `skills/<name>/SKILL.md`, namespaced as `$<plugin>:<skill>` |
| hook | `hooks/hooks.json` |
| subagent | `roles/<name>.md`, a reference prompt (see below) |
| instruction | Project scope: written to the root `AGENTS.md`, outside the package |
| mcp_server, settings | Dropped |

Codex plugins cannot ship subagents, so a package carries each role as a reference file
instead. `roles/<name>.md` holds the rendered body as plain Markdown with no frontmatter, and
its path uses the role name. A package carries its own roles plus the roles it reaches through
rendered `delegate` or `dispatch` calls to declared local dependencies. The native
`.codex/agents/<name>.toml` file is still written in a flat project. In a package, the copy is a
prompt that the dispatching skill passes in the child's opening `message`, with the model and
effort pins applied to the launch.

A role-only source unit can supply prompts to packages that depend on it. It creates no manifest
or marketplace entry of its own.

Packages need Codex 0.173.0 or later. Whether an installed Codex client can launch a package
role depends on its tool schema, so a missing required launch control stops dispatch. See
[Subagents](../subagents.md#codex) and [Plugin packages](../plugin-packages.md).

## Checks

| Rule | Meaning |
| --- | --- |
| [WLB003](../rules/wlb003.md) | The merged `AGENTS.md` exceeds 32,768 bytes. Error. |
| [WLB004](../rules/wlb004.md) | `weaft-lint` found that Codex's cumulative instruction cap cuts off an installed chain. |
| [WLC017](../rules/wlc017.md) | `model_reasoning_effort` is outside the accepted set. |
| [WLC003](../rules/wlc003.md) | A top-level field has no Codex key. |
| [WLC019](../rules/wlc019.md) | An authored activation or tool guard is not enforced on a Codex skill, agent or emitted package role prompt. |
| [WLS005](../rules/wls005.md) | `weaft-lint` could not read `.codex/config.toml` or a value in it is the wrong type. |
| [WLX005](../rules/wlx005.md) | `weaft-lint` could not inspect an instruction file in the chain. |
| [WLP001](../rules/wlp001.md) | In a collection, an instruction is written outside its package. |

`weaft-lint --emitted codex dist/codex` checks the output. It skips the TOML agent files and
says so: "TOML agent lint is unsupported".

## Install the output

Paths under `dist/codex/` are relative to the repository root. Copy the contents of the
directory, including dot directories, into the root of the repository you want Codex to read:

```bash
cp -a dist/codex/. /path/to/repo/
```

`weaft build --target codex --zip` writes the same tree as `codex.zip` in the output directory.

Antigravity writes skills to the same `.agents/skills/<name>/SKILL.md` path. If you build both
hosts, install one tree per repository, because a later copy overwrites an earlier skill.
