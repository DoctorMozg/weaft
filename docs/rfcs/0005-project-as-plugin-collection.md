# RFD-0005: Project-as-plugin-collection — one project, multiple named plugins

**Status**: committed (resolved by [ADR-0012](../decisions/0012-plugin-collections.md), 2026-12-10)
**Authors**: Stanislav Gonorovskii (drmozg)
**Created**: 2026-06-21

---

## Summary

Today a weaft project is a 1:1 mapping — one `weaft.yaml` = one plugin published to one
dist tree. When a developer wants to ship multiple related plugins, they must maintain
separate weaft project directories. This RFD proposes making a project a _collection_ of
plugins: a new `plugins:` hierarchy layer in both the manifest and the IR so a single
project directory can produce multiple independently-publishable plugins.

---

## Problem statement

**P1 — No plugin grouping exists.** A `weaft.yaml` project today owns a flat
`Vec<Artifact>` with no grouping above the artifact level. There is no way to declare
"these skills and agents belong to plugin A, those to plugin B" within one project.

**P2 — Multi-plugin repositories require duplication.** Repository authors maintaining a
monorepo of related plugins must maintain N weaft project directories with duplicate
`targets:`, `parameters:`, `meta:`, and `fragments/`. Changes to shared config require
N-file edits.

**P3 — `PluginIdentity` semantics are ambiguous for a collection model.**
`ProjectInfo.plugin: Option<PluginIdentity>` (re-exported from `weaft-core/src/lib.rs`,
live consumer at `parse.rs:85-96`, test-pinned at `ir.rs:603-633`) currently carries
project-level plugin metadata — one optional identity for the whole project. Its
`#[serde(flatten)] extra` bag (ir.rs:88) is an intentional forward-compat growth path. In
a project-as-collection model, this type's semantics would change (become per-plugin
metadata) or the type would be removed — **either option is a manifest wire-format change
for any `weaft.yaml` that currently writes a `plugin:` block.** The `C-OPEN-QUESTIONS`
comment in the source explicitly marks this as provisional, but "provisional" does not mean
"inert." Its disposition is a required determination before implementation.

**P4 — Artifact name collisions would be silent.** The emit path is constructed purely from
`path_template.replace("{name}", name)` in `weaft-core/src/pipeline/emit.rs:48` (e.g.
`"skills/{name}/SKILL.md"`). Artifact name uniqueness is **enforced nowhere** — not at
parse, not in lint, not in the merge stage. The failure mode bifurcates by host:

- **Per-path hosts (claude-code, cursor)**: `merge_and_check` (`build.rs:227-259`) takes
  a last-wins branch for `merge == false` specs (`build.rs:255`). Plugin A's `calendar`
  silently overwrites plugin B's `calendar` in `dist/`.
- **Single-file hosts (agents-md, codex AGENTS.md)**: `merge_and_check` takes the
  concatenation branch (`build.rs:251-253`) since these cells use `merge=true`. Two same-
  named artifacts from different plugins silently concatenate into one undelimited file.

Additionally, bundled `assets/` are placed via a second, independent `{name}`-template
consumer: `skill_asset_dir` at `build.rs:360` (called from `copy_assets`, `build.rs:341`).
It runs the same `path_template.replace("{name}", name)` substitution separately from
`emit()`. If `{plugin}` scope is added only to `emit()`, a multi-plugin build splits a
skill's `SKILL.md` to the new plugin-scoped path while its assets still land at the old
`skills/<name>/` path — with no diagnostic, on the asset-bundling showcase hosts (claude-
code, codex).

---

## Impact

