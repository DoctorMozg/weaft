# Models

Operations that read the model, tier and reasoning effort of a subagent, and the `model_profiles`
key in `weaft.yaml` that maps a tier to a real model on each host.

```yaml
# weaft.yaml
targets:
  supported: [claude-code, codex]
model_profiles:
  standard:
    claude-code: { model: sonnet, reasoning_effort: medium }
    codex: { model: gpt-5, reasoning_effort: medium }
```

```markdown
---
# agents/reviewer.md
name: reviewer
description: Inspect the final changes.
model_tier: standard
---
{% from "weaft/ops.j2" import model, model_tier, reasoning_effort %}
Tier {{ model_tier() }}, model {{ model() }}, effort {{ reasoning_effort() }}.
```

Claude Code emits `model: sonnet` and `effort: medium` in the agent's frontmatter and renders:

```text
Tier standard, model sonnet, effort medium.
```

Codex emits `model` and `model_reasoning_effort` in `.codex/agents/reviewer.toml` and renders:

```text
Tier standard, model gpt-5, effort medium.
```

The role names a tier. The project decides what the tier means on each host. weaft ships no
default mapping, so every tier a role uses needs an entry for every host that writes subagents. Without
`targets.supported` that is four hosts (Claude Code, Cursor, opencode, Codex), which is why the
example lists two. AGENTS.md and Pi skip the role, and the build still passes.

## Host support

