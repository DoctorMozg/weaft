# weaft.yaml

`weaft.yaml` is the project manifest. It names the project, picks the hosts to build, and holds the
shared parameters and singleton config. Pass the file or its directory to `--manifest-path`
(default `weaft.yaml`).

```yaml
name: demo
version: 0.1.0
description: Demo project.
targets:
  supported: [claude-code, cursor, codex]
parameters:
  tone:
    type: string
    default: friendly
settings:
  permissions:
    defaultMode: acceptEdits
mcp_servers:
  fs:
    command: npx
```

Only `name` and `version` are required. `weaft lint` reports an empty value for either as
[WLS001](../rules/wls001.md).

## Unknown keys

An unknown top-level key fails every command that reads the project. The error names the key and lists
the accepted ones. For a misspelled `parameter:`:

```text
× invalid weaft.yaml
 1 │ name: fx
   · ┬
   · ╰── unknown field `parameter`, expected one of `name`, `version`, `description`, ...
```

The excerpt points at the start of the file, so search for the key by name. A key that is known but
malformed fails the same way, with the excerpt on the key itself:

```text
 4 │   p: {type: float}
   ·             ┬
   ·             ╰── parameters.p.type: unknown variant `float`, expected one of `string`, `bool`, `int`
```

Blocks that reject their own unknown keys are `model_profiles` entries, `template_imports` entries,
`shared_resources` entries and `marketplace`. `targets.pi` accepts only `subagents`.

## Project layout

```text
my-project/
├── weaft.yaml
├── skills/           # name.md, or name/SKILL.md plus companion files
├── agents/           # subagents, name.md
├── instructions/     # name.md
├── commands/         # name.md
├── hooks/hooks.json  # one structured file, never Markdown
├── fragments/        # shared Jinja partials, included as fragments/<file>
└── assets/           # copied to hosts that support assets
```