| Layer | Today | After |
|---|---|---|
| `weaft.yaml` manifest | flat: one name, one targets, artifact globs implicit | `plugins:` list (or directory convention), each with name + scoped artifact refs |
| `ProjectInfo` in `ir.rs` | singleton fields (`name`, `version`, `settings`, …) | `plugins: Vec<PluginInfo>` + shared fields at project level |
| `parse.rs` | single `load_artifacts` pass | must scope artifact load per plugin or group by plugin annotation |
| `pipeline/emit.rs` | `emit()` signature: `(resolved, name, framed)` — one `{name}` placeholder | **signature change required**: new `{plugin}` placeholder or plugin param threaded through |
| `build.rs:360` `skill_asset_dir` | `path_template.replace("{name}", name)` independent of `emit()` | **second `{name}` site** — must widen in lockstep with `emit()` or assets split from `SKILL.md` |
| `crates/weaft-hosts/src/capability.rs` templates | 8 path-template constants (e.g. `"skills/{name}/SKILL.md"`) | 8 constants need `{plugin}` scope added |
| agents-md / codex `AGENTS.md` | all skills/instructions fold into one file (`merge=true`, `path_template: "AGENTS.md"`) | **path widening cannot apply** — see §Single-file host policy |
| `dist/` layout (per-artifact-path hosts) | `dist/<host>/skills/<artifact>/` | `dist/<host>/plugins/<plugin>/skills/<artifact>/` or equiv. |
| CLI `build` | one project → one dist | one project → N per-plugin dist trees merged under same `dist/` |
| CLI `lint` | one diagnostic set | diagnostic set per plugin + cross-plugin duplicate-name check |
| CLI `tokens` | one budget per artifact | budget scoped per plugin (contingent on path-key containing plugin scope) |
| `PluginIdentity` (public API) | `lib.rs:26` re-export; live parse consumer at `parse.rs:85-96` | repurpose (per-plugin metadata, breaking wire-format change), retain (default plugin), or delete (API break) |
| Tests / snapshots | 8 `.snap` files + ≈16 `is_file()`/`exists()` path assertions across `cli_tests.rs` (incl. config-singleton paths, mixed/negative assertions) | **all fail on path widening** — require regeneration and `INSTA_UPDATE=always` regen pass; `asset_path_tests` (`build.rs:643-692`) also break |
| README / CLAUDE.md docs | `dist/` paths in `README.md:86,135,142`; e2e `diff` invariant in `CLAUDE.md:39-40` | documented paths break; e2e invariant must be re-pointed |
| ADR-0007 / ADR-0008 | current dist layout and wire-format fidelity | **amendment required** as a deliverable, not a footnote |

---

## Single-file host policy (required determination)

`agents-md` and the `codex` Instruction cell emit all artifacts into a single root file
(`AGENTS.md` with `merge=true` in `crates/weaft-hosts/src/capability.rs`). There is no `{name}` directory in
the path and therefore **no path to widen** — the Q4 dist-path solution is structurally
inapplicable to these hosts.

Two strategies exist for single-file hosts in a multi-plugin project:

**Strategy S1 — In-document plugin sections**: emit a plugin-heading block per plugin
within `AGENTS.md`, ordering plugins deterministically. This mirrors the honesty-about-
host-format principle (ADR-0008) but requires an explicit ordering/collision rule and
changes the emitted content format.

**Strategy S2 — Warn-and-skip per plugin**: treat multi-plugin projects on single-file
hosts as "unsupported plurality" — emit the first plugin or a selected plugin, skip the
rest with a warning (matching the existing posture for unrepresentable artifacts). Clean
but may surprise authors who expected all plugins to appear.

**Determination needed (from Q_SF)**: which strategy applies; can a per-plugin target
restriction (`targets.supported` excluding agents-md) be used to avoid the conflict
entirely for the known-incompatible host.

---

## Flag / capability implications

**No new host capability flags** are needed for the grouping concept itself — plugin
membership is a compile-side concern. However, two emission concerns are not "just the
backends":

1. **Two `{name}`-template sites must be widened in lockstep.** Path construction for
   artifact bodies is in core: `emit(resolved, name, framed)` (`pipeline/emit.rs:48`)
   substitutes `{name}` into `weaft_hosts::capability::Layout::path_template`. Every backend delegates
   to this (`lib.rs:86-90`, `agents_md.rs:40`). A **second, independent** site constructs
   the asset placement path: `skill_asset_dir` at `build.rs:360` runs the same
   `path_template.replace("{name}", name)` substitution without calling `emit()`. Widening
   one site without the other splits a skill's `SKILL.md` from its bundled `assets/`
   directory silently. Both sites must receive the `{plugin}` scope change together. The
   implementation adds a `{plugin}` token to the 8 path-template constants in
   `crates/weaft-hosts/src/capability.rs`, changes the signature of `emit()` in core,
   and updates `skill_asset_dir` and `copy_assets` in the CLI.

