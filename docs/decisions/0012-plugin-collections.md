---
status: "accepted"
human_signoff: "drmozg (2026-12-10)"
date: 2026-12-10
deciders: drmozg
consulted: govern critic panel (alternatives, reversibility, blast-radius, assumptions)
informed: mozg-pipelines plugin maintainers
---

# Plugin collections: directory-per-plugin projects (resolves RFD-0005)

<!-- mz-gov:agdr start -->
agdr_id: agdr-adr-0012
timestamp: 2026-12-10T00:04:34Z
agent: govern (orchestrator)
model: claude-opus-5-5
trigger: user-prompt
status: approved
human_signoff: drmozg@2026-12-10T00:04:34Z
<!-- mz-gov:agdr end -->

## Context and Problem Statement

Today one `weaft.yaml` compiles to exactly one plugin. An author who ships several related
plugins (the mozg-pipelines ecosystem has 12 plugins and 53 skills) keeps one weaft project
per plugin, duplicating targets, parameters and fragments, and runs one build per plugin.
RFD-0005 proposed making a project a *collection* of plugins. Q1 (ADR-0009: a project
without the collection key stays one implicit plugin) and Q3 (ADR-0010: keep
`PluginIdentity` as single-plugin metadata) are decided. On 2026-12-09 drmozg answered the
remaining questions. This ADR records those answers as one decision: how a project
declares plugins, how artifacts and config join them, where output lands, how the build
enforces the rules, and which CLI surface ships.

## Decision Drivers

- **One project, N publishable plugins.** A single project must emit N separately
  publishable plugin trees in one build (the 12-plugin mozg-pipelines case).
- **Shared sources once.** Fragments, targets and parameters are written once per project.
- **Additive (ADR-0009).** Every existing `weaft.yaml` builds byte-identically with no edit.
- **Consistency with ADR-0007.** Skills already use directory-as-identity
  (`skills/<name>/SKILL.md`); plugins should not introduce a second membership model.
- **Honest output (ADR-0008).** A host receives a file it can load or a warning — never a
  silently overwritten, mis-merged or misplaced file. Rules that protect this must fail
  `weaft build`, not only `weaft lint`.
- **Minimal new manifest surface.** Every manifest key is a one-way door for adopters.

## Considered Options

Membership mechanism (RFD-0005 §Proposed approaches): **0** status quo + `extends:` ·
**A1/A2** `plugins:` list with paths/globs · **B1** nested projects, each with a
`weaft.yaml` · **B2** `plugins_dir:` key, directory name = plugin name, optional
`plugin.yaml` · **C** `*.plugin.yaml` sidecars · **D** `plugin:` frontmatter annotation ·
**E** `plugins:` declaration + annotation.

Sub-questions:

- **Q4 dist path:** (i) per-plugin subtree only when the project has 2+ plugins · (ii) per-plugin
  subtree whenever `plugins_dir:` is present · (iii) per-plugin root `dist/<plugin>/<host>/`
  · (iv) always widen, including non-collection projects
- **Q_SF single-file hosts:** S1 one file, sections per plugin · S2 warn and skip all but one
  plugin · S3 one `AGENTS.md` per plugin subtree · lint error
- **Q2/Q5 per-plugin config:** narrow targets + overridable config · narrow targets only ·
  nothing per plugin
- **Q7 CLI filter:** ship `--plugin` now · defer · ship marked unstable

## Decision Outcome

Chosen option: **B2 (directory-per-plugin)**. Additivity and shared fragments do not
separate it from A1/A2/D/E — those meet both too. What decides it:

- against **0**: `extends:` still means N projects and N builds, so it fails the first
  driver (as sketched in RFD-0005 it covers manifest config; sharing fragments would need
  more design);
- against **A1/A2/E**: a structured `plugins:` list is the largest manifest commitment and
  every new file needs a manifest edit (A1) or glob reasoning with tie-breaks (A2);
- against **D**: plugin metadata (description, per-plugin targets and config, which Q2/Q5
  require) has no home, and renaming a plugin edits every member file;
- against **C**: adds a list format and leaves the no-sidecar case undefined;
- against **B1**: doubled manifests, a recursive `load_project`, and an explicit fragment
  re-rooting rule;
- for **B2**: one key, a plugin is just a directory, fragments are shared by construction,
  and it mirrors ADR-0007. An explicit key (rather than "a `plugins/` directory exists")
  keeps the mode switch greppable and matches ADR-0009's key-presence rule.

