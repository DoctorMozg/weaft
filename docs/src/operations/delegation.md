# Delegation operations

Delegation operations hand work to a subagent. `delegate` is the one to reach for. The others build on it or
cover one detail of the launch. To keep a handle on a running agent, see [Agent lifecycle](agent-lifecycle.md).

All examples use this project: a `reviewer` subagent and a skill that calls the operation. The output shown is
the body of the rendered skill. `...` marks the omitted frontmatter.

```text
agents/reviewer.md
skills/review/SKILL.md
weaft.yaml
```

## `delegate`

Renders instructions to start a fresh subagent for a task and to require a complete result. Call it whenever a
skill hands work to a role defined in the project.

```jinja
delegate(role, task="", fallback="error", independent=false, model=none, effort=none,
         context="fresh", isolation="shared", provider="native", inputs=none)
```

| Parameter | Default | Meaning |
| --- | --- | --- |
| `role` | required | Name of a subagent in the project. `plugin:role` selects a role from a direct plugin dependency. |
| `task` | `""` | The task text. A call block replaces it. One of the two is required. |
| `fallback` | `"error"` | `"error"` or `"inline"`. `"inline"` renders "Perform this task yourself" when delegation is unavailable. |
| `independent` | `false` | Require a separate agent. Makes the call an error when the role cannot be launched, whatever `fallback` says. |
| `model` | `none` | A model or tier the role must already resolve to. See [Models](models.md). |
| `effort` | `none` | A reasoning effort the role must already resolve to. |
| `context` | `"fresh"` | `"fresh"` or `"inherit"`. Only `"fresh"` renders. |
| `isolation` | `"shared"` | `"shared"` or `"worktree"`. Only Claude Code at top level can render `"worktree"`. |
| `provider` | `"native"` | Only `"native"` renders. |
| `inputs` | `none` | A list of the only inputs the child may receive. |

`model` and `effort` do not change the role. They assert that the role's pin is the one you expect, and they
fail the build if it is not. Set the pin itself through `model_tier` or the role's own fields.

```jinja
{% from "weaft/ops.j2" import delegate %}
{{ delegate("reviewer", "Review the staged diff.") }}
```

A call block works as the task, which suits multi-line instructions:

```jinja
{% call delegate("reviewer") %}
Review the staged diff. Report only blocking problems.
{% endcall %}
```

Claude Code:

```text
...
Compare any later user request against installed pins, inherited constraints and the actual launch schema before spawning. Stop on a conflict or an unverifiable requirement.
Use `Task` to start a fresh `reviewer` subagent (agents/reviewer.md). Verify the launch schema, effective permissions and role before dispatch. Stop if the requested context or selection cannot be honored.

Task: Review the staged diff.
Require a completed result. Missing or partial results leave this task incomplete.
```

Antigravity names its own tool and path:

```text
...
Use `invoke_subagent` to start a fresh `reviewer` subagent (.agents/agents/reviewer.md). Verify the launch schema, effective permissions and role before dispatch. Stop if the requested context or selection cannot be honored.

Task: Review the staged diff.
Require a completed result. Missing or partial results leave this task incomplete.
```