2. **Host-discovery premise (blocking precondition, not a step).** The current backends
   emit artifacts to a named directory tree with no plugin discovery descriptor. If any
   target host expects a descriptor (marketplace index, `plugin.json`) to recognize a
   plugin, a bare `plugins/<name>/skills/` tree is unrecognized — plugins emit but are
   invisible to the host. This verification must complete before committing to a path-
   widening shape; a negative result (any host needs a descriptor) re-opens the "no new
   capability flags" claim and adds a new emit artifact to scope. The per-proposal
   reversibility scoring and the Q4 dist-path commitment silently assume this verification
   returns positive. **Treat as a blocking precondition alongside Q1/Q3/Q_SF** — see
   Decision bar gate 5 in §Reversibility.

---

## Decision criteria

✓ = satisfied · ~ = partial · ✗ = not satisfied · — = N/A (no hierarchy added)

| Criterion | 0 (status quo) | A1 | A2 | B1 | B2 | C | D | E |
|---|---|---|---|---|---|---|---|---|
| **Membership explicitness** | — | ✓ explicit | ~ (glob ambiguity) | ✓ per-dir | ✓ per-dir | ✓ per-sidecar | ~ (scattered, no schema) | ✓ (declared + annotated) |
| **Zero-config to add an artifact** | ✓ (no hierarchy) | ✗ (manifest edit) | ~ (glob match, but tiebreak risk) | ✓ (drop file in dir) | ✓ (drop file in dir) | ~ (sidecar per plugin, not per artifact) | ✓ (add `plugin:` annotation) | ~ (need annotation) |
| **Per-plugin `targets` override** | — | ~ (requires Q2 design) | ~ | ✓ (per-sub-manifest) | ~ (optional sidecar) | ~ (Q2) | ✗ (no plugin metadata home) | ~ (requires Q2 design) |
| **Shared config model (settings, mcp)** | ✓ (one project) | ~ (Q5 must resolve) | ~ | ~ (sub-manifest per plugin, may leak) | ~ (Q5 must resolve) | ~ (Q5) | ~ (no per-plugin config) | ~ (Q5 must resolve) |
| **Fragment inheritance deterministic** | ✓ | ✓ (outer root) | ✓ (outer root) | ✗ (sub-root; outer invisible) | ✓ (outer root by convention) | ✓ (outer root) | ✓ (outer root) | ✓ (outer root) |
| **Migration purely additive (Q1)** | ✓ | ~ (Q1 resolution required) | ~ | ✗ (directory restructure) | ~ (Q1 resolution required) | ~ (Q1 resolution required) | ~ (Q1 resolution required) | ~ (Q1 resolution required) |
| **New compiler surface** | low (extends only) | high (manifest parser, IR, emit) | high | highest (recursive load_project) | medium (plugins_dir scan, IR, emit) | medium (sidecar discovery, IR, emit) | medium (annotation parse, emit) | high (manifest + annotation) |
| **Name-collision safety** | — | ~ (requires explicit lint; A2 adds glob-tiebreak rule) | ~ | ~ (requires lint on logical (plugin,name)) | ✗ (dir name = identifier with no normalization check; requires lint at plugin AND artifact level) | ~ (requires lint) | ~ (requires lint) | ~ (requires lint) |
| **Shared-artifact (N:M) membership** | — | ✓ (explicit path in multiple plugins) | ✓ (glob matching) | ✗ (one dir per artifact) | ✗ (one dir per artifact) | ✓ (listed in multiple sidecars) | ✗ (one `plugin:` value per file) | ~ (one annotation; multi-annotation would need design) |
| **Standalone plugin reuse** | ✗ (each project is standalone already) | ✗ (membership in outer manifest) | ✗ | ✓ (sub-project is self-contained) | ~ (dir can be moved; needs plugins_dir re-registration) | ✗ (sidecars stay in outer dir) | ✗ (annotations stay in files; outer manifest gone) | ✗ |
| **Reversibility** | two-way | one-way (manifest) | one-way (manifest) | most irreversible | medium | medium-low | low | one-way (manifest) |

---

## Proposed approaches

### Proposal 0 — Status quo + manifest-level shared-config include/extends

