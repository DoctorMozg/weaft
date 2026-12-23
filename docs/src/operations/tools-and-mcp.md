# Tools and MCP

Operations that ask what a host can do, print the host's name for a tool, and tell the agent to
check that a tool or MCP server is there before it continues.

```jinja
{% from "weaft/ops.j2" import supports, require_tool %}
{% if supports("read_file") %}
{{ require_tool("read_file") }}
{% else %}
Ask the user for the file contents before continuing.
{% endif %}
```

On Claude Code and opencode the `if` branch renders:

```text
Verify that `Read` is available before continuing. Stop if unavailable.
```

```text
Verify that `read` is available before continuing. Stop if unavailable.
```

On Cursor, `supports("read_file")` is false and the `else` text renders.

weaft knows a fixed set of portable names, listed in [portable tool names](#portable-tool-names).
Anything else, such as a third-party tool, goes through
[`discover_tool`](#discover_tool) as free text.

## Host support

Levels as reported by `weaft targets --operations`. `supports`, `available` and `tool` are
template functions. Each portable tool name has its own row in the report.

| Operation | Claude Code | Cursor | AGENTS.md | opencode | Codex | Antigravity | Pi |
| --- | --- | --- | --- | --- | --- | --- | --- |
| `tool` | unverified | unverified | unverified | unverified | unverified | unverified | unverified |
| `tool_label` | prose | prose | prose | prose | prose | prose | prose |
| `require_tool` | unverified | unverified | unverified | unverified | unverified | unverified | unverified |
| `discover_tool` | unverified | unverified | unverified | unverified | unverified | unverified | unverified |
| `require_mcp` | unverified | unverified | unsupported | unverified | unverified | unsupported | unsupported |
| `mcp_tool` | unverified | unverified | unsupported | unverified | unverified | unsupported | unsupported |

The same levels apply in subagents. See
[support and availability](../portable-operations.md#support-and-availability) for what each level
means. `unverified` on `require_mcp` and `mcp_tool` does not describe what the macros do. They
depend on whether weaft writes the server, covered under [`require_mcp`](#require_mcp).

## Portable tool names

The real name each host gives the tool. A dash means weaft has no verified name for that host.

| Portable name | Claude Code | Cursor | AGENTS.md | opencode | Codex | Antigravity | Pi |
| --- | --- | --- | --- | --- | --- | --- | --- |
| `read_file` | `Read` | - | - | `read` | - | `read_file` | `read` |
| `search_text` | `Grep` | - | - | `grep` | - | - | - |
| `edit_file` | `Edit` | - | - | `edit` | `apply_patch` | `edit_file` | `edit` |
| `shell` | `Bash` | - | - | `shell` | - | `run_command` | `bash` |
| `web_search` | `WebSearch` | - | - | - | - | `search_web` | - |
| `web_fetch` | `WebFetch` | - | - | `webfetch` | - | - | - |
| `ask_user` | `AskUserQuestion` | - | - | `question` | - | `ask_question` (label only) | - |
| `tool_search` | `ToolSearch` | - | - | - | - | `tool_search` (label only) | - |
| `subagent` | `Task` | `Agent` | - | `Task` | `spawn_agent` | `invoke_subagent` | `subagent` (extension only) |
| `delegate_worktree` | `Agent` | - | - | - | - | - | - |
| `send_message` | `SendMessage` (label only) | - | - | - | `send_input` | `send_message` | - |
| `task_create` | `TaskCreate` (label only) | - | - | - | - | `update_steps` (label only) | - |

Pi names `subagent` only when the project enables the `pi-subagents` extension with
`targets.pi.subagents: pi-subagents-0.90.0`. Without it Pi has no subagents.

"Label only" means [`tool_label`](#tool_label) returns the name and [`tool`](#tool) fails. A name
resolves through `tool` only when the host's level for that operation is `native` or `adapted` in
the calling context. In a subagent template, `tool` also fails for `subagent`,
`delegate_worktree`, `send_message` and `task_create` on every host, and for `ask_user` on Claude
Code. `ask_user` on Antigravity and `task_create` everywhere are prose operations, so they never
resolve through `tool`.

## `supports`

True when the operation's level is `native` or `adapted` for the host and the calling context. It
is false for `prose`, `unsupported` and `unverified`.

```jinja
supports(operation)
```

| Parameter | Default | Meaning |
| --- | --- | --- |
| `operation` | required | Any operation or tool name from `weaft targets --operations`. |

`supports("delegate")` is true on Claude Code and Codex and false on AGENTS.md. A name that is not
in the report fails the build with `unknown operation "<name>" for <host>`.

## `available`

True when the target host can address a named thing in this package.

```jinja
available(kind, name)
```

| Parameter | Default | Meaning |
| --- | --- | --- |
| `kind` | required | One of `skill`, `subagent`, `command`, `asset`, `mcp`, `tool`. |
| `name` | required | The artifact, asset path, server or tool name. |

```jinja
{% if available("asset", "schema.json") %}...{% endif %}
```

For one project the results differ by host:

| Query | Claude Code | Cursor | Codex |
| --- | --- | --- | --- |
| `available("skill", "other")` | true | true | true |
| `available("subagent", "rev")` | true | true | true |
| `available("asset", "a.txt")` | true | false | true |
| `available("command", "x")` | false | false | false |
| `available("tool", "shell")` | true | false | false |

`tool` follows the same rule as [`tool`](#tool). An unknown `kind` fails with
`unknown reference kind <kind>`. A name containing `\`, `:` or `..`, or a `/` outside `asset`,
fails with `invalid <kind> reference`. A query creates no dependency between artifacts.

## `tool`

Prints the host's verified name for a portable tool.

```jinja
tool(name, fallback=none)
```

| Parameter | Default | Meaning |
| --- | --- | --- |
| `name` | required | A portable name from the table above. |
| `fallback` | `none` | Text to print when the host has no verified name. |

```jinja
{% from "weaft/ops.j2" import tool %}
Use `{{ tool("shell", fallback="your shell tool") }}` to run the tests.
```

Claude Code prints `Bash`. Codex has no verified `shell`, so it prints the fallback:

```text
Use `Bash` to run the tests.
```

```text
Use `your shell tool` to run the tests.
```

Without a fallback, the build fails:

```text
  × template render failed for codex: s
  ├─▶ invalid operation: codex: unavailable tool "shell" (in <string>:3)
  ╰─▶ portable operation failed
```

A name outside the portable set fails with `unknown operation`. In a template that imports
`weaft/ops.j2`, a literal vendor tool name or a `host.id` switch between two names is flagged by
[WLT007](../rules/wlt007.md).

## `tool_label`

Prints the host's name for a tool in prose, even when the agent cannot call it in this context.

```jinja
tool_label(name, fallback=none)
```

Parameters match [`tool`](#tool). `tool_label` skips the support check, so it names tools that
`tool` rejects. It gives `SendMessage` and `TaskCreate` on Claude Code, and `ask_question` on
Antigravity. It leaves tool grants unchanged. A known name that the host lacks, with no fallback, fails with
`no tool label for "<name>"`.

```jinja
{% from "weaft/ops.j2" import tool_label %}
Track progress with {{ tool_label("task_create", fallback="a checklist") }}.
```

```text
Track progress with TaskCreate.
```

On Codex the same line reads `Track progress with a checklist.`.

## `require_tool`

Tells the agent to confirm a tool exists before it goes on.

```jinja
require_tool(name)
```

| Parameter | Default | Meaning |
| --- | --- | --- |
| `name` | required | A portable name. |

The output is the sentence shown at the top of the page, built on [`tool`](#tool). It has the same
build errors, including on hosts with no verified name. Wrap the call in `supports(name)` to
choose a different instruction on those hosts.

## `discover_tool`

Tells the agent to find a tool that weaft cannot name and to read its schema before use.

```jinja
discover_tool(name)
```

| Parameter | Default | Meaning |
| --- | --- | --- |
| `name` | required | Free text. weaft prints it unchanged and checks nothing. |

```jinja
{{ discover_tool("T3 delegate_task") }}
```

```text
Look up the installed tool for T3 delegate_task and check its schema before use.
```

It never fails and renders the same on every host.

## `require_mcp`

Tells the agent to confirm that a configured MCP server is connected.

```jinja
require_mcp(server)
```

| Parameter | Default | Meaning |
| --- | --- | --- |
| `server` | required | A key under `mcp_servers` in `weaft.yaml`. |

```yaml
# weaft.yaml
mcp_servers:
  fs:
    command: npx
    args: ["-y", "@modelcontextprotocol/server-filesystem", "."]
```

```jinja
{{ require_mcp("fs") }}
```

```text
Verify that the configured MCP server `fs` is connected before continuing. Stop if unavailable.
```

Only Claude Code writes `mcp_servers` today (to `.mcp.json`). On the other six hosts the kind is
dropped with a [WLC001](../rules/wlc001.md) warning, so the server is not part of the output and the
call fails:

```text
  × template render failed for codex: s
  ├─▶ invalid operation: codex: unavailable mcp "fs" (in weaft/ops.j2:80)
  ╰─▶ portable operation failed
```

An undeclared server fails the same way on Claude Code. Use `available("mcp", name)` to render an
alternative. weaft checks the declaration. The agent checks the live connection at runtime.

## `mcp_tool`

Like [`require_mcp`](#require_mcp), and then tells the agent to resolve one tool on that server by
the name the server advertises.

```jinja
mcp_tool(server, name)
```

| Parameter | Default | Meaning |
| --- | --- | --- |
| `server` | required | A key under `mcp_servers`. |
| `name` | required | The tool's name on the server. weaft does not check it. |

```jinja
{{ mcp_tool("fs", "read_text_file") }}
```

```text
Verify that the configured MCP server `fs` is connected before continuing. Stop if unavailable. Resolve `read_text_file` on that server using its advertised name.
```

Availability and errors match `require_mcp`.