Codex prepends the `spawn_agent` launch schema checks that [`dispatch`](#dispatch) renders. The tool name
comes from the host: `Task` on Claude Code and OpenCode, `Agent` on Cursor, `invoke_subagent` on Antigravity,
`spawn_agent` on Codex, `subagent` on Pi with subagents enabled.

When the role carries a pin, the text also states it, for example `Requested model: sonnet. Reasoning effort:
medium.` A flagship tier adds a line that requires the user to select that tier before dispatch (not on
Codex).

With `inputs=["ticket.md", "diff"]` the text gains `Pass only these inputs: ticket.md, diff.`

With `isolation="worktree"` the text tells the agent to record the approved checkout and HEAD, require
`worktree.baseRef` to be `head`, and pass `isolation: "worktree"` in the launch call. weaft leaves settings
and permissions alone. This was tested with Claude Code 2.1.352, using the approved HEAD and a different
remote default commit. See
[Claude Code worktree behavior](https://code.claude.com/docs/en/worktrees#choose-the-base-branch).

### Host support

| Context | claude-code | cursor | agents-md | opencode | codex | antigravity | pi |
| --- | --- | --- | --- | --- | --- | --- | --- |
| top level | native | native | unsupported | native | adapted | native | unsupported |
| subagent | unverified | unverified | unsupported | unverified | unverified | unverified | unsupported |

Pi reports `native` when `targets.pi.subagents` is set to the pinned extension version. The matrix prints
the base profile. The `delegate_worktree` row is `native` on Claude Code at top level and `unverified` on
the hosts with subagents. `supports("delegate_worktree")` reads that row.

### Failure

These are build errors:

- An unknown `fallback`, `context` or `isolation` value, or a missing task.
- `provider` other than `"native"`, or `context="inherit"`. Both fail as unverified.
- `isolation="worktree"` on any host or context other than Claude Code at top level. No fallback applies.
- `model` or `effort` that differs from the role's resolved pin.
- `independent=true` when the role cannot be launched.
- The role is unknown, excluded for the host, or the host has no subagents, with `fallback="error"`. On
  `agents-md` the project also gets [WLC001](../rules/wlc001.md) for the skipped subagent.

```text
× template render failed for claude-code: review
├─▶ invalid operation: claude-code: ghost: required subagent unavailable (in
│   weaft/ops.j2:46)
╰─▶ portable operation failed
```

`fallback="inline"` renders `Perform this task yourself: <task>` and warns with
[WLT006](../rules/wlt006.md). It applies only to shared-checkout calls with no `model`, `effort` or `inputs`.
A subagent body can call `delegate` only through this fallback, since delegation inside a subagent is
unverified, except for the Codex plugin case below.

```text
warning[WLT006 operation-fallback]: using inline fallback for ghost (review → claude-code)
```

On Codex, a subagent inside a plugin package can still delegate. The text then asks the agent to confirm
nested delegation depth, child tool availability and fresh context at runtime before it launches.

## `parallel`

Renders an instruction to run a group of tasks concurrently and collect every result. Wrap several
`delegate` calls in it. It does not launch anything by itself.

```jinja
parallel(tasks=[], fallback="error")
```

| Parameter | Default | Meaning |
| --- | --- | --- |
| `tasks` | `[]` | A list of task strings, joined one per line. A call block replaces it. |
| `fallback` | `"error"` | `"error"` or `"sequential"`. `"sequential"` renders a one-at-a-time instruction instead. |

```jinja
{% from "weaft/ops.j2" import delegate, parallel %}
{% call parallel() %}
{{ delegate("reviewer", "Check the tests.") }}
{{ delegate("reviewer", "Check the docs.") }}
{% endcall %}
```

Antigravity:

```text
...
Run these tasks concurrently and collect every result:

Compare any later user request against installed pins, inherited constraints and the actual launch schema before spawning. Stop on a conflict or an unverifiable requirement.
Use `invoke_subagent` to start a fresh `reviewer` subagent (.agents/agents/reviewer.md). Verify the launch schema, effective permissions and role before dispatch. Stop if the requested context or selection cannot be honored.

Task: Check the tests.
Require a completed result. Missing or partial results leave this task incomplete.
...
```

With `fallback="sequential"` on a host that cannot run concurrently, the first line becomes `Run the following
tasks one at a time and collect every result:` and the build warns with WLT006.

Host support for `parallel` is shared with the lifecycle operations. See the
[table](agent-lifecycle.md#host-support).

Failure: with `fallback="error"` on any host or context where `parallel` is not `native` or `adapted`, the
build fails with `parallel execution unverified`. At top level that is every host except Codex and
Antigravity, and every subagent body. Use `fallback="sequential"` there. Any other `fallback` value is an
error.

## `dispatch`

Renders the host's launch instruction for a role, without a task, a fallback or pin checks. weaft imports it
automatically in skills, subagents and rendered plugin Markdown. Prefer `delegate` unless you want the bare
launch text. `delegate` on Codex embeds this output.

```jinja
dispatch(role)
```

Claude Code, Antigravity, and Pi with the [subagent extension](../targets/pi.md):

```text
Use `Task` to delegate the task to the `reviewer` subagent.
```

On Antigravity the tool is `invoke_subagent`, on Pi `subagent`. Cursor, OpenCode, Agents.md and Pi without
the extension print a fixed line instead:

```text
Subagent dispatch is unavailable on cursor.
```

Codex renders the full `spawn_agent` launch checklist for the role:

```text
...
Put the task and its allowed inputs in `message`.

Before launching, stop if any of the following applies and report the specific reason. For mandatory isolation, also report `isolation: unavailable` and keep the review gate pending.

- The exposed schema cannot start with fresh history.
- `message` is unavailable.
- The v2 schema lacks `task_name`.
- `agent_type` is unavailable or cannot select the named native role.

Use the launch that matches the exposed `spawn_agent` schema. Replace `<message>` with the task message and `<task-name>` with a unique task name.

- v1: `{"message": "<message>", "fork_context": false, "agent_type": "reviewer"}`
- v2: `{"message": "<message>", "task_name": "<task-name>", "fork_turns": "none", "agent_type": "reviewer"}`
```

Inside a Codex plugin package the checklist instead reads the role prompt from the installed package. See
[Subagents](../subagents.md#codex). Pinned models and efforts add `model` and `reasoning_effort` fields and
matching stop conditions.

Failure: on Codex, an unknown, excluded or ambiguous role is a build error. On Claude Code, Antigravity and Pi
the role name is not checked, so a typo renders as is. `dispatch` is not available in instructions.

## `handoff`

Delegates a task whose body is "Take over this work using the following context", followed by the context you
pass. It suits transferring partly finished work.

```jinja
handoff(role, context)
```

| Parameter | Default | Meaning |
| --- | --- | --- |
| `role` | required | Subagent name, resolved like `delegate`. |
| `context` | required | Text the new agent starts from. |

```jinja
{{ handoff("reviewer", "Tests pass; review the diff.") }}
```

Claude Code:

```text
...
Compare any later user request against installed pins, inherited constraints and the actual launch schema before spawning. Stop on a conflict or an unverifiable requirement.
Use `Task` to start a fresh `reviewer` subagent (agents/reviewer.md). Verify the launch schema, effective permissions and role before dispatch. Stop if the requested context or selection cannot be honored.

Task: Take over this work using the following context: Tests pass; review the diff.
Require a completed result. Missing or partial results leave this task incomplete.
```

Host support is `prose` on every host, in both contexts, but the call fails wherever `delegate` fails. It
takes no `fallback`, so a missing role is always an error.

## `launch_mode`

Renders the launch setting for running a subagent in the foreground or background. Put it in a sentence that
tells the agent how to start a child.

```jinja
launch_mode(mode)
```

| Parameter | Default | Meaning |
| --- | --- | --- |
| `mode` | required | `"foreground"` or `"background"`. |

```jinja
Use {{ launch_mode("background") }}.
```

| Host | `foreground` | `background` |
| --- | --- | --- |
| claude-code | `run_in_background: false` | `run_in_background: true` |
| codex | `wait for each subagent to finish before ending the turn` | `run subagents concurrently` |
| antigravity | `wait for each subagent to complete before ending the turn` | `run subagents concurrently in the background` |

Claude Code renders `Use run_in_background: true.` for the example above.

Host support: `prose` on all seven hosts in both contexts. The call still fails on Cursor, OpenCode,
Agents.md and Pi with `launch mode unavailable`, and on any other mode value with `unknown launch mode`. It
only renders text. Check the live launch schema and verify completion separately.
