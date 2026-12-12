---
status: "accepted"
date: 2026-06-21
deciders: drmozg
human_signoff: "drmozg (2026-06-21)"
---

<!-- mz-gov:agdr start -->
agdr_id: agdr-adr-0010
timestamp: 2026-06-21T00:00:00Z
agent: gov-artifact-writer
model: claude-sonnet-4-6
trigger: user-prompt
status: approved
human_signoff: drmozg 2026-06-21
<!-- mz-gov:agdr end -->

# Retain `PluginIdentity` as single-plugin metadata, ignore in collection mode (RFD-0005 Q3)

## Context and Problem Statement

RFD-0005 proposes a `plugins:` hierarchy layer. Before implementation, RFD-0005 marks Q3
as a blocking gate:

> **What is the disposition of `PluginIdentity` when the plugin collection model is
> introduced?**

`PluginIdentity` currently occupies three positions in the codebase:

1. **Public re-export** at `lib.rs:20` [line moved with ADR-0011's extraction] — part of the published `weaft-core` crate API.
2. **Live parse consumer** at `parse.rs:85-96` (`singleton_artifacts`) — when
   `ProjectInfo.plugin` is `Some`, the type is re-serialized to a `serde_yaml_ng::Value`
   and pushed as an `ArtifactKind::Plugin` singleton into the artifact vec.
3. **`ArtifactKind::Plugin`** at index 6 in `kind::ALL` — the stable slot assigned to
   plugin-metadata artifacts. Its `index()` value is load-bearing for any stable
   serialization of `ArtifactKind` (none yet, but the comment at `kind.rs:37` warns
   about order stability).

### What `plugin:` looks like today

```yaml
# weaft.yaml — current single-plugin shape
name: my-plugin
version: "0.1.0"
plugin:
  name: my-plugin          # optional override; defaults to ProjectInfo.name
  version: "1.2.0"         # optional, independent of ProjectInfo.version
  homepage: https://...    # arbitrary extra fields captured by extra BTreeMap
```

The `#[serde(flatten)] extra: BTreeMap<String, serde_yaml_ng::Value>` on `PluginIdentity`
is an intentional forward-compat growth contract: any future plugin metadata field (e.g.
`license`, `repository`) can be written in existing manifests and round-trips without a
schema change.

### Scope

This ADR governs the semantic disposition of `PluginIdentity` and its `plugin:` parse
path relative to the forthcoming `plugins:` collection mode. It does **not** govern the
shape of per-plugin entries in the `plugins:` list (that belongs to RFD-0005 proper).
Option 0 — "do not implement the collection feature at all" — is out of scope: this ADR
assumes RFD-0005 proceeds and governs only how `PluginIdentity` fits within it.

---

## Decision Drivers

- **ADR-0009 constraint (Q1)**: zero migration cost for existing manifests. Any `plugin:`
  block in a live `weaft.yaml` must continue to parse and compile without modification
  when weaft gains the collection feature.
- **Public API stability**: `PluginIdentity` is a re-exported public type. Removing or
  renaming it is an API break for any library consumer, even pre-v0.1.
- **Forward-compat growth contract**: the `extra` BTreeMap means field additions to
  `PluginIdentity` are non-breaking. Discarding this contract early (by deleting or
  repurposing the type) loses accumulated forward-compat for no benefit in the single-
  plugin case.
- **Correctness in collection mode**: when `plugins:` is present, the project-level
  `plugin:` block has no clear semantic home — it cannot be "the plugin" when there are
  multiple plugins. The handling must be defined, not left implicit.

---

## Considered Options

### Option A — Repurpose `PluginIdentity` as per-plugin metadata in collection mode

In collection mode, each entry in `plugins:` carries a `PluginIdentity`-shaped struct.
The project-level `plugin:` key is redefined as a "collection-level default" that each
plugin entry inherits for unset fields.

**Pros**: one type serves both modes; the type's name (`PluginIdentity`) remains accurate
in both contexts.  
**Cons**: the semantic of the project-level `plugin:` key changes for any `weaft.yaml`
with a `plugins:` list. Authors who wrote `plugin: { name: foo }` meaning "this project's
plugin identity" now find that their `plugin:` is a default template, not a declaration.
This is a **manifest wire-format behavior change** — not a parse error, but a silent
semantic shift. Violates ADR-0009's zero-migration-cost constraint for the edge case of
users who write both `plugin:` and `plugins:` in the same manifest (even experimentally).

### Option B — Delete `PluginIdentity`

Remove the type, the `ProjectInfo.plugin` field, the `parse.rs:85-96` singleton path, and
the `lib.rs:20` re-export. The `ArtifactKind::Plugin` slot becomes a dead index with no
producer.

**Pros**: clean slate for the collection model; no legacy type to reason about.  
**Cons**: **public API break** — any code that imported `PluginIdentity` from `weaft-core`
stops compiling. `ArtifactKind::Plugin` index 6 becomes a dead slot or must be renumbered
(which invalidates the stable-order comment at `kind.rs:37`). The `#[serde(flatten)]
extra` forward-compat contract is discarded. The `parse.rs:85-96` singleton synthesis is
removed, so existing manifests with `plugin:` parse without error (serde drops the key
silently, as noted in ADR-0009) but produce no `ArtifactKind::Plugin` artifact —
**silent behavior change for live adopters**. Violates ADR-0009.

### Option C — Retain as single-plugin metadata; treat as lint advisory in collection mode

`PluginIdentity` stays at its current position in the public API and parse path. The
semantics in the two modes:

- **Single-plugin mode** (`plugins:` absent): `plugin:` is optional project-level
  metadata providing an explicit name/version/extras for the implicit plugin. The
  `singleton_artifacts` path (`parse.rs:85-96`) emits it as `ArtifactKind::Plugin` when
  present, unchanged from today.
- **Collection mode** (`plugins:` present): the project-level `plugin:` block is ignored
  for artifact emission (each plugin in `plugins:` carries its own identity). A lint pass
  emits a `Severity::Warning` advisory — "project-level `plugin:` is unused when
  `plugins:` is declared" — but does not fail the build.

**Pros**: zero migration cost (ADR-0009 satisfied); `PluginIdentity` remains valid public
API; `ArtifactKind::Plugin` slot 6 stays occupied; `extra` forward-compat contract is
preserved; the silent-drop serde gap (noted in ADR-0009) does not regress (it remains the
same and is documented).  
**Cons**: `PluginIdentity` has slightly different semantics in single vs. collection mode
(metadata for the one plugin vs. unused-with-warning). This is an honest distinction, not
a hidden one — the lint advisory makes it explicit.

---

## Decision

**Option C — Retain `PluginIdentity` as single-plugin metadata; ignore with lint advisory
in collection mode.**

**This decision is a two-way door.** No public API is removed, no manifest parse behavior
changes, and the collection-mode lint advisory can be upgraded to an error in a future ADR
if stricter enforcement is warranted.

### Rationale

1. **ADR-0009 eliminates options A and B.** Any option that produces different build
   behavior for a `weaft.yaml` with a `plugin:` block violates Q1's zero-migration-cost
   constraint. Option B produces a silent behavior change (no `ArtifactKind::Plugin`
   artifact where there was one before) for manifests with `plugin:` that also gain a
   `plugins:` list. Option A changes the semantic of `plugin:` when `plugins:` is also
   present.

2. **Preserving the `extra` contract has positive future value.** The flattened `extra`
   BTreeMap lets manifest authors add arbitrary fields to `plugin:` today (e.g. `license`,
   `repository`) that will deserialize correctly through future schema iterations. Deleting
   this costs future adopters without any current benefit.

3. **`ArtifactKind::Plugin` slot occupancy is stable.** Keeping `PluginIdentity` means
   slot 6 remains occupied by its producer. A gap at slot 6 (from deletion) is a latent
   footgun if any future serialization binds to numeric indices.

4. **The lint advisory is honest.** The warning "project-level `plugin:` is unused when
   `plugins:` is declared" gives authors an actionable signal without breaking their build.
   It matches the project's existing "warn rather than error on unrepresentable artifacts"
   posture.

### Consequences

- `PluginIdentity`, `ProjectInfo.plugin`, `parse.rs:85-96` singleton path, and
  `ArtifactKind::Plugin` are all **unchanged**.
- The `lib.rs:20` public re-export of `PluginIdentity` is **unchanged**.
- `ArtifactKind::Plugin` is currently a `drop_cell` on all shipped targets (`capability.rs`
  — claude-code, cursor, agents-md); Option C's single-plugin-mode behavior therefore
  produces no visible emit output. The blast radius of this decision is intra-core only.
- RFD-0005 implementation must: (a) when `plugins:` is present, skip the
  `ArtifactKind::Plugin` singleton emit even if `info.plugin.is_some()`; (b) add a lint
  pass entry that warns on `plugin:` co-occurrence with `plugins:`. The suppression in (a)
  must be covered by a test asserting `artifacts.iter().filter(|a| a.kind ==
  ArtifactKind::Plugin).count() == 0` when both `plugin:` and `plugins:` are present —
  this is the only behavioral guard for Option C's collection-mode invariant, since
  `drop_cell` on all hosts means a missing suppression would be invisible in emit output.
- When Q3 (this ADR) and Q1 (ADR-0009) are both in effect, the collection parse branch
  must check `plugins:` key presence *before* calling `singleton_artifacts` — specifically,
  it must not call `singleton_artifacts` in collection mode (or must suppress the Plugin
  singleton emit within it), to avoid producing a stale `ArtifactKind::Plugin` artifact
  from the project-level `plugin:` block.
- If Q3 (option C) is later revisited (e.g. to tighten `plugin:` + `plugins:` co-
  occurrence to a hard error), that change requires a new ADR amendment — not a silent
  lint severity bump. The lint pass entry for this warning must carry a code comment:
  `// Q3 ADR-0010: severity is Warning by policy; bump to Error requires a new ADR`
  to anchor this requirement at the code site.

---

## Relationship to RFD-0005 and ADR-0009

- **ADR-0009 (Q1)**: the zero-migration-cost constraint is the primary decision driver
  that eliminates options A and B.
- **RFD-0005**: Q3 is now resolved; Q_SF (single-file host policy) and host-discovery
  verification remain as blocking gates.
- If the per-plugin entry shape in `plugins:` (RFD-0005) reuses `PluginIdentity` as its
  per-entry type, that is a separate design choice and does not conflict with this ADR —
  the project-level `plugin:` field and the per-plugin `plugins:` entries are distinct
  parse paths.

---

## Provenance / Links

Branch: `claude/weaft-v0-1-spec-pKbqm` · Base commit: `79051fc`

## Amendment (2026-12-10)

Amended by [ADR-0012](0012-plugin-collections.md): The collection-mode key is `plugins_dir:`. In collection mode, `settings` and `mcp_servers` singletons are synthesized per plugin rather than skipped (item 7; [ADR-0013](0013-plugin-packages.md) item 9 moves `settings` back to `weaft.yaml` at project scope); the `plugin` template variable falls back to the `plugin:` block in non-collection projects (item 8).