- Every folder is optional. Unknown top-level folders are skipped without an error.
- A skill is either `skills/<name>.md` or `skills/<name>/SKILL.md`. When both exist for one name, the
  directory form wins and the flat file is shadowed. Only the directory form can carry
  [companion files](../plugin-packages.md#skill-companion-files).
- Skills, subagents, and instructions need a `---` YAML frontmatter block. See
  [Frontmatter](./frontmatter.md).
- `hooks/` holds `hooks.json`. A `hooks/*.md` file is a build error. See [Hooks](./hooks.md).
- Claude Code emits `commands/` files in project and plugin builds. Other hosts report
  [WLC001](../rules/wlc001.md) when they drop a command. Run `weaft targets` for the matrix.
- Files in `assets/` are listed recursively and copied on hosts with asset support.
- With `plugins_dir`, the root `skills/`, `agents/`, `instructions/`, `commands/`, `hooks/` and
  `assets/` folders are rejected. Put them inside each plugin. `fragments/` stays at the root.

## Keys

| Key | Type | Required | Default |
| --- | --- | --- | --- |
| `name` | string | yes | none |
| `version` | string | yes | none |
| `description` | string | no | `""` |
| `meta` | map | no | empty |
| `targets` | map | no | the five default hosts |
| `parameters` | map | no | none |
| `model_profiles` | map | no | none |
| `template_imports` | list | no | none |
| `shared_resources` | list | no, needs `plugins_dir` | none |
| `settings` | any YAML | no | none |
| `mcp_servers` | map | no | none |
| `ignore` | list of strings | no | none |
| `plugin` | map | no | none |
| `lint` | map | no | none |
| `plugins_dir` | string | no | none |
| `marketplace` | map | with `plugins_dir` | none |

### `name`, `version`, `description`

Strings. Templates read them as `{{ project.name }}` and so on, see
[Template context](./template-context.md). Quote a version YAML would read as a number, such as `"1.0"`.

### `meta`

```yaml
meta:
  authors: [Ada]
  tags: [demo]
```

`authors` and `tags` are lists of strings, both default to empty. A string where a list is expected
fails with `meta.authors: invalid type`. Other keys under `meta` are ignored.

### `targets`

```yaml
targets:
  supported: [claude-code, cursor, codex]
  pi:
    subagents: pi-subagents-0.90.0
```

`supported` lists the hosts to build. Without it a project builds `claude-code`, `cursor`,
`agents-md`, `opencode` and `codex`. `antigravity` and `pi` build only when listed here or named by
`--target`. An unknown ID, in `supported` or as a key under `targets`, is a
[WLF002](../rules/wlf002.md) error from `weaft lint`. `build` rejects one in `supported` with an
`unknown target` error and ignores one used as a key.

The only project-level host block the compiler reads is `targets.pi.subagents`. Its single accepted
value is `pi-subagents-0.90.0`, which turns on Pi subagents. Any other `pi` key or value fails to
parse. Other host blocks are checked for a valid host ID and otherwise not read.

Artifacts narrow this list with their own `targets.supported`, see [Frontmatter](./frontmatter.md#targets).

### `parameters`

```yaml
parameters:
  tone:
    type: string
    default: friendly
    description: Voice.
  strict: { type: bool, default: false }
  retries: { type: int, default: 3 }
```

| Field | Meaning |
| --- | --- |
| `type` | Required. `string`, `bool` or `int`. |
| `default` | Optional, must match the type. Without one, the parameter is unset until `--param`. |
| `description` | Optional text. |

Templates read `{{ params.tone }}`. `--param name=value` overrides a default. Accepted `bool` values
are `true`, `1`, `yes`, `false`, `0` and `no`. An `int` must parse as an integer. Any bad value is an
error that names the parameter. `--param` accepts an undeclared name as a string. Declaring a
parameter that nothing references draws [WLT002](../rules/wlt002.md). `when` conditions in
frontmatter count as references. Only `bool` parameters can drive `targets.<host>.when.<param>` branches.

### `model_profiles`

```yaml
model_profiles:
  standard:
    claude-code: { model: sonnet }
    cursor: { model: auto }
    codex: { model: gpt-5, reasoning_effort: medium }
```

Maps a tier to a native model per host. Tiers are `light`, `standard`, `advanced`, `flagship` and
`inherit`. Any other tier fails to parse. Each host entry takes `model` and `reasoning_effort`, both
strings, and nothing else. A host ID that is not a registered host is not checked.

A subagent opts in with `model_tier` or `reasoning_effort` in its frontmatter. A tier with no mapping
for a selected host fails the build: `no model mapping for tier `standard``. See
[Model profiles](../portable-operations.md#model-profiles) and [`models`](../operations/models.md).

### `template_imports`

```yaml
template_imports:
  - from: weaft/ops.j2
    names: [delegate, plugin_root]
  - from: fragments/helpers.j2
    names: [shout]
```

Binds macros as bare names in every prose body, so templates need no `{% from ... import %}`. Use it
for project wrappers kept in `fragments/`. The built-in operations already work as bare calls, so a
`weaft/ops.j2` entry is optional. `from` is `weaft/ops.j2` or a file under `fragments/`. Each entry needs a nonempty
`names`. Rejected at load time with `template_imports[N]: ...`: a missing file, a name that is not
a public operation of `weaft/ops.j2`, duplicate names or sources, names starting with `_`, `ask`,
`dispatch`, context names (`skill`, `agent`, `project`, `host`, `params`, `plugin`) and compiler
globals. Root manifest only. `plugin.yaml` does not accept it.

### `shared_resources`

```yaml
shared_resources:
  - from: resources/common
    plugins: [review, release]
```

Collection only. Mounts a project directory under each listed plugin's `shared/`. Without
`plugins_dir` the build fails with `requires plugins_dir`. See
[Shared resources](../plugin-packages.md#shared-resources).

### `settings`

Opaque YAML, written verbatim. Claude Code emits it as `.claude/settings.json`. Every other host drops
it with [WLC001](../rules/wlc001.md). In a collection, `settings` stays project-level.

### `mcp_servers`

```yaml
mcp_servers:
  fs:
    command: npx
    args: ["-y", "@modelcontextprotocol/server-filesystem"]
```

A map from server name to an opaque declaration. All servers merge into one document under an
`mcpServers` key. Claude Code writes it to `.mcp.json`. Other hosts drop it with
[WLC001](../rules/wlc001.md). In a collection each plugin gets the project's servers unless its
`plugin.yaml` sets `mcp_servers`.

### `ignore`

A list of patterns. Every host currently drops the ignore kind, so a nonempty list only produces
[WLC001](../rules/wlc001.md) warnings. Anything but a list fails with `ignore: invalid type`.

### `plugin`

```yaml
plugin:
  name: demo-plugin
  version: 1.2.3
```

Identity for a flat project. `name` is required, `version` optional, and extra keys are kept
unvalidated. `name` is the plugin name `--plugin` filters on. Every host drops the plugin artifact with
[WLC001](../rules/wlc001.md). Inside a collection it has no effect and `weaft lint` warns
[WLP010](../rules/wlp010.md). Put per-plugin metadata in `plugin.yaml` instead.

### `lint`

Rule levels, allowances and profiles for `weaft lint`. Accepted keys are `rules`, `allow` and
`profiles`. Any other key is a `WLF001` error. See [Lint configuration](../lint-config.md).

### `plugins_dir`

```yaml
plugins_dir: plugins
```

Turns the project into a plugin collection: each subdirectory is a plugin, built as a per-host package.
The value must be a relative path to an existing directory strictly inside the project. It cannot be
`.`, contain `..`, start with `fragments` or `assets`, or name a kind folder. A directory with no
`plugin.yaml` and no kind folder is skipped with [WLP009](../rules/wlp009.md). Plugin directory names
must be kebab-case and cannot start with `claude-` or `anthropic-`. A `plugins_dir` with no plugin is an
error. See [Plugin packages](../plugin-packages.md) and [plugin.yaml](./plugin-yaml.md).

### `marketplace`

```yaml
marketplace:
  name: team-tools
  owner:
    name: Acme
    email: ops@example.com
  description: Tools for the team.
  version: 1.0.0
```

Collection only. `name` and `owner.name` are required. `owner.email`, `description` and `version` are
optional. Unknown keys fail. Hosts that write an index (`claude-code`, `cursor`, `codex`) need it,
else [WLP007](../rules/wlp007.md). `name` must be kebab-case and `version` semver
([WLP006](../rules/wlp006.md)). Cursor skips `description` and `version`
([WLP023](../rules/wlp023.md)).
