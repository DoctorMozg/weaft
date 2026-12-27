# Plugin packages

A weaft project becomes a **plugin collection** when `weaft.yaml` sets `plugins_dir:`.
For hosts that support packages, each nonempty package is written under
`dist/<host>/plugins/<plugin>/`. Manifest and marketplace index output depends on the host.
OpenCode writes a TypeScript entry point for each package with inline artifacts.

Flat projects without `plugins_dir:` remain unchanged
([ADR-0012](https://github.com/DoctorMozg/weaft/blob/master/docs/decisions/0012-plugin-collections.md),
[ADR-0013](https://github.com/DoctorMozg/weaft/blob/master/docs/decisions/0013-plugin-packages.md)).

Build a collection with:

```bash
cargo run -p weaft-cli -- build --manifest-path examples/plugin-collection
```

## Directory layout

```text
my-collection/
├── weaft.yaml            # project metadata, plugins_dir:, marketplace:, shared params/settings/mcp_servers
├── fragments/            # shared Jinja partials ({% include "fragments/..." %})
└── plugins/
    ├── greeter/
    │   ├── plugin.yaml   # optional per-plugin metadata and config overrides
    │   ├── skills/
    │   └── assets/
    └── reviewer-kit/
        ├── plugin.yaml
        ├── agents/
        ├── skills/
        └── instructions/
```

Rules for the collection tree:

- **`plugins_dir`** must be a relative path inside the project root (no absolute paths, no `.` or
  `..`, not `fragments`, `assets`, or a kind folder, and not resolving to or outside the root).
- **No root source folders.** Once `plugins_dir:` is set, root `skills/`, `agents/`,
  `instructions/`, `commands/`, `hooks/`, and `assets/` are rejected (`weaft::plugin::root_sources`).
  Shared `fragments/` stay at the project root.
- **Plugin discovery.** Direct subdirectories of `plugins_dir` that contain `plugin.yaml` or at
  least one kind folder (`skills/`, `agents/`, `instructions/`, `commands/`, `hooks/`) load as
  plugins. Other subdirectories (including `assets/`-only directories and symlinks) warn
  `WLP009` (`skipped-dir`) and are skipped. Direct files under `plugins_dir` are ignored.
- **Plugin names.** Every plugin directory name must be kebab-case (`^[a-z0-9]+(-[a-z0-9]+)*$`)
  and must not start with `claude-` or `anthropic-`.
- **Singletons.** `settings` and `ignore` stay project-level in `weaft.yaml`. Plugin Markdown
  files cannot declare manifest-only kinds (`settings`, `mcp_server`, `plugin`, `ignore`).
- **Template context.** Inside plugin units, templates see `{{ plugin.name }}`,
  `{{ plugin.description }}`, and `{{ plugin.version }}`. Flat projects keep their existing
  context and do not expose `plugin`.

## `plugin.yaml`

All keys are optional; unknown keys (including `name` and `settings`) are rejected.

| Key | Type | Notes |
| --- | --- | --- |
| `description` | string | Package description (required by Codex) |
| `display_name` | non-empty string | Listing name in the Claude Code and Codex plugin manifests |
| `category` | non-empty string | Free-form category in the Claude Code marketplace entry |
| `documentation_url`, `support_url` | HTTPS URLs | Directory metadata in the Claude Code plugin manifest |
| `privacy_policy_url`, `terms_of_service_url` | HTTPS URLs | Directory metadata in the Claude Code and Codex plugin manifests |
| `version` | string | Semver `MAJOR.MINOR.PATCH` with optional `-pre`/`+build` (required by Codex) |
| `author` | `{ name, email?, url? }` | Author metadata (required by Codex; Cursor omits `author.url`) |
| `homepage` | string | URL with scheme (`https://...`) |
| `repository` | string | URL with scheme |
| `license` | string | License identifier |
| `keywords` | list of strings | Omitted from emitted manifests when empty |
| `dependencies` | list of strings | Runtime dependencies emitted in Claude Code plugin manifests |
| `targets` | map | Narrows the project's effective hosts and holds Claude Code and Codex package settings |
| `parameters` | map | Extends or narrows project parameters |
| `user_config` | map of runtime option definitions | Emits `userConfig` in the Claude Code package manifest |
| `mcp_servers` | map | Replaces project `mcp_servers` wholesale when present |

Merge semantics against `weaft.yaml`:

- **`targets`:** `targets` absent, `targets: {}`, or `targets: { supported: [] }` inherit the
  project's effective host list. A non-empty list narrows that list, preserving project order. Any
  host ID outside the project's effective hosts (including unknown IDs) is a parse error.
- **`parameters`:** New parameter names are added. Existing names must keep the same `type`
  (changing type is a parse error). Omitting `default` or `description` — or setting either to
  `null` — inherits the project value; a non-null value overrides it.
- **`mcp_servers`:** Absent inherits the project's `mcp_servers`. Present replaces them wholesale
  (`mcp_servers: {}` clears them so the plugin emits no `.mcp.json`).

### Codex listing fields

Use `targets.codex.interface` for Codex-specific listing fields. It accepts
`short_description`, `long_description`, `developer_name` and `category` as strings,
`website_url` as an HTTPS URL, `brand_color` in quoted `"#RRGGBB"` form, and
`capabilities` and `default_prompt` as lists of strings.

```yaml
display_name: Review Tools
targets:
  codex:
    interface:
      category: Developer Tools
      website_url: https://example.com/review
      brand_color: "#7a2bFC"
      default_prompt: ["Review the current change."]
```

Supply at most three default prompts. When whitespace is trimmed and runs are collapsed to
single spaces, each prompt must contain 1–512 Unicode scalar values. The manifest preserves
the authored prompt text. Omitted fields remain absent. A Codex category goes into both the
manifest interface and the marketplace entry when the index is written.

### Runtime options

Declare options for Claude Code users in `plugin.yaml`. The host supplies these values when
using the installed plugin. For example:

```yaml
user_config:
  enabled:
    type: boolean
    title: Enable checks
    description: Run checks after edits.
    default: true
  api_token:
    type: string
    title: API token
    description: Token for the review service.
    sensitive: true
```

The option types are `string`, `number`, `boolean`, `directory`, and `file`. Options need a
`title` and `description`. Optional fields include `required`, `default`, and `sensitive`.
String options accept `multiple` for lists or `options` for a picker. Number options accept
`min` and `max`. Use `${user_config.api_token}` in Claude MCP fields that support runtime
substitution. Other targets warn with [WLP023](rules/wlp023.md) when they omit `user_config`.
See [Claude Code's user configuration reference](https://code.claude.com/docs/en/plugins/manifest-reference#user-configuration).

### Codex package MCP

Set `targets.codex.mcp_servers: true` in a plugin's `plugin.yaml` to bundle that plugin's
own nonempty `mcp_servers` in its Codex package:

```yaml
targets:
  codex:
    mcp_servers: true
mcp_servers:
  docs:
    type: http
    url: https://example.com/mcp
```

Codex receives `.codex-plugin/mcp.json` with a `mcpServers` pointer from the package manifest.
Supported configurations are stdio (`command`, optional `args` and `env` of literal strings)
and HTTP (`url` without embedded credentials). weaft withholds the Codex host when an opted-in
server uses other fields or substitution syntax. Claude preserves its runtime references.
Without the opt-in, or when a plugin only inherits project-level servers, Codex keeps its
existing drop behavior. Flat Codex projects also keep that behavior.

Build into fresh output when withdrawing a package, then reinstall from that output to
update the installed version. Codex 0.179.0 discovered both transports from the installed
cache in a network-isolated local marketplace fixture. The fixture used a nonexistent
stdio command and a loopback HTTP URL. After the source configuration was removed,
`codex mcp list --json` showed both cached declarations. Clearing the manifest pointer
left the same file in the cache and removed both declarations from the inventory.
This check covers local installation and discovery. See the
[Codex manifest reference](https://developers.openai.com/plugins/deploy/submission#package-identity-and-components).

## Marketplace index and `--plugin`

Hosts that publish a marketplace index require a top-level `marketplace:` block in `weaft.yaml`
whenever at least one package for that host is non-empty:

```yaml
marketplace:
  name: my-marketplace    # kebab-case
  owner:
    name: my-org
    email: ops@example.com  # optional
  description: Tools for reviewing changes.  # optional
  version: 2.3.4  # optional semver
```

Claude Code writes the optional marketplace fields under `metadata`. Package metadata that
a host cannot represent draws a grouped [WLP023](rules/wlp023.md) warning. When a command
omits the index, it omits warnings for unsupported marketplace fields.

For Claude Code, set [`marketplace_entry`](reference/plugin-yaml.md#marketplace-keys) in a plugin's
`plugin.yaml` to customize its listing. Publish the generated `dist/claude-code/` directory as a
tree. Keep `.claude-plugin/marketplace.json` and `plugins/` under that same root so Claude Code
can resolve each entry's `./plugins/<name>` source.

`build`, `preview`, `tokens`, and `lint` accept repeatable `--plugin <name>` flags:

- Merged project-level files (`CLAUDE.md`, `AGENTS.md`) stay complete and fence each plugin's
  sections with `<!-- weaft:plugin <name> -->` / `<!-- weaft:end plugin -->`.
- Non-merged artifacts of excluded plugins are skipped without rendering, and excluded plugins'
  parameter types are not coerced.
- Marketplace indexes are omitted under `--plugin` with a `WLP013` (`index-skipped`) warning per
  index host, because a filtered build does not contain the other packages.
- Cross-plugin collision checks still see the full collection inventory so `--plugin` cannot hide
  a clash.
- `--sourcemap` cannot be combined with `--plugin`.

## Per-host package output

| Host | Manifest | Marketplace index | Package kinds | Project-scope kinds | Namespaced |
| --- | --- | --- | --- | --- | --- |
| `claude-code` | `.claude-plugin/plugin.json` | `.claude-plugin/marketplace.json` | `skill`, `subagent`, `command`, `mcp_server`, `hook` | `instruction`, `settings` | yes |
| `cursor` | `.cursor-plugin/plugin.json` | `.cursor-plugin/marketplace.json` | `skill`, `subagent` | — | no |
| `codex` | `.codex-plugin/plugin.json` | `.agents/plugins/marketplace.json` | `skill`, `hook`, `subagent` (reference prompt), `mcp_server` (opt-in) | `instruction` | yes (`$<plugin>:<skill>`) |
| `agents-md` | — | — | — | `instruction`, `skill` | — |
| `opencode` | `plugins/<plugin>/index.ts` (code plugin) | — | `skill`, `subagent` (`inline`, prefixed `<plugin>/<name>`) | — | yes (`<plugin>/<name>`) |
| `antigravity` | — | — | — | — | — |
| `pi` | — | — | — | — | — |

The isolated Antigravity candidate compiles unrestricted skills and agents and supported
hooks into a package with root `plugin.json` and `hooks.json`. The manifest requires a
version and references `assets/logo.{ext}` when an icon is selected. Its package writer
produces no publisher index.

### Approved Mozg Antigravity bundles

`weaft package-antigravity-hooks --out <new-dir>` builds the four approved hook-only packages.
`weaft package-antigravity-handoff --out <new-dir>` adds the explicit handoff skill and verifies
that the default and T3 variants have the same approved inventory. Both commands take the Mozg
source project via `--manifest-path` and refuse modified or unapproved output. The combined
bundle is approved for clean native profiles and replacement of the exact managed hook-only
baseline on Antigravity CLI 1.6.1 for Linux x86-64. Full Mozg profile replacement is outside that
scope. See the [hook approval](https://github.com/DoctorMozg/weaft/blob/master/docs/decisions/0042-mozg-hook-runtime.md#six-hook-publication-approval).

`weaft stage-antigravity-back-translator --agy <executable> --out <new-dir>` writes the exact
compiled child package to private local staging. Pass `--t3` for the verified T3 variant. Before
installing, the owner checks the profile, parent settings and active definition origin under
[ADR-0029](https://github.com/DoctorMozg/weaft/blob/master/docs/decisions/0029-antigravity-readonly-restrictions.md#back-translator-parent-reply).

`weaft stage-antigravity-workspace --agy <executable> --out <new-dir>` privately stages
the three `mz-workspace` skills and their child-only evidence worker. Pass `--t3` for the
T3 variant. Both commands check the qualified Linux x86-64 Antigravity CLI 1.6.1 executable
and refuse output that differs from the pinned package inventory. Use the workspace stage
with a clean native test profile under the [workspace qualification](https://github.com/DoctorMozg/weaft/blob/master/docs/decisions/0029-antigravity-readonly-restrictions.md#workspace-evidence-worker).

### Full Antigravity package activation

Public activation requires two pieces of evidence.

1. Run the [ADR-0026 confirmation checks](https://github.com/DoctorMozg/weaft/blob/master/docs/decisions/0026-antigravity-plugin-packages.md#confirmation)
   on `agy` **1.5.30**. Record the exact client version, strict JSON validation results for
   generated packages, manifest selection and probe diagnostics, and isolated runtime
   results for install, discovery, hooks and rollback.
2. Record the results and the approval to activate in a signed ADR amendment. The related
   restriction, hook and installed-port checks must qualify before release.

### Rust package writer migration

Callers and implementations of `Target::package_files` pass the selected
`&HostCapabilities` immediately after `&self`. Use the same capability view that
resolved the package files, which is normally `target.capabilities()`.
The `PluginPackage`, optional marketplace input and diagnostic result keep their types.

A package needs at least one package-scoped or inlined artifact. On Codex, a skill or an emitted
hook qualifies a package. Codex role prompts can be added to such a package at `roles/<name>.md`.
A role-only source unit can supply prompts to packages that dispatch them through declared local
dependencies. It creates no standalone manifest or marketplace entry. Role copies keep their
authored source in the sourcemap and resolve parameters in that source unit.

Codex package installation has a 0.173.0 floor. Installed dispatch has a separate qualification
gate for the specific client, tool schema and execution route. See [Codex roles](./subagents.md#codex).

## Hook packages

For a host-specific hook file, list the JSON source and its package destination
under `native_hooks` in `plugin.yaml`.

```yaml
native_hooks:
  claude-code:
    - from: native/claude/default.json
      path: hooks/hooks.json
    - from: native/claude/additional.json
      path: config/extra-hooks.json
  codex:
    - from: native/codex/hooks.json
      path: hooks/hooks.json
```

Use the receiving host's wrapped `{"hooks": {...}}` document format. Sources
must be plain files below `native/`, and destinations must be free of other
component owners. Claude loads its default hook file first and registers the
remaining entries in order. Codex registers one file. A native declaration
replaces the structured hook for its host and can anchor a package by itself.
The structured declaration still supplies other targets.

Claude native hook documents can also contain a nonempty `modules` list. Use
`./` paths relative to the hook document and list each entry point and its local
dependencies under `package_files` for `claude-code`. To register a TypeScript
contract, declare its package-relative `.d.ts` path in `targets.claude-code.types`
and include the file in the same target's `package_files`.

An in-place build withholds the affected host when a discoverable hook from
an earlier build would remain stale, including a hook left by a retired plugin.
Move to a fresh output directory to publish a changed registration set.

The structured hook source is `plugins/<plugin>/hooks/hooks.json`. It uses the Claude Code
plugin shape: a `hooks` object that maps each event to matcher groups, and an optional
`description`. Claude Code and Codex ship it as `hooks/hooks.json` inside the package with
mode `0644`. Scripts the hooks run ship from the plugin's `scripts/` directory with mode
`0755` (see [Plugin-root files](#plugin-root-files)). Other files under `hooks/` need a
[declared package file](#declared-package-files) or a native hook declaration.
Undeclared files draw [WLP022](rules/wlp022.md). A `hooks/*.md` file is a build error.

Each selected host translates the file before it ships:

- Claude Code gets the authored file with the compiler's `targets` keys removed.
- Codex keeps the events and handler fields it runs.
- A handler can carry a `targets.<host>` route that drops it, moves it to another event
  or replaces it on that host. Each accepted route prints one [WLH005](rules/wlh005.md)
  notice in `build`, `build --zip`, `preview` and `lint`. Rule levels and `--strict` do
  not hide it.
- A handler the host cannot publish is a [WLH006](rules/wlh006.md) error that withholds
  that host.

The Codex package manifest uses the Legacy path `.codex-plugin/plugin.json`. A competing
package-root `plugin.json` entry blocks a build for Codex before it writes the new manifest,
index or source map.

When structured hooks survive translation, Codex registers them with
`"hooks": "./hooks/hooks.json"` in `.codex-plugin/plugin.json`. Claude Code discovers
that file automatically. Extra native Claude hook files are registered in the manifest
in declaration order.

A plugin that only has hooks gets a package with a manifest and the hook file. If no
handler is left for a host, [WLH007](rules/wlh007.md) warns and the host gets no hook
file, manifest pointer, ZIP member or source map entry. Empty hooks alone do not create a
package. A directory build that would leave a stale hook from an earlier build, or write
through a linked or misplaced destination, fails that host with
[WLH008](rules/wlh008.md) before writing.

`weaft lint` checks the emitted hook commands with [WLH002](rules/wlh002.md) and
[WLH003](rules/wlh003.md) against the planned file modes. Routes for hosts that do not
publish hooks get [WLC003](rules/wlc003.md#hook-routes-and-keys) or
[WLC005](rules/wlc005.md#hook-routes).

Compiling a hook checks its declaration, routes, script paths and file modes. It does not
check what the script does at runtime. A script written for one host's input and output
protocol still compiles for another host, so test the packaged hook on each host you
ship.

Hooks ship only in plugin packages. A flat project's `hooks/hooks.json` drops on every
host with one [WLC001](rules/wlc001.md) per host, and no hook file is written. weaft does
not install user-scope hooks.

## Claude Code dependencies

In a collection, `plugin.yaml` accepts a list such as
`dependencies: [review, shared-tools@team-marketplace]`. A bare name resolves in
the plugin's own marketplace. A qualified name identifies another marketplace.
Users must install and enable a qualified dependency at the same scope, or an
administrator can configure `allowCrossMarketplaceDependenciesOn` independently.
weaft emits nonempty lists only to Claude Code plugin manifests. A list alone
does not create a package for a plugin with no package artifacts.
Other package hosts report unsupported dependencies through [WLP023](rules/wlp023.md).

Older compilers reject `dependencies` as an unknown manifest key. The [Claude
Code dependency documentation](https://code.claude.com/docs/en/plugins/dependencies)
describes installation and scope rules.

## Skill companion files

A directory skill can ship files beside its `SKILL.md`. Paths under
`skills/<name>/` stay relative to the installed skill directory. Flat skills have no
companions. Hidden paths and files reached through literal template includes stay out of
the installed set. Claude Code and Codex carry companions in plugin packages.

Standalone `.md` companions render in the parent skill's template context. Put an optional
`when:` expression in the opening YAML fence to control presence. For example,
`skills/review/references/host-notes.md` can ship only for Claude Code and Codex when
`params.extra_notes` is a declared Boolean and is true.

```markdown
---
when: host_is("claude-code", "codex") and params.extra_notes
---
Use these notes for {{ host.display_name }}.
```

The expression sees `params` and host-wide capabilities. It must be a YAML string
that evaluates to a Boolean. `host_is()` checks its arguments against the host registry.
A false result skips the body entirely. To keep a literal opening YAML fence in the
output, put an empty fence (two lines containing `---`) before it. Included files use
conditions around their include call. Raw companions and legacy `assets/` files are
copied byte for byte and cannot use `when:`.

A path under `scripts/` or a file name ending in `.sh` gets mode `0755`. Other files
get mode `0644`. The same mode is recorded in host ZIPs and applied to Unix builds.
Companion path collisions with compiled files or assets block writes for the affected host.

### Choosing how to use a companion

Three tools bring a file into a skill. They differ in whether the text is copied, what the file
sees, and whether it ships.

| | `{% include "phases/run.md" %}` | `{{ read_companion("phases/run.md") }}` | `{{ read_asset("schema.json") }}` |
| --- | --- | --- | --- |
| Where the file lives | Beside `SKILL.md` | Beside `SKILL.md` | The shared `assets/` folder |
| On a host that ships companions | Copies the text | Refers to the file | Refers to the asset |
| On a host that doesn't | Copies the text | Copies the text | Fails, unless `fallback` is `embed` or `omit` |
| What the file sees | The skill's variables, including `{% set %}` | Only the host and `params`, like a shipped companion | Nothing: the file isn't rendered |
| Does the file ship | No | Yes, where the call refers | Yes, where assets ship |
| `when:` header | No | Yes | No |

A reference tells the agent to open a file, and an agent can skip reading it. Instructions that
must always apply belong in the skill itself or in an `{% include %}`. Use `read_companion` for
phases the agent can load when it reaches them. A file that is both included and passed to
`read_companion` is a build error. See [`read_companion`](operations/files-and-paths.md#read_companion)
for the errors, and [`read_asset`](operations/files-and-paths.md#read_asset) for assets.

Preview shows omissions in path order. With `--sourcemap`, a host's v1 source map lists
selected companions with their authored path and emitted-byte digest. Its optional
`omitted` array records the output path, authored path, and false expression for each
omission. An in-place rebuild leaves files from earlier builds on disk. Use a fresh
output directory or ZIP to inspect the current set of files.

## Plugin-root files

Claude Code and Codex preserve paths under a package's `scripts/`, `shared/` and
`references/` directories and copy its exact `README.md`. The host must emit a
package artifact before any of these files can ship. Each `shared/` file ships
once at the package root in directory builds and host ZIPs. The `assets/` tree
ships alongside each emitted skill where assets are supported. See the
[migration example](./port-migration.md#move-per-skill-assets-to-the-package-root).
Other visible root entries outside the recognized package inputs draw
[WLP021](rules/wlp021.md). The `partials/` folder remains available to templates.

Standalone `.md` files in `shared/` and `references/` render with `project`,
`host`, `params` and `plugin`. The loader resolves includes from the plugin root
and also supports project `fragments/`. These templates have no skill or kind
context, so `skill_dir()` fails. Other operations, including `ask`, are bare calls.
A file remains eligible to ship when another template includes it. The optional
YAML string `when:` controls standalone placement under the same rules as skill companions. Scripts, icons,
the README and non-Markdown files are copied byte for byte.

Claude Code also auto-discovers `.js` files directly under a plugin's `workflows/`
directory. weaft copies them byte for byte at mode `0644` and can emit a package and
marketplace entry for a plugin with only workflows. Other targets report these files
with [WLP022](rules/wlp022.md), including when the plugin emits no package there.
See [Claude Code workflows](https://code.claude.com/docs/en/workflows#distribute-a-workflow-in-a-plugin).

Use one `icon.<ext>` with PNG, SVG, JPG, JPEG or WebP. Discovery checks the icon name
case-insensitively and rejects unsupported or multiple icons even in filtered
commands. Claude Code copies it to `.claude-plugin/icon.<ext>` with a lowercase
extension and writes that destination to the manifest's `icon` field. See the
[capability matrix](./capability-matrix.md#plugin-scope-disposition)
for the release gate and other hosts. [WLP022](rules/wlp022.md) lists selected files
that have no placement on a host where the plugin emits a package.

### Declared package files

Use `package_files` in `plugin.yaml` to ship a literal file at its original
package-relative path. For example, a Claude Code package can ship a helper at
the path referenced by its hook.

```yaml
package_files:
  - path: scripts/check.sh
    targets: [claude-code]
    executable: true
  - path: assets/example.json
    targets: [claude-code, codex]
```

Each entry names an exact regular file and at least one target supported by the
plugin. The file's bytes stay intact. `executable` sets the mode to `0755` and
defaults to false (`0644`), including after a source ZIP round trip. A declaration
takes over the source path for all targets, so these files skip folder discovery,
Markdown rendering and asset copying into individual skill directories.

An exact skill companion path under `skills/<owner>/` requires a regular
`skills/<owner>/SKILL.md`. The declared companion ships only on targets where
that owner compiles into the package. Flat skills, `SKILL.md` files and skill
registration metadata such as `agents/openai.yaml` are reserved.

Claude Code and Codex ship declared files in eligible packages. Native hooks
can qualify a package on either host, and workflows can qualify one on Claude Code.
WLP022 reports selected files where the package or host cannot ship them.
Paths cannot use links or overlap one another,
compiler control paths or locations the selected host treats as components.
Directory builds and ZIPs use the same file inventory.

## Shared resources

Declare common package files once in the collection's `weaft.yaml`.

```yaml
shared_resources:
  - from: resources/common
    plugins: [review, release]
```

Each listed plugin gets one copy of each visible file under its installed
`shared/` directory on hosts that support plugin-root files. A package anchor is
still required. A Markdown file renders with the recipient's `plugin`, `host`,
and `params`, and uses that recipient's dispatch scope. Resolve local includes
from `from` and put compile-only templates in project `fragments/`.

Use a project-relative directory disjoint from other shared sources and from
the plugin, artifact, fragment, and asset roots. Validation rejects links and
special files throughout the source tree, including hidden descendants. Hidden
files and directories are excluded from shipping and local includes. Raw files
retain their bytes and use the installed path to determine executable modes.

With `--plugin`, excluded plugins reserve their output paths against other
plugins. Run the release build unfiltered to check all recipients' active
local and shared files together, for both directory output and host ZIPs.
Run `weaft lint --param t3=false` and `weaft lint --param t3=true` when your
project ships both environments.

Pin a supporting compiler before replacing physical copies. Verify the
expected shared paths in each host output before publication. To roll back,
restore each copy, its include paths and executable modes, remove the shared
declaration, and switch the source bundle and compiler together.

See [ADR-0044](https://github.com/DoctorMozg/weaft/blob/master/docs/decisions/0044-shared-package-resources-and-lint-environments.md)
for validation, diagnostics and Rust API changes.

## Per-host file variants

For a raw skill companion or package-root file under `scripts/`, `shared/` or
`references/`, place `##<host-id>` before the final extension or after an
extensionless name. For example, `scripts/run##codex.sh` takes the place of
`scripts/run.sh` on Codex. Other hosts use the plain file when present.
Without a matching variant or plain file, hosts that could ship it report
[WLP020](rules/wlp020.md). Raw variant families cannot be used as template
dependencies. [WLP019](rules/wlp019.md) describes the naming errors.

The same naming works for rendered Markdown in directory skills, plugin
`shared/` and `references/`, opt-in plugin READMEs, and project `fragments/`.
For example, `phases/run##codex.md` overrides `phases/run.md`, and
`README.md##codex.j2` overrides `README.md.j2`. Declare `SKILL.md` once and
include `phases/run.md` to vary the body while preserving its metadata.
Refer to the logical name in `include`, `import`, `from`, `extends`, and
`template_imports`. A selected standalone Markdown file whose `when:` is false
is omitted. A path reached by a literal skill include stays out of the package
along with its siblings. Plugin-root Markdown keeps its standalone placement.
Declared shared-resource roots retain their raw variant rules.

Directory builds and host ZIPs use the selected bytes at the logical path. A file
with a `scripts/` component relative to its skill or plugin, or a name ending in
`.sh`, gets mode `0755`. Other files get mode `0644`. Source ZIPs preserve authored
variant names and use the canonical destination to determine each member's mode.

## Warnings and errors

Plugin diagnostics use `WLP` rule IDs (see [Lint rules](./lint-rules.md)):

- **Write-blocking errors** (`WLP002 clash`, `WLP005 manifest-field`, `WLP006 manifest-value`,
  `WLP007 marketplace`, `WLP015 duplicate`): any `WLP` error withholds the affected host's files
  and assets in `build` (and prints nothing for that host in `preview`), while clean hosts still
  write and the command exits 1. Within-plugin logical duplicates fail before any host writes.
  Hook errors (`WLH006 hook-translation-failed`, `WLH008 hook-output-unsafe`) withhold the host
  the same way.
- **Placement warnings:** `WLP001` (`outside-package`) flags project-scope files emitted outside
  packages on package hosts. `WLP004` (`opencode-pending`) remains registered for pending
  plugin cells, with an OpenCode-specific diagnostic. The enabled OpenCode cells no longer
  emit it. `WLP014` (`inline-assets`) flags assets on an inlined skill.
- **Lint advisories:** `WLP010` (`unused-identity`) warns when `weaft.yaml` keeps a root `plugin:`
  block alongside `plugins_dir:`; `WLP011` (`missing-plugins-dir`) hints when a flat project has
  no root kind folders but contains a `<dir>/<plugin>/` layout; `WLP003` (`bare-reference`) flags
  unqualified sibling `/name`, `@name`, and `subagent_type: name` references inside a plugin
  (`$<name>` is intentionally excluded to avoid false positives on shell and environment variables).

## Migrating a flat project to a collection

1. Create a directory for your plugins (for example `plugins/<name>/`) and set `plugins_dir: plugins`
   in `weaft.yaml`.
2. Move root `skills/`, `agents/`, `instructions/`, `commands/`, `hooks/`, and `assets/` into the
   corresponding plugin subdirectories. Keep `fragments/`, `settings`, `ignore`, and shared
   `parameters` / `mcp_servers` at the root.
3. Move per-plugin metadata (`description`, `version`, `author`, `license`, `repository`,
   `homepage`, `keywords`) into each plugin's `plugin.yaml`, and remove the root `plugin:` block
   from `weaft.yaml` (otherwise `weaft lint` warns `WLP010`).
4. Add a `marketplace:` block to `weaft.yaml` if you target `claude-code`, `cursor`, or `codex`.
5. Run `weaft lint` and qualify any sibling references flagged by `WLP003` (for example
   `/<plugin>:<skill>` on Claude Code). For Codex, manually update any bare `$<skill>` references
   to `$<plugin>:<skill>` (bare `$<skill>` does not resolve for Codex plugin skills, and `WLP003`
   intentionally does not scan `$<name>`).
