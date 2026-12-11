---
status: "accepted"
date: 2026-06-21
deciders: drmozg
human_signoff: "drmozg (2026-06-21)"
---

<!-- mz-gov:agdr start -->
agdr_id: agdr-adr-0009
timestamp: 2026-06-21T00:00:00Z
agent: gov-artifact-writer
model: claude-sonnet-4-6
trigger: user-prompt
status: approved
human_signoff: drmozg 2026-06-21
<!-- mz-gov:agdr end -->

# Implicit single-plugin compatibility for projects without a `plugins:` key (RFD-0005 Q1)

## Context and Problem Statement

RFD-0005 proposes introducing a `plugins:` hierarchy layer to weaft so a single
`weaft.yaml` project can produce multiple independently-publishable plugins. Before any
implementation can proceed, RFD-0005 marks Q1 as a blocking gate:

> **What is the migration story for existing `weaft.yaml` files without a `plugins:`
> key?**

The answer determines whether the plugin hierarchy feature is purely **additive** (existing
projects continue to build unchanged) or **breaking** (existing projects must be edited to
build under the new parser).

### Current state

Every live `weaft.yaml` today follows the flat shape:

```yaml
name: my-plugin
version: "0.1.0"
targets:
  supported: [claude-code, cursor]
# ... no plugins: key
```

`ProjectInfo.name` holds the plugin name. `parse.rs:49-96` (`singleton_artifacts`) runs
when no `plugins:` key is present and synthesizes MCP/Settings/Plugin/Ignore singletons
from `ProjectInfo` fields. The parse path has no `plugins:` key concept — `ProjectInfo`
is `#[derive(Deserialize)]` with no `#[serde(deny_unknown_fields)]`, so an unknown
`plugins:` key in a `weaft.yaml` today would be silently dropped by serde with no
diagnostic.

### Scope

This decision covers only the parse-time handling of the absence of a `plugins:` key. It
does not govern what the `plugins:` key looks like when present (that is part of the
proposal in RFD-0005), nor the single-file host policy (Q_SF), nor `PluginIdentity`
disposition (Q3). If Q3 resolves to option (a) or (b) (repurpose or delete
`PluginIdentity`), this ADR's Consequences bullet regarding the singleton synthesis path
(`parse.rs:85-96`) will require amendment alongside Q3's own artifact, since both share
the same `singleton_artifacts` function.

---

## Decision Drivers

- **Additive-first principle.** weaft is pre-v0.1 but the mozg-pipelines ecosystem
  (12 plugins, 53 skills) already has authored `weaft.yaml` files that must compile
  without modification.
- **Principle of least surprise.** A user who has never heard of "plugin collection" opens
  their existing project and runs `weaft build` — it should work.
- **Correctness under a collection model.** When a `plugins:` key IS present, the parser
  must not fall back to the singleton path — the two modes must be mutually exclusive and
  deterministic.
- **Preserving honesty invariants.** The implicit plugin name must be derived from a
  deterministic, documented source (not guessed), and the behavior must match what the
  user specified in the manifest.

---

## Considered Options

### Option A — Implicit single-plugin (treat project as one plugin named `ProjectInfo.name`)

When no `plugins:` key is present, the compiler treats the whole project as one plugin
whose name is `ProjectInfo.name`. The current code at `parse.rs:49-96` synthesizes a
singleton Plugin artifact from `info.plugin` — this is the *existing* behavior that
Option A preserves as the default. The `plugins:` key presence check (collection routing)
does not yet exist and will be added as part of RFD-0005 implementation. The change to
existing `weaft build` behavior is **zero**: the singleton path runs as it always has.

When a `plugins:` key IS present, the singleton path is bypassed and the collection path
is taken instead. The two modes are mutually exclusive: `plugins:` absent → singleton;
`plugins:` present → collection.

**Migration cost**: zero. No existing `weaft.yaml` needs to change.  
**Opt-in**: automatic — adding `plugins:` activates the collection mode.  
**Lint**: optionally, a future lint could warn "you have multiple artifact groups; did you
mean to add a `plugins:` key?" — but this is advisory, not a hard error.

### Option B — Explicit opt-in required (missing `plugins:` key is a parse error or default-mode pin)

