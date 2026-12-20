---
name: check
description: Review changes in Alpha.
---

Review changes on codex.
Find and verify the installed package root from the containing skill directory. Read the complete role prompt from `roles/reviewer.md` under that root. Include the complete installed role prompt in `message` and pass the verified installed package root as an explicit allowed input in the same message.

Before launching, stop if any of the following applies and report the specific reason. For mandatory isolation, also report `isolation: unavailable` and keep the review gate pending.

- The exposed schema cannot start with fresh history.
- `message` is unavailable.
- The v2 schema lacks `task_name`.
- The installed package root cannot be verified.
- The complete installed role prompt cannot be obtained.

Use the launch that matches the exposed `spawn_agent` schema. Replace `<message>` with the task message and `<task-name>` with a unique task name.

- v1: `{"message": "<message>", "fork_context": false}`
- v2: `{"message": "<message>", "task_name": "<task-name>", "fork_turns": "none"}`
Summarize the result.
