---
status: "accepted"
date: 2026-12-14
deciders: drmozg
consulted: gov-program panel (pipeline_port_gaps)
informed: weaft maintainers
---

# Conditional frontmatter values: per-host override blocks with a `when.<param>` form

<!-- mz-gov:agdr start -->
agdr_id: agdr-0031
timestamp: 2026-12-14T06:01:38Z
agent: gov-artifact-writer
model: gpt-6.2-sol
trigger: user-prompt
status: accepted
human_signoff: drmozg@2026-12-14T11:01:39Z
<!-- mz-gov:agdr end -->

## Context and Problem Statement

weaft never templates frontmatter. Only `artifact.body` goes through `env.template_from_str` (`crates/weaft-core/src/compile.rs`, `render_body`). The `map` stage (`crates/weaft-core/src/pipeline/map.rs`, `map_fields` / `read_canonical`) reads a field from one fixed place per field-map rule. `FieldSource::TargetOverride(key)` reads `targets.<host>.<key>`, and `FieldSource::TopLevel(key)` reads the top-level field. `map_fields` gets no build parameters. `description` is always `TopLevel("description")`, so `targets.<host>.description` is never read. The Claude subagent `tools` rule is `TopLevel("tools")`, so a per-host tool list for subagents has nowhere to go (research: research.md, "Code — G5 Frontmatter templating / silent override drops").

The Mozg pipelines port hits this in three places (GAPS.md G5):

- **T3 tool lists.** 44 sources (40 skills, 4 agents) keep their T3 tools in `targets.claude-code.t3_tools`. The `--param t3=true` build therefore leaves them out of `allowed-tools` / `tools`. The default build is correct.
- **Per-host descriptions.** Six files keep Codex and Antigravity descriptions under `targets.<host>.description`, with Claude tokens such as `AskUserQuestion` and `CLAUDE.md` rewritten. weaft emits the Claude description on every host.
- **T3-only hints.** Five skills author hints containing the T3-only `[reviewer-family:claude]` token. The field is currently unread. D11/D12 together emit a base hint without it and a T3 hint with it.

How should a frontmatter value, a scalar or a list, vary by host and by build parameter?

## Decision Drivers

- Parity with the old Python renderers' installed output (brief priority 1). Those renderers rewrote whole files with string transforms (research: research.md, "Code — G5 (b)"). The port has already turned those transforms into per-host values under `targets.<host>`.
- Matrix as data, in ADR-0002 tier order (brief priority 2). The field map decides which keys a host reads. `FieldTransformSet` comes in only when data can't express the value, and it can't see params today.
- Determinism: output stays byte-identical across runs (`crates/weaft-cli/tests/determinism.rs`).
- Honest diagnostics: a conditional or override that no host reads must be reportable. [ADR-0032](0032-claude-metadata-and-lint.md) owns that diagnostic, and this decision must give it a closed set of places to look.
- Type safety: tool lists are YAML sequences on some hosts and comma strings on others (the port's `allowed_tools` is a string, Antigravity `tools` is a list). Hosts disagree on field shape (research: research/R8-frontmatter-variation-prior-art.md, "Trend Analysis").
- Strict rendering (`UndefinedBehavior::Strict`) and the single render stage of ADR-0001 stay intact.

## Considered Options

- (0) Keep the existing compiler and continue using the Python renderer for parity distributions. Low source churn, but leaves 44 tool lists, six host descriptions and five hints unresolved in standalone weaft and keeps both distribution pipelines alive.
- (a) Render frontmatter string values through the template engine, with the body's context (`host`, `params`, `project`, `skill`/`agent`).
- (b) Read per-host override blocks (`targets.<host>.<field>`) for description and tool lists, plus a parameter-conditioned form `targets.<host>.when.<param>.<field>`.
- (c) Both (a) and (b).
- (d) Typed append limited to tool fields, with replacement still available for descriptions and hints. Avoids repeating the base tools, but needs field-specific shape, ordering, separators, duplicate semantics and validation for sequences and comma strings. Full replacement preserves native field forms with one selection rule.

## Decision Outcome

Chosen option: **(b) per-host override blocks with a `when.<param>` form**. It covers all three G5 drivers with typed YAML values the field map already knows how to read. The host descriptions already use direct overrides. The 44 `t3_tools` declarations need full-value replacements and the five hints need base and T3 values. Nothing is added to the template contract. This is the shape agent-config compilers have settled on: rulesync uses per-tool sections and ruler uses `targets.opencode`. Neither templates frontmatter (research: research/R8-frontmatter-variation-prior-art.md, "Key Findings 1", "Key Findings 2"). Option (a) can't express list fields without retyping rendered text (Copier's approach) or adding list-only syntax. It also brings the coercion and injection hazards that Helm documents (research: research/R8-frontmatter-variation-prior-art.md, "Key Findings 7", "Key Findings 8"). An opt-in variant of (a) could render full lists and reparse them but adds collection conversion, source attribution and template contracts for metadata. Option (c) also needs precedence across mechanisms. Option (d) avoids list duplication, but we choose full replacement to preserve the exact typed host value without a second merge rule.