Do not add a plugin hierarchy. Kill the duplication pain (P2 — the stated motivation)
with a manifest `extends: ../shared/weaft.yaml` or a shared-include mechanism: each
project directory includes a shared `weaft.yaml` fragment for targets, parameters, and
meta. Plugin identity is handled by promoting `PluginIdentity` to a first-class
per-project concept (the stub's intended purpose) rather than multiplying it.

**Pros**: zero new compiler/IR/lint/emit surface; P3 and P4 never arise; `PluginIdentity`
remains a clean project-level concept; migration cost is zero (it is the status quo).
**Cons**: does not give plugins a first-class identity at the project level; does not
enable per-plugin publishing from a single project directory; `extends:` would itself need
design and implementation; does not address P1 (no grouping exists) for authors who *want*
grouped builds.

**This option is the correct baseline**: every other proposal must beat it on the *real*
driver. If the driver is per-plugin publishing from a single project, Proposal 0 loses
because `extends:` cannot produce N independently-publishable artifacts from one project
root. If the driver is only deduplication, Proposal 0 wins because it adds no complexity.

---

### Proposal A — `plugins:` list in `weaft.yaml` with explicit artifact paths or globs

#### A1 — explicit paths

```yaml
plugins:
  - name: productivity-tools
    skills: [skills/calendar.md, skills/files.md]
    agents: []
  - name: code-helpers
    agents: [agents/reviewer.md, agents/explainer.md]
```

#### A2 — glob membership

```yaml
plugins:
  - name: productivity-tools
    skills: [skills/calendar*.md, skills/files*.md]
```

A1 pros: explicit membership, lint-validatable, no ambiguity.
A1 cons: adding a file requires manifest edit; full path lists are churn.
A2 pros: zero churn on add — drop a file in the matching glob and it's picked up.
A2 cons: glob evaluation introduces ordering/ambiguity; an artifact matching two globs (across plugins) requires a tiebreak rule. Both sub-variants require the manifest parser to understand per-plugin `targets` override and the `fragments/` root question (Q_FRAG).

**Reversibility**: HIGH COST — `plugins:` enters the canonical `weaft.yaml` schema. See §Reversibility.

---

### Proposal B1 — Nested plugin directories with mandatory per-plugin `weaft.yaml`

```
my-monorepo/
  weaft.yaml              # project envelope; declares plugin_dirs: [plugins/productivity, ...]
  fragments/              # shared
  plugins/
    productivity/
      weaft.yaml          # per-plugin manifest
      skills/
    code-helpers/
      weaft.yaml
      agents/
```

Each sub-directory is loaded as an independent sub-project (`load_project` must recurse).
Fragment inheritance must be explicitly specified — the outer `fragments/` is invisible to a
sub-project whose `project_root` = the sub-dir, unless explicitly re-rooted (Q_FRAG).

**Pros**: each plugin is self-contained; could be extracted and used standalone.
**Cons**: doubled manifests; fragments sharing needs explicit design; `load_project`
recursive; most structurally irreversible (directory topology + second manifest layer;
rolling back means un-nesting every adopter's repository).

**Reversibility**: HIGHEST COST. See §Reversibility.

---

### Proposal B2 — Directory-name-as-plugin convention, optional metadata sidecar

```
my-monorepo/
  weaft.yaml              # project envelope; declares plugins_dir: plugins/
  fragments/              # shared; inherited by all plugins
  plugins/
    productivity/         # name IS the plugin name — no sub-manifest required
      skills/
      agents/
      plugin.yaml         # optional: description, targets override only
    code-helpers/
      agents/
```

Directory name is the plugin name. No mandatory per-plugin `weaft.yaml`. An optional
`plugin.yaml` sidecar inside the directory adds description and per-plugin `targets`
override when needed. The outer `project_root` is used for `fragments/` resolution — all
plugins share the same Jinja environment. Adding a new plugin = create a directory.

**Pros**: zero new file per plugin; consistent with ADR-0007's directory-layout precedent
(which already ships `skills/{name}/` and explicitly targets the "12 plugins, 53 skills"
mozg-pipelines ecosystem); `fragments/` sharing is structural, not a workaround.
**Cons**: plugin metadata (description, targets) has no home if no sidecar is written;
per-plugin `parameters` (Q5) would need the optional sidecar anyway; "what is a plugin dir
vs a stray dir" requires a disambiguation rule (though ADR-0007 §7 already shipped the
analogous rule for skills — warn-and-ignore a dir lacking the marker file — so this is a
known-low-cost rule, not an open design question); **the directory name is an unvalidated
identifier** — two dirs differing only by case/separators/reserved chars normalize to the
same `{plugin}` emit-path segment, reintroducing the P4 collision class one level up
(requires a normalization-collision lint on plugin directory names, covering both SKILL.md
and asset-directory collision surfaces).

**Reversibility**: MEDIUM COST — directory topology is adopted by users; no `plugins:` in
the canonical manifest schema (the `plugins_dir:` key is the only manifest change).

---

### Proposal C — `*.plugin.yaml` sidecar files

Each `*.plugin.yaml` declares a plugin's name and its artifact list. Main `weaft.yaml`
unchanged. This is structurally identical to Proposal A's per-plugin entry but relocated to
a per-file format — the membership model (config-declared) is the same.

**Pros**: additive; `weaft.yaml` untouched.
**Cons**: another file format; no-sidecar policy unclear (one implicit plugin? error?).

**Reversibility**: LOW-MEDIUM COST — sidecars can be deleted; `weaft.yaml` is untouched.

---

### Proposal D — Artifact-level `plugin:` frontmatter annotation

```yaml
# skills/calendar.md frontmatter
---
name: calendar
plugin: productivity-tools
---
```

Artifacts self-declare plugin membership. Plugin names are discovered dynamically.

**Pros**: zero manifest change; membership is with the artifact.
**Cons**: plugin metadata (description) has no schema home; renaming a plugin = N file
edits; no parse-time validation unless a `plugins:` declaration is added anyway.

**Reversibility**: LOW COST — annotation is per-artifact file; `weaft.yaml` unchanged.

---

### Proposal E (hybrid) — `plugins:` declaration + artifact annotation

Declare plugins in `weaft.yaml` for metadata and validation. Artifacts opt in via
`plugin:` frontmatter. The manifest's `plugins:` list validates annotation values.

This is Proposal A (manifest declaration) × Proposal D (artifact annotation). Reversibility
matches Proposal A (manifest-change cost) since `plugins:` enters the canonical schema.

---

## Fragment inheritance per proposal (Q_FRAG)

| Proposal | `project_root` for Jinja env | `fragments/` behavior |
|---|---|---|
| 0 | unchanged (one project) | unchanged |
| A / C / D / E | outer project root | all plugins share one `fragments/` — no change to current behavior |
| B1 | sub-project root | outer `fragments/` **invisible** unless explicitly re-rooted — hard render error if a sub-plugin uses shared fragments |
| B2 | outer project root | all plugins inherit the outer `fragments/` — structural sharing by convention |

**Determination needed**: For B1, fragment inheritance semantics must be specified before
implementation (explicit re-root parameter, symlink convention, or parent-lookup fallback).

---

## Open questions

**Q1 — Single-plugin compatibility (gate-keeps whether the feature is additive or
breaking).** What is the migration story for existing `weaft.yaml` files without a
`plugins:` key? Options: (a) treat the whole project as one implicit plugin named after
`ProjectInfo.name` — purely additive; (b) require explicit opt-in — breaking; (c) fail
with a lint error — breaking. **This must resolve before any implementation begins.**

**Q2 — Plugin-level `targets:` override.** Should each plugin restrict or extend the
project's `targets.supported` list? Coupled to Q5: if plugins can target different hosts,
shared `settings`/`mcp_servers` become wrong (see Q5).

**Q3 — `PluginIdentity` stub disposition** (not a free choice — see P3):
- (a) Repurpose as per-plugin metadata: **breaks manifest wire-format** for any current
  `weaft.yaml` with a `plugin:` block; removes the `ArtifactKind::Plugin` singleton path;
  changes `lib.rs:26` public re-export semantics.
- (b) Delete: **public API break** (re-export removed); `parse.rs:85-96` singleton
  synthesis removed; `ArtifactKind::Plugin` index 6 becomes a dead slot.
- (c) Retain as "default plugin" metadata: no wire-format break; the current one-plugin-
  per-project meaning is preserved as the default when no `plugins:` key is declared.
  **This is the lowest-cost option.**
**Must resolve as a determination before implementation.**

**Q4 — Dist output path widening.** Widening to
`dist/<host>/plugins/<plugin>/skills/{name}/…` is the primary-case outcome for any real
multi-plugin project, given P4's collision argument. The dual-emit alias (old + new path)
is a second irreversible commitment (you cannot stop emitting the alias without breaking
consumers who bound to it). The path is constructed in `pipeline/emit.rs:48` (core, not
backends); the 8 `path_template` constants in `crates/weaft-hosts/src/capability.rs` need a `{plugin}` token; the
`emit()` signature needs a plugin parameter. This requires amending ADR-0007.

**Q5 — Shared `parameters:`, `settings:`, `mcp_servers:` (coupled to Q2).** If per-plugin
`targets` is in scope (Q2 yes), then `settings` and `mcp_servers` may need to be
per-plugin: a cursor-only plugin and a claude-only plugin sharing one `mcp_servers`
document leaks config across plugin boundaries. Resolution: either (a) per-plugin
`settings`/`mcp_servers` with project-level as the inherited default, or (b) forbid
heterogeneous-host plugins in one project and lint that constraint.

**Q6 — Artifact-to-plugin membership uniqueness (1:1 or N:M).** Can an artifact belong to
multiple plugins (shared) or is membership exclusive? Relevant per-mechanism: annotation
(D) naturally 1:1; config-declared lists (A) and directory structure (B) can express
sharing. Coupled to P4's collision analysis (shared artifacts appear in N emit paths by
design, not by accident).

