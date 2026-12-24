# Files and paths

Operations that print the location of a bundled asset, a skill directory or a host configuration
folder, so a template does not hard-code `.claude/` or `.agents/`.

```jinja
{{ read_asset("schema.json") }}
{{ run_script("scripts/check.sh", ["--strict", "src"]) }}
```

Claude Code renders:

```text
Read `skills/audit/schema.json`.
Run the bundled script at `skills/audit/scripts/check.sh` with separate arguments --strict, src.
```

Two kinds of paths exist, and the operations differ in which they return.

- **Output paths** point at files weaft writes: `skill_dir`, `asset_path`, `read_asset`,
  `run_script`, and the default scope of `plugin_root` and `plugin_manifest`. They are relative to
  the host's output directory (`dist/<host>/` by default). In a plugin collection they start with
  `plugins/<name>/`.
- **Host locations** are fixed folders a host reads from a repository or user profile:
  `instructions_path`, `rules_dir`, `skills_dir`, `memory_dir`, and the `runtime` and `user`
  scopes. They come from a table in the compiler, not from your project.

## Host support

Levels as reported by `weaft targets --operations`. A cell reads `top-level / subagent` where the
contexts differ. See [support and availability](../portable-operations.md#support-and-availability)
for the levels.

| Operation | Claude Code | Cursor | AGENTS.md | opencode | Codex | Antigravity | Pi |
| --- | --- | --- | --- | --- | --- | --- | --- |
| `skill_dir` | adapted / unverified | adapted / unverified | adapted / unverified | adapted / unverified | adapted / unverified | adapted / unverified | adapted / unverified |
| `asset_path` | adapted | unsupported | unsupported | unsupported | adapted | adapted | adapted |
| `read_asset` | adapted | unsupported | unsupported | unsupported | adapted | adapted | adapted |
| `read_companion` | adapted / unsupported | prose / unsupported | prose / unsupported | prose / unsupported | adapted / unsupported | adapted / unsupported | adapted / unsupported |
| `run_script` | unverified | unverified | unverified | unverified | unverified | unverified | unverified |
| `instructions_path` | adapted | unverified | adapted | adapted | adapted | adapted | unverified |
| `rules_dir` | adapted | adapted | unverified | unverified | unverified | adapted | unverified |
| `skills_dir` | adapted | unverified | unverified | unverified | adapted | adapted | unverified |
| `memory_dir` | adapted | unverified | unverified | unverified | unverified | unverified | unverified |
| `plugin_root` | unverified | unverified | unverified | unverified | unverified | unverified | unverified |
| `plugin_manifest` | adapted | adapted | unverified | unverified | adapted | unverified | unverified |

The macros do not read these levels. They fail only when the lookup has no answer. Where this page
says a host "has no location", the call is a build error.

## `skill_dir`

Prints the directory of the skill being rendered. Only skills can call it.

```jinja
skill_dir(scope="output")
```

| Parameter | Default | Meaning |
| --- | --- | --- |
| `scope` | `"output"` | `output`: where weaft writes the skill. `runtime`: how the skill refers to its own folder once installed. |

```jinja
Dir: {{ skill_dir() }}
Installed: {{ skill_dir(scope="runtime") }}
```

| Host | `skill_dir()` | `skill_dir(scope="runtime")` |
| --- | --- | --- |
| Claude Code | `skills/probe` | `${CLAUDE_SKILL_DIR}` |
| Cursor | `rules` | no location |
| AGENTS.md | `.` | no location |
| opencode | `.opencode/skills/probe` | no location |
| Codex | `.agents/skills/probe` | `<directory containing this SKILL.md>` |
| Antigravity | `.agents/skills/probe` | `<directory containing this SKILL.md>` |
| Pi | `.pi/skills/probe` | no location |

Use `runtime` for a command the installed skill runs, such as a script next to `SKILL.md`. Claude
Code gets its substitution variable. Codex and Antigravity get a placeholder sentence that the
agent has to resolve to the real folder before running the command.

Calling `skill_dir()` from a subagent or instruction fails with `skill_dir() needs a skill`,
because there is no current skill. `scope="runtime"` from a non-skill fails with
`skill_dir requires a skill`.

## `asset_path`

Prints the output path of a file from the project's `assets/` folder.

```jinja
asset_path(path)
```

| Parameter | Default | Meaning |
| --- | --- | --- |
| `path` | required | Path inside `assets/`, using `/`. `asset_path("schema.json")` is `assets/schema.json`. |

weaft copies the whole `assets/` tree next to every skill that the host writes, so the result is
`<skill_dir>/<path>`. In a plugin collection each plugin has its own `assets/`.

```jinja
Asset: {{ asset_path("schema.json") }}
```

```text
Asset: skills/audit/schema.json
```

On Codex the same call prints `.agents/skills/audit/schema.json`.

Failure: the build fails with `unavailable asset "<path>"` when the host cannot ship assets
(Cursor, AGENTS.md and opencode), when the file is not in `assets/`, or when the caller is not a
skill. Subagents hit the last case on every host, even where the report lists `adapted`.

```text
weaft::compile::render

  × template render failed for cursor: audit
  ├─▶ invalid operation: cursor: unavailable asset "schema.json" (in weaft/
  │   ops.j2:67)
  ╰─▶ portable operation failed
```

## `read_asset`

Tells the agent to read a bundled asset. When the host cannot ship it, you choose what happens.

```jinja
read_asset(path, fallback="error")
```

| Parameter | Default | Meaning |
| --- | --- | --- |
| `path` | required | Path inside `assets/`. |
| `fallback` | `"error"` | What to do when the asset cannot ship. `error` fails the build. `embed` inlines the source file's text. `omit` renders nothing. |

```jinja
{{ read_asset("schema.json", fallback="embed") }}
```

Claude Code and Codex read the file:

```text
Read `skills/audit/schema.json`.
```

Cursor cannot ship assets, so the text lands in the rendered rule, and weaft warns:

```text
warning[WLT006 operation-fallback]: embedding asset schema.json (audit → cursor)
```

```text
{"type":"object"}
```

`embed` and `omit` raise [WLT006](../rules/wlt006.md) each time they fire. An invalid `fallback`
value fails with `invalid asset fallback`. `embed` also fails with `missing asset <path>` when the
file does not exist in `assets/`. An unavailable asset with `fallback="error"` fails as shown for
[`asset_path`](#asset_path). Subagents always take the fallback, because they cannot address assets.

## `read_companion`

Refers the agent to a file beside the skill's `SKILL.md`, or copies the file's text into the skill
when the host doesn't ship it.

```jinja
read_companion(path)
```

| Parameter | Default | Meaning |
| --- | --- | --- |
| `path` | required | Path of a Markdown companion, relative to the skill's directory. It can be computed. For a `##host` variant, use the plain name. |

```jinja
## Research
{{ read_companion("phases/research.md") }}
```

Claude Code ships `phases/research.md` next to the skill and refers to it:

```text
## Research
Read `phases/research.md` in this skill's directory.
```

Cursor emits one rule file with no place for companions, so the rendered text of the file lands
in the rule:

```text
## Research
Read the diff and list the files it touches.
```

| Scope | Refers to the file | Copies the text in | Skill isn't built |
| --- | --- | --- | --- |
| Project | Claude Code, Codex, Antigravity, Pi | Cursor, OpenCode, AGENTS.md | none |
| Plugin collection | Claude Code, Codex | Cursor, OpenCode, AGENTS.md | Antigravity, Pi |

The rule is the same one that decides where a skill's companions ship, so the two can't disagree.
Copied text is rendered the way a shipped companion is, in the skill's context and with the host's
parameters. Variables the skill sets with `{% set %}` aren't visible, and headings aren't shifted,
so put the call on its own line. Companions can call `read_companion` too. Copying raises no
[WLT006](../rules/wlt006.md), and `weaft tokens` and the token budget count copied text as part of
the skill, while a referred file isn't counted.

An agent can skip reading a referred file. Instructions that must always apply belong in the
skill itself or in an `{% include %}`. The call only protects its own path: a copied companion that
says "run `scripts/check.sh`" or links to a neighbor in plain Markdown still points at a file that
isn't there. [Choosing how to use a companion](../plugin-packages.md#choosing-how-to-use-a-companion)
compares it with `{% include %}` and `read_asset`.

`supports("read_companion")` is true where a call in this skill would refer to the file. In a
directory skill, false means the call copies the text, so there is nothing to guard. Anywhere else
it is false and the call fails. In `weaft targets --operations` the main table shows `adapted` where
the call refers and `prose` where it copies, and the subagent table shows `unsupported`.

The build fails, on every host that renders the call, when:

- the file doesn't exist, isn't Markdown or has no variant for the host;
- its `when:` condition is false there, so put the call behind the same condition;
- the file is also the target of a literal `{% include %}`, because included files don't ship;
- the call isn't in a directory skill, its companions or a fragment they use;
- companions that copy each other form a loop. Hosts that refer to files allow the loop.

```text
  × template render failed for cursor: review
  ├─▶ invalid operation: cursor: no companion `phases/resarch.md` in skill
  │   `review` (in weaft/ops.j2:75)
  ╰─▶ portable operation failed
```

```text
  × template render failed for claude-code: review
  ├─▶ invalid operation: claude-code: `phases/research.md` is also the target
  │   of an `{% include %}`, so it doesn't ship; use one of the two for every
  │   use of this file (in weaft/ops.j2:75)
  ╰─▶ portable operation failed
```

```text
  × template render failed for claude-code: flat
  ├─▶ invalid operation: claude-code: read_companion works only in a directory
  │   skill, its companions and the fragments they use (in weaft/ops.j2:75)
  ╰─▶ portable operation failed
```

A call to a missing file therefore fails on Claude Code too, not only where the text is copied.
Calling it twice for one file copies the text twice. [WLC015](../rules/wlc015.md) leaves out
copied companions, and [WLT002](../rules/wlt002.md) counts every parameter in the skill's Markdown
companions as used.

## `run_script`

Tells the agent to run a bundled script.

```jinja
run_script(path, args=[])
```

| Parameter | Default | Meaning |
| --- | --- | --- |
| `path` | required | Script path inside `assets/`. |
| `args` | `[]` | Arguments, rendered as a comma-separated list after `with separate arguments`. |

```jinja
{{ run_script("scripts/check.sh", ["--strict", "src"]) }}
```

```text
Run the bundled script at `skills/audit/scripts/check.sh` with separate arguments --strict, src.
```

It uses [`asset_path`](#asset_path), so it fails the same way and has no fallback. weaft does not
check that the host may run the script.

## `instructions_path`

Prints the file where a host reads project-wide or user-wide instructions.

```jinja
instructions_path(scope="project")
```

| Parameter | Default | Meaning |
| --- | --- | --- |
| `scope` | `"project"` | `project`: the file in the repository. `user`: the file in the user's home. |

| Host | `project` | `user` |
| --- | --- | --- |
| Claude Code | `CLAUDE.md` | `~/.claude/CLAUDE.md` |
| Cursor | no location | no location |
| AGENTS.md | `AGENTS.md` | no location |
| opencode | `AGENTS.md` | no location |
| Codex | `AGENTS.md` | `~/.codex/AGENTS.md` |
| Antigravity | `AGENTS.md` | `~/.gemini/config/AGENTS.md` |
| Pi | no location | no location |

Any other scope fails with `unknown <scope> location for instructions_path`.

## `rules_dir`, `skills_dir`, `memory_dir`

Print a host's project folder for rules, skills or agent memory. None takes a parameter.

```jinja
rules_dir()
skills_dir()
memory_dir()
```

| Host | `rules_dir` | `skills_dir` | `memory_dir` |
| --- | --- | --- | --- |
| Claude Code | `.claude/rules` | `.claude/skills` | `.claude/agent-memory` |
| Cursor | `.cursor/rules` | no location | no location |
| AGENTS.md | no location | no location | no location |
| opencode | no location | no location | no location |
| Codex | no location | `.agents/skills` | no location |
| Antigravity | `.agents/rules` | `.agents/skills` | no location |
| Pi | no location | no location | no location |

These are the folders the host reads, which can differ from the output layout. Claude Code writes
`skills/audit/SKILL.md` into its output directory, while `skills_dir()` is `.claude/skills`. opencode
and Pi write skills too but have no registered `skills_dir`. A host with no location fails with
`<host>: unknown project location for <name>`:

```text
  × template render failed for cursor: probe
  ├─▶ invalid operation: cursor: unknown project location for skills_dir (in
  │   weaft/ops.j2:98)
  ╰─▶ portable operation failed
```

Use `supports("skills_dir")` to branch. It is true where the level is `adapted`, which matches the
hosts with a location.

## `plugin_root`

Prints the root folder of the plugin that owns the template. Only templates inside a plugin
collection can call it.

```jinja
plugin_root(scope="output")
```

| Parameter | Default | Meaning |
| --- | --- | --- |
| `scope` | `"output"` | `output`: the package folder in the build output. `runtime`: how installed files refer to the plugin root. |

| Host | `plugin_root()` | `plugin_root(scope="runtime")` |
| --- | --- | --- |
| Claude Code | `plugins/kit` | `${CLAUDE_PLUGIN_ROOT}` |
| Cursor | `plugins/kit` | no location |
| AGENTS.md | `plugins/kit` | no location |
| opencode | `plugins/kit` | no location |
| Codex | `plugins/kit` | `${PLUGIN_ROOT}` |
| Antigravity | no plugin package | `${PLUGIN_ROOT}` |
| Pi | no plugin package | no location |

Antigravity and Pi write no plugin package, so no plugin template renders for them and the calls
above never run. Use `runtime` in commands that the installed plugin runs. A flat project fails with
`plugin_root requires a plugin`. `scope="relative"` is not valid here.

## `plugin_manifest`

Prints the path of the plugin manifest.

```jinja
plugin_manifest(scope="output")
```

| Parameter | Default | Meaning |
| --- | --- | --- |
| `scope` | `"output"` | `output`: the manifest in the build output. `relative`: the path inside the package. |

| Host | `output` | `relative` |
| --- | --- | --- |
| Claude Code | `plugins/kit/.claude-plugin/plugin.json` | `.claude-plugin/plugin.json` |
| Cursor | `plugins/kit/.cursor-plugin/plugin.json` | `.cursor-plugin/plugin.json` |
| Codex | `plugins/kit/.codex-plugin/plugin.json` | `.codex-plugin/plugin.json` |
| AGENTS.md, opencode | no manifest | no manifest |

Antigravity and Pi write no plugin package, so nothing renders there. Hosts without a manifest fail with `no manifest for <host>`. A flat project fails with
`plugin_manifest requires a plugin`. `scope="runtime"` is not valid and fails with
`unknown runtime location for plugin_manifest`. For the package layout, see
[plugin packages](../plugin-packages.md).
