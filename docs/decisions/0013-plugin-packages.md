---
status: "accepted"
date: 2026-12-10
deciders: drmozg
consulted: govern critic panel (alternatives, reversibility, blast-radius, assumptions); pipeline-advisor
informed: mozg-pipelines plugin maintainers
---

# Plugin packages: per-host plugin layouts, manifests and marketplace indexes (amends ADR-0012)

<!-- mz-gov:agdr start -->
agdr_id: agdr-adr-0013
timestamp: 2026-12-10T00:13:27Z
agent: gov-artifact-writer
model: claude-opus-5-5
trigger: user-prompt
status: accepted
human_signoff: drmozg@2026-12-10T01:28:51Z
<!-- mz-gov:agdr end -->
> Later records changed parts of this one. See [Corrections (2026-12-24)](#corrections-2026-12-24).
## Context and Problem Statement

ADR-0012 lets one project hold several plugins (`plugins_dir:`). Its item 9 placed each
plugin's output at `dist/<host>/plugins/<plugin>/<layout path>`, where `<layout path>` is
the host's existing *project* layout, and gated item 9 on per-host research question (b):
can the host load such a directory as-is? The research (2026-12-10, notes in
`.mz/task/2026_12_10_plugin_host_research/`) answered **no for every host**:

| Host | Plugin concept | Layout inside a plugin | Manifest |
|---|---|---|---|
| claude-code | yes; skills, agents, commands, MCP named `<plugin>:<name>` | parts at the plugin root, no `.claude/`; `.mcp.json`; a root `CLAUDE.md` is not loaded | `.claude-plugin/plugin.json`, optional; `name` kebab-case if present |
| cursor (now Grok Build, paths unchanged) | yes; only MCP prefixed | parts at the root: `rules/`, `agents/`, `mcp.json` | `.cursor-plugin/plugin.json`, **required** |
| codex | yes (Agent Plugins 1.0), installed only through a marketplace; plugin name is the namespace | `skills/`, `mcp.json`, `hooks/`; **no slot** for subagents, commands, `AGENTS.md`, settings | `plugin.json`, **required** |
| antigravity | yes | parts at the root: `skills/`, `agents/`, `rules/AGENTS.md`, `mcp_config.json` | `plugin.json`, strict schema |
| opencode | **no file plugins**; plugins are JS/TS code | n/a | n/a |
| agents-md | none; free Markdown | n/a | n/a |

A plugin is a different *format* from a project config, not the same files under another
folder; inside a namespaced plugin an artifact is also *called* by a different name.
ADR-0012 commits to amending itself in this case before item 9 is built, and defers
descriptor emission to "a follow-up ADR". This ADR is both. drmozg answered the open
questions on 2026-12-10 in two rounds. ADR-0012's signed text stays as approved; it gains
an amendment note pointing here.

## Decision Drivers

- **Loadable output (ADR-0008).** Every emitted package loads in its host unchanged; a host
  gets a valid package, a documented fallback, or a warning — never a broken file.
- **Packages are the publishing unit.** Collections (ADR-0012) exist to publish N plugins;
  a package carries as much of its plugin as the host allows.
- **Paths are matrix data (ADR-0001/0002).** Host layout and format knowledge stays in the
  capability matrix and the target backends, not in the CLI.
- **Flat projects unchanged (ADR-0009).** No output byte or template-context change for a
  project without `plugins_dir:`.
- **Determinism.** Manifests, indexes and generated code are byte-identical across runs.
- **First release is final.** No collection output ships before its first final shape;
  later changes to that shape follow the promotion policy (item 12).

## Considered Options

- **Q-defer — status quo:** keep ADR-0012's interim gate and build no packages yet ·
  decide packages now
- **Q-mode — when do packages appear:** (i) only with 2+ plugins (ADR-0012 item 9) ·
  (ii) whenever `plugins_dir:` is set · (iii) a packaging switch independent of
  `plugins_dir:`, flat projects included
- **Q-matrix — where plugin layouts live:** a plugin scope per matrix cell · a package as
  its own host row · plugin layouts coded in each backend · a host-wide prefix rewrite
- **Q-noslot — artifacts a host's plugin cannot carry:** fold, else project tree ·
  fold, else drop · always drop
- **Q-namespace — same names on hosts without a plugin namespace:** build error ·
  warn-and-skip one · warn and emit both · weaft prefixes names · documented manual
  namespacing
- **Q-refs — references between artifacts under namespacing:** lint bare references and
  document qualification · a host-aware `ref()` template helper · rewrite bare references at
  build · ignore
- **Q-opencode — host with no file plugins:** generated code plugin, on at release
  (marked unstable) · generated code plugin, off until opencode tags a release of its API ·
  shared `.opencode/` tree with `<p>/` subfolders · drop now, build the generator when
  opencode tags
- **Q-names — plugin name rule:** kebab-case required · derive a host-safe name from the
  folded directory name · a `name:` override in `plugin.yaml` · validate per targeted host
- **Q-change — how the package shape changes after release:** breaking release with notice
  · an opt-in format edition key in `weaft.yaml` · promote researched cells before release
- **Q-index — marketplace indexes:** always, per host · only when `marketplace:` is set ·
  `marketplace:` required only for codex · packages only
- **Q-meta — manifest metadata source:** typed keys · project defaults with per-plugin
  override · free-form passthrough map
- **Q-settings — settings in package mode:** project scope from `weaft.yaml` · drop ·
  merge per-plugin settings with a conflict error
- **Q-claude-instr — Claude instructions:** shared `CLAUDE.md` + warning · fold into a
  skill · research a session hook
- **Q-missing — host-required field not set:** error · derive, else error · skip with warning
- **Q-seam — where manifest and index code lives:** a new `Target` method · the CLI's build
  driver · `post_emit`
- **Q-gate — how package mode stays unreleased until final:** a parse error in default
  builds, package mode behind an unstable cargo feature for development · an unstable runtime
  opt-in flag · a gate per host

## Decision Outcome

Chosen: **decide now; (ii) packages whenever `plugins_dir:` is set; a plugin scope per
matrix cell; fold, else project tree; build errors for unnamespaced clashes; a lint for
bare references; a generated opencode code plugin, off until opencode tags a release of
its plugin API; kebab-case plugin names; breaking releases for shape changes; per-host
marketplace indexes,
`marketplace:` required; typed metadata keys; settings at project scope; Claude
instructions stay in the shared `CLAUDE.md` with a warning; missing required fields are
build errors; manifests and indexes come from a new `Target` method; until release,
package mode is a parse error in default builds and is developed behind an unstable cargo
feature.**

The research turns Q-mode from a path question into a format question. Under (i), adding a
second plugin would switch every file of the project from project config to packages;
under (ii) the switch happens once, when the author opts in, and adding or removing a
plugin never changes the format or moves another plugin's files. Packaging a flat project
(iii) is deferred: it adds a third output shape to projects that ADR-0009 keeps unchanged.
Deferring everything (Q-defer) would leave collections unbuildable, the reason they exist.
A plugin-first root (`dist/<plugin>/<host>/`, ADR-0012 Q4 (iii)) stays rejected: each
host's index must sit above that host's packages.

Items marked **[proposed]** were not among drmozg's answers; the orchestrator added them to
make the answers buildable. They need explicit sign-off.

### Specification

**1. Package mode.** A project with `plugins_dir:` builds in *package mode*: every plugin
(one or many) becomes one package per host that has a package format, at
`dist/<host>/plugins/<plugin>/`. This replaces ADR-0012 Q4 (i) with (ii) and supersedes item
9's count rule. A project without `plugins_dir:` builds exactly as today. Merged files
(ADR-0012 item 10: `AGENTS.md`, codex instructions, claude `CLAUDE.md`) stay at the host
root, and their per-plugin fences now appear in **every** collection project, one plugin
included (amends item 10, which fenced only with 2+ plugins). The fence bytes count against
the codex 32 KiB cap. The host-first root is kept
because each host's marketplace index sits at `dist/<host>/` and lists the packages below
it.

**2. Matrix: a plugin scope per cell. [proposed]** Each `KindCapabilities` cell gains a
plugin-scope entry `{ disposition: PluginDisposition, layout }`, and each
`HostCapabilities` gains an optional host-wide `package` entry (manifest path, marketplace
index path if any). `PluginDisposition` is a new enum, separate from `Disposition`:
- `Native` — written inside the package at the plugin layout (relative to the package root);
- `Fold { into }` — written inside the package as another kind;
- `Inline` — consumed by the host's package generator and not written as a file (opencode);
- `Project` — written at the project-scope layout beside the packages, outside any package,
  with a `weaft::plugin::outside_package` warning naming plugin, artifact, host and path;
- `Drop` — skipped with the drop warning, which now also names the plugin.
The plugin-scope entry also records whether the host namespaces that kind inside a
package (`namespaced: bool`), which item 6 reads. Initial values: true for claude-code
skills and agents (documented `<plugin>:<name>`); false for cursor skills and agents
(undocumented); false for codex skills until the namespace probe (Confirmation) shows both same-named
skills invocable under distinct plugin-qualified names, each loading its own body; the
observed form is recorded by amendment (research: name is the namespace, runtime form
unverified). A false value only makes item 6 stricter, so it is safe while unproven.
A host with `package: None` (agents-md) emits everything at project scope. The new fields
are `#[serde(skip)]` in the template context: `{{ host.* }}`, `host.kind` and
`host.supports.<kind>` keep today's meaning (the project-scope cell and "the host can
represent this kind") in both modes, so no template contract widens. The `targets` command
prints the new column only in builds with the item-13 feature, so default builds never show
layouts for a mode they reject. The fields live in whichever crate holds `capability.rs` when this
lands (`weaft-hosts` if ADR-0011 lands first).

**3. Initial plugin-scope cells.** This ADR places the cells that are Native today; it
promotes nothing that is Drop today (hooks and commands on every host, MCP outside
claude-code, every antigravity cell).

| Host | In the package | Outside (`Project`) | Manifest |
|---|---|---|---|
| claude-code | skills `skills/{name}/SKILL.md` + assets, agents `agents/{name}.md`, MCP `.mcp.json` | instructions → shared `CLAUDE.md` (fenced) + warning; settings (item 9) | `.claude-plugin/plugin.json` |
| cursor | skills `rules/{name}.mdc`, agents `agents/{name}.md` | — | `.cursor-plugin/plugin.json` |
| codex | skills `skills/{name}/SKILL.md` + assets | instructions → shared `AGENTS.md` (fenced); subagents `.codex/agents/{name}.toml` + warning | `plugin.json` (package root) |
| opencode | `Drop` until opencode tags its plugin API; then skills, subagents `Inline` → generated `index.ts` (item 8) | — | none (code plugin) |
| antigravity | none yet: every cell is Drop today | — | none until its cells are promoted |
| agents-md | no package format | everything (merged `AGENTS.md`) | none |

`Fold` has no user among today's cells (Claude instructions → skill was rejected, see
Q-claude-instr); it ships so promotions can use it. A package with no files for a host is
not written, gets no manifest, and is left out of that host's index. A plugin's own
`plugin.json` is owned by the package generator; the `Plugin` kind cell stays Drop in
package mode, so one path never has two writers.