**Q7 — CLI UX.** Should `weaft build` produce all plugins by default, or add a
`--plugin <name>` filter? Any shipped `--plugin` flag enters the CLI contract and is not
freely removable post-ship; if this door should remain open, ship it behind an "unstable"
marker or defer until the manifest model settles.

**Q8 — `PluginIdentity` extra fields for per-plugin metadata (contingent on Q3).** If Q3
resolves to (a), what fields beyond `name`/`version` should be first-class vs. `extra`?
Out of scope until Q3 resolves.

**Q_SF — Single-file host policy (required, see §Single-file host policy).** Which
strategy (S1 in-document sections, S2 warn-and-skip) applies to agents-md and other single-
file hosts. Must resolve before implementation; a multi-plugin project without this policy
silently merges cross-plugin content into one undifferentiated file.

**Q_FRAG — Fragment root per plugin.** See §Fragment inheritance per proposal. Especially
critical for Proposal B1.

---

## Reversibility notes

This is a **mixed-door decision** — each surface must be classified separately:

| Surface | Door class | Rollback cost |
|---|---|---|
| Internal IR grouping (`Vec<Artifact>` → plugin-grouped) | **Two-way** — compiler-private; no external consumer | An afternoon |
| Manifest `plugins:` key (Proposals A/E) | **One-way for adopters** — authored into user `weaft.yaml` files; older compilers reject them | Migration: edit every adopter's manifest |
| `plugins_dir:` key (Proposal B2) | **One-way for adopters** — lighter than A/E (one key, not a list structure) | Migration: lower than A/E |
| Directory topology (Proposal B1) | **Most irreversible** — directory structure + second manifest layer; rolling back means un-nesting every repository | High: coordinate with adopters |
| Dist path widening (primary case, not conditional) | **One-way for consumers** — every downstream consumer binds to path shape; dual-emit alias is a second irreversible commitment | External coordination required |
| `PluginIdentity` repurpose/delete (Q3-a or Q3-b) | **One-way manifest wire-format change** — any current `plugin:` block changes meaning or fails parse | Potential adopter breakage |
| `--plugin` CLI filter (Q7) | **One-way for scripting** — scripts bind to flag presence and semantics | Once shipped, not freely removable |