For Q4, option (i) wins on one criterion: **adopting collection mode should move nothing**.
A project can add `plugins_dir:` with a single plugin and keep every output path; paths
move only when a second plugin actually appears. For the 12-plugin target case (i) and (ii)
produce identical output.

Items marked **[proposed]** below were not part of drmozg's answers; the orchestrator added
them to close gaps the critic panel found. drmozg approved each of them at sign-off on
2026-12-10.

### Specification

**1. Collection mode.** A top-level `plugins_dir: <relative path>` key in `weaft.yaml`
turns it on. ADR-0009 and ADR-0010 were written against a hypothetical `plugins:` key;
their "`plugins:` present" condition now reads "`plugins_dir:` present", and ADR-0009's
requirement that the parser capture (not silently drop) the key transfers to
`plugins_dir:`. Without the key nothing changes. In collection mode a project-level
`plugin:` block is unused and draws ADR-0010's advisory. The value must be an existing,
strict subdirectory of the project (not `.`, not `..`-escaping, not `fragments`, `assets`
or a kind folder) containing at least one plugin; anything else is a parse error. A
project with no `plugins_dir:` key, no root-level sources, and a subdirectory that would
qualify as a plugin under item 2 draws a warning (likely a misspelled key).

**2. Plugin directories.** A direct subdirectory of `plugins_dir` is a plugin when it holds
a kind folder (`skills/`, `agents/`, `instructions/`, `commands/`, `hooks/`) or a
`plugin.yaml`. `assets/` is recognized but does not make a directory a plugin; a
plugin's `plugins/<p>/assets/` is the asset source for that plugin's skills only (replacing
today's project-root `assets/`, which is copied into every skill). Any other
subdirectory is skipped with a warning. The directory name is the plugin name and must
match `[a-z0-9][a-z0-9._-]*`; two names that collide after separator folding (`.`, `-`,
`_`) are an error, never last-wins.

**3. Membership is 1:1.** A prose artifact belongs to the plugin whose directory holds it.
Sharing an artifact between plugins is not supported; shared prose lives in `fragments/`
(settles Q6).

**4. Fragments and loader roots.** Every render pre-registers the project-root
`fragments/` table, as today, for every plugin (settles Q_FRAG); the render's project root
stays the project root. ADR-0007's per-skill loader root for `phases/` is unchanged.
**[proposed]** Flat sources inside a plugin (agents, instructions, flat skills) use the
plugin directory as loader root instead of the project root, so a relative include cannot
reach into another plugin. (Rejected: keep the project root — existing includes keep
working unchanged, but cross-plugin includes stay silently possible, against item 3.)

**5. [proposed] Root-level sources in collection mode.** Kind folders and `assets/` at the
project root alongside `plugins_dir` are an error: every artifact must belong to a named
plugin. (Rejected alternative: treat root-level artifacts as shared by all plugins — it
reintroduces N:M membership through the back door and duplicates their output N times.)

**6. `plugin.yaml`.** Optional. Allowed keys: `description`, `version`, `targets`,
`settings`, `mcp_servers`, `parameters`; unknown keys are an error.
- `targets.supported` may only **narrow** the project list; naming a host the project
  does not support is an error. Narrowing applies in the build path too: `compile_target`
  and `copy_assets` skip a plugin's artifacts for hosts outside its list. An explicit
  `--target X` outside a plugin's list skips that plugin with a warning naming both.
- **[proposed]** `settings` and `mcp_servers`: a key present in `plugin.yaml` **replaces the
  project value wholesale** for that plugin. (Rejected: deep merge — more convenient, but
  removing an inherited server becomes impossible without a delete syntax.)
- **[proposed]** `parameters` merge **by parameter name**: a plugin may add a parameter or
  change an existing one's `default`/`description`; changing its `type` is an error.
  Resolution, including `--param` coercion, runs **per plugin**; `--param` still wins.
  (Rejected: a plugin's `parameters` replaces the project's wholesale — consistent with
  settings, but every plugin would have to redeclare every shared parameter.)
- These merge rules are a one-way door: changing them later alters output for existing
  `plugin.yaml` files with no edit, so any change needs a new ADR.

**7. [proposed] Config singletons.** In collection mode, singleton synthesis runs **per
plugin**: each plugin gets its own `settings` and `mcp_servers` artifact (project value,
replaced by the plugin's if present). They are emitted inside that plugin's output like any
other non-merged file (item 9), so each published plugin carries its own config. Whether a
host keeps same-named MCP servers from two installed plugins apart, or collides them, is
research question (d) below; until answered, inheriting the project `mcp_servers` into N
plugins may register the same server N times on such a host. (Rejected: project-wide
singletons emitted once at the host root — no duplication, but a published plugin subtree
would ship without its MCP config, and per-plugin overrides would be impossible.) `ignore`
stays one project-wide artifact (it is dropped on every host today). The `plugin`
singleton follows item 1. Drop warnings name the plugin in collection mode.
This amends ADR-0004 (singletons are declared in the manifest — now in `weaft.yaml` *or*
`plugin.yaml`) and ADR-0010's note that the collection path skips `singleton_artifacts`.

**8. [proposed] Template context.** Templates gain a `plugin` variable
`{ name, description, version }`. In collection mode they come from the directory name and
`plugin.yaml`. In a non-collection project `name` and `version` come from the ADR-0010
`plugin:` block when set, else from `ProjectInfo`; `description` comes from `ProjectInfo`.
The same name is the only valid `--plugin` value there. `project.*` keeps meaning the whole
project. (Rejected: bind `project.*` to the plugin in collection mode and add a
`collection` variable — no template rewrite on consolidation, but `project` would mean
different things in different modes.) Authors consolidating separate projects into a collection must replace
`{{ project.name }}` with `{{ plugin.name }}` where they meant the plugin (affects the
`init` scaffold and quickstart templates, which should switch to `plugin.name`).

**9. Output paths (Q4).** With two or more plugins, every non-merged file lands under
`dist/<host>/plugins/<plugin>/<layout path>`, where `<layout path>` is the host's existing
layout template. With one plugin (implicit or explicit) paths are unchanged, so a
one-plugin collection builds exactly like the equivalent flat project. The count is the
**project's** plugin count, never the `--plugin`-filtered count. Changing the count across
1↔2 (adding, removing or extracting a plugin) moves every non-merged path; this is a
breaking change for that project's dist consumers, in both directions. Path construction
gains a plugin scope at every site, changed together: `pipeline/emit.rs` `emit()`, the
`Target::emit_artifact` trait method and the agents-md override, and `skill_asset_dir`
plus `copy_assets` (destination and source) in `commands/build.rs`. This amends ADR-0007's output-path rule.

**10. Merged files (Q_SF, S1).** A `merge = true` cell (agents-md `AGENTS.md`, codex
instructions, claude-code `CLAUDE.md`) stays at its unwidened path. With two or more
plugins its contents are grouped per plugin, ordered by plugin name, artifacts in today's
order within a group. **[proposed]** Because artifact bodies already contain `#`/`##`
headings, a bare `## <plugin>` heading cannot delimit groups. Each group is instead wrapped
in comment fences — `<!-- weaft:plugin <name> -->` … `<!-- weaft:end plugin -->` — with a
`# Plugin: <name>` heading inside for human readers. To build the groups, `EmittedFile`,
`EmittedSpec` and `TaggedSpec` carry the artifact's plugin, and `merge_and_check` groups
and fences by it. Merged files always contain every plugin's group, even under
`--plugin`, so a filtered build never overwrites them with partial content and the hard
byte budget (ADR-0005) is always checked on the full file. Consolidating many plugins
concentrates size; per-plugin target narrowing is the escape.

**11. Enforcement.** The plugin rules are enforced where `weaft build` sees them, not only
in `weaft lint` (`build::run` does not call `lint::run`):
- **parse errors** (fail every command): plugin name format and separator-folding
  collisions (item 2), root-level sources (item 5), unknown `plugin.yaml` keys, targets that
  widen instead of narrow, parameter type changes (item 6);
- **build-path gate** before `merge_and_check` in `build`, `preview` and `lint`: duplicate
  logical `(plugin, kind, name)` identity, duplicate asset destination directories, and any
  two non-merged files with the same final path (the last catches what logical identity
  cannot);
- **lint passes run per plugin** with that plugin's source directory (for discovery and
  layout checks only — rendering keeps the project root), merged parameters and narrowed
  hosts; ADR-0007's `duplicate_skill` / `missing_skill_md` checks scan
  `plugins/<p>/skills/`. Cross-plugin checks always run on the full plugin set, regardless
  of `--plugin`.
- Same-name artifacts in **different** plugins are allowed: their identity and final paths
  differ. Whether they collide once installed side by side on a host without a plugin
  namespace is research question (a).

**12. CLI (Q7).** `build`, `preview`, `tokens` and `lint` accept a repeatable
`--plugin <name>`. Without it, every plugin is processed. An unknown name is an error
listing the known plugins; in a non-collection project only the implicit plugin's name
(item 8) is valid.
In collection mode `tokens` prefixes each line with the plugin name.

### Precondition and release gating

This ADR fixes the Q4 path shape ahead of RFD-0005's gate 5 (host discovery). Before item 9
is implemented, sourced research must answer, per host:
(a) does the host have a plugin or namespace concept;
(b) can it load files emitted at `dist/<host>/plugins/<plugin>/<layout path>` as-is;
(c) does it need a descriptor (e.g. Claude Code `.claude-plugin/plugin.json`), and with
what content;
(d) how does it combine same-named MCP servers, settings and artifacts across installed
plugins.
A negative answer to (b) for any host **reopens Q4 by amending this ADR** before item 9 is
built. For a host answering "no" to (a), the follow-up ADR chooses between warn-and-skip,
name prefixing, or documented manual namespacing. Descriptor emission is decided in that
follow-up ADR.

Until item 9 ships, a collection-mode project with **two or more plugins is a parse error**
("multi-plugin output requires path widening, not yet available"). Items 1–8 and 10–12 may
land earlier, but only one-plugin collections build in that window, so no interim flat
multi-plugin layout is ever released and no output path moves twice.

### Consequences

- Good, because existing projects build byte-identically; new behavior sits behind a key.
- Good, because shared fragments, targets and parameters are written once per project.
- Good, because each plugin's non-merged output, including its own config singletons, is a
  separable subtree. Merged files (`AGENTS.md`, codex instructions, `CLAUDE.md`) and
  `ignore` stay at the host root and are not part of any subtree.
- Good, because plugins reuse ADR-0007's directory-as-identity rule.
- Bad, because `plugins_dir:`, the `plugin.yaml` keys and merge rules, the
  `plugins/<plugin>/` segment, the merged-file fences, `--plugin`, and the `plugin`
  template variable (with its non-collection fallback) are one-way doors for adopters,
  consumers and scripts.
- Bad, because an artifact cannot be shared between plugins without duplicating it.
- Bad, because crossing 1↔2 plugins moves every non-merged path and adds or removes the
  fences in merged files (both directions).
- Bad, because renaming a plugin directory breaks that plugin's consumers (paths,
  `--plugin`, any future descriptor identity); the directory name is a public identifier.