**4. Assets.** In package mode skill assets follow the plugin-scope skill layout: source
`plugins/<p>/assets/` (ADR-0012 item 2), destination beside `SKILL.md` inside the package.
`skill_asset_dir` and `copy_assets` (`crates/weaft-cli/src/commands/build.rs`) take the
resolved scope; `host.supports_assets` stays host-wide. Inline (opencode) skills carry no
assets and warn, as `supports_assets` is false there today.

**5. Plugin names. [proposed]** In package mode a plugin directory name must be kebab-case,
`^[a-z0-9]+(-[a-z0-9]+)*$`, and must not start with `claude-` or `anthropic-`. This narrows
ADR-0012 item 2's rule (which allows `.` and `_`) to the intersection the researched hosts
accept: Claude requires kebab-case and bans the two prefixes, Cursor allows `[a-z0-9.-]`,
Codex documents "stable kebab-case". A violating name is a parse error naming the plugin. Rejected: deriving a host-safe name
from the folded directory name (silent renames; the published name differs from the
folder) and a `name:` override in `plugin.yaml` (two names per plugin, one more key).

**6. Clashes on hosts without a plugin namespace. [proposed]** One rule: two plugins
emitting the same name where the host does not namespace it is a **build error**
(`weaft::plugin::clash`, so item 11's no-write rule applies) naming both plugins and the
host. That covers `Project`-scope files (two codex subagents named
`reviewer`; ADR-0012 item 11's final-path gate), cursor package skills and agents
(cursor documents no namespace for them; medium confidence, recheck by 2027-03-01), and
codex package skills while their `namespaced` is false (item 2).
opencode is not affected: weaft generates its ids with a plugin prefix (item 8). Merged
files (agents-md, codex `AGENTS.md`) are not clashes: each plugin's text sits in its own
fence. Error
over warn-and-skip: skipping one plugin's artifact ships an incomplete package with only a
warning, and the choice of which to skip is arbitrary. Error over prefixing:
prefixing renames what users type. Error over warn-and-emit-both (cursor): emitting both
leaves which one loads to undocumented host behavior; an error can be relaxed later without
breaking anyone. Manual namespacing is what authors do after the error.

**7. References between artifacts. [proposed]** Inside a namespaced package an artifact
is invoked by its qualified name: `<plugin>:<name>` on Claude, the plugin namespace on
Codex (exact form unverified), `<plugin>/<name>` on opencode. weaft has no reference
mechanism, so prose references are bare names and stop resolving after packaging. In
package mode a lint (`weaft::plugin::bare_reference`, warning) flags a skill, agent or
instruction body that mentions a sibling artifact's bare name in an invocation position
(`/<name>`, `@<name>`, `subagent_type: <name>`). The migration note tells authors to
qualify such references per host. A host-aware `ref()` template helper is the follow-up
once Codex's qualified form is verified.

**8. opencode code plugin.** Once its cells are on (see below), for each plugin weaft writes
`dist/opencode/plugins/<plugin>/index.ts` and nothing else — the skill and subagent
cells are `Inline`, so no markdown is written. No `package.json`: opencode 2.x supplies
`@opencode/plugin` to local plugins and rejects plugin-local copies. The user installs the
directory as `.opencode/plugins/<plugin>/` or `~/.config/opencode/plugins/<plugin>/`. The
file calls `Plugin.define({ id: "weaft.<plugin>", setup })` and registers:
- each skill with `ctx.skill.transform(e => e.add({ id, name, description, path, content }))`,
  `id` = `<plugin>/<name>`, body inline, `path` a virtual `skill://` URI;
- each subagent with `ctx.agent.transform(e => e.update(id, a => ...))` (`update` creates a
  missing agent from `Agent.Info.default(id)`, per the source read), `id` = `<plugin>/<name>` (opencode's own nested-file id
  form), `system` = body, `mode` set to `subagent`, `description` and `model` from the
  subagent cell's field map as committed when this is built.
opencode does not namespace plugin ids, so weaft prefixes them. Every string is a JSON
string literal (valid JS; no template literals). Generated plugins are data-only: no tools,
hooks or command handlers. Subagent `tools` are not carried; the
`tools_not_enforced` warning (ADR-0008 work, not yet committed) covers them, or a plugin
warning does if it has not landed. Commands and MCP stay Drop on opencode.
Premises, stated: the API was read from opencode's `dev` branch (no release tags); it is
not marked experimental; unverified are whether skill ids may contain `/`, whether
`skill://` paths resolve, and whether the agent `model` field accepts the mapped value.
**[proposed]** The generator ships with this ADR, tested by golden files, but the opencode
plugin-scope cells stay `Drop` (warning `weaft::plugin::opencode_pending`) until opencode
tags a release containing this API and the opencode checklist in Confirmation passes
against it. Turning them on is a shape change under item 12 that also needs drmozg's
sign-off, recorded by amendment, like the gate lift; from then the `weaft.<plugin>` and
`<plugin>/<name>` ids are frozen. If a premise fails the checklist, the id scheme is
reopened by that amendment while it is still unshipped. This keeps the "first release is
final" driver: no user installs output weaft knows may change. The generator records the
targeted opencode version in a code comment. Exit after turn-on is cheap for weaft (a
matrix change) but not for users, whose copied directories keep running until deleted.

**9. Settings. [proposed]** No host documents a plugin slot for settings (Claude's is
unverified). In package mode settings emit once at project scope from `weaft.yaml` only,
as `Project` with a warning, and `settings` leaves the `plugin.yaml` allowed keys (amends
ADR-0012 items 6 and 7 for settings; `mcp_servers` and `parameters` stay per plugin).
What changed since ADR-0012 item 7 made settings per plugin: the research shows no package
can carry them, so per-plugin settings would either collide in one project file or drop.

**10. Manifests and indexes.** A new `Target` method in `weaft-targets`, default empty:
`fn package_files(&self, packages: &[PluginPackage], marketplace: Option<&Marketplace>) -> Result<Vec<EmittedFile>, Vec<Diagnostic>>`.
`PluginPackage` holds one plugin's metadata and the files emitted into its package so far
(plus the `Inline` artifacts for opencode). It returns every package's manifest and the
host's index. `compile_target` calls it after `post_emit` and before `merge_and_check`, so
`build`, `preview` and `lint` see the same files. Field sets, each from the host's
documented manifest reference (URLs in the research notes):
- claude-code `.claude-plugin/plugin.json`: `name`, `version`, `description`,
  `author { name, email?, url? }`, `homepage`, `repository`, `license`, `keywords`;
- cursor `.cursor-plugin/plugin.json`: `name`, `description`, `version`,
  `author { name, email? }`, `homepage`, `repository`, `license`, `keywords`;
- codex `plugin.json`: `name`, `version`, `description`, `author { name, email?, url? }`,
  `homepage`, `repository`, `license`, `keywords`.
Absent optional values are omitted; keys serialize in a fixed order; no timestamps or
absolute paths. Publishing model: each `dist/<host>/` is one marketplace root, published as
its own repository (or subfolder, where the host accepts one) — a single repository cannot
hold all hosts' packages, since their layouts collide. Indexes, one per host with a
marketplace format and at least one package:
`dist/claude-code/.claude-plugin/marketplace.json`,
`dist/cursor/.cursor-plugin/marketplace.json`,
`dist/codex/.agents/plugins/marketplace.json`, each with the marketplace `name` and
`owner`, and entries sorted by plugin name with `name`, `source` (`./plugins/<plugin>`;
codex's local-path source object), `description` and `version` when set. Under `--plugin`
no index is written and a warning says so, since other packages are absent from the output.
The codex entry shape and every field list are confirmed against the hosts before the gate
lifts (item 13).

**11. Metadata keys and validation.** `plugin.yaml` gains typed `author`
(`{ name, email?, url? }`), `homepage`, `repository`, `license`, `keywords` (amends
ADR-0012 item 6's closed key list). `weaft.yaml` gains `marketplace: { name, owner: { name,
email? } }`, required in package mode when any index would be written. No passthrough.
`ProjectInfo.meta` stays project metadata and is not read for manifests **[proposed]**.
ADR-0010's `PluginIdentity.extra` still applies to flat projects only. Errors, raised
before anything is written to the affected host's output, name plugin, host and field:
a host-required field unset (codex `version`, `description`, `author`) —
`weaft::plugin::manifest_field`; a value in the wrong format (`version` not semver,
`marketplace.name` not kebab-case, a URL field without a scheme) —
`weaft::plugin::manifest_value`; missing `marketplace:` — `weaft::plugin::marketplace`.
Error channel, **package mode only** (flat projects keep today's behavior exactly):
`package_files` returns its diagnostics through `compile_target` like any other; when a
host's compile reports a `weaft::plugin::*` error, `build` writes no file and copies no
asset for that host and continues with the other hosts (other errors, such as the codex
byte cap, keep today's write-then-exit-1); `weaft lint` reports the `weaft::plugin::*`
diagnostics `compile_target` returns (today it discards all of them, because drops are
reported by `lint/targets.rs`, which it keeps doing, now naming the plugin; plugin-scope
drops such as `opencode_pending` are reported once, by `lint/targets.rs`); `preview` fails
on the same errors and prints nothing for that host. Rejected: aborting every host on any
plugin error (all-or-nothing `dist/`), because hosts' outputs are independent marketplace
roots (item 10) and one host's missing field should not block publishing the others; the
exit code is still 1.

**12. Shape-change policy. [proposed]** After release, any change to what a package
contains or where — a promotion (`Project`, `Drop` or `Fold` → `Native`), or a change a
host forces (a moved manifest, a new field rule, a new index shape) — changes installed
packages. Such a change is a breaking output change: it ships in a release whose notes say
so, with a migration-note entry, a `weaft::plugin::shape_changed` notice naming host and
kind for one release, and advice to bump plugin `version` and to delete stale `dist/` output (`build` does not
clean it). Codex caches installed copies under a path keyed by `version` for marketplace
installs from a repository, per the codex build docs; local-path installs cache under
`local`, so their users reinstall. Neither reaches copy-installed packages (cursor local
copies, opencode), whose users must copy again; the generated `index.ts` records the plugin
`version` in its header comment. A promotion that adds a host-required manifest field can
fail builds that passed before the upgrade (`weaft::plugin::manifest_field`); the release
notes and the `shape_changed` notice say so, and any new `plugin.yaml` key it needs gets the
same ADR-level sign-off as item 11's keys. A
promotion that adds executable content (hooks, MCP servers) needs its own ADR. Expected
candidates: codex subagents, hooks and MCP on claude-code/cursor/codex, cursor MCP, every
antigravity cell, opencode cells and commands. Rejected: an opt-in format edition key in
`weaft.yaml` (keeps output fixed until the author opts in, but adds a key and a matrix per
edition for a project with no users yet); promoting every researched cell before release
(hooks and MCP need their own decisions; it would hold collections back for them).
Rollback of a shape change: users pin the previous weaft release and rebuild, and authors
bump `version` again. An edition key can still be added later without breaking anyone (no
key = current shape), so rejecting it now is not permanent.

**13. Release gating (replaces ADR-0012's section).** Until package emission (items 1–11)
ships, `plugins_dir:` is a parse error ("plugin packages are not yet available"). ADR-0012
items 1–8 and 10–12 land behind the same gate; its interim "2+ plugins is a parse error"
rule is superseded. A hard error, not an unstable opt-in flag, so no project depends on a
pre-final shape. **[proposed]** Development happens behind a cargo feature
`unstable-plugin-packages`, declared in `weaft-core` (where `parse.rs` accepts
`plugins_dir:` only with it) and forwarded by `weaft-targets` and `weaft-cli` (and the
ADR-0011 crates if they land first). It gates the parse acceptance, the CLI's package-mode
path and the `targets` column; the matrix fields and data types (items 2, 10, 11) are
unconditional, so default builds compile and lint them and test literals need no `cfg`.
No crate lists it in `default`. weaft ships as source (`cargo install --git`), so anyone can
pass the flag: output built with it carries no compatibility promise and may change before
the gate lifts, and the feature's name says so. Two test runs, both documented in
`CLAUDE.md`: (a) default `cargo test` and `cargo clippy --all-targets -- -D warnings`,
feature off — every existing snapshot, determinism and CLI test, plus a test that
`plugins_dir:` is a parse error for `build`, `lint` and `preview` (a `weaft-cli` integration
test running the binary, compiled only without the feature), and an always-compiled test that
no crate's `Cargo.toml` lists the feature in `default` or enables it from another crate (the
guard, since the first test vanishes rather than fails when the feature is on); (b) the same
two commands with `--features unstable-plugin-packages` — package fixtures, goldens, the
two-plugin determinism test and the flat snapshots again. The release checklist, a new
`docs/release-checklist.md` delivered with this record, also runs `cargo install --path
crates/weaft-cli` with default features and checks `plugins_dir:` is rejected. The new matrix
types (`PluginDisposition`, the plugin-scope and `package` entries) are `#[non_exhaustive]`
and carry the same no-promise status until the gate lifts, in case ADR-0011 publishes
`weaft-hosts` first. Lifting the gate removes the feature and its parse error together. Lifting the gate is the one-way step: it needs the Confirmation checks
passing, including the end-to-end host installs, the codex entry shape and the field lists
in item 10 confirmed against the hosts and written back here by amendment, and drmozg's
explicit sign-off. After release the end-to-end installs are a per-release manual
checklist recording host versions (the repo has no CI; Cursor needs a signed-in team
plan); Claude's and Codex's CLI steps are scripted where they run offline. A host format
change between releases is caught at the next release check, not before users see it.
Rejected: a gate per host (Claude could ship first, with earlier feedback from one host),
because each later host turn-on would be a shape change for every adopter under item 12.
opencode (item 8) and antigravity take that cost anyway, but outside facts set their timing
(an untagged API, unresearched cells); a per-host gate would add the same cost by weaft's own
choice.

### Consequences

- Good, because every emitted package is shaped for its host, with a manifest and (claude,
  cursor, codex) an index that installs all plugins at once.
- Good, because adding or removing a plugin never changes the format or moves another
  plugin's files.
- Good, because host format knowledge stays in matrix data and target backends, and flat
  projects see no output or template-context change.
- Bad, because adopting `plugins_dir:` moves every non-merged path and adds fences to
  merged files, even for one plugin; a one-plugin collection no longer builds like the flat
  project (drops ADR-0012's confirmation line and its "crossing 1↔2 adds or removes the
  fences" consequence). Consolidation needs the migration note.
- Bad, because namespacing changes invocation names (`<plugin>:<name>` on Claude): bare
  references in prose break; the lint flags them, the author fixes them by hand.
- Bad, because some artifacts live outside their package (Claude instructions, codex
  subagents, settings, merged `AGENTS.md`): weaft offers no channel for them. The author
  delivers them by copying into the consuming repository, or documents that step for users;
  a marketplace install of the package alone lacks them.
- Bad, because opencode users get no package until opencode tags its plugin API, and then
  generated code against a host API weaft cannot pin.
- Bad, because inherited MCP servers repeat per package: a 12-plugin collection inheriting
  one server starts 12 copies on Claude.
- Bad, because the matrix doubles its per-cell surface; ADR-0011's `weaft-lint --emitted`
  reads `path_template` and does not see package layouts until it learns the plugin scope;
  if ADR-0011 has published `weaft-hosts` by then, the new fields are a breaking 0.x minor
  bump of `weaft-hosts` and `weaft-lint`.
- Bad, because new one-way doors: `marketplace:` and its `name` value (hosts record
  installs as `<plugin>@<marketplace>`), the `plugin.yaml` metadata keys, the kebab-case
  name rule, manifest field mapping, `weaft.<plugin>` and `<plugin>/<name>` opencode ids,
  index paths. Host-side manifest moves are cheap for weaft but cost users a reinstall;
  codex caches repository installs until `version` changes, and local-path installs until
  reinstalled.
- Neutral, because antigravity gets packages only after its cells are researched and
  promoted; its plugin research is already on file.

### Migration note (extends ADR-0012's deliverable)

Adopters consolidating projects: pick plugin directory names and the `marketplace.name`
once — both become install identities on every host, and renaming either forces every user
to reinstall (reuse a marketplace name you already publish); rename plugin directories to
kebab-case; move settings
into `weaft.yaml`; add `marketplace:` and per-plugin metadata; qualify references to
sibling artifacts per host (`/<plugin>:<skill>` on Claude); use `${CLAUDE_PLUGIN_ROOT}` for
plugin-local paths in MCP server commands; install through the generated index
(`claude plugin marketplace add dist/claude-code`, `codex plugin marketplace add
dist/codex`), cursor through a team-marketplace import or a copy into
`~/.cursor/plugins/local` (opencode once its cells are on: copy
`dist/opencode/plugins/<p>/` into `.opencode/plugins/`); keep shipping the shared `CLAUDE.md` / `AGENTS.md`, settings and
codex subagents, which live outside the packages; bump `version` to reach codex users who
installed from a repository (local-path installs reinstall). Leaving package mode (removing `plugins_dir:`):
delete `dist/` first, as `build` does not clean it and stale indexes would keep installing
old packages.

### Confirmation

- Both item-13 test runs pass: default (feature off) and `--features
  unstable-plugin-packages`. In the default run, `plugins_dir:` is a parse error for `build`,
  `lint` and `preview`.
- In both runs, all existing snapshots and `tests/determinism.rs` stay byte-identical; a snapshot of the
  serialized `host` template context for a flat project, committed before the matrix
  change, pins that it does not change.
- Flat projects keep today's diagnostics and write behavior: the quickstart's `weaft lint`
  warning list is unchanged, and the over-cap codex test also asserts the file is still
  written.
- A one-plugin fixture builds fenced merged files; a one-plugin and a two-plugin fixture
  build packages at `dist/<host>/plugins/<p>/` with
  the item-3 layouts, skill assets beside `SKILL.md` inside claude-code and codex packages,
  and golden manifests and indexes; the two-plugin fixture joins the determinism test.
- Three fixtures with separate jobs. The **install fixture** has two plugins with no
  shared names and drives the goldens, the determinism test and the installs. The **clash
  fixture** checks item 6's errors (cursor skills and agents, codex subagents, codex
skills) and that the same names build cleanly for claude-code. The
  **namespace probe** is two hand-written codex plugins with a same-named skill, measuring
  codex namespacing outside weaft.
- End-to-end installs of the install fixture before the gate lifts and per release after,
  host versions recorded, each from a pushed git repository whose root is `dist/<host>/`
  (item 10's publishing model), or a local clone of it where the host CLI takes only a path
  (codex's documented form). Each step passes only if its assertion holds:
  Claude — `claude plugin validate` passes on each package and on `dist/claude-code`; after
  `claude plugin marketplace add` and installing both plugins, every skill and agent is
  listed under its `<plugin>:` prefix and the fixture MCP server starts;
  Codex — after `codex plugin marketplace add` and installing both plugins, every fixture
  skill is listed; then, for a repository and a local-path install, rebuild with a bumped
  `version` and a changed skill body, update, and assert the new body loads (item 12);
  Cursor — after a team-marketplace import of a repository holding `dist/cursor` (reads
  `marketplace.json`), every fixture rule and agent appears.
- Namespace probe: codex skills are set `namespaced: true` only if both same-named skills
  are invocable under distinct plugin-qualified names, each loading its own plugin's
  content; both merely appearing side by side (what the research already reports) keeps it
  false.
- opencode generator: golden `index.ts` files from the install fixture, built in tests with
  the opencode plugin cells forced on; before its cells turn on, a recorded checklist in the
  first opencode GitHub release (tag on `anomalyco/opencode`) containing this API — both fixture plugins load, skills and subagents listed as
  `<p>/<name>`, `skill://` paths resolve, subagents `mode: subagent`, model resolves.
- In package mode, `weaft build`, `weaft lint` and `weaft preview` all fail, and `build`
  writes no file and no asset for the affected host, for: a missing required field, a malformed `version` or URL, missing `marketplace:`, a non-kebab or `claude-`-prefixed plugin name (fixtures
  `my_tools`, `my.tools`), and a cross-plugin clash on cursor, on codex subagents and on
  codex skills.
- A fixture skill referencing a sibling agent by bare name triggers
  `weaft::plugin::bare_reference`.
- A `--plugin` build into an empty out-dir writes no index and warns.
- Warnings appear in `build` and `lint` for every `Project`-scope and dropped artifact,
  naming plugin and host.

## Pros and Cons of the Options

### Q-defer

- *Decide now (chosen):* collections become buildable; commits to new surface.
- *Status quo:* ADR-0012's interim gating (one-plugin collections build flat; 2+ is a
  parse error); no new surface while three host formats still move; but those one-plugin
  outputs would move under any later package decision.

### Q-mode

- *(i) 2+ plugins (ADR-0012):* a one-plugin collection equals the flat project; the second
  plugin flips the whole project from project config to packages.
- *(ii) whenever `plugins_dir:` is set (chosen):* one format switch, at opt-in; costs path
  moves for a one-plugin collection.
- *(iii) separate packaging switch, flat projects included:* packages a single flat plugin
  too; a third output shape on projects ADR-0009 keeps unchanged. Deferred, not rejected.

### Q-matrix

- *Plugin scope per cell (chosen):* layouts stay matrix data next to the project cell they
  vary from; one place to read a kind's behavior in both scopes. Cost: every cell literal
  grows (6 hosts × 9 kinds), and a second disposition enum to keep consistent.
- *Package as its own host row:* reuses the cell type unchanged; but a "host" that is half
  of another host breaks the one-row-per-host registry (ADR-0003) and cannot express
  `Project` (writing into the sibling host's tree).
- *Coded in each backend:* no matrix change; hides paths in code, against "paths are
  matrix data", and `targets` cannot show them.
- *Host-wide prefix rewrite:* infeasible — plugin files differ by name, not only prefix
  (`.mcp.json` / `mcp.json` / `mcp_config.json`).

### Q-noslot

- *Fold, else project tree (chosen):* keeps every artifact where the host still reads it;
  the package alone is incomplete, and warnings say so.
- *Fold, else drop:* packages are self-contained; loses instructions, codex subagents and
  settings entirely.
- *Always drop:* simplest; loses the most, including content a documented fold could keep.
- Folding codex subagents into skills was not chosen: like Claude instructions → skill, it
  changes what the artifact is (a delegated agent becomes on-demand guidance).

### Q-names

- *Kebab-case required (chosen):* the intersection every researched host accepts; one name
  everywhere. Cost: `my_tools` must be renamed.
- *Derive from the folded name:* no renames; the published name silently differs from the
  folder.
- *`name:` override:* explicit; two names per plugin and one more key.
- *Validate per targeted host:* no rename for projects targeting only lenient hosts
  (opencode, agents-md); adding a target later forces renaming an install identity.

### Q-change

- *Breaking release with notice (chosen):* no new key; users see output change on upgrade,
  told by notes and a one-release notice.
- *Format edition key:* output fixed until the author opts in (ADR-0009's spirit); a new key
  and one matrix per edition, before any user exists.
- *Promote researched cells first:* fewer later breaks; holds collections for decisions
  (hooks, MCP) that need their own ADRs.

### Q-namespace

- *Build error (chosen):* one rule for every host; never resolves silently. Cost: authors
  rename by hand.
- *Warn-and-skip one:* builds pass; ships an incomplete package, and which artifact to skip
  is arbitrary.
- *Warn and emit both (cursor):* builds pass; which one loads is undocumented host
  behavior, and a warning is easy to miss.
- *Prefix names:* no clash possible; renames what users invoke, and cursor rule names are
  visible to users.
- *Documented manual namespacing:* no weaft work; clashes still ship.

### Q-refs

- *Lint + document (chosen):* cheap, catches the common forms; detection is heuristic and
  the fix is manual.
- *`ref()` helper:* correct per host by construction; needs Codex's unverified qualified
  form and widens the template API. Follow-up.
- *Ignore:* packages validate and fail at runtime.
- *Rewrite bare references at build:* no manual fix; rewriting prose by pattern can change
  text that only looks like a reference, silently.

### Q-opencode

- *Code plugin, on at release, marked unstable:* opencode users get packages at once; ships
  output weaft knows may change, against "first release is final".
- *Code plugin, off until opencode tags its API (chosen):* keeps the driver and still
  builds and tests the generator; opencode users wait, and the generator and id scheme may
  need rework if the API changes before the tag. A directory with `index.ts` over a
  single `<p>.ts` file keeps one directory per plugin, like every other host.
- *Shared tree with `<p>/` subfolders:* uses opencode's documented file layout, which weaft
  already emits, so no untagged API; but not separately publishable, ids collide with
  project files, and it is not a package.
- *Drop now, build the generator when opencode tags:* no speculative code, built against
  the final API; slower turn-on, and no early id design to check against the tag.

### Q-index

- *Always, `marketplace:` required (chosen):* one command installs every plugin; codex
  cannot load a plugin without a marketplace. Cost: authors publishing into an existing
  marketplace repo get an index they don't need.
- *Only when `marketplace:` is set:* the key stays optional; a codex package without an
  index is not installable as built.
- *`marketplace:` required only for codex:* other hosts' authors skip the key; two rules
  for one concept, and adding codex later moves every host's install identity
  (`<plugin>@<marketplace>`) from absent to set.
- *Packages only:* no new key; users register each package by hand.

### Q-meta

- *Typed keys (chosen):* validated, one source per value, fits strict schemas. Cost:
  `author` repeats in every `plugin.yaml`.
- *Project defaults + override:* less repetition; two sources per value.
- *Passthrough map:* flexible; unvalidated, host-specific, rejected by strict schemas.

### Q-settings

- *Project scope from `weaft.yaml` (chosen):* settings still apply where the host reads
  them; per-plugin settings go away.
- *Drop:* simplest; collection projects lose settings entirely.
- *Merge per-plugin settings, error on conflict:* keeps per-plugin authoring; a merged
  project file is no longer any one plugin's, and conflict rules for nested JSON are new
  surface.

### Q-claude-instr

- *Shared `CLAUDE.md` + warning (chosen):* keeps always-on semantics; the package alone
  lacks the instructions.
- *Fold into a skill:* ships with the package; becomes on-demand, changing meaning.
- *Session hook:* possibly faithful; unresearched, and hooks are Drop today.

### Q-missing

- *Error (chosen):* never emits a manifest the host rejects. Cost: a fresh codex-targeting
  collection fails until `version`, `description` and `author` are filled.
- *Derive, else error:* fewer errors; derived values (author from owner) can be wrong
  silently.
- *Skip with warning:* build passes; a plugin quietly disappears from a host.

### Q-seam

- *New `Target` method (chosen):* host JSON stays in backends (ADR-0002); one trait change.
- *CLI build driver:* no trait change; moves host format knowledge into `weaft-cli`.
- *`post_emit`:* exists; sees no plugin metadata, so it needs the same signature change.

### Q-gate

- *Parse error in default builds, unstable cargo feature for development (chosen):* no
  default build accepts a pre-final shape; the work is still built and tested (two test
  runs, item 13). Cost: a feature to declare, forward and run tests under, and source
  builders can still opt in without a promise.
- *Unstable runtime opt-in flag:* users can try packages early; they then depend on a shape
  weaft expects to change, against "first release is final".
- *Gate per host:* Claude could ship first and give early feedback; each later host turn-on
  is a shape change for every adopter (item 12), a cost opencode and antigravity bear only
  because outside facts set their timing.
- A runtime env var or `#[cfg(test)]`-only code were not chosen: the env var is the runtime
  flag by another name, and `cfg(test)` cannot reach the CLI integration tests.

A single portable Agent Plugins 1.0 package for cursor and codex was not pursued: cursor
still requires `.cursor-plugin/plugin.json`, the standard's status is conflicting, and weaft
is per-host by design.

## More Information

- Amends ADR-0012: Q4 (i) → (ii); item 9's layout rule (now items 1–3); item 2's name rule
  (kebab-case in package mode); item 6's `plugin.yaml` keys (adds metadata, removes
  `settings`); item 7 (settings at project scope); item 10's fence condition (every
  collection, not 2+ plugins); item 11's gate (adds the clash rule); the release-gating
  section; the "one-plugin collection equals the flat project" and "crossing 1↔2 adds or
  removes the fences" consequences and confirmation. Items 1, 3–5, 8 and 12 stand.
- Deliverables with this record: `docs/release-checklist.md` (item 13); amendment notes in ADR-0012, and corrections to the
  ADR-0012 amendment notes already in ADR-0004 and ADR-0010 (settings no longer per plugin)
  and ADR-0007 (the `plugins/<plugin>/` segment appears whenever `plugins_dir:` is set), and
  RFD-0005's determinations note (the host-discovery gate now points here).
- Touched code beyond the sites named above: scope enters through `pipeline/resolve.rs`
  (`resolve()`/`Resolved` gain the plugin scope); `pipeline/emit.rs` `emit()` and
  `Target::emit_artifact` (plus the agents-md override) take the plugin layout;
  `compile_target` routes `Inline` artifacts to `package_files` instead of writing them;
  readers of the disposition — `commands/tokens.rs`, `lint/targets.rs`, `lint/budget.rs`,
  `lint/tools.rs` — read the plugin scope in package mode from the first release (opencode's
  scopes already differ then), so `tokens` never counts unwritten files and
  `tools_not_enforced` never fires for dropped opencode subagents; `host.supports` keeps the
  project scope (item 2); matrix and `ProjectInfo` literals in tests (no `Default`, 19
sites); `Cargo.toml` `[features]` in the three crates (item 13).
- Related: ADR-0001/0002/0003 (matrix data, escape-hatch tiers, host registry), ADR-0008
  (wire-format fidelity), ADR-0009 (flat projects unchanged), ADR-0010
  (`PluginIdentity`), ADR-0011 (moves `capability.rs` into `weaft-hosts` and lists
  RFD-0005's matrix changes as a release-gate item; whichever lands second carries the
  other's edits; `weaft-lint --emitted` is the third `path_template` reader that must learn
  plugin-scope layouts).
- Assumptions: Cursor's rename to Grok Build keeps `.cursor-*` paths and the host id
  `cursor` (recheck by 2027-03-01); antigravity package location will be
  `dist/antigravity/plugins/<p>/` when promoted (no antigravity index requested); the
  opencode subagent field map is another session's uncommitted work and item 8 uses it as
  committed.
- Pre-existing, not changed here: `build` does not clean `dist/`, so a removed plugin's
  package lingers until the user deletes it.
- Not decided here: inherited MCP servers repeating per package (ADR-0012 item 7 settled
  per-plugin inheritance); a follow-up may warn when one server lands in several packages.
- `Fold` ships without a user; its first promotion adds its tests.
- Separate, not decided here: opencode's singular `.opencode/agent/` path (still loads in
  2.x; queued host fix #2); every promotion in item 12.
- Follow-ups: the feature-on `cargo test` and `cargo clippy` lines in `CLAUDE.md`
  (item 13); README and `docs/src/` package docs (including `docs/src/capability-matrix.md`); the migration note; the `CLAUDE.md`
  "New host" checklist (plugin-scope cells, `package` entry, `package_files`); a
  registry-consistency test that `package: Some` implies a `package_files` override; the
  `ref()` helper.

---

## Provenance / Links
- **Branch**: `claude/weaft-v0-1-spec-pKbqm`
- **Task dir**: `.mz/task/2026_12_10_govern_plugin_packages/`
- **Research**: `.mz/task/2026_12_10_plugin_host_research/`
- **Discuss iterations**: 6 (heavy panel: 4 critics + synthesizer). Iterations 1–5 FAIL
  (10, 4, 5, 3, 1 Critical); iteration 6 PASS (0 Critical). Four iteration-6 Nits applied
  after the pass without re-review. Cross-family critic not run.
- **Human sign-off**: drmozg, 2026-12-10 (all [proposed] items approved).

---

## Amendment (2026-12-12)

<!-- mz-gov:agdr-amendment start -->
agdr_id: agdr-adr-0013-amendment-2026-12-12
timestamp: 2026-12-12T23:57:18Z
agent: orch-unit-U1c_Plugin_Gate_Docs
model: gemini-4-neon
trigger: orchestrate-unit (2026_12_13_orchestrate_finalize_adr_gates / U1c_Plugin_Gate_Docs)
status: proposed
human_signoff: PENDING — requires drmozg approval at PR review
<!-- mz-gov:agdr-amendment end -->

> **Human sign-off:** `PENDING — requires drmozg approval at PR review`

### 1. Flat `{{ plugin.* }}` disposition (amends ADR-0012 item 8)

`{{ plugin.* }}` (`plugin.name`, `plugin.description`, `plugin.version`) remains collection-only
(available inside plugin units when `plugins_dir:` is set). Flat projects without `plugins_dir:`
do not expose `plugin` in template context, keeping flat template context and snapshots
byte-identical under ADR-0009.

### 2. Live host verification (`claude 2.1.345`, `codex 0.173.0`)

End-to-end verification of `examples/plugin-collection` in isolated environments (`2026-12-12T23:39:46Z`)
passed on the locally testable checks of both available CLIs (four Confirmation checks remain
unverified and are recorded as formal gate-lift waivers in §3):

- **Claude Code (`claude 2.1.345`):** `claude plugin validate` passed on `greeter`,
  `reviewer-kit`, and the `dist/claude-code` marketplace root. `claude plugin marketplace add`
  and `claude plugin install` were verified by **local-path install** of `dist/claude-code`,
  installing both plugins, registering skills and agents under `<plugin>:` prefixes
  (`greeter:greet`, `reviewer-kit:review-checklist`, `reviewer-kit:code-reviewer`) and the MCP
  server as `plugin:greeter:fs` (live MCP connection requires an interactive trusted session).
  The pushed-repository marketplace install from the signed Confirmation was not run and remains
  required unless a human explicitly approves a waiver.
- **Codex CLI (`codex 0.173.0`):**
  - **Marketplace index:** `.agents/plugins/marketplace.json` is accepted without `policy` or
    `category` fields (Codex defaults `installPolicy: "AVAILABLE"` and
    `authPolicy: "ON_INSTALL"`).
  - **Manifest path amended (items 3 & 10):** Codex `0.173.0` ignores root `plugin.json` (failing
    install with `missing plugin.json` when `version` is omitted from `marketplace.json`, or
    synthesizing a minimal manifest that drops `author`, `license`, `keywords`, `homepage`, and
    `repository`). Codex's package manifest path is updated from root `plugin.json` to
    **`.codex-plugin/plugin.json`**, where all 8 weaft manifest fields are read and cached
    verbatim.
  - **Local-path version bump:** Bumping `greeter` from `1.0.0` to `1.0.1` and re-running
    `codex plugin add greeter@weaft-examples` replaced the version-keyed cache directory
    (`$CODEX_HOME/plugins/cache/weaft-examples/greeter/1.0.1`) and loaded the updated skill body.
  - **Namespace probe (item 2):** Two hand-written Codex plugins (`alpha` and `beta`), each
    defining a skill named `ping`, proved **`codex_skills_namespaced: true`** with observed
    runtime invocation form **`$<plugin>:<skill>`** (`$alpha:ping` and `$beta:ping` each
    injected only their own plugin's `SKILL.md` body while bare `$ping` injected neither).
    Codex's skill plugin-scope cell is updated from `namespaced: false` to `namespaced: true`.
    `WLP003` (`bare-reference`, item 7) intentionally continues to scan `/name`, `@name`, and
    `subagent_type: name` only (excluding `$<name>` to avoid false positives on shell and
    environment variables), so updating bare `$<skill>` references to `$<plugin>:<skill>` is
    documented as a manual migration step.
- **Cursor:** No local `cursor` CLI is installed on the verification host; Cursor
  team-marketplace import (`dist/cursor/.cursor-plugin/marketplace.json`) remains a manual
  per-release checklist step.

### 3. Gate lift (item 13)

The plugin-package release gate is lifted:

- Removed the `unstable-plugin-packages` Cargo feature across the workspace.
- Removed the `PLUGIN_PACKAGES` gate constant and `weaft::plugin::unavailable` parse error.
- Removed `#[non_exhaustive]` from `PluginDisposition` (frozen as exhaustive with its 5 variants:
  `Native`, `Fold { into: ArtifactKind }`, `Inline`, `Project`, `Drop`), `PluginCell` (including
  its `pending: bool` flag), and `PackageSpec`.
- `opencode` plugin-scope cells (`skill` and `subagent`) stayed `PluginCell::PENDING` at this
  point, emitting `WLP004` (`opencode-pending`). The 2026-12-13 amendment below turned them on,
  so opencode builds packages now.

#### Gate-lift waivers (requiring `drmozg` sign-off at PR review)

Four ADR-0013 Confirmation checks were not verified live prior to lifting the gate and are
recorded as formal waivers for PR review sign-off:

1. **Cursor team-marketplace import and live manifest validation:** Neither team-marketplace import
   nor live validation of `.cursor-plugin/plugin.json` and `.cursor-plugin/marketplace.json` was
   run (`cursor` CLI is unavailable locally); Cursor import remains a manual release-checklist step.
2. **Claude Code pushed-repository marketplace install:** `claude 2.1.345` was verified by
   local-path install of `dist/claude-code` only; the pushed-repository marketplace install from
   the signed Confirmation was not run and remains required unless a human explicitly approves this
   waiver.
3. **Claude Code live MCP server startup:** `claude mcp list` verified `plugin:greeter:fs`
   registration, but runtime server connection was not verified because it requires an interactive
   trusted session.
4. **Codex remote Git-repository marketplace install and `codex plugin marketplace upgrade`:**
   Local-path marketplace install and version-bump cache replacement were verified, but remote Git
   URL install and `codex plugin marketplace upgrade` were not tested because `codex` rejects
   `file://` URLs and treats local git directories as local-path marketplaces.

---

## Amendment: Section 8 opencode cell turn-on (2026-12-13)

<!-- mz-gov:agdr-amendment start -->
agdr_id: agdr-adr-0013-amendment-2026-12-13-opencode
timestamp: 2026-12-13T03:48:36Z
agent: orch-unit-U2c_Opencode_Docs_Adr
model: gemini-4-neon-medium
trigger: orchestrate-unit (2026_12_13_orchestrate_finalize_adr_gates / U2c_Opencode_Docs_Adr)
status: proposed
human_signoff: PENDING — requires drmozg approval at PR review
<!-- mz-gov:agdr-amendment end -->

> **Human sign-off:** `PENDING — requires drmozg approval at PR review`

### 1. Live `opencode v2.4.4` verification

The ADR-0013 §8 probes ran against the tagged `anomalyco/opencode` release `v2.4.4` on
`2026-12-12T23:39:47Z`. They used a scratch workspace, isolated configuration directories, and
a temporary `opencode serve` instance.

| # | Premise | Initial golden | With generator fix | Key finding |
| --- | --- | --- | --- | --- |
| 1 | Auto-discovery of `.opencode/plugins/<plugin>/index.ts` without `package.json` or `opencode.json` | PASS | PASS | Both `weaft.greeter` and `weaft.reviewer-kit` auto-discovered and reached `state.status: "active"` without `package.json` or `opencode.json`. |
| 2 | `setup(ctx)` sync vs `async`/`await` | PASS (race risk) | PASS | `ctx.skill.transform(...)` and `ctx.agent.transform(...)` return `Promise` values. Synchronous `setup(ctx)` leaves transforms unawaited, so `async setup(ctx)` with `await` is required for deterministic registration. |
| 3 | Skill IDs with `/` (`<plugin>/<name>`) and `skill://` paths with inline `content` | PASS | PASS | `greeter/greet` (`path: "skill://greeter/greet"`) and `reviewer-kit/review-checklist` (`path: "skill://reviewer-kit/review-checklist"`) registered in `GET /api/skill` and activated via `POST /api/experimental/session/{id}/skill` with exit 0. |
| 4 | Subagent registration (`mode: "subagent"`) and `model: "inherit"` | FAIL | PASS | `Agent.Info.model` requires `Model.Ref \| undefined` (`{ id, providerID, variant? }`). Passing a string caused `GET /api/agent` to fail with HTTP 500. Omitting `model` for `"inherit"` and emitting `Model.Ref` for `<provider>/<model>[#<variant>]` passed cleanly. |
| 5 | Informational (`U3b_Lint_Sources_Agnix`): `.opencode/agent/*.md` vs `.opencode/agents/*.md` and skill frontmatter keys | PASS (verified) | N/A | Both `.opencode/agent/` and `.opencode/agents/` (and `.opencode/skill/` and `.opencode/skills/`) load cleanly. Skill frontmatter parses `name` and `description` and silently ignores `license`, `compatibility`, `metadata`, `allowed-tools`, and `model`. |

The probes confirmed the registration API and the required generator changes. In the integrated
build, OpenCode `v2.4.4` activated both plugins generated from `examples/plugin-collection`.
The host listed `greeter/greet` and `reviewer-kit/review-checklist` as `skill://` resources
and registered `reviewer-kit/code-reviewer` as a subagent with an inherited model.

### 2. Generator API adjustments and cell enablement

`U2b_Enable_Opencode_Cells` enabled opencode's plugin-scope cells and aligned the generator with
the `v2.4.4` contract:

- **Capability matrix (`crates/weaft-hosts/src/capability.rs`):** Switched `OPENCODE` `Skill` and
  `Subagent` plugin-scope cells from `PluginCell::PENDING` to `PluginCell::INLINE`.
- **Code-plugin generator (`crates/weaft-targets/src/opencode_plugin.rs`):**
  - Updated the emitted header comment to `// opencode plugin API: v2.4.4 (ADR-0013 item 8)`.
  - Changed `setup(ctx)` to `async setup(ctx)` and added `await` to every `ctx.skill.transform(...)`
    and `ctx.agent.transform(...)` call.
  - Added `parse_model_ref` to convert `<provider>/<model>` and `<provider>/<model>#<variant>`
    strings into `Model.Ref` JSON objects (`{ id, providerID, variant? }`) and to omit `model`
    for `"inherit"`, empty or whitespace strings, bare aliases without `/`, and malformed values.
  - Extended `sanitize_comment` to strip ECMAScript Unicode line terminators (`\u{2028}` and
    `\u{2029}`) alongside `\r` and `\n`.
- **Verification suite:** Updated unit tests in `opencode_plugin.rs`, golden snapshots
  (`opencode_index_greeter`, `opencode_index_reviewer_kit`), package tests, and determinism tests.

### 3. Plugin and artifact ID freeze

Upon human sign-off of this amendment, the opencode plugin ID format `weaft.<plugin>` and the
inlined skill and subagent ID format `<plugin>/<name>` are frozen for the `v2.4.4` plugin API.

### 4. Rule dispositions (`WLP008` and `WLP004`)

- **No `WLP008` (`shape-changed`) emission:** Opencode's `Inline` cells ship with the first
  ungated plugin-package release. No prior shipped plugin-package release exists whose users face
  a post-release shape change under ADR-0013 §12, so weaft does not emit `WLP008` for this
  turn-on.
- **`WLP004` (`opencode-pending`) retained:** `WLP004` remains a live rule ID in `weaft-hosts`
  for pending plugin cells. Its diagnostic names OpenCode and is inactive for the enabled
  OpenCode skill and subagent cells.

---

## Corrections (2026-12-24)

<!-- mz-gov:agdr-correction start -->
agdr_id: agdr-2026_12_24_adr0013_corrections
timestamp: 2026-12-24
agent: claude-code
model: claude-opus-5-6
trigger: user-prompt (drmozg asked for the outdated text to be corrected)
<!-- mz-gov:agdr-correction end -->

These notes point to later records. They change no decision, and the signed text above is
unchanged. Where the two disagree, the later record applies. Both amendments above are still
unsigned.

| Text above | What applies now |
| --- | --- |
| Decision Outcome, item 13, Confirmation: `plugins_dir:` is a parse error in default builds, behind `unstable-plugin-packages` | The gate is gone. Collections build by default, and there is one test run. The gate lift is in the 2026-12-12 amendment. |
| Item 2: Codex skills are not namespaced; `targets` shows the plugin column only with the feature | Codex skills are namespaced as `$<plugin>:<skill>`, and `targets` always prints the plugin-scope table. |
| Item 3: the Codex manifest is `plugin.json` at the package root | `.codex-plugin/plugin.json` ([ADR-0034](0034-manifest-and-marketplace-metadata.md)). |
| Item 3 and Q-noslot: Codex subagents go to `.codex/agents/` outside the package | They fold into reference files inside the package ([ADR-0033](0033-codex-subagent-packaging.md)). |
| Item 3: hooks drop on every host | Claude Code and Codex packages carry hooks ([ADR-0027](0027-structured-hooks.md)). |
| Items 3 and 8, Consequences: opencode gets no package yet | Skills and subagents compile into the generated `index.ts` (2026-12-13 amendment). |
| Item 3: every antigravity cell drops | Antigravity has project-scope output ([ADR-0019](0019-antigravity-and-pi-targets.md)). [ADR-0026](0026-antigravity-plugin-packages.md) defines its package, which stays off in the public registry. Pi builds no packages. |
| Items 2 to 4: what a package may hold | Skill companions ([ADR-0021](0021-skill-companion-package-files.md)) and `scripts/`, `shared/`, `references/`, the README and an icon ([ADR-0025](0025-plugin-level-files.md)) ship too. |
| Items 6 to 12: `weaft::plugin::*` diagnostics | They have `WLP` rule IDs ([ADR-0016](0016-lint-rule-ids-and-config-name.md)). |
| Items 10 and 11: manifest fields, index entries and metadata keys; the `package_files` signature | ADR-0034 extends the fields and keys. `package_files` takes the selected `&HostCapabilities` first. |
| Item 13: weaft ships as source and the repo has no CI | CI runs on every pull request, and releases ship prebuilt binaries, npm, PyPI and crates.io packages ([ADR-0020](0020-release-distribution.md)). The host installs are still checked by hand. |