Projects must declare either `plugins:` (collection mode) or `mode: single` (or similar)
to signal the intended build mode. A manifest without either key fails at parse or is
treated as a legacy-mode pin.

**Migration cost**: every existing `weaft.yaml` needs a `mode: single` line added.  
**Benefit**: no ambiguity between "author forgot `plugins:`" and "author wants single."  
**Drawback**: every single-plugin author is forced to write boilerplate they don't
understand; the feature announces itself as a breaking change before a single plugin has
adopted the collection model.

### Option C — Lint error for absence of explicit plugin declaration

A lint pass hard-errors on a manifest with no `plugins:` key and no explicit single-plugin
marker. `weaft build` fails until the author opts in to one of the two modes.

**Migration cost**: same as B — all existing manifests fail lint until edited.  
**Benefit**: maximally explicit, no silent inferences.  
**Drawback**: the first `weaft build` after updating weaft fails for every existing user,
even those who never intend to use the collection feature. This is the most aggressive
possible breaking change for a feature that is optional by design.

---

## Decision

**Option A — Implicit single-plugin.**

A `weaft.yaml` with no `plugins:` key is compiled as a single-plugin project whose plugin
name is `ProjectInfo.name`. This is additive: the existing singleton synthesis path in
`parse.rs` is preserved as the default, and `plugins:` present activates the collection
path. The two modes are mutually exclusive and determined by key presence.

**This decision is a two-way door.** The singleton path is existing behavior; the
collection-path branch does not yet exist. Reverting means removing a parse branch with
zero adopter manifest impact.

### Rationale

1. **Zero migration cost is non-negotiable for an additive feature.** The plugin collection
   hierarchy is an opt-in extension — a user who never authors a multi-plugin project
   should never notice it was added. Requiring manifest edits for an opt-in feature
   inverts that principle.

2. **The implicit derivation is already documented and deterministic.** `ProjectInfo.name`
   is the existing, test-pinned source of the plugin name. There is no ambiguity in what
   the implicit plugin name is.

3. **Option B and C introduce non-monotonic behavior.** They make weaft *less capable* at
   existing tasks after a version bump — a `weaft build` that worked yesterday fails
   today without any content change by the author. This violates the Rust/Cargo-community
   norm for minor-feature releases.

4. **Pre-v0.1 status does not override user experience.** The project is pre-v0.1 for
   public API versioning purposes, but the mozg-pipelines ecosystem is a live first-party
   consumer. Needlessly breaking it adds integration friction with zero design benefit.

5. **A future strict-mode lint is still possible.** If a future lint wants to warn authors
   with multi-skill/multi-agent projects "this looks like it might benefit from `plugins:`",
   it can do so as a `weaft lint` advisory without blocking `weaft build`.

### Consequences

- Existing `weaft.yaml` files compile unchanged. No adopter migration required.
- `parse.rs` gains a branch: if `plugins:` key is absent → singleton path (current
  behavior); if present → collection path (RFD-0005 implementation).
- The `plugins:` key must be captured, not silently dropped. Because `ProjectInfo` uses
  `#[derive(Deserialize)]` without `deny_unknown_fields`, an unknown `plugins:` key is
  currently swallowed by serde and the singleton path runs regardless — undermining the
  mutual-exclusion invariant. The implementation must add `plugins: Option<RawPlugins>`
  (or an equivalent `serde_yaml_ng::Value` catch field) to `ProjectInfo` so the key's
  presence can be detected and routed. The RFD-0005 implementation owns this change;
  before it lands, a `weaft.yaml` with a `plugins:` key is silently treated as single-plugin.
- `PluginIdentity` disposition (Q3) is deferred — this ADR only concerns parse-time
  routing, not the type's internal representation.

---

## Relationship to RFD-0005

This ADR resolves Q1 and removes it as a blocking gate for RFD-0005 implementation. Q3
(`PluginIdentity` disposition), Q_SF (single-file host policy), and host-discovery
verification remain as blocking gates.

---

## Provenance / Links

Branch: `claude/weaft-v0-1-spec-pKbqm` · Base commit: `79051fc`

## Amendment (2026-12-10)

Amended by [ADR-0012](0012-plugin-collections.md): The collection-mode trigger key is `plugins_dir:`, not `plugins:`; this ADR's key-presence rule and the capture-not-drop requirement apply to it (item 1).