- Bad, because an older weaft silently ignores `plugins_dir:` and, with no root sources,
  builds nothing with exit 0; adopters must pin a version that understands the key.

### Migration note (deliverable)

A doc section for adopters consolidating projects: move each project's sources to
`plugins/<name>/`, move per-project config into `plugin.yaml`, switch
`{{ project.name }}` to `{{ plugin.name }}`, re-point dist consumers to
`dist/<host>/plugins/<name>/`, and check the shared codex 32 KiB `AGENTS.md` cap.

### Confirmation

- All existing snapshots and `tests/determinism.rs` stay byte-identical.
- CLI tests for a two-plugin temp project (after item 9): paths under `plugins/<plugin>/`,
  assets next to their `SKILL.md`, per-plugin `.mcp.json`/settings, fenced groups in
  `AGENTS.md` with heading-bearing bodies, `--plugin` filtering without path changes,
  plugin-prefixed `tokens` lines.
- `weaft build` (not only `lint`) fails for each item-11 parse error and gate case,
  including two same-name skills inside one plugin; and, before item 9, for any 2+-plugin
  project.
- A plugin narrowed to one host emits nothing for other hosts in `build`, `preview` and
  `tokens`; a `--plugin` build leaves merged files identical to the full build.
- A one-plugin collection produces the same paths as the equivalent flat project.
- `duplicate_skill` / `missing_skill_md` fire inside `plugins/<p>/skills/`; a plugin-only
  parameter renders cleanly in `weaft lint`.
