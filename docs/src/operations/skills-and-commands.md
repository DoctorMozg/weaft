# Skills and commands

Operations that point one artifact at another skill or command, and that pass the user's arguments
through. Import them from `weaft/ops.j2` like every [portable operation](../portable-operations.md).

```jinja
{% from "weaft/ops.j2" import invoke_skill, skill_path, arguments %}
{{ invoke_skill("changelog", "the new version") }}
```

Names resolve inside the package that holds the calling artifact: the project for a flat project,
the plugin for a plugin collection. A skill in another plugin is `unavailable`. An artifact that
the host does not write, because of `targets.supported` or a dropped kind, is `unavailable` too.

## Host support

Levels as reported by `weaft targets --operations`. Where the top-level and subagent contexts
differ, the cell reads `top-level / subagent`. See
[support and availability](../portable-operations.md#support-and-availability) for what each level
means.

| Operation | Claude Code | Cursor | AGENTS.md | opencode | Codex | Antigravity | Pi |
| --- | --- | --- | --- | --- | --- | --- | --- |
| `invoke_skill` | native | prose | prose | prose | prose | native | native |
| `invoke_command` | prose | prose | prose | prose | prose | prose | prose |
| `arguments` | unverified | unverified | unverified | unverified | unverified | unverified | unverified |
| `skill_path` | adapted / unverified | adapted / unverified | adapted / unverified | adapted / unverified | adapted / unverified | adapted / unverified | adapted / unverified |

`native` on `invoke_skill` means the host has slash commands. It does not change the rendered text,
which is the same sentence on every host. The macros do not check the support level. Only
`supports("invoke_skill")` does. Subagent templates can still call `skill_path`, although the report
lists it as unverified there.

## `invoke_skill`

Renders one sentence that tells the agent to use another skill, with the path where the host
finds it.

```jinja
invoke_skill(name, args="")
```

| Parameter | Default | Meaning |
| --- | --- | --- |
| `name` | required | Name of a skill in the same package. No `/`, `\`, `:` or `..`. |
| `args` | `""` | Text appended after `with`. Passed through unchanged. |

```jinja
{% from "weaft/ops.j2" import invoke_skill %}
{{ invoke_skill("changelog", "the new version") }}
```

Claude Code:

```text
Use the skill `changelog` at `skills/changelog/SKILL.md` with the new version.
```

Cursor folds skills into rules, so the path changes:

```text
Use the skill `changelog` at `rules/changelog.mdc` with the new version.
```

Every call records a reference from the calling artifact to the target. A loop fails the build:

```text
weaft::compile::render

  × template render failed for claude-code: b
  ├─▶ invalid operation: cyclic operation reference: /skill/b -> /skill/a (in
  │   weaft/ops.j2:59)
  ╰─▶ portable operation failed
```

A name that does not resolve is also an error:

```text
  × template render failed for claude-code: s
  ├─▶ invalid operation: claude-code: unavailable skill "missing" (in weaft/
  │   ops.j2:59)
  ╰─▶ portable operation failed
```

Guard optional calls with `available("skill", name)` (see [tools and MCP](tools-and-mcp.md)).
The operation has no fallback and raises no warning. Forgetting the import fails with
`unknown function: invoke_skill is unknown`.

## `invoke_command`

Renders one sentence that tells the agent to run a command from the command's emitted path.

```jinja
invoke_command(name, args="")
```

| Parameter | Default | Meaning |
| --- | --- | --- |
| `name` | required | Name of a command in the same package. |
| `args` | `""` | Text appended after `with`. Passed through unchanged. |

Today every host drops the `command` kind in both project and plugin scope (see the
[capability matrix](../capability-matrix.md)). The source `commands/ship.md` builds with a
[WLC001](../rules/wlc001.md) warning, and `invoke_command("ship")` fails on all seven hosts:

```text
weaft::compile::render

  × template render failed for claude-code: s
  ├─▶ invalid operation: claude-code: unavailable command "ship" (in weaft/
  │   ops.j2:62)
  ╰─▶ portable operation failed
```

`available("command", "ship")` returns `false` everywhere, so a guarded call renders the `else`
branch. Use [`invoke_skill`](#invoke_skill) for workflows that need to run on a host today.

## `arguments`

Names the arguments the user passed to the current skill, in the host's own placeholder.

```jinja
arguments()
```

```jinja
{% from "weaft/ops.j2" import arguments %}
Entry request: {{ arguments() }}
```

Claude Code emits its placeholder:

```text
Entry request: $ARGUMENTS
```

Every other host gets plain prose:

```text
Entry request: the user's request
```

The macro only looks at `host.id`, so it renders in skills, subagents and instructions alike. It
never fails.

## `skill_path`

Prints the path of another skill's emitted file, relative to the host's output directory.

```jinja
skill_path(name)
```

| Parameter | Default | Meaning |
| --- | --- | --- |
| `name` | required | Name of a skill in the same package. |

```jinja
{% from "weaft/ops.j2" import skill_path %}
Path: {{ skill_path("changelog") }}
```

| Host | Result |
| --- | --- |
| Claude Code | `skills/changelog/SKILL.md` |
| Cursor | `rules/changelog.mdc` |
| AGENTS.md | `AGENTS.md` |
| opencode | `.opencode/skills/changelog/SKILL.md` |
| Codex | `.agents/skills/changelog/SKILL.md` |
| Antigravity | `.agents/skills/changelog/SKILL.md` |
| Pi | `.pi/skills/changelog/SKILL.md` |

In a plugin collection the path includes the package directory, for example
`plugins/kit/skills/probe/SKILL.md` on Claude Code. The result is a compiler output path. For where
a host looks for skills in a repository, see [`skills_dir`](files-and-paths.md#rules_dir-skills_dir-memory_dir). The
errors are the same as for [`invoke_skill`](#invoke_skill), without the cycle check.
