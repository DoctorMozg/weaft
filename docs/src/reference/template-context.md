# Template context

Everything a weaft template can read: variables, functions, macros, includes and the rules for printing values.

Templates are [MiniJinja](https://docs.rs/minijinja/2.24.0/minijinja/) 2.24 with the `loader`, `macros` and `loop_controls` features. Every render uses strict undefined behavior.

```jinja
# {{ skill.name }} on {{ host.display_name }}
{% if host.supports_subagents %}{{ ask("Which files?", options=["a", "b"]) }}{% endif %}
{% if host_is("codex", "pi") %}Prefer short answers.{% endif %}
Retries: {{ params.retries }}
```

## Variables by artifact

Only these bodies are templates: skills, subagents, instructions, skill companion Markdown and plugin-root Markdown. Commands, hooks, MCP servers, settings, plugin identity and ignore files are not rendered.

| Variable | Skill and its companions | Subagent | Instruction | Plugin-root Markdown |
| --- | --- | --- | --- | --- |
| `host` | with `host.kind` | with `host.kind` | with `host.kind` | without `host.kind` |
| `project` | yes | yes | yes | yes |
| `params` | yes | yes | yes | yes |
| `skill` | yes | no | no | no |
| `agent` | no | yes | no | no |
| `plugin` | plugin units only | plugin units only | plugin units only | plugin units only |

Plugin-root Markdown means standalone `.md` files under `shared/` and `references/`, plus opt-in READMEs. See [Plugin-root files](../plugin-packages.md#plugin-root-files).

A `when:` expression sees a smaller context: `params`, `host_is()` and the host-wide `host.*` fields. It has no `host.kind`, no `host.supports` and none of the other variables.

### `host`

`host.*` holds the facts of the host being compiled. Every host-wide field is available in every template. Values below come from rendering a skill for each host.

| Field | Type | `claude-code` | `cursor` | `agents-md` | `opencode` | `codex` | `antigravity` | `pi` |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| `id` | string | `claude-code` | `cursor` | `agents-md` | `opencode` | `codex` | `antigravity` | `pi` |
| `display_name` | string | Claude Code | Cursor | AGENTS.md (generic) | opencode | OpenAI Codex | Antigravity | Pi |
| `init_default` | bool | true | true | false | false | false | false | false |
| `supports_tool_allowlist` | bool | true | false | false | false | false | false | false |
| `supports_per_skill_model` | bool | true | false | false | false | false | false | false |
| `supports_assets` | bool | true | false | false | false | true | true | true |
| `supports_slash_commands` | bool | true | false | false | false | false | true | true |
| `supports_mcp` | bool | true | true | false | true | true | false | false |
| `supports_subagents` | bool | true | true | false | true | true | true | false |
| `subagent_tool` | string or none | Task | Agent | none | Task | none | invoke_subagent | none |
| `agent_layout` | string | claude_agents | cursor_agents | none | opencode_agents | codex_agents | antigravity_agents | none |
| `agent_supports_tools` | bool | true | false | false | false | false | false | false |
| `agent_supports_readonly` | bool | false | true | false | false | false | false | false |
| `permission_model` | string | explicit | implicit | explicit | implicit | sandboxed | explicit | explicit |
| `ask_user_support` | string | structured | non_blocking | none | structured | none | none | none |
| `ask_user_primitive` | string or none | AskUserQuestion | none | none | question | none | none | none |
| `ask_user_in_subagents` | bool | false | true | false | true | false | false | false |
| `max_skill_tokens` | int or none | 8000 | 6000 | none | none | none | none | none |
| `tokenizer` | string | cl100k_base | cl100k_base | cl100k_base | cl100k_base | o200k_base | gemini_approx | cl100k_base |
| `skill_layout` | string | claude_style | cursor_mdc | agents_md | opencode_skill | codex_skill | codex_skill | pi_skill |
| `frontmatter_dialect` | string | yaml_dashes | yaml_dashes | none | yaml_dashes | toml | yaml_dashes | yaml_dashes |

Notes on the values:

- `ask_user_support` is `structured`, `non_blocking` or the string `none`. `ask_user_primitive` is the real `none` literal when the host has no named question tool.
- `permission_model` is `explicit`, `implicit` or `sandboxed`.
- `tokenizer` names an approximation. `max_skill_tokens` is a weaft heuristic that does not come from any host.
- `agent_layout` and `frontmatter_dialect` print the literal text `none` when the host has no subagent files or no frontmatter. These are strings, so `host.agent_layout == "none"` is true.
- `frontmatter_dialect` is the host-wide value. Codex prints `toml` here because its subagent files are TOML, while `host.kind.frontmatter_dialect` for a Codex skill is `yaml_dashes`.

`host.ask_user_syntax` is the prose fallback the `ask` macro prints on hosts without a question tool:

| Host | `host.ask_user_syntax` |
| --- | --- |
| `claude-code` | Pause and ask the user explicitly in chat before proceeding. |
| `cursor` | Output a clear question in the chat panel and wait for the user's reply. |
| `agents-md` | Ask the user explicitly before any destructive action. |
| `opencode` | Use the question tool to ask the user and wait for their selection. |
| `codex` | Ask the user before crossing the sandbox boundary; Codex gates approvals itself. |
| `antigravity` | Ask the user explicitly before any destructive action. |
| `pi` | Ask the user explicitly before any destructive action. |

Misspelled fields fail the render, so a typo never silently turns a branch off. To test for a field that may not exist, use `is defined`:

```jinja
{% if host.maybe_new_field is defined %}...{% endif %}
```

### `host.kind`

`host.kind` is the capability cell of the artifact being rendered: the skill cell in a skill, the subagent cell in a subagent, the instruction cell in an instruction. It is absent in plugin-root Markdown, so reading it there is an undefined-value error.

| Field | Meaning |
| --- | --- |
| `kind` | `skill`, `subagent`, `instruction`, and so on. |
| `disposition` | `native` or `drop`. A kind folded into another prints as a map with `fold.into`. No built-in host uses it. |
| `layout.path_template` | Output path with `{name}` placeholders. |
| `layout.merge` | `true` when artifacts share one file, such as `AGENTS.md`. |
| `format` | `yaml_frontmatter_markdown`, `mdc`, `plain_markdown`, `toml` or `json`. |
| `frontmatter_dialect` | `yaml_dashes`, `toml` or `none`. |
| `field_map` | List of `{canonical, emitted, transform}` entries in emission order. |
| `budget` | `{limit, unit, severity, source}` or `none`. |

The skill cell for each host:

| Host | `layout.path_template` | `layout.merge` | `format` | `field_map` entries |
| --- | --- | --- | --- | --- |
| `claude-code` | `skills/{name}/SKILL.md` | false | `yaml_frontmatter_markdown` | 7 |
| `cursor` | `rules/{name}.mdc` | false | `mdc` | 3 |
| `agents-md` | `AGENTS.md` | true | `plain_markdown` | 0 |
| `opencode` | `.opencode/skills/{name}/SKILL.md` | false | `yaml_frontmatter_markdown` | 4 |
| `codex` | `.agents/skills/{name}/SKILL.md` | false | `yaml_frontmatter_markdown` | 4 |
| `antigravity` | `.agents/skills/{name}/SKILL.md` | false | `yaml_frontmatter_markdown` | 2 |
| `pi` | `.pi/skills/{name}/SKILL.md` | false | `yaml_frontmatter_markdown` | 2 |

Only Claude Code and Cursor have a skill `budget`. Claude Code prints `{"limit": 8000, "unit": {"tokens": "cl100k_base"}, "severity": "soft", "source": "weaft heuristic"}`. Cursor's limit is 6000. The other hosts print `none`. See the [capability matrix](../capability-matrix.md) for the cells of every kind.

### `host.supports`

`host.supports.<kind>` is `true` when the host's cell for that kind is not `drop`. The keys are `instruction`, `skill`, `subagent`, `command`, `mcp_server`, `settings`, `plugin`, `hook` and `ignore`. It reads the project-scope cell, so a kind that a host ships only inside plugin packages, such as hooks on Claude Code, is `false`.

| Kind | `claude-code` | `cursor` | `agents-md` | `opencode` | `codex` | `antigravity` | `pi` |
| --- | --- | --- | --- | --- | --- | --- | --- |
| `instruction` | true | false | true | false | true | true | false |
| `skill` | true | true | true | true | true | true | true |
| `subagent` | true | true | false | true | true | true | false |
| `mcp_server` | true | false | false | false | false | false | false |
| `settings` | true | false | false | false | false | false | false |

`command`, `plugin`, `hook` and `ignore` are `false` on all seven hosts.

### `params`

`params.<name>` holds the values of the parameters declared in `weaft.yaml`, with `--param name=value` overrides applied. Each value keeps its declared type: string, bool or int. A bool override accepts `true`, `1`, `yes`, `false`, `0` and `no`.

A parameter with no default and no override is missing from `params`. Reading it is an undefined-value error. Use `params.name | default("x")` or `params.name is defined` when that is expected. An override for an undeclared name is accepted as a string.

### `skill`

`skill.name`, `skill.description` and `skill.targets` (`{"supported": [...]}`). Companion Markdown of a directory skill sees the same `skill`.

### `agent`

`agent.name`, `agent.description`, `agent.tools` (list), `agent.model`, `agent.readonly`, `agent.is_background` and `agent.targets`. Unset values are `none`. Host override blocks are not part of `agent`.

The ask macro tests `agent is defined` to detect that it runs in a subagent, so `agent` is a reliable subagent check.

### `project`

| Field | Meaning |
| --- | --- |
| `name`, `version`, `description` | From `weaft.yaml`. |
| `meta` | `{authors, tags}`. |
| `targets` | `{supported: [...]}` as written in the manifest. |
| `parameters` | Declarations: `{type, default, description}` per name. |
| `settings`, `mcp_servers`, `ignore` | The manifest singletons as authored. |
| `plugin` | The project-level plugin identity, or `none`. Not the same as the `plugin` variable. |

Lint settings, `plugins_dir`, `marketplace`, `model_profiles`, `template_imports` and `shared_resources` are not exposed.

### `plugin`

Inside a plugin of a collection: `plugin.name`, `plugin.description` (empty string when absent) and `plugin.version` (`none` when absent). Outside a collection the name does not exist, and `{{ plugin.name }}` is an undefined-value error. Test with `plugin is defined`.

## `host_is(...)`

`host_is("claude-code", "codex")` is `true` when the current host is any listed ID. It works in bodies and in `when:` expressions.

```jinja
{% if host_is("cursor") %}...{% endif %}
```

An ID that is not one of `claude-code`, `cursor`, `agents-md`, `opencode`, `codex`, `antigravity` or `pi` is a render error: ``unknown host `claud-code`; known hosts: claude-code, cursor, agents-md, opencode, codex, antigravity, pi``.

## Macros and imports

| Name | Where it is available without an import |
| --- | --- |
| `ask(question, options=[], multi=false, subagent=false)` | Skills, subagents and skill companions. |
| `dispatch(role)` | Skills, subagents, skill companions and plugin-root Markdown. |
| Names listed under `template_imports` in `weaft.yaml` | Every rendered body, including instructions and plugin-root Markdown. |

`ask` renders the host's question tool where it has one and prose otherwise:

```jinja
{{ ask("Which one?", options=["a", "b"]) }}
```

```text
claude-code: Use the `AskUserQuestion` tool to ask the user: "Which one?" (options: a, b).
cursor:      Use the ask question tool to ask the user: "Which one?" (options: a, b). You may keep working while you wait for the reply.
```

In an instruction, import it yourself: `{% from "weaft/ask.j2" import ask %}`. In plugin-root Markdown, `ask` is not available without an explicit import, and calling it fails with ``the `ask` macro requires an explicit import in plugin Markdown``.

The built-in operations (`delegate`, `skill_path`, `supports` and the rest) live in the `weaft/ops.j2` module. Import them with `{% from "weaft/ops.j2" import delegate %}` or bind them project-wide with `template_imports`. See [Portable operations](../portable-operations.md#project-wide-imports) and the [operations reference](../operations/index.md).

`template_imports` rejects names that collide with the variables above (`skill`, `agent`, `project`, `host`, `params`, `plugin`), `host_is`, `ask` and `dispatch`.

## Includes and fragments

`{% include %}`, `{% import %}`, `{% from %}` and `{% extends %}` resolve in this order:

1. Files under `fragments/` in the project root, by their project-relative path: `{% include "fragments/footer.md.j2" %}`. This works from every artifact.
2. The artifact's loader root.

The loader root depends on the artifact:

| Artifact | Loader root |
| --- | --- |
| Directory skill (`skills/name/SKILL.md`) and its companions | The skill's own directory, so `{% include "phases/run.md" %}` finds `skills/name/phases/run.md`. |
| Flat skill (`skills/name.md`), subagent, instruction | The unit root: the project root, or the plugin directory inside a collection. |
| Plugin-root Markdown | The plugin directory. |

Path segments that start with `.` and paths with a backslash never resolve, so `../x` is a not-found error. A missing target reads `template not found: tried to include non-existing template "phases/nope.md"`. Inside a collection, includes may not resolve outside the plugin, and the error says `resolves outside the project` or `resolves outside the plugin`.

A directory skill that includes `phases/one.md` also ships that file as a companion on hosts that carry companions. On hosts that do not, such as Cursor, the include is inlined and the companion is skipped with [WLC015](../rules/wlc015.md).

### `##host` variants

A file named `name##<host-id>.ext` replaces `name.ext` on that host. Include the logical name, never the variant:

```text
skills/review/phases/run.md
skills/review/phases/run##cursor.md
```

```jinja
{% include "phases/run.md" %}
```

On Cursor this renders `run##cursor.md`. On every other host it renders `run.md`. Including the variant file by name fails with `use a separate include path for raw variant templates` and [WLP019](../rules/wlp019.md). Fragments, plugin `shared/` and `references/` Markdown and plugin READMEs follow the same rule. See [Per-host file variants](../plugin-packages.md#per-host-file-variants) for the naming rules and the raw-file case.

## Undefined values are errors

A name that does not exist stops the build. The same error covers a typo in `host.*`, a missing parameter, a variable from another context, and `host.kind` in plugin-root Markdown.

```jinja
line one
{{ host.no_such_field }}
```

```text
weaft::compile::render

  × template render failed for claude-code: probe
  ╰─▶ undefined value (in <string>:3)
```

The message names the artifact and the host but not the missing name. The line number counts the import line the compiler prepends to skills and subagents, so it is one more than the line in your body. Compile errors in a `when:` expression report as [WLT001](../rules/wlt001.md).

`is defined` and `default()` are the supported ways to read something optional.

## How values print

Templates print `true`, `false` and `none` in lowercase, and the same inside lists and maps:

```jinja
{{ true }} {{ false }} {{ none }}
{{ [true, none, "a"] }} {{ {"k": false} }}
```

```text
true false none
[true, none, "a"] {"k": false}
```

Conversions go through MiniJinja instead and produce `True`, `False` and `None`: the `~` operator, `join`, `string` and `format`.

```jinja
{{ "v=" ~ true }} | {{ true | string }} | {{ [true, false] | join(",") }} | {{ "%s" | format(none) }}
```

```text
v=True | True | True,False | None
```

Compare with `==` or branch with `if` instead of building text from a bool.