- The determinism test gains a two-plugin fixture.

## Pros and Cons of the Options

### 0 — status quo + `extends:`

- Good, because no new IR, lint, emit or path surface; the cross-plugin collision class never
  appears; fully two-way.
- Bad, because one project still cannot emit N plugins in one build.

### A1 / A2 — `plugins:` list

- Good, because membership is explicit and validatable; can share an artifact (N:M).
- Bad, because a new file needs a manifest edit (A1) or glob reasoning with tie-breaks (A2).
- Bad, because a structured `plugins:` list is the largest manifest commitment.

### B1 — nested projects

- Good, because each plugin is a standalone project with its own targets — reusable alone.
- Bad, because manifests double, `load_project` recurses, and shared fragments need an
  explicit re-root rule; un-nesting later is the costliest rollback.

### B2 — plugin directories (chosen)

- Good, because one key, no file required per plugin, fragments shared by construction.
- Good, because it mirrors ADR-0007.
- Bad, because directory names become public identifiers that need validation.
- Bad, because it introduces the `plugin.yaml` format (six keys) and strict 1:1 membership.

### C — sidecar files

- Good, because `weaft.yaml` is untouched and an artifact can be listed in two sidecars.
- Bad, because it adds a list format and leaves the no-sidecar case undefined.

### D — frontmatter annotation

