# Port migration

Pin a weaft build and the source revision it compiles before changing your port.
Keep the previous source and compiler (or legacy renderer) together with the last
verified installable generation. Use fresh output directories for the migration.

## Import a Claude plugin

Run [`weaft import-claude`](reference/cli.md#weaft-import-claude) against a local
plugin directory. Review the JSON inventory for omissions and moved files,
then use the [parity checker](https://github.com/DoctorMozg/weaft/blob/master/scripts/plugin-parity.md) to test required
components and references against the pinned original. Try the
[import example](https://github.com/DoctorMozg/weaft/blob/master/examples/README.md#import-a-claude-plugin) for a small
plugin that builds for Claude Code and Codex.

## Upgrade existing packages to 0.3.0

Claude Code now receives native slash commands under `commands/` and native
plugin workflows under `workflows/`. Affected packages get a
[`WLP008`](rules/wlp008.md) warning in 0.3.0. Review those directories before
shipping a package, including any same-name command and skill. A reused output directory
with stale or uninspectable hook registrations can cause `WLH008` and withhold
the affected target. Build into a fresh output directory, bump the plugin's
version for a versioned marketplace install, and reinstall local or copy-installed
packages through their original owner. Retain the previous package for rollback.

## Check the directory and archive together

Build the same fixture, host and parameters twice, once as a directory and once
as a host ZIP. Compare the extracted relative paths, file bytes and executable
modes, including hidden manifests and indexes. Raw files keep their bytes,
including binary data and CRLF. On Unix, a companion or plugin-level file with a
`scripts` component in its relative path or a `.sh` suffix ships with mode 0755.
Other files in these classes ship with mode 0644 unless an explicit
[`package_files`](plugin-packages.md#declared-package-files) declaration sets
the mode.

```sh
weaft build --manifest-path . --target claude-code --out "$STAGE/tree"
weaft build --manifest-path . --target claude-code --out "$STAGE/zip" --zip
unzip "$STAGE/zip/claude-code.zip" -d "$STAGE/extracted"
```

Use a mode-preserving extractor such as Info-ZIP `unzip` on supported Unix and
invoke an extracted helper directly by path. A source ZIP made with
`weaft bundle-source . --out "$STAGE/source.zip"` holds authored files, including
condition headers, script variants and hook route declarations. Keep `STAGE`
outside the source directory and compile the extracted source with the matching
weaft executable. Directory and ZIP results describe the candidate. A host's
installed copy needs its own checks. See the [ZIP runtime example](https://github.com/DoctorMozg/weaft/blob/master/examples/zip-runtime/README.md)
and [release checklist](https://github.com/DoctorMozg/weaft/blob/master/docs/release-checklist.md).

## Update the source

Review every directory skill before building. Eligible files that used to be
inert now ship as companions on hosts with per-skill directory and asset support.
Move private files out of the skill directory. Dot-files and dot-directories
are skipped. For source bundles, materialize symlinked inputs in the curated
source first. [ADR-0021](https://github.com/DoctorMozg/weaft/blob/master/docs/decisions/0021-skill-companion-package-files.md)

- For a Markdown skill companion or plugin-level Markdown in `shared/` or
  `references/`, put a Boolean expression in an optional leading header:

  ```markdown
  ---
  when: params.t3
  ---
  T3-only procedure.
  ```

  The compiler strips the header and omits the file when the condition is false.
  An empty render still ships. If the leading fence is part of the document,
  prepend an empty fenced header (`---` followed by `---` on the next line).
  Move a condition on an included file to the caller's Jinja `if` and remove
  the included file's `when` header. A literal skill-local include is source
  content and is withheld from the companion inventory even when the caller is
  conditionally omitted. Eligible plugin-level Markdown can ship and be included.
  An older compiler can render the header as text and ship files meant to be
  absent. [ADR-0023](https://github.com/DoctorMozg/weaft/blob/master/docs/decisions/0023-conditional-files.md)
- Assert physical absence of T3-only files in the port's fresh default tree and
  ZIP when the deferred port source migration is tested. A source map's
  `omitted` entries record the current build. Reusing an output directory can
  leave old files on disk, and an installed copy needs owner-controlled removal.
- Reserve `targets.<host>.when.<param>` for conditional artifact metadata. Move
  template-only data out of that position. Replace additive `t3_tools` with the
  complete list in `when.t3.tools` where that host and artifact support it.
  Active overrides replace whole values, including lists. Recheck authored
  description overrides where the host now reads them.
  [ADR-0031](https://github.com/DoctorMozg/weaft/blob/master/docs/decisions/0031-conditional-frontmatter.md)
- Give a raw script variant the `##host` marker before the extension, for example
  `scripts/run##codex.sh` beside `scripts/run.sh`. The selected script ships as
  `scripts/run.sh`. Keep its bytes and executable mode and qualify the exact
  installed command and receiving event. Keep port hook route actions and script
  variants together across default and T3.
  [ADR-0024](https://github.com/DoctorMozg/weaft/blob/master/docs/decisions/0024-per-host-script-variants.md),
  [ADR-0028](https://github.com/DoctorMozg/weaft/blob/master/docs/decisions/0028-hook-routes-and-release-publication.md)

### Move per-skill assets to the package root

On Claude Code and Codex, a collection plugin can ship a file once for all its
skills. For example, move `plugins/review/assets/schema.json` to
`plugins/review/shared/schema.json`. The original ZIP for a plugin with `scan` and
`fix` skills contains two entries for the schema.

```text
plugins/review/skills/fix/schema.json
plugins/review/skills/scan/schema.json
```

After the move, the ZIP contains one entry for the schema.

```text
plugins/review/shared/schema.json
```

Update every consumer to read the installed path. In a skill template, use
`{{ plugin_root(scope="runtime") }}/shared/schema.json` where you previously
used `asset_path("schema.json")`. This renders a path under `${CLAUDE_PLUGIN_ROOT}`
on Claude Code and `${PLUGIN_ROOT}` on Codex. Keep files that need to sit beside
each skill in `assets/`. Check other targets before moving files because this
placement requires plugin-root file support.

### Replace vendored copies

Inventory files, modes and Codex roles from a physical-copy build for each
target and environment before moving shared files. Put one copy in the source
directory and declare its recipients with
[`shared_resources`](./plugin-packages.md#shared-resources). Each recipient gets
one copy under its own `shared/`, even when several skills use the file. Update
relative includes for the new source root. Pin the compiler in the same change that
removes the copies and compare the candidate ZIP payload with the inventory.
Keep the baseline outside the compiler under test so it can detect omissions
from an older compiler.

Build, preview and lint with the same `--param` values. Review host switches
printed in reference files and runtime references to `CLAUDE_PLUGIN_ROOT` or
`PLUGIN_ROOT` in their installed context. Source paths and build paths alone
cannot verify those runtime expressions.

### Verify guard preservation with `--strict-migration`

Ordinary `weaft build`, `weaft build --zip`, `weaft preview` and `weaft lint`
warn with [`WLC019`](./rules/wlc019.md) whenever a target projection loses or
cannot validate an authored activation or tool guard (including merged
`AGENTS.md` contributors and emitted Codex role prompts). To gate a migration or
release job on guard preservation, run with `--strict-migration`:

```sh
weaft lint --manifest-path . --strict-migration --param live=true
weaft build --manifest-path . --strict-migration --param live=true --out "$STAGE/strict"
```

- Run `--strict-migration` for every `--param` configuration you plan to publish.
- Build into a fresh `--out` directory and publish only after the command exits `0`.
  `--strict-migration` checks the current run's output plan and withholds affected
  targets; reusing a destination can leave older files, source maps or archives
  from an earlier build on disk.
- Review changed Claude Code output when upgrading: documented Claude skill and
  project-scope subagent guards (`disable-model-invocation`, `user-invocable`,
  `disallowed-tools`, `paths`, `hooks`, `context`, `agent`, `disallowedTools`,
  `permissionMode`) are now preserved where documented.
- When excluding a restricted Codex role from Codex, update its callers (for
  example with `{% if host_is('claude-code') %}`) so Codex workflows do not
  dispatch the excluded role.
  [ADR-0049](https://github.com/DoctorMozg/weaft/blob/master/docs/decisions/0049-strict-migration-guard-loss.md)

## Stage package and installer changes together

| Surface | Candidate and cutover |
| --- | --- |
| Codex manifest | Use Legacy `.codex-plugin/plugin.json` with no `$schema`. Stage with no root `plugin.json` entry. Codex 0.173.0 is the package install floor. Live dispatch is qualified separately under C78. |
| Codex roles | Collection roles ship as plain Markdown under `roles/<name>.md` in the package. Update default and T3 dispatch sites, including prose and shared references, to resolve the installed package root explicitly and pass the complete role prompt without `agent_type`. Flat projects continue to use `.codex/agents/<name>.toml` and native role selection. |
| Codex installer | Remove reliance on external role TOMLs and legacy dependency side files. When the current profile has legacy bridge registrations, stage native install in a clean profile and retain the old one. Use the verified repository version-bump or local reinstall procedure under the install owner. Verify active origin and hook trust after replacement and restoration. |
| Claude Code | Keep native package agents. Verify the actual cached install, including namespacing, packaged scripts and icon, and retain a verified owner reinstall route. |
| Antigravity | Public package support stays disabled. The isolated D8 layout has a versioned root `plugin.json`, optional `assets/logo.<ext>` and eligible skill, agent and hook files. Live validation, permissions and questions have separate holds. Qualify a local native install in an isolated profile or the pinned same-owner Python bridge for a managed profile before replacing anything. |

For Codex, migrate to `dispatch(role)` at the staged call sites and carry the
required package-relative files with the workflow. Install the beneficiary alone
for C78, with no source checkout, native role TOMLs or separate dependency
installation. Record the exposed spawn schema, authenticated surface, reliable
depth and capacity, selected prompt and effective pins. Map v1 to
`fork_context: false` and v2 to `fork_turns: "none"` and `task_name`. Verify
fresh history and any stronger isolation the workflow requires. Hold affected
review, scanner and worker cutovers while a required route or qualification is
missing. [ADR-0033](https://github.com/DoctorMozg/weaft/blob/master/docs/decisions/0033-codex-subagent-packaging.md),
[ADR-0034](https://github.com/DoctorMozg/weaft/blob/master/docs/decisions/0034-manifest-and-marketplace-metadata.md)

For an Antigravity managed profile, resolve the profile once using
`--antigravity-home`, `ANTIGRAVITY_CONFIG_DIR`, then the installer's default.
Confirm the exact staged manifest passes both parsers and attribute all affected
raw registrations by origin, including excluded identities. Stop on unresolved
ownership or remaining affected registrations. Retain the verified prior bundle
and registry snapshot and rehearse recovery through the same owner.
[ADR-0026](https://github.com/DoctorMozg/weaft/blob/master/docs/decisions/0026-antigravity-plugin-packages.md)

### Stage the approved Antigravity hooks

Use the pinned Mozg source from [ADR-0042](https://github.com/DoctorMozg/weaft/blob/master/docs/decisions/0042-mozg-hook-runtime.md#six-hook-publication-approval):

```sh
weaft --manifest-path /path/to/mozg-pipelines-weaft package-antigravity-hooks --out "$STAGE/agy-hooks"
```

The command writes four package directories under `agy-hooks/plugins/`. They contain
the six approved hooks, their verified scripts and adapter, and native manifests.
Both T3 modes use this same set. A fingerprint mismatch in any approved package
holds the entire set before output is written. The output directory must be new.

Install these packages only in a clean, isolated Antigravity CLI 1.6.1 profile.
They reuse the existing plugin names, so installing them into a profile that has
the full plugins can replace those installations. General Antigravity package
builds and collection release promotion still follow their existing gates.

## Publish or restore a complete generation

The port release wrapper stages default and T3 separately, checks both outcomes
and all configured hosts and indexes, then exposes them together under
`dist/releases/<generation>/`. Readers resolve the active generation once for
the pair. Update installer, marketplace and README consumers of the legacy
`dist/default` and `dist/t3` paths. Direct, filtered, ZIP and one-variant builds
use scratch destinations. A held host in either variant keeps the previous
generation active. Vendor Marketplace publication has independent gates.

To roll back, restore the complete previous pair with its matching source and
compiler and reinstall through the active owner. Verify the active cache,
manifest, paths, permissions, trust and execution, and confirm withdrawn hooks,
external role paths and stale side files are absent. Restore previously changed
user files separately from history or backup.
[ADR-0027](https://github.com/DoctorMozg/weaft/blob/master/docs/decisions/0027-structured-hooks.md),
[ADR-0028](https://github.com/DoctorMozg/weaft/blob/master/docs/decisions/0028-hook-routes-and-release-publication.md)

## Rust callers

In 0.3.0, update struct literals for the new fields on `PluginManifest`,
`PluginTargets`, `CodexPluginTarget`, `CodexInterface`, `RootFiles` and
`PackageSpec`. Handle `PluginDisposition::NativeOptIn` in exhaustive matches.
Use the applicable workspace minor release for changed public Rust inputs.
A `SourceMap` literal needs `omitted: Vec::new()` when there are no omissions.
Update exhaustive patterns with `omitted` or `..`. The JSON format remains v1
and omits the empty field. Strict readers must accept the additive key.

Resolve the artifact's effective `OverrideView` through `weaft_core::pipeline::overrides::select`.
Pass that view to `map_fields`, `Target::preflight` and
`Target::validate_artifact`. For sources that use `dispatch(role)`, build a `RoleLookup` and pass
`&lookup.ctx()` to `render_scoped`, `render_companion_scoped`, `render_plugin_markdown_scoped` or
`render_shared_markdown_scoped`, which still takes the resource root before it. Handle `PluginDisposition::ReferenceFile` in exhaustive matches. Update literals for the typed fields in `PluginManifest`,
`PluginTargets` and `Marketplace`. When constructing `PluginPackage`, pass the
resolved host-relative `icon_path` from its final inventory, or `None` when
there is no icon.

After rendering a skill, `RenderCtx::take_copied_companions(&skill)` returns one entry per
companion file that a [`read_companion`](operations/files-and-paths.md#read_companion) call copied into
it, each with an optional `CompanionFinding` raised by the copied text. Leave those files out of
your skipped-companion count, as `WLC015` does. `render_scoped` needs no extra wiring.

Update implementations and callers of `Target::package_files` to pass the
selected `&HostCapabilities` before the package slice and marketplace.
Use that same host view when writing the manifest and index. The return type
is unchanged. Callers using the registered hosts can keep using `lint::collect`.
For a custom capability view, pass the same resolver to `lint::collect_with_host_view`
so source diagnostics and package output agree.

`HostCapabilities` has two more fields, `operations: OperationProfile` and
`models: Option<ModelRules>`. A full literal must fill both. A literal that copies a registered host,
such as `HostCapabilities { id: "custom", ..CODEX }`, keeps that host's tool names, locations and
model rules under the new id. The dated tables of accepted values stay tied to the registered id, so
for a role that sets `model_tier` or `reasoning_effort`, `profiles::resolve` rejects every effort on
such a copy of Codex and every model on a copy of Antigravity.
`operations::location` takes the `&HostCapabilities` instead of the id.

For projects without shared resources, set `shared_resources: Vec::new()` in
`ProjectInfo` and `Collection` struct literals. Handle
`WeftError::SharedResource` in exhaustive matches. To pass invocation overrides to lint, call
`lint::collect_with_params` with a `LintRequest` that also names the host resolver.

These public items moved. The old paths are gone:

| Old path | New path |
| --- | --- |
| `weaft_hosts::capability::Tokenizer` | `weaft_hosts::tokens::Tokenizer` |
| `weaft_hosts::hooks::{JsonValue, JsonDecodeError, decode_json, encode_json, pointer_push}` | `weaft_hosts::ordered_json` |
| `weaft_core::compile` | `weaft_core::render` |
| `weaft_core::dispatch`, except the two types below | `weaft_core::render` |
| `weaft_core::dispatch::{RolePin, RolePins}` | `weaft_core::profiles` |
| `weaft_core::operations::Inventory` | `weaft_core::render::Inventory` |
| `weaft_core::overrides` | `weaft_core::pipeline::overrides` |
| `weaft_core::plugin::{Author, CodexInterface, CodexPluginTarget, Collection, Marketplace, Owner, Plugin, PluginManifest, PluginTargets, package_root}` | `weaft_core::ir` |
| `weaft_core::plugin::files::{Icon, RootFiles}` | `weaft_core::ir` |
| `weaft_core::plugin::diags::malformed_variant` | `weaft_core::variants` |
| `weaft_core::companions::{MalformedVariant, VariantInventory}` | `weaft_core::variants` |
| `weaft_core::companions::variant_path` | `weaft_hosts::variants::variant_path` |
| `weaft_core::profiles::{ModelProfiles, ModelSelection, ModelTier}` | `weaft_core::ir` |
| `weaft_core::shared_resources::{SharedResource, SharedResourceDecl}` | `weaft_core::ir` |
| `weaft_core::template_imports::TemplateImport` | `weaft_core::ir` |
| `weaft_core::hooks::HookSourceError` | `weaft_core::diag` |
| `weaft_core::lint::{info_hosts, unit_hosts}` | `weaft_core::ir` |

`Parameter::description`, `ArtifactMeta::from_skill_meta` and `ArtifactMeta::from_agent_meta` are
removed from `weaft-core`. Match on the `Parameter` variant to read its `description`. Build an
`ArtifactMeta` literal instead of converting a `SkillMeta` or an `AgentMeta`; the agent's `tools`,
`model`, `readonly` and `is_background` go in `fields`.

A `FieldTransformSet::transform` implementation reads the host id, kind, field and artifact from
`&FieldContext`. `Target::post_emit` and `WeftError::FoldChainTooDeep` are removed.
`post_emit` could rewrite every file a host emitted, and nothing replaces it. `emit_artifact` changes
the output of one artifact. `package_files` adds manifests and indexes, only for plugin collections.

[ADR-0023](https://github.com/DoctorMozg/weaft/blob/master/docs/decisions/0023-conditional-files.md),
[ADR-0031](https://github.com/DoctorMozg/weaft/blob/master/docs/decisions/0031-conditional-frontmatter.md),
[ADR-0033](https://github.com/DoctorMozg/weaft/blob/master/docs/decisions/0033-codex-subagent-packaging.md),
[ADR-0034](https://github.com/DoctorMozg/weaft/blob/master/docs/decisions/0034-manifest-and-marketplace-metadata.md),
[ADR-0044](https://github.com/DoctorMozg/weaft/blob/master/docs/decisions/0044-shared-package-resources-and-lint-environments.md),
[ADR-0048](https://github.com/DoctorMozg/weaft/blob/master/docs/decisions/0048-host-operation-and-model-facts.md),
[ADR-0049](https://github.com/DoctorMozg/weaft/blob/master/docs/decisions/0049-strict-migration-guard-loss.md)