### Specification

1. **Effective override block.** For an artifact, a host and the resolved `ParamValues`, the effective override block is `targets.<host>` without its `when` key. Each `targets.<host>.when.<param>` mapping whose param resolves to `true` is merged over it key by key. A key set under a true `when` block replaces the direct key's whole value, lists included. Nothing is appended or merged deeper than the top level.
2. **Every override read uses the effective block.** Every `FieldSource::TargetOverride` rule reads the effective block instead of the raw one. Admit conditional values for existing Claude skill `allowed_tools` and `model` and Cursor `always_apply`. Keep the current direct `targets.cursor.globs` behavior. Conditional Cursor `globs` is deferred until the string and sequence wire shapes have been verified on a supported Cursor runtime. The port uses neither conditional form.
3. **Override-first fields.** A data policy keyed by host, kind and field reads the effective host override first, then falls back to the base. Use it for Codex and Antigravity skill descriptions where emitted, Antigravity subagent descriptions, the native project-scope Codex subagent description and Claude Code subagent `tools`. Codex package roles fold to plain Markdown under [ADR-0033](0033-codex-subagent-packaging.md) and have no description reader. [ADR-0032](0032-claude-metadata-and-lint.md) covers authored base and override positions under the scoped lint policy. Keep the serialized `FieldSource` forms. Other host description paths stay as they are. OpenCode’s inline skills keep their base description and Pi keeps its existing restriction checks. D9, D10 and D12 own their added rows.

   The base description is still required. An override description must be a string with at least one non-whitespace character, consistent with the base metadata rule. A Claude subagent override tools value must be a YAML sequence of nonempty strings. Enable explicit empty overrides only after pinned Claude runtime confirms that an empty sequence limits tools as intended. Until then reject that override with its source path. An absent list still leaves host defaults available. Null, mixed lists and scalar override tools are errors. Keep existing base value behavior and direct Claude skill and Cursor field shapes. For conditional values, validate the actual receiving row: Claude skill `allowed_tools` accepts its supported string or string-list form, `model` is a nonempty string, and Cursor `always_apply` is Boolean. An authored `targets.cursor.when.<param>.globs` is rejected with its full path under the conditional validation rule, even when inactive. The direct form, where supported by the existing cell, remains a reader and stays outside this new shape check. Reject a malformed value even in an inactive branch. Shared rows are checked against their actual host consumers, including the relevant project and package placements.
4. **Validate against declarations, then select.** `when` is a YAML mapping of string parameter names to field mappings with string keys. Reject null and non-mapping values and nested `when`. Resolve names against the effective unit’s declared parameters after inheritance and plugin overrides. A declared, unset Boolean is inactive. Undeclared and non-Boolean names fail even when an ad-hoc override uses that name. Validate grammar and value shapes in active and inactive branches for selected compilation scopes. Evaluate activity from the unit’s Boolean values. If two true branches set the same key, identify both parameters and the key. Disjoint active branches are valid.

   Build, host ZIP and preview check outputs they actually compile, including a merged contributor and a dependency role reached under [ADR-0033](0033-codex-subagent-packaging.md) from a sibling plugin. Preserve that artifact’s original source identity and the benefiting unit where applicable. Source lint also checks each such contributor, with authored grammar and shapes in selected scopes and active conflicts under the manifest defaults. Unrelated unrendered siblings and hosts are outside these checks. Nondefault combinations are checked through build and preview. Route errors through a dedicated WL rule with full path, plugin, artifact and host. Withhold the invalid host’s output before any file or sidecar replacement in flat and collection builds, and before printing preview bodies. Preserve existing output and continue to independent clean hosts in a multi-host directory build. ZIP publication fails before replacing an existing archive.