Levels as reported by `weaft targets --operations`. Each cell reads `top-level / subagent`. See
[support and availability](../portable-operations.md#support-and-availability) for the levels.

| Operation | Claude Code | Cursor | AGENTS.md | opencode | Codex | Antigravity | Pi |
| --- | --- | --- | --- | --- | --- | --- | --- |
| `model` | native / native | unsupported / native | unsupported / unsupported | unsupported / native | unsupported / native | unsupported / native | unsupported / unsupported |
| `model_tier` | unsupported / adapted | unsupported / adapted | unsupported / unsupported | unsupported / adapted | unsupported / adapted | unsupported / adapted | unsupported / unsupported |
| `reasoning_effort` | unsupported / native | unsupported / unsupported | unsupported / unsupported | unsupported / unsupported | unsupported / native | unsupported / unsupported | unsupported / unsupported |

AGENTS.md and Pi write no subagents in a default build, so they have no model to report. The
top-level `model` cell is the host's per-skill model support, which only Claude Code has.

## `model_profiles`

Maps a tier to host-specific values. Tiers are `light`, `standard`, `advanced`, `flagship` and
`inherit`.

```yaml
model_profiles:
  <tier>:
    <host-id>: { model: <string>, reasoning_effort: <string> }
```

Both fields are optional. Unknown keys under a host entry are rejected. Host IDs are the target IDs
from `weaft targets`. A role opts in by setting `model_tier` or `reasoning_effort` in its
frontmatter. A role with neither keeps its existing `model` pin and is not touched. See the
[`weaft.yaml` reference](../reference/weaft-yaml.md) and the
[frontmatter reference](../reference/frontmatter.md).

weaft checks the shape of a value for the host. It does not know which models your account can
use, so the names in the table below are valid forms, not recommendations.

| Host | `model` accepted | Emitted as | `reasoning_effort` accepted | Emitted as |
| --- | --- | --- | --- | --- |
| Claude Code | Any string without whitespace. `inherit` only through the `inherit` tier. | `model` | `low`, `medium`, `high`, `xhigh`, `max` | `effort` |
| Cursor | Any string without whitespace. | `model` | none | none |
| opencode | `provider/model`, with an optional `#variant` suffix. | `model` | none | none |
| Codex | A model slug without whitespace. Not `inherit`. | `model` | `low`, `medium`, `high`, `xhigh` | `model_reasoning_effort` |
| Antigravity | `pro` or `flash`. | `model` | none | none |
| AGENTS.md, Pi | none | none | none | none |

A role may override either value for one host under `targets.<host>`, using the emitted key from
the table:

```yaml
model_tier: standard
targets:
  codex: { model_reasoning_effort: high }
```

### Resolution order

Model and effort resolve separately. The first source that sets a value wins.

| Value | Order |
| --- | --- |
| Model | `targets.<host>.model`, then the role's `model` field, then the tier's mapping. |
| Effort | `targets.<host>.<effort key>`, then the role's `reasoning_effort`, then the role's `effort` (Claude Code only), then the tier's mapping. |

The role's `model` field takes part once `model_tier` is set. On Claude Code, Cursor and opencode it
takes part even without one.

### The `inherit` and `flagship` tiers

`inherit` asks for no pin. Claude Code and Antigravity emit `model: inherit`. Other hosts omit
the field. It fails when any source sets a model other than `inherit`. A mapping that sets `inherit`
for another tier fails too.

`flagship` is the explicit opt-in for your most expensive model. A model that matches the
`flagship` mapping, or `fable` on Claude Code, fails under any other tier. Outside Codex, a delegation
that launches a flagship role also tells the agent to get explicit user selection first (see
[delegation](delegation.md)).

## `model`

Prints the model a subagent resolves to on this host, or the model a tier maps to.

```jinja
model(role=none, tier=none)
```

| Parameter | Default | Meaning |
| --- | --- | --- |
| `role` | `none` | Name of a subagent. Omit it inside a subagent's own template to mean that subagent. |
| `tier` | `none` | A tier. Prints the project's mapping for the current host. Cannot be combined with `role`. |

```jinja
{% from "weaft/ops.j2" import model %}
Reviewer: {{ model("reviewer") }}. Standard here: {{ model(tier="standard") }}.
```

On Codex:

```text
Reviewer: gpt-5. Standard here: gpt-5.
```

On opencode with `anthropic/claude-sonnet-4-5` mapped:

```text
Reviewer: anthropic/claude-sonnet-4-5. Standard here: anthropic/claude-sonnet-4-5.
```

With no pin the result is `inherit`. `model(tier="inherit")` is `inherit` and needs no mapping.
`model(tier=...)` only reads the mapping for instruction text. It does not change what a role
emits.

Failures, all build errors:

| Call | Error |
| --- | --- |
| `model()` outside a subagent | `expected a subagent name` |
| `model("nope")` | `unknown role "nope" in this unit or its declared local dependencies` |
| `model("reviewer", tier="standard")` | `model requires either a role or tier` |
| `model(tier="light")` with no mapping | `no model mapping for tier "light"` |
| `model(tier="bogus")` | `unknown model tier "bogus"` |

## `model_tier`

Prints the tier a subagent resolved to.

```jinja
model_tier(role=none)
```

| Parameter | Default | Meaning |
| --- | --- | --- |
| `role` | `none` | Name of a subagent. Omit it inside the subagent's own template. |

The result is the role's tier when it set one. A role that opted out gets `native` when it pins a
model, `flagship` when that model is the flagship mapping or `fable` on Claude Code, and `inherit`
when it pins nothing. A legacy role with `model: sonnet` returns `native` on Claude Code and
opencode, and `inherit` on Codex, where a canonical `model` does not carry over.

## `reasoning_effort`

Prints the effort a subagent resolved to, or `inherit` when none applies.

```jinja
reasoning_effort(role=none)
```

| Parameter | Default | Meaning |
| --- | --- | --- |
| `role` | `none` | Name of a subagent. Omit it inside the subagent's own template. |

Only Claude Code and Codex have an effort field. A role or mapping that asks for an effort on any
other host fails the build:

```text
  × template render failed for cursor: s
  ├─▶ invalid operation: model profile for subagent `reviewer` on cursor:
  │   reasoning effort `high` has no supported native representation (in
  │   weaft/ops.j2:92)
  ╰─▶ portable operation failed
```

## Model profile errors

These fail the build for the host whenever the subagent compiles, even if no template calls the
model operations. `weaft lint` reports them as [WLT001](../rules/wlt001.md). Each message starts with
``model profile for subagent `<name>` on <host>:``.

| Cause | Message |
| --- | --- |
| Tier has no mapping for the host | ``no model mapping for tier `light` `` |
| Mapped or pinned value has no form on the host | ``model `sonnet` has no supported native representation`` |
| Effort the host cannot take | ``reasoning effort `ultra` has no supported native representation`` |
| `inherit` tier with a pin | `model_tier inherit conflicts with a model pin` |
| Other tier mapped to `inherit` | `model_tier standard cannot select inherit` |
| Flagship model under another tier | `this model requires an explicit flagship tier` |
| Tier not in the list | ``invalid model_tier: ...`` |

For a request made at delegation time, see [delegation](delegation.md).
