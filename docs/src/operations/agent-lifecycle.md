# Agent lifecycle operations

These operations manage a subagent after it starts: run it in the background, wait for it, message it, resume it
and cancel it. They render instructions only. weaft does not track handles, so the `agent` and `agents` values
are names you choose and repeat in each call.

All five fail the build unless the host reports the operation as `native` or `adapted` in the current context.
There is no fallback. Today that means Codex and Antigravity at top level, as the [host support](#host-support)
table shows. On other hosts, write the sequence in your own words under a `supports()` check, or use
[`delegate`](delegation.md#delegate), which waits for a complete result.

The examples render for Antigravity. They use the project from [Delegation](delegation.md): a `reviewer`
subagent and a skill that calls the operation. `...` marks omitted frontmatter.

```jinja
{% from "weaft/ops.j2" import background, send_message, wait %}
1. {{ background("reviewer", "Review the staged diff.") }}
2. {{ send_message("reviewer", "Skip the docs.") }}
3. {{ wait(["reviewer"]) }}
```

```text
...
1. Start in the background, retain its handle and continue independent work:
Compare any later user request against installed pins, inherited constraints and the actual launch schema before spawning. Stop on a conflict or an unverifiable requirement.
Use `invoke_subagent` to start a fresh `reviewer` subagent (.agents/agents/reviewer.md). Verify the launch schema, effective permissions and role before dispatch. Stop if the requested context or selection cannot be honored.

Task: Review the staged diff.
Require a completed result. Missing or partial results leave this task incomplete.
2. Send this message to the active agent `reviewer`: Skip the docs.
3. Wait for completed results from reviewer. Treat missing, failed or cancelled results as incomplete.
```

## Host support

| Operation | claude-code | cursor | agents-md | opencode | codex | antigravity | pi |
| --- | --- | --- | --- | --- | --- | --- | --- |
| `background`, `wait`, `send_message`, `cancel_agent` | unverified | unverified | unsupported | unverified | adapted | adapted | unsupported |
| `resume_agent` | unverified | unverified | unsupported | unverified | unverified | adapted | unsupported |

This is the top-level context. In a subagent body every operation is `unverified`, or `unsupported` on
`agents-md` and Pi. `parallel` has the same support values. See [`parallel`](delegation.md#parallel).

`supports("send_message")` is false on Claude Code even though the host has a `SendMessage` tool, because
weaft has not verified its contract. After a `supports` check, `tool("send_message")` returns the host's
messaging tool: `send_input` on Codex and `send_message` on Antigravity.

The failure is the same for each operation:

```text
× template render failed for claude-code: review
├─▶ invalid operation: claude-code: wait requires verified agent lifecycle
│   support (in weaft/ops.j2:121)
╰─▶ portable operation failed
```

## `background`

Starts a subagent without waiting for it, tells the agent to keep its handle and to continue with independent
work. It wraps [`delegate`](delegation.md#delegate) with the same role and task.

```jinja
background(role, task)
```

| Parameter | Default | Meaning |
| --- | --- | --- |
| `role` | required | Subagent name, resolved as for `delegate`. |
| `task` | required | The task text. |

The output is the line `Start in the background, retain its handle and continue independent work:` followed
by the full `delegate` text, as in the example above. On Codex the `delegate` text includes the `spawn_agent`
launch checklist.

`background` accepts none of the other `delegate` options and takes no `fallback`. The call fails when
`delegate` would fail for the same role, for example when the role is unknown or excluded for the host. The
text does not itself select a background launch setting. Add [`launch_mode`](delegation.md#launch_mode) where
the host needs one.

## `wait`

Renders an instruction to wait for the named agents and to treat missing, failed or cancelled results as
incomplete.

```jinja
wait(agents)
```

| Parameter | Default | Meaning |
| --- | --- | --- |
| `agents` | required | A list of agent names. They are joined with `, `. |

```jinja
{{ wait(["reviewer", "linter"]) }}
```

```text
Wait for completed results from reviewer, linter. Treat missing, failed or cancelled results as incomplete.
```

## `send_message`

Renders an instruction to send a message to an agent that is still running.

```jinja
send_message(agent, message)
```

| Parameter | Default | Meaning |
| --- | --- | --- |
| `agent` | required | Name of the active agent. |
| `message` | required | The message text. |

```jinja
{{ send_message("reviewer", "Skip the docs.") }}
```

```text
Send this message to the active agent `reviewer`: Skip the docs.
```

## `resume_agent`

Renders an instruction to continue an existing agent with its prior history, rather than start a fresh one.

```jinja
resume_agent(agent, message)
```

| Parameter | Default | Meaning |
| --- | --- | --- |
| `agent` | required | Name of the existing agent. |
| `message` | required | What the agent should do next. |

```jinja
{{ resume_agent("reviewer", "Continue with the tests.") }}
```

```text
Resume the existing agent `reviewer` with its prior history: Continue with the tests.
```

Only Antigravity reports `adapted` for this operation. On Codex it fails the build even though `send_message`
and `cancel_agent` work.

## `cancel_agent`

Renders an instruction to cancel an outstanding agent and verify that it stopped.

```jinja
cancel_agent(agent)
```

| Parameter | Default | Meaning |
| --- | --- | --- |
| `agent` | required | Name of the outstanding agent. |

```jinja
{{ cancel_agent("reviewer") }}
```

```text
Cancel the outstanding agent `reviewer` and verify that it stopped.
```