5. **Effective selection feeds validation and mapping.** Validate and select once per output. Pass the resulting view to host checks and field mapping before emission. Give the guards both the effective selected view and the direct and conditional authored occurrences with full paths. For Antigravity, only validated description and D10 model metadata and separately verified D9 restriction fields are exempt from the raw override rejection, including when nested under a valid condition. Other authored fields and malformed blocks remain rejected, even in inactive branches. D8 package placement and D9’s restriction changes are prerequisites to verify installed Antigravity port output. Pi keeps its existing raw-block guard and also rejects unsupported overrides under inactive conditions. `weaft tokens` resolves the selected unit’s parameters before validation and supplies the same authored and effective views for standalone artifacts it renders. It reports rejected inputs before printing a token line for that artifact, then continues reporting valid entries and returns failure when it found a validation error.
6. **Template and Rust contracts.** Keep raw `agent` and `skill` metadata and the serialized field-row shape in `host.kind.field_map`. The override policy is registry data used by mapping, and neither it nor selected fields replace the raw template values. A public `map_fields` or validator input change ships on the workspace minor bump with documented caller migration. Update the CLI compile and lint paths, backend and Pi test callers, and the integration tests.
7. **Lint attribution and readonly.** Enumerate direct and conditional fields with their full paths, including inactive valid source branches. This ADR owns grammar and invalid mapped shapes. D12 owns unknown and known-but-unread keys. Avoid duplicate findings for a single rejected occurrence. WLC004 checks each possible selected Claude list, with its authored path, and retains the warning about host defaults whenever a missing allowlist is reachable. For `readonly: true`, emit the selected list unchanged beside ADR-0015’s fixed `disallowedTools` denylist. Preserve all ADR-0015 WLC004 outcomes for each possible selected list: name the tools removed by the fixed denylist, flag that launch may fail when denial removes every selected tool, and name unclassified tools that remain. When a reachable selection has no authored tools list, retain the warning about host defaults. Distinguish that from an explicit empty list and from a list emptied by native denial. A valid `when.<param>` counts as a WLT002 parameter reference with existing project-wide deduplication. Template authors who enumerate tools in prose use matching host and parameter conditions because the body still sees raw metadata.

### Affected callers and contracts

- `weaft-core::pipeline::map`, capability registry, CLI compile and lint, host validation and backend tests including Pi. Supply the effective override view through the public map and validation inputs.
- The WLC003/WLC004 authored-position and readonly checks consume selected field policy and full source paths. Shared field arrays do not enable new override positions on their other hosts.
- Migration covers 44 tool declarations and five hints. The six existing descriptions retain their source form.

### Compatibility and migration

- **Reserved key.** `when` is reserved inside artifact `targets.<host>` blocks. Today no host maps `when`, so such a key is silently unread. Reserving it changes no existing output. Project-level `targets` (for example `targets.pi.subagents`, parsed by `deserialize_project_targets`) is not affected.
- **Output change.** Sources that already carry `targets.<host>.description` change output: the override now wins. That is the intended fix for the port's six files.
- **Port migration.** The port replaces its additive `t3_tools` lists with full `when.t3.<field>` lists. `t3_tools` stays an unread key, which [ADR-0032](0032-claude-metadata-and-lint.md)'s diagnostic will report.
- **One-way door.** Reserving `when` and enabling direct Claude subagent tool overrides changes how existing source can compile. Before upgrading, move template-only data out of any reserved `when` position and update its references. Remove or correct overrides kept only as ignored data. Later retirement needs a superseding decision and migration.
- **Release pairing.** Use the 0.2 workspace minor line if D11 is included in its initial compatible release. If the public API ships first, use the next applicable minor for a breaking signature change under ADR-0020. Record the exact compiler version or build and source revision tested for both rollout and rollback. Pin the compatible compiler for port CI and the ADR-0017 source-bundle runtime before source migration. Earlier compilers may ignore the new controls or reject nonempty Antigravity overrides. Restore published host packages from the compatible source and compiler pair if rollback is needed. Roll back with the matching pre-migration source and compiler, or keep the compatible compiler until migrated source is replaced.

### Consequences

