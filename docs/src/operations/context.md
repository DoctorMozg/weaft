# Context

Operations that ask the agent to write down or recall what it knows, so work survives a new session
or a context reset.

```jinja
{% from "weaft/ops.j2" import checkpoint, restore_context %}
```

They render instructions and weaft does not write the files. The agent decides how to read and write
them, and the path is printed as given. weaft does not check that it exists. The text is the same on
all seven hosts.

**Host support, all operations on this page.** `prose` in both contexts.

| | claude-code | cursor | agents-md | opencode | codex | antigravity | pi |
| --- | --- | --- | --- | --- | --- | --- | --- |
| Top level | prose | prose | prose | prose | prose | prose | prose |
| Subagent | prose | prose | prose | prose | prose | prose | prose |

**Failure.** None of the macros has a build-time check beyond its required arguments.

To use a host's memory directory as the path, pass `memory_dir()`. It resolves only on Claude Code,
where it prints `.claude/agent-memory`. On the other hosts the build fails with
`unknown project location for memory_dir`.

## `checkpoint`

Asks the agent to record its progress in a file.

```jinja
checkpoint(path)
```

| Parameter | Default | Meaning |
| --- | --- | --- |
| `path` | required | File to write, printed in backticks. |

```jinja
{{ checkpoint("notes/checkpoint.md") }}
```

```text
Record the current goal, decisions, completed checks and next step in `notes/checkpoint.md`.
```

## `save_context`

Asks the agent to save what a later session needs to resume. It tells the agent to leave out
secrets.

```jinja
save_context(path)
```

```jinja
{{ save_context("notes/context.md") }}
```

```text
Save the context needed to resume this work in `notes/context.md`, including relevant files, decisions, and open questions. Leave out secrets.
```

`checkpoint` records a fixed set of progress fields. `save_context` also asks for relevant files and
open questions.

## `restore_context`

Asks the agent to read a saved file and check that it still applies before continuing.

```jinja
restore_context(path)
```

```jinja
{{ restore_context("notes/context.md") }}
```

```text
Read `notes/context.md` and verify its current relevance before resuming the work it describes.
```

## `summarize_context`

Asks for a summary of the current work, optionally on one topic. It does not write a file.

```jinja
summarize_context(focus="")
```

| Parameter | Default | Meaning |
| --- | --- | --- |
| `focus` | `""` | Appended as `, focusing on <focus>`. |

```jinja
{{ summarize_context() }}
{{ summarize_context("open risks") }}
```

```text
Summarize the goal, decisions, results, and open questions.
Summarize the goal, decisions, results, and open questions, focusing on open risks.
```

## `remember`

Asks the agent to keep a fact for later, in a file if you give a path.

```jinja
remember(detail, path="")
```

| Parameter | Default | Meaning |
| --- | --- | --- |
| `detail` | required | The fact to keep. |
| `path` | `""` | File to record it in, printed in backticks. Without a path, the agent chooses where. |

```jinja
{{ remember("The staging database is read-only on Fridays.") }}
{{ remember("The staging database is read-only on Fridays.", path="notes/facts.md") }}
```

```text
Record this durable context: The staging database is read-only on Fridays.
Record this durable context in `notes/facts.md`: The staging database is read-only on Fridays.
```
