# Questions and approval

Operations that ask the user, gate an action on a reply, restrict what the agent may do, or ask it to
plan first. Import them from `weaft/ops.j2`. `ask` is also imported automatically in skills and
subagents.

```jinja
{% from "weaft/ops.j2" import choose, confirm, readonly %}
```

See [Portable operations](../portable-operations.md) for imports and the full operation list.

## Instruction or enforcement

Every operation on this page renders text for the model to follow. weaft does not turn any of them
into a host-enforced gate. The compiler emits no permission settings, hooks or tool grants for them.

| Operation | What the text asks for | Who enforces it |
| --- | --- | --- |
| `ask`, `choose`, `ask_many` | Call the host's question tool, or ask in chat | The model. The host provides the tool where one exists |
| `notify` | Tell the user something | The model |
| `confirm`, `require_approval`, `approve_plan` | Stop unless the user answers yes | The model |
| `readonly` | Do not modify files or external state | The model |
| `restrict_tools` | Use only the listed tools | The model |
| `plan`, `enter_plan_mode` | Write a plan first | The model |

A model can ignore any of these. To make a restriction binding, set it on the subagent itself, where
the host reads it. See [Enforce a restriction](#enforce-a-restriction).

## `ask`

Renders a question for the user. Use the host's question tool when it has one, and a prose request
otherwise.

```jinja
ask(question, options=[], multi=false, subagent=false)
```

| Parameter | Default | Meaning |
| --- | --- | --- |
| `question` | required | Question text, printed inside double quotes without escaping. |
| `options` | `[]` | Choices, printed as `(options: a, b)`. Empty prints none. |
| `multi` | `false` | Adds "The user may select more than one option." Only when `options` is set. |
| `subagent` | `false` | Renders as if called inside a subagent. Subagent bodies are detected automatically. |
| `fallback` | `none` | `weaft/ops.j2` only. `"chat"` or `"error"`. See below. |

Two macros share the name `ask`:

- The auto-imported one comes from `weaft/ask.j2`. Skills and subagents get it without an import. It
  has no `fallback`.
- The one in `weaft/ops.j2` wraps it and adds `fallback`. Import it to use that parameter. An
  explicit import shadows the automatic one for that template.

Without `fallback`, both render the same text. In an instruction, nothing is imported
automatically. Import `ask` from either module.

`fallback` applies only when the host's `ask` support is below `native`. That is every host except
Claude Code and OpenCode at the top level, and every host except OpenCode in a subagent. It also
applies when you pass `subagent=true` on a host whose question tool is unavailable in subagents.

- `fallback="chat"` renders `Ask the user in chat: "..."` and reports [WLT006](../rules/wlt006.md).
- `fallback="error"` fails the build on those hosts.

```jinja
{% from "weaft/ops.j2" import ask %}
{{ ask("Which files should I delete?", options=["build/", "dist/"]) }}
```

Claude Code uses its question tool at the top level:

```text
Use the `AskUserQuestion` tool to ask the user: "Which files should I delete?" (options: build/, dist/).
```

OpenCode names its tool `question`. Cursor's tool is non-blocking and has no fixed name:

```text
Use the ask question tool to ask the user: "Which files should I delete?" (options: build/, dist/). You may keep working while you wait for the reply.
```

Codex has no structured tool. It prints its host-specific sentence, then the question:

```text
Ask the user before crossing the sandbox boundary; Codex gates approvals itself. Ask the user: "Which files should I delete?" (options: build/, dist/).
```

AGENTS.md, Antigravity and Pi print `Ask the user explicitly before any destructive action.` in
front of the question. Inside a Claude Code subagent the question tool is unavailable, so the macro
prints `Pause and ask the user explicitly in chat before proceeding.` and then the question.

With `fallback="chat"` on Cursor:

```text
Ask the user in chat: "Pick a scope" (options: x, y).
```

The build prints `warning[WLT006 operation-fallback]: using chat fallback for question (fb → cursor)`.

**Host support.** `ask_many` and `choose` use this table too.

| | claude-code | cursor | agents-md | opencode | codex | antigravity | pi |
| --- | --- | --- | --- | --- | --- | --- | --- |
| `ask`, top level | native | prose | prose | native | prose | prose | prose |
| `ask`, subagent | prose | prose | prose | native | prose | prose | prose |
| `choose`, `ask_many`, top level | adapted | prose | prose | adapted | prose | prose | prose |
| `choose`, `ask_many`, subagent | prose | prose | prose | adapted | prose | prose | prose |

**Failure.** An unknown `fallback` value fails the build with `invalid question fallback`.
[WLC006](../rules/wlc006.md) warns at lint time that a body asks on a host with no question
primitive. [WLC007](../rules/wlc007.md) warns when a subagent asks on a host that excludes the tool
from subagents.

## `choose`

Asks the user to pick from a list, optionally with a recommendation.

```jinja
choose(question, options, recommended=none, multi=false)
```

| Parameter | Default | Meaning |
| --- | --- | --- |
| `question` | required | Question text. |
| `options` | required | Non-empty list of choices. |
| `recommended` | `none` | One of `options`. Appends `Recommend "<value>" and let the user choose.` |
| `multi` | `false` | Allow several selections. |

```jinja
{{ choose("Pick a scope", ["local", "global"], recommended="local") }}
```

Claude Code:

```text
Use the `AskUserQuestion` tool to ask the user: "Pick a scope" (options: local, global). Recommend "local" and let the user choose.
```

Cursor:

```text
Use the ask question tool to ask the user: "Pick a scope" (options: local, global). You may keep working while you wait for the reply. Recommend "local" and let the user choose.
```

Support is in the [`ask` table](#ask). **Failure.** An empty `options` fails with `choose requires at
least one option`. A `recommended` value outside `options` fails with `choose recommendation must be
one of the listed options`.

## `ask_many`

Renders one `ask` per entry, each on its own line. It does not combine them into one tool call.

```jinja
ask_many(questions)
```

| Parameter | Default | Meaning |
| --- | --- | --- |
| `questions` | required | List. Each entry is a string, or a mapping with `question` and optional `options` and `multi`. |

```jinja
{{ ask_many(["What is the deadline?", {"question": "Which files?", "options": ["notes.md", "plan.md"], "multi": true}]) }}
```

Claude Code:

```text
Use the `AskUserQuestion` tool to ask the user: "What is the deadline?".
Use the `AskUserQuestion` tool to ask the user: "Which files?" (options: notes.md, plan.md). The user may select more than one option.
```

Codex:

```text
Ask the user before crossing the sandbox boundary; Codex gates approvals itself. Ask the user: "What is the deadline?".
Ask the user before crossing the sandbox boundary; Codex gates approvals itself. Ask the user: "Which files?" (options: notes.md, plan.md). The user may select more than one option.
```

Support is in the [`ask` table](#ask).

## `notify`

Tells the user something without waiting for an answer.

```jinja
notify(message)
```

```jinja
{{ notify("Starting the migration") }}
```

Every host renders the same line:

```text
Tell the user: "Starting the migration".
```

**Host support.** All seven hosts report `prose` at the top level and in subagents. It cannot fail.

## `confirm`, `require_approval`, `approve_plan`

Asks a yes or no question and stops the workflow unless the user says yes. The optional action runs
only after approval. `require_approval` and `approve_plan` render the same text and take the same
arguments.

```jinja
confirm(question, action="", enforce=false)
require_approval(question, action="", enforce=false)
approve_plan(question="Approve this plan?", action="", enforce=false)
```

| Parameter | Default | Meaning |
| --- | --- | --- |
| `question` | required (`"Approve this plan?"` for `approve_plan`) | The yes or no question. |
| `action` | `""` | Text to run after approval. A `{% call %}` block replaces it. |
| `enforce` | `false` | `true` fails the build. See [Enforce a restriction](#enforce-a-restriction). |

```jinja
{% call confirm("Apply the plan?") %}Run the approved changes.{% endcall %}
```

On Claude Code at the top level, and on OpenCode, the question goes through the question tool with
`Yes` and `No` as options:

```text
Use the `AskUserQuestion` tool to ask the user: "Apply the plan?" (options: Yes, No).
Wait for an explicit affirmative reply before proceeding. If the user declines, gives an ambiguous answer, cancels, or does not reply, stop.

Only after approval:

Run the approved changes.
```

Every other host, and Claude Code subagents, ask in prose:

```text
Ask the user to confirm: "Apply the plan?" (options: Yes, No).
Wait for an explicit affirmative reply before proceeding. If the user declines, gives an ambiguous answer, cancels, or does not reply, stop.

Only after approval:

Run the approved changes.
```

Without an action, the `Only after approval:` part is omitted. The three differ only in the default question. Pick the name that reads best at the call site.

**Host support.** All seven hosts report `prose` for `confirm`, `require_approval` and
`approve_plan` at the top level and in subagents. The tool used for the question is a separate
matter. See the [`ask` table](#ask).

**Failure.** `enforce=true` fails the build on every host.

## `readonly`

Asks the agent to inspect without changing anything.

```jinja
readonly(enforce=false)
```

```jinja
{{ readonly() }}
```

All hosts render the same line:

```text
Inspect the relevant material without modifying files or external state.
```

## `restrict_tools`

Asks the agent to use only the listed tools. An empty list asks it to use none.

```jinja
restrict_tools(tools, enforce=false)
```

| Parameter | Default | Meaning |
| --- | --- | --- |
| `tools` | required | List of tool names, printed as written. weaft does not translate them. |
| `enforce` | `false` | `true` fails the build. |

```jinja
{{ restrict_tools(["Read", "Grep"]) }}
{{ restrict_tools([]) }}
```

```text
Use only these tools: Read, Grep. Stop if they cannot complete the task.
Work without using tools.
```

**Host support for `readonly` and `restrict_tools`.** Both are `prose` at the top level on all hosts.
In a subagent, two cells differ.

| | claude-code | cursor | agents-md | opencode | codex | antigravity | pi |
| --- | --- | --- | --- | --- | --- | --- | --- |
| `readonly`, subagent | prose | native | prose | prose | prose | prose | prose |
| `restrict_tools`, subagent | native | prose | prose | prose | prose | prose | prose |

`native` here reports that the host has a subagent frontmatter field for this: `readonly:` on
Cursor, `tools:` on Claude Code. The macro still renders the same prose line. The field is what
restricts the agent. See [Enforce a restriction](#enforce-a-restriction).

**Failure.** `enforce=true` fails the build, including in the `native` cells.

## Enforce a restriction

Passing `enforce=true` to `confirm`, `require_approval`, `approve_plan`, `readonly` or
`restrict_tools` fails the build on all seven hosts, at the top level and in subagents, whatever the
support level. It is a guard for authors who assume the macro blocks anything:

```text
  × template render failed for claude-code: e
  ├─▶ invalid operation: claude-code: readonly requires host enforcement; this
  │   operation emits instructions only (in weaft/ops.j2:209)
  ╰─▶ portable operation failed
```

Cursor fails the same way with `cursor:` in the message, even though it reports `native` for
`readonly` in subagents. Leave `enforce` at `false` and put the restriction on the subagent.

Author `tools` and `readonly` in the subagent frontmatter, then check what each host receives. This
subagent:

```markdown
---
name: checker
description: Checks things.
tools: [Read, Grep]
readonly: true
---
```

becomes:

| Host | Result (observed with `weaft preview` and `weaft lint`) |
| --- | --- |
| claude-code | `tools` (Read, Grep) and `disallowedTools` (Write, Edit, NotebookEdit) |
| cursor | `readonly: true`. `tools` is not emitted ([WLC003](../rules/wlc003.md)) |
| opencode | Neither is emitted ([WLC003](../rules/wlc003.md)) |
| codex | Neither is emitted ([WLC003](../rules/wlc003.md)) |
| antigravity | Error ([WLC018](../rules/wlc018.md)) for both |
| agents-md, pi | The subagent is dropped (WLC001) |

On OpenCode and Codex the prose lines from `readonly` and `restrict_tools` are the only restriction,
so treat them as advice. This table covers what weaft writes, not how a host applies it. See the [target pages](../targets/index.md) and
[frontmatter reference](../reference/frontmatter.md).

## `plan`

Asks the agent to write an ordered plan with a check per step. A call block adds your own
requirements underneath.

```jinja
plan(goal="")
```

| Parameter | Default | Meaning |
| --- | --- | --- |
| `goal` | `""` | Appended as `for <goal>`. |

```jinja
{% call plan("the release") %}Include a rollback step.{% endcall %}
```

```text
Write an ordered plan for the release. Give each step an observable completion check.

Include a rollback step.
```

The text is the same on every host.

## `enter_plan_mode`

Asks the agent to draft a plan and wait for approval before implementing. It does not switch the host
into a plan mode. weaft emits only the text.

```jinja
enter_plan_mode()
```

```text
Inspect the relevant material and draft a plan. Wait for the user's approval before implementing it.
```

Pair it with `approve_plan` to ask for that approval.

**Host support for `plan` and `enter_plan_mode`.** `prose` on all seven hosts, top level and
subagent. Neither can fail.