- Good, because values stay typed YAML nodes. A list stays a list, and casing comes from the field map, as ADR-0008 requires.
- Good, because every per-host or per-param variation sits at one enumerable source position, `targets.<host>[.when.<param>].<key>`, which gives [ADR-0032](0032-claude-metadata-and-lint.md)'s diagnostic a closed set to check.
- Good, because the template contract, the render stage and ADR-0007 stay as they are. Strict rendering covers bodies exactly as before.
- Good, because selection is a pure function of (artifact, host, params). Field order is still field-map order, so determinism holds.
- Bad, because replace semantics duplicate the base list in each T3 variant: 44 port sources carry two lists that can drift apart. A base-list edit has to be made twice.
- Bad, because nesting a condition inside a host block has no direct prior art. The nearest is Hugo `cascade.target.environment` (research: research/R8-frontmatter-variation-prior-art.md, "Key Findings 3", "Trend Analysis"). Authors meet a weaft-specific idiom.
- Bad, because per-host descriptions are full copies. The port's six descriptions repeat about 300 characters per host instead of templating the two differing tokens.
- Neutral: `map` now reads params. This extends the list of `map` inputs in ADR-0001 Decision Outcome item 1 ("declared matrix data and already-rendered content"). It doesn't reverse anything, since params are resolved build inputs and no template runs outside `render`.

### Confirmation

Observations gathered by research (code reading, nothing executed): the current read paths in `map.rs` and `compile.rs`; the `FieldSource` variants in `capability.rs`; WLC003's position logic in `lint/represented.rs`; the port's source shapes in `plugins/mz-gov/skills/govern/SKILL.md` and `plugins/mz-dev-pipe/agents/pipeline-test-runner.md`.

Checks left for implementation:

- Build both port configurations. Verify default and T3 Claude tools and, with D12, distinct default and T3 hints. Compare six eligible Codex and Antigravity descriptions with their authored overrides. Verify installed Antigravity artifacts after D8 and D9.
- Check direct and conditional supported descriptions in both scopes where the placement reads them, including native Codex project subagents and Antigravity packaged subagents. For folded Codex roles, verify direct and conditional description values get D12 findings and no description is serialized. Check existing OpenCode inline output and Pi restrictions. Verify accepted Antigravity description metadata and unsupported active and inactive source restrictions for Antigravity and Pi through CLI tests.
- Check invalid description and tool shapes, readonly with different override lists, raw template metadata and serialized registry row shape. Pin an inactive malformed Cursor `always_apply` value. Confirm direct Cursor `globs` fixtures emit the same bytes and diagnostics as before. Exercise string and sequence conditional globs in separate active and inactive fixtures and require a conditional-validation error at the authored path, with no duplicate unread-key diagnostic. Check valid conditional `always_apply` still works. Verify both proposed globs wire shapes in a supported Cursor runtime before extending conditional eligibility. Verify Claude output and WLC004 findings for base and active lists. Use the pinned CLI to distinguish missing tools, explicit empty tools, and a list emptied by native denial before enabling empty overrides. Assert WLC004 names removed Write for conditional `[Read, Write]` and adds the launch warning for conditional `[Write]`. Retain the missing-list and unclassified-tool findings.
- Exercise named malformed branches, defaultless Boolean, plugin-local and inherited declarations, non-Boolean and ad-hoc flags, and an excluded invalid sibling in build, preview and lint. Confirm an invalid merged contributor retains its plugin-attributed diagnostic despite the filter, the failed host writes nothing and a later clean host still builds. Include a flat preview and a cross-command `tokens` variant that reports the malformed condition, prints no line for that artifact, prints a later valid line and exits with failure. A selector-only declared Boolean must pass strict lint without WLT002.
- Check both false, each true, both true on the same field and both true on disjoint fields, through build and preview. Lint checks default-active conflicts. Verify paired compiler and source migration/rollback, and two-build determinism.

## Pros and Cons of the Options

| Criterion | (a) render scalars | (b) overrides + `when` | (c) both |
| --- | --- | --- | --- |
| Tool lists (YAML sequences) | needs retyping or list-item syntax | native | native via (b) |
| Port parity effort | rewrite 6 descriptions and 44 tool lists as templates | sources already shaped this way; `t3_tools` → `when.t3` | either |
| Matrix as data / field map decides keys | partly: host branching moves into strings | yes | mixed |
| Unread-key diagnostic ([ADR-0032](0032-claude-metadata-and-lint.md)) | can't see inside a rendered string | closed key positions | both surfaces |
| ADR-0007 render contract | amended (frontmatter rendered) | unchanged | amended |
| Strict / determinism risk | new: every string becomes a template | none new | as (a) |