**Per-proposal reversibility summary:**

| Proposal | Highest-cost lock-in | Verdict |
|---|---|---|
| 0 (status quo + extends) | `extends:` mechanism (if designed) | Two-way door |
| A1/A2 | Canonical manifest `plugins:` schema | One-way for adopters |
| B1 | Directory topology + second manifest layer | Most irreversible |
| B2 | `plugins_dir:` key + directory convention | Medium |
| C | Sidecar convention | Medium-low |
| D | Per-artifact annotation | Low (N artifact edits to revert) |
| E | Same as A (manifest `plugins:` schema) | One-way for adopters |

**Decision bar.** Given genuinely one-way surfaces:

1. **Q1 and Q3 are blocking gates** — resolve before writing any implementation code. Q1
   determines whether the feature is additive or breaking. Q3 determines what happens to a
   shipped public type.
2. **Q_SF is a blocking gate** — agents-md is a shipped target; silent cross-plugin merge
   is a honesty-invariant violation. The policy must be decided before any multi-plugin
   build is possible.
3. The chosen proposal must ship with an **adopter migration note** for the manifest/path
   surfaces that are one-way.
4. **ADR-0007 amendment is a named deliverable** — not a future consideration.
5. **Host-discovery verification is a blocking precondition** — see §Flag / capability
   implications item 2. A negative result re-opens the "no new capability flags" claim and
   changes the implementation scope.
