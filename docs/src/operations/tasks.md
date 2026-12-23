# Tasks

Operations that ask the agent to keep a task list. They render instructions, and weaft does not
create tasks or call a host task tool.

```jinja
{% from "weaft/ops.j2" import task_create, task_start, task_done %}
```

Every task operation renders the same text on all seven hosts. The text refers to "the current task
list" and leaves it to the agent to use whatever task tool or note it has. Some hosts have a native
task tool, such as `TaskCreate` on Claude Code and `update_steps` on Antigravity. These operations do
not name it.

**Host support, all operations on this page.** `prose` in both contexts.

| | claude-code | cursor | agents-md | opencode | codex | antigravity | pi |
| --- | --- | --- | --- | --- | --- | --- | --- |
| Top level | prose | prose | prose | prose | prose | prose | prose |
| Subagent | prose | prose | prose | prose | prose | prose | prose |

**Failure.** None of the macros has a build-time check beyond its required arguments.

## `task_create`

Adds a task to the list.

```jinja
task_create(title, detail="")
```

| Parameter | Default | Meaning |
| --- | --- | --- |
| `title` | required | Task name, printed in double quotes. |
| `detail` | `""` | Appended as `Include: <detail>`. |

```jinja
{{ task_create("Migrate data", "Use the staging copy first.") }}
{{ task_create("Write tests") }}
```

```text
Add a task named "Migrate data" to the current task list. Include: Use the staging copy first.
Add a task named "Write tests" to the current task list.
```

## `task_start`

Marks a task as in progress.

```jinja
task_start(task)
```

```jinja
{{ task_start("Migrate data") }}
```

```text
Mark "Migrate data" as in progress in the current task list.
```

## `task_update`

Records new information on a task.

```jinja
task_update(task, detail)
```

```jinja
{{ task_update("Migrate data", "Schema step finished.") }}
```

```text
Update "Migrate data" in the current task list with: Schema step finished.
```

## `task_get`

Reads one task's status and details.

```jinja
task_get(task)
```

```jinja
{{ task_get("Migrate data") }}
```

```text
Read the current status and details of "Migrate data" from the task list.
```

## `task_list`

Reads the whole list.

```jinja
task_list()
```

```text
Read the current task list and report each task's status.
```

## `task_stop`

Stops work on a task and records why.

```jinja
task_stop(task, reason="")
```

| Parameter | Default | Meaning |
| --- | --- | --- |
| `task` | required | Task name. |
| `reason` | `""` | Appended as `Record the reason: <reason>`. |

```jinja
{{ task_stop("Write tests", "Scope changed.") }}
{{ task_stop("Write tests") }}
```

```text
Stop work on "Write tests" and record it as stopped. Record the reason: Scope changed.
Stop work on "Write tests" and record it as stopped.
```

## `task_done`

Asks the agent to check a task's completion criteria before it marks the task done.

```jinja
task_done(task)
```

```jinja
{{ task_done("Migrate data") }}
```

```text
Verify the completion checks for "Migrate data" before marking it done.
```

The text names no checks itself. Pair it with [`plan`](questions-and-approval.md#plan), which asks
for a completion check per step.

## `task_blocked`

Marks a task as blocked and records what unblocks it.

```jinja
task_blocked(task, reason)
```

```jinja
{{ task_blocked("Migrate data", "Waiting for a backup") }}
```

```text
Mark "Migrate data" as blocked and record what must be resolved: Waiting for a backup
```