### (a) Render frontmatter string values

- Good, because one mechanism handles host and param variation, and authors already know `{% if params.t3 %}` from bodies.
- Good, because a description could template just its two differing tokens instead of being copied per host.
- Neutral, because rendering after the YAML parse, string values only and under Strict, is the safe pattern from Eleventy and Copier (research: research/R8-frontmatter-variation-prior-art.md, "Key Findings 5", "Key Findings 7").
- Bad, because tool lists are sequences on the subagent and Antigravity cells. A template string can't produce a list without re-parsing against a declared type, which weaft's field map doesn't carry. Eleventy needs JS functions for non-string values (research: research/R8-frontmatter-variation-prior-art.md, "Key Findings 5").
- Bad, because every existing frontmatter string becomes a template under Strict. Any literal `{{`, `{%` or `{#` in a description turns into a render error.
- Bad, because the body context exposes `skill` / `agent` frontmatter. A rendered description creates an order dependency between frontmatter and body rendering, like the dependency resolution Eleventy needs.
- Bad, because host branching moves into frontmatter strings. ADR-0001 rejected "fully template-driven emission (templates produce final files, including frontmatter)" because host-format logic leaks into user templates. Option (a) is narrower but moves in that direction.
- Bad, because it amends the ADR-0007 render contract (§5 strict scope, §14 "backends receive a flat rendered string" of the body only) and `compile.rs` `render` dispatch.

### (b) Per-host override blocks with `when.<param>`

- Good, because it matches agent-config prior art: rulesync per-tool sections, ruler `targets.opencode` (research: research/R8-frontmatter-variation-prior-art.md, "Key Findings 1", "Key Findings 2").
- Good, because values keep host-native types, and the field map, not the author, decides emitted keys and casing.
- Good, because the port's data is already in this shape (`targets.codex.description`, `targets.antigravity.tools`).
- Good, because conditions select between typed values and never template text. That is the form build-parameter conditions take in Hugo and Copier (research: research/R8-frontmatter-variation-prior-art.md, "Trend Analysis").
- Bad, because whole-value replacement duplicates lists and descriptions.
- Bad, because `when` is a new reserved key and a new source idiom, a one-way door once shipped.

### (c) Both

- Good, because authors can pick whichever fits each field.
- Bad, because there are two ways to vary one value, and they need a precedence rule. That rule is `<to be resolved in discussion>` and no research covers it.
- Bad, because it carries all of (a)'s costs, including the ADR-0007 amendment and the Strict hazard for existing strings.
- Bad, because the diagnostic surface doubles: [ADR-0032](0032-claude-metadata-and-lint.md) would have to reason about rendered strings as well as override keys.

## More Information

- ADR-0007 (`../decisions/0007-skill-directory-layout.md`) is **not amended**. Frontmatter stays unrendered, so its render contract (§5, §14) holds as written.
- ADR-0001 (`../decisions/0001-weaft-v2-compilation-pipeline-shape.md`), Decision Outcome item 1: **extended**, not superseded. `map` gains resolved params as an input, and render isolation still holds.
- ADR-0002 (`../decisions/0002-field-mapping-escape-hatch-tiers.md`): the host/kind/field override policy is tier-1 data, so this decision is consistent with ADR-0002 and doesn't amend it.
- Open items:
  - `<to be resolved in discussion>`: whether a list-append form (for example `when.t3.allowed_tools_add`) is worth adding later to remove the T3 duplication. It is rejected for now because `allowed_tools` is a comma string in the port while `t3_tools` is a list, so appending across the two shapes is ill-defined.
  - `<to be resolved in discussion>`: the WL rule ID for item 4.
  - `<unconfirmed: R8>`: whether other agent-config tools (agconf, docs-ssot) offer a conditional override form. R8 did not read them.

## Links

- Part of: [Design 0001](../design/0001-mozg-pipelines-port-support.md)
- Amends: ADR-0001 `../decisions/0001-weaft-v2-compilation-pipeline-shape.md` (extends Decision Outcome item 1, the list of `map` inputs; no determination reversed)