6. The pre-v0.1 window is the opportunity to get the schema right cheaply. This is the
   reason to raise the bar now, not relax it.

---

## Relationship to prior decisions

- **ADR-0007 (skill-directory-layout)**: current dist layout convention. **Amendment
  required** for path widening (Q4). ADR-0007's "12 plugins, 53 skills" evidence base
  directly supports Proposal B2.
- **ADR-0008 (host-wire-format-fidelity)**: emit paths and format choices per host.
  Any path widening and the single-file-host policy must not violate host expectations.
- **RFC-0002 (generalized ask-gates)**: no direct dependency.
- **RFC-0004 (conditional phase-file inclusion, prediscussion)**: `{% part %}` tags scope
  inside one artifact body — independent of plugin scope. No conflict.
- **`PluginIdentity` stub**: `C-OPEN-QUESTIONS` comment at `ir.rs:80` marks it as
  provisional. Its disposition is governed by Q3 above and is **not free to ignore**.

---

## Determinations

- **Source of truth**: The weaft manifest is the single source of truth for plugin
  membership at build time. Any future registry/published descriptor is a projection of it,
  not an independent authority.
- **Name-collision lint**: regardless of which proposal is chosen, a cross-plugin artifact
  name-collision check is required that **gates the `weaft build` path** — specifically,
  it must run inside `build::run` before `merge_and_check` (`build.rs:227`), so a plain
  `weaft build` aborts on collision without the user running `weaft lint` separately.
  **The check must key on logical `(plugin, name)` identity — not on the post-template
  emit path.** Keying on the emit path fails on single-file hosts (`merge=true`), where
  all artifacts already share `AGENTS.md` by design and emit-path equality is the normal
  case. The check must also cover the asset destination directory (`skill_asset_dir` at
  `build.rs:360`), not just the `SKILL.md` emit path. Adding it only to `lint::run`
  (the separate `weaft lint` command) is insufficient — the build path today calls
  `merge_and_check` with no lint step and would silently overwrite. This is not optional.
- **B2 disambiguation rule**: if Proposal B2 is selected, a rule for distinguishing plugin
  directories from stray directories must be specified before implementation (e.g. "a plugin
  dir is one containing at least one `skills/` or `agents/` subdir, OR a `plugin.yaml`;
  everything else is ignored with a debug log"). Raw directory names fed as plugin
  identifiers must be validated against a normalization-collision rule (same logical name
  after case/separator normalization = error, not last-wins).
- **All other determinations**: resolved. Q1 by ADR-0009, Q3 by ADR-0010; Proposal B2,
  Q2, Q4, Q5, Q6, Q7, Q_SF and Q_FRAG by
  [ADR-0012](../decisions/0012-plugin-collections.md) (2026-12-10). The collision check
  above is refined there (item 11): logical `(plugin, kind, name)` identity plus a
  final-path check. Host-discovery verification answered "no" for every host; the
  layout question is settled by [ADR-0013](../decisions/0013-plugin-packages.md)
  (per-host packages, manifests and marketplace indexes), whose item 13 is now the release
  gate.

---

## Provenance / Links

<!-- mz-gov:agdr start -->
agdr_id: agdr-rfc-0005
timestamp: 2026-06-21T00:00:00Z
agent: gov-artifact-writer
model: claude-sonnet-4-6
trigger: user-prompt
status: committed
human_signoff: drmozg 2026-06-21
<!-- mz-gov:agdr end -->

Branch: `claude/weaft-v0-1-spec-pKbqm` · Base commit: `79051fc`