- Good, because membership travels with the file and no manifest key is added.
- Bad, because plugin metadata has no home and renaming a plugin edits N files.

### E — declaration + annotation

- Good, because annotations are validated against a declared list.
- Bad, because it carries A's manifest cost and D's per-file edits.

### Q4 alternatives (all judged as collection-mode-only, keeping ADR-0009)

- *(i) widen with 2+ plugins (chosen):* a one-plugin collection is identical to a flat
  project, so adopting the key alone moves nothing; cost: paths move when the count crosses
  1↔2.
- *(ii) widen whenever `plugins_dir:` is present:* paths never move as plugins are added or
  removed; cost: adopting collection mode with one plugin already moves every path, and a
  one-plugin collection differs from the flat project. Not among the options drmozg was
  offered on 2026-12-09; raised by the critic panel; drmozg kept (i) at sign-off on 2026-12-10.
- *(iii) `dist/<plugin>/<host>/`:* one tree per plugin is the most natural publishing unit;
  cost: inverts today's host-first layout, so per-host consumers (and the merged-file rule)
  need a second shape.
- *(iv) always widen:* one shape everywhere; cost: moves every existing project's output,
  violating ADR-0009.

### Q_SF alternatives

- *S2 warn and skip:* honest, but drops the content of all but one plugin on agents-md and
  codex by design.
- *S3 one `AGENTS.md` per plugin subtree:* nested `AGENTS.md` files carry directory-scope
  meaning on hosts that read them, so they would apply to the wrong directories.
- *Lint error:* forces every plugin to exclude single-file hosts; heavy-handed.

### Q2/Q5 alternatives

- *Targets only:* project-wide MCP and settings leak onto hosts a plugin does not target.
- *Nothing per plugin:* simplest, but forces separate projects as soon as hosts differ.

### Q7 alternatives

- *Defer:* no CLI commitment, but large collections cannot build one plugin.
- *Unstable marker:* keeps the flag changeable, but scripts get no stability promise either way.

## More Information

- Resolves RFD-0005 (`docs/rfcs/0005-project-as-plugin-collection.md`), which moves to
  `committed`. Amends ADR-0009 (trigger key is `plugins_dir:`, item 1), ADR-0010 (singleton
  handling, item 7), ADR-0007 (output paths, item 9) and ADR-0004 (singleton sources,
  item 7).
- RFD-0005 Q4 dual-emit alias: not adopted — no pre-collection path moves, and the 1↔2 move
  is handled by the migration note. Q8: moot under ADR-0010.
- Follow-ups: per-host plugin packaging research, then an ADR on descriptors and hosts
  without a plugin concept; the migration note; README, `docs/src/` and `CLAUDE.md` updates.

## Provenance / Links

- **Branch**: `claude/weaft-v0-1-spec-pKbqm`
- **Task dir**: `.mz/task/2026_12_10_govern_rfd0005_resolve/`
- **Discuss iterations**: 2 (heavy panel: 4 critics + synthesizer). Iteration 1 FAIL
  (11 Critical), iteration 2 PASS (0 Critical).
- **Human sign-off**: drmozg, 2026-12-10 (all [proposed] items approved; Q4 (i) kept).

## Amendment (2026-12-10)

Amended by [ADR-0013](0013-plugin-packages.md) after the per-host research answered precondition (b) "no" for every host. Q4 (i) → (ii): every collection project, one plugin included, emits real per-host packages (plugin layout + manifest + per-host marketplace index) at `dist/<host>/plugins/<plugin>/`; this replaces item 9's layout rule. Item 10's fences now appear in every collection. Item 2's name rule narrows to kebab-case; item 6's `plugin.yaml` keys gain typed metadata and lose `settings`; item 7's settings move to project scope; item 11's gate adds the cross-plugin clash error. The release-gating section is replaced by ADR-0013 item 13 (`plugins_dir:` is a parse error in default builds). The "one-plugin collection equals the flat project" consequence and confirmation no longer hold.

Further amended on 2026-12-12 by [ADR-0013's gate-lift amendment](0013-plugin-packages.md#amendment-2026-12-12): the `unstable-plugin-packages` gate is lifted and item 8's `{{ plugin.* }}` variable remains collection-only.
