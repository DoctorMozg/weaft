# Portable operations reference

Portable operations are Jinja macros that render the right instructions for the host you build for. You write
`delegate("reviewer", "Review the diff.")` once. weaft renders the host's launch tool, or fails the build
when the host has no way to do it.

This section is the lookup reference. For migration steps, project-wide imports and model profiles, read
[Portable operations](../portable-operations.md).

## Use an operation

Import the operations you need from `weaft/ops.j2` at the top of a skill, subagent or instruction body.

```jinja
{% from "weaft/ops.j2" import delegate, supports %}
{% if supports("delegate") %}
{{ delegate("reviewer", "Review the staged diff.") }}
{% else %}
Review the staged diff yourself.
{% endif %}
```

To skip the import line, list the names under `template_imports` in `weaft.yaml`. See
[Project-wide imports](../portable-operations.md#project-wide-imports).

Two operations need no import in skills and subagents: `ask` and `dispatch`. weaft imports them for you.
Instructions import `ask` by hand with `{% from "weaft/ask.j2" import ask %}`.

An operation renders instructions for the agent. It does not run anything at build time. The host decides at
runtime whether a tool is installed, allowed or reachable.

## Support levels

`weaft targets --operations` prints one level per operation and host. The levels describe what weaft can
verify about the host profile.

| Level | Meaning |
| --- | --- |
| `native` | The host has a tool or field for this, and weaft knows its name. |
| `adapted` | The host reaches the same result through a different mechanism, and weaft renders that route. |
| `prose` | weaft can only write an instruction in plain language. Nothing in the host backs it. |
| `unsupported` | The host has no portable route. |
| `unverified` | weaft has no evidence for the behavior, so it does not claim it. |

`supports(operation)` is true for `native` and `adapted` only. `prose`, `unsupported` and `unverified` all
return false. A false result does not stop you from calling the operation. Whether the call renders or fails
depends on the operation. Each reference page says which.

The matrix is static. It describes the host profile only. Tools installed on a user's machine do not appear in it.

## Top-level and subagent context

Support depends on where the template renders. A skill, command or instruction renders in the top-level
context. A subagent body renders in the subagent context. `weaft targets --operations` prints one table for
each.

The two contexts differ most for delegation. No host reports `delegate`, `parallel` or the agent
lifecycle operations as verified inside a subagent, so a subagent that delegates needs an inline
fallback. Questions also differ: Claude Code's structured question tool is `native` at top level and
`prose` in a subagent.

## Query helpers

Four helpers read the matrix and the project instead of rendering a step. They are documented with the tool
operations in [Tools and MCP](tools-and-mcp.md).

| Helper | Returns |
| --- | --- |
| `supports(operation)` | Whether the operation is `native` or `adapted` in the current context. |
| `available(kind, name)` | Whether a skill, subagent, command, asset or MCP server is addressable after filtering. |
| `tool(name, fallback=none)` | The host's tool name for a canonical tool, or the fallback text. |
| `tool_label(name, fallback=none)` | The host's tool name for use in prose, even where the tool is not usable. |

## Fallbacks

A fallback is an explicit, per-call choice of what to render when the host cannot do the real thing. The
default is always an error. These operations take a `fallback` argument:

| Operation | Values |
| --- | --- |
| `delegate` | `error` (default), `inline` |
| `parallel` | `error` (default), `sequential` |
| `read_asset` | `error` (default), `embed`, `omit` |
| `ask` | none (default), `chat`, `error` |
| `tool`, `tool_label` | any text |

When a call uses a fallback, the build prints [WLT006](../rules/wlt006.md) naming the artifact and host:

```text
warning[WLT006 operation-fallback]: using inline fallback for ghost (review → claude-code)
```

A fallback never satisfies a requirement it cannot meet. For example, an inline run cannot stand in for
independent delegation, a pinned model or a worktree. Those stay errors.

## Enforcement

`confirm`, `require_approval`, `approve_plan`, `readonly` and `restrict_tools` take `enforce`. It defaults to
`false`, and weaft renders an instruction. Setting `enforce=true` is always a build error, because weaft
cannot make a host enforce a rule:

```text
× template render failed for claude-code: review
├─▶ invalid operation: claude-code: confirm requires host enforcement; this
│   operation emits instructions only (in weaft/ops.j2:193)
╰─▶ portable operation failed
```

For mandatory restrictions, use native role metadata such as a subagent's `tools` field.

## All operations

Anchors point to the page where each operation is documented.

| Operation | Purpose | Page |
| --- | --- | --- |
| `delegate` | Start a fresh subagent for a task. | [delegation.md](delegation.md#delegate) |
| `parallel` | Run a group of tasks concurrently. | [delegation.md](delegation.md#parallel) |
| `dispatch` | Name the host's launch tool for a role. | [delegation.md](delegation.md#dispatch) |
| `handoff` | Pass work and context to a subagent. | [delegation.md](delegation.md#handoff) |
| `launch_mode` | Render the foreground or background launch setting. | [delegation.md](delegation.md#launch_mode) |
| `background` | Start a subagent without waiting for it. | [agent-lifecycle.md](agent-lifecycle.md#background) |
| `wait` | Wait for named agents to finish. | [agent-lifecycle.md](agent-lifecycle.md#wait) |
| `send_message` | Message a running agent. | [agent-lifecycle.md](agent-lifecycle.md#send_message) |
| `resume_agent` | Continue a finished agent with its history. | [agent-lifecycle.md](agent-lifecycle.md#resume_agent) |
| `cancel_agent` | Stop a running agent. | [agent-lifecycle.md](agent-lifecycle.md#cancel_agent) |
| `invoke_skill` | Tell the agent to use a skill. | [skills-and-commands.md](skills-and-commands.md#invoke_skill) |
| `invoke_command` | Tell the agent to run a command. | [skills-and-commands.md](skills-and-commands.md#invoke_command) |
| `skill_path` | Output path of a skill. | [skills-and-commands.md](skills-and-commands.md#skill_path) |
| `arguments` | The incoming user arguments, in the host's syntax. | [skills-and-commands.md](skills-and-commands.md#arguments) |
| `skill_dir` | Directory of the current skill. | [files-and-paths.md](files-and-paths.md#skill_dir) |
| `asset_path` | Output path of a bundled skill asset. | [files-and-paths.md](files-and-paths.md#asset_path) |
| `read_asset` | Tell the agent to read a bundled asset. | [files-and-paths.md](files-and-paths.md#read_asset) |
| `run_script` | Tell the agent to run a bundled script. | [files-and-paths.md](files-and-paths.md#run_script) |
| `instructions_path` | The host's instruction file path. | [files-and-paths.md](files-and-paths.md#instructions_path) |
| `rules_dir` | The host's rules directory. | [files-and-paths.md](files-and-paths.md#rules_dir-skills_dir-memory_dir) |
| `skills_dir` | The host's skills directory. | [files-and-paths.md](files-and-paths.md#rules_dir-skills_dir-memory_dir) |
| `memory_dir` | The host's agent memory directory. | [files-and-paths.md](files-and-paths.md#rules_dir-skills_dir-memory_dir) |
| `plugin_root` | Root directory of the current plugin package. | [files-and-paths.md](files-and-paths.md#plugin_root) |
| `plugin_manifest` | Manifest path of the current plugin package. | [files-and-paths.md](files-and-paths.md#plugin_manifest) |
| `supports` | Test whether an operation is verified on this host. | [tools-and-mcp.md](tools-and-mcp.md#supports) |
| `available` | Test whether a named artifact can be addressed. | [tools-and-mcp.md](tools-and-mcp.md#available) |
| `tool` | The host's name for a canonical tool. | [tools-and-mcp.md](tools-and-mcp.md#tool) |
| `tool_label` | A tool name for prose. | [tools-and-mcp.md](tools-and-mcp.md#tool_label) |
| `require_tool` | Tell the agent to verify a tool before continuing. | [tools-and-mcp.md](tools-and-mcp.md#require_tool) |
| `discover_tool` | Tell the agent to look up a tool and check its schema. | [tools-and-mcp.md](tools-and-mcp.md#discover_tool) |
| `require_mcp` | Tell the agent to verify an MCP server connection. | [tools-and-mcp.md](tools-and-mcp.md#require_mcp) |
| `mcp_tool` | Verify an MCP server and resolve one of its tools. | [tools-and-mcp.md](tools-and-mcp.md#mcp_tool) |
| `model` | The resolved model for a role or tier. | [models.md](models.md#model) |
| `model_tier` | The tier of a role. | [models.md](models.md#model_tier) |
| `reasoning_effort` | The reasoning effort of a role. | [models.md](models.md#reasoning_effort) |
| `ask` | Ask the user one question. | [questions-and-approval.md](questions-and-approval.md#ask) |
| `choose` | Ask a question with options and a recommendation. | [questions-and-approval.md](questions-and-approval.md#choose) |
| `ask_many` | Ask several questions in order. | [questions-and-approval.md](questions-and-approval.md#ask_many) |
| `notify` | Tell the user something. | [questions-and-approval.md](questions-and-approval.md#notify) |
| `confirm` | Require a yes before an action. | [questions-and-approval.md](questions-and-approval.md#confirm-require_approval-approve_plan) |
| `require_approval` | Require explicit approval before an action. | [questions-and-approval.md](questions-and-approval.md#confirm-require_approval-approve_plan) |
| `approve_plan` | Require approval of a plan. | [questions-and-approval.md](questions-and-approval.md#confirm-require_approval-approve_plan) |
| `readonly` | Ask the agent to avoid changes. | [questions-and-approval.md](questions-and-approval.md#readonly) |
| `restrict_tools` | Limit the agent to a list of tools. | [questions-and-approval.md](questions-and-approval.md#restrict_tools) |
| `plan` | Ask for an ordered plan with completion checks. | [questions-and-approval.md](questions-and-approval.md#plan) |
| `enter_plan_mode` | Draft a plan and wait for approval. | [questions-and-approval.md](questions-and-approval.md#enter_plan_mode) |
| `task_create` | Add a task to the task list. | [tasks.md](tasks.md#task_create) |
| `task_start` | Mark a task in progress. | [tasks.md](tasks.md#task_start) |
| `task_update` | Add detail to a task. | [tasks.md](tasks.md#task_update) |
| `task_get` | Read one task's status. | [tasks.md](tasks.md#task_get) |
| `task_list` | Read the whole task list. | [tasks.md](tasks.md#task_list) |
| `task_stop` | Stop a task and record why. | [tasks.md](tasks.md#task_stop) |
| `task_done` | Verify a task's checks, then mark it done. | [tasks.md](tasks.md#task_done) |
| `task_blocked` | Mark a task blocked with a reason. | [tasks.md](tasks.md#task_blocked) |
| `checkpoint` | Record goal, decisions and next step in a file. | [context.md](context.md#checkpoint) |
| `save_context` | Save the context needed to resume. | [context.md](context.md#save_context) |
| `restore_context` | Reload saved context and check it is current. | [context.md](context.md#restore_context) |
| `summarize_context` | Summarize goal, decisions and open questions. | [context.md](context.md#summarize_context) |
| `remember` | Record durable context. | [context.md](context.md#remember) |

`weaft targets --operations` also lists capability names such as `delegate_worktree`, `read_file` and
`session_start`. You can pass them to `supports`, and the tool names to `tool`, but they are not macros.
