---
status: "accepted"
date: 2026-12-14
deciders: drmozg
---

# Antigravity `mainAgent` comes from an explicit source field

<!-- mz-gov:agdr start -->
agdr_id: agdr-0035
timestamp: 2026-12-14T07:20:15Z
agent: gov-artifact-writer
model: gpt-6.2-sol
trigger: user-prompt
status: accepted
human_signoff: drmozg@2026-12-14T11:01:39Z
<!-- mz-gov:agdr end -->

## Context and Problem Statement

weaft emits every Antigravity agent with a constant `mainAgent: false`. The value is a `FieldSource::Const { field: "mainAgent", value: "false" }` row in `ANTIGRAVITY_AGENT_FIELDS` (`crates/weaft-hosts/src/capability.rs`), and the `RoleFlags` transform in `crates/weaft-targets/src/antigravity.rs` turns the string into a YAML boolean (research: research.md, "Code G8 (a)"). ADR-0019 (`../decisions/0019-antigravity-and-pi-targets.md`, "Compiler contract") fixed this constant. Antigravity's documented default for `mainAgent` is `true` (research: research.md, "Api: Antigravity 3"). The old Python renderer computed `mainAgent = not pipeline-only`. It treated an agent as pipeline-only when its description held one of the markers "pipeline-only", "never user-triggered" or "do not dispatch standalone" (research: research.md, "Code G8 (b)"). In the port, 94 of 107 agents under `mozg-pipelines-weaft/plugins/*/agents/` match one of these markers, case-insensitively. All 107 already author the matching Boolean under `targets.antigravity.mainAgent`. Antigravity’s effective port selection includes 102 roles (89 false, 13 true). Today the package cells drop them, and existing Antigravity guards reject their authored tool restrictions and nonempty override blocks if emission is enabled alone.

Where should an Antigravity agent's `mainAgent` value come from?

## Decision Drivers

- Priority 1: parity with the old renderers' installed output. Agents that users invoke can be the main agent, and pipeline-only agents cannot (brief.md, "Priorities").
- Priority 2: matrix-as-data, following the ADR-0002 tier order. A code hook needs proof that a field map cannot express the transform (`../decisions/0002-field-mapping-escape-hatch-tiers.md`, "Decision Outcome" item 2).
- Honest diagnostics: authored intent is either emitted or reported, never dropped in silence. Findings carry WL rule IDs.
- Determinism: the output bytes depend only on the source (`crates/weaft-cli/tests/determinism.rs`).
- A description is free text and doubles as the routing prompt. Editing it should not change structural output.

## Considered Options

1. **Explicit source field.** The author states the value. Compare retaining weaft’s default of `false` with omitting the key and inheriting Antigravity’s default of `true`. The former requires 13 opt-ins in the eligible port; the latter requires 89 explicit false values. Both need migration of existing nested values. Omission fits the current top-level field reader, but changes existing source behavior and depends on host defaults. Retaining false requires a default in mapping and keeps the existing eligibility boundary.
2. **Derive it from description markers.** Port the old renderer's rule into a `FieldTransformSet` (the ADR-0002 code tier).
3. **Keep `Const mainAgent="false"`.** No change. ADR-0019 stands as written.

Option 1 has three possible shapes. Each one uses a `FieldSource` variant that already exists, so all three stay in the data tier:

| Shape | Source | Unset agent | Other hosts | Collides with |
| --- | --- | --- | --- | --- |
| 1a `main_agent: false` | `TopLevel("main_agent")` → `mainAgent` | either retain `false` or inherit the host default | current WLC003 treats true as set and false as unset; specify a scoped policy | none |
| 1b `pipeline_only: true` | `TopLevelFlag { key: "pipeline_only", emit: Bool(false) }` → `mainAgent` | key omitted; host default `true` | one WLC003 per flagged agent on each other host that emits subagents, unless that cell lists the key in `omitted_on_purpose` | none |
| 1c `targets.antigravity.mainAgent` | `TargetOverride("mainAgent")` | has the same default choice | authoring and diagnostics naturally scoped to one host | `reject_agent_overrides` (`crates/weaft-targets/src/lib.rs`) rejects any non-empty `targets.antigravity` block on subagents. Relaxing that guard is in [ADR-0029](0029-antigravity-readonly-restrictions.md)'s area. |

## Decision Outcome

Chosen option: **explicit `main_agent` Boolean with weaft’s existing default `false`**. This gives authors a direct way to enable the 13 eligible main agents while preserving the behavior of sources with no new field. Explicit false also keeps a role out of the main selector when authors want to record that intent. Relying on the host default through omission would require more adopted source flags and change behavior for every existing unset agent. Description parsing can match the port at its current revision but ties structural behavior to free text. Keeping the existing constant offers no way to represent the 13 opt-ins.

A native host override scopes the field naturally but requires an exception to the restriction guard, coordination with D9, and semantics for conditional frontmatter. The canonical field works without that exception for an unrestricted agent. A supported static native override would preserve the 107 existing keys in place; conditional behavior is separate. The field describes Antigravity eligibility. It does not change OpenCode’s existing `mode: subagent` or other hosts’ dispatch behavior. This backs C66.

### Determinations

1. **Mapping.** The Antigravity agent field map reads optional top-level `main_agent` into native `mainAgent`. Retain `false` as the capability’s default when the field is absent. Keep the default as per-field registry data read at mapping time, with no new public enum case and no description logic. The field-map row remains visible in `host.kind.field_map`; its canonical source changes from const to top-level and the context changes accordingly. `subagent: true` stays intact.
2. **Type and diagnostics.** A present value must be a YAML Boolean, including an explicit false. Null, quoted booleans and other types fail validation for an eligible Antigravity output. Route a typed error into a dedicated compile-owned WL diagnostic, with artifact path, field, expected type, plugin and host. Lint reports this error independently of WLT001 render failures and does not allow rule configuration to turn the invalid artifact into a passing lint result. Check all eligible selected flags before rendering a host. Lint and CLI diagnostics retain a malformed flag even when an earlier artifact fails with a render or restriction error. Flat and collection builds, including ZIP, preserve prior host output and the sidecar on failure. Preview reports the error without a body. Tokens reports the invalid value without a token line and retains valid entries. Apply only after placement and selection establish an eligible Antigravity artifact; a Drop keeps its own diagnostic. Register the new WL rule and regenerate its reference page and navigation.
3. **Scope.** Both explicit Boolean values are intent. A known host-scoped field is quietly outside other hosts’ output when the artifact can compile on Antigravity. If a manifest or artifact excludes Antigravity everywhere it could emit, source lint reports a single scoped WLC003 with the field and unavailable consumer, including when the authored value is false. A normal invocation that chooses only a subset of an otherwise eligible project does not change that source-level representation check. Do not change global Boolean `is_set` rules.
4. **Rollout.** Migrate from the existing authoritatively typed `targets.antigravity.mainAgent` values. The pinned corpus has 107 source flags and 102 eligible Antigravity roles, with 89 false and 13 true. Keep explicit false where useful or use the unchanged default. Remove the superseded nested field in the coordinated port migration. The upstream Claude Markdown has no authored Boolean. Retain the existing classifier only in `tools/port.py::antigravity_agent`, which computes the nested Boolean from description markers. Pass that computed flag to `port_agent`, write top-level `main_agent` in the generated result and omit the retired nested key. Preserve independent native policy and tool fields. An authored upstream field or versioned inventory would need an owner, a rule for absent or renamed roles and precedence over independent source edits. The chosen legacy importer recomputes from the description on a forced re-import, and normal Rust builds read the typed source value without classifying text. The re-import fixture pins source revision, role identities and both Boolean values against the legacy render. Retain the other authored metadata and restrictions. Installed parity waits for D8 placement, D9’s verified fail-closed restriction and override handling, D10’s applicable model behavior and the runtime checks below. D15 alone governs the field on otherwise-emittable artifacts and does not loosen the host guard.

For a restricted `main_agent: true` definition, managed rollout follows [ADR-0029](0029-antigravity-readonly-restrictions.md)’s activation gate. The same installed role stays withheld until the verified origin and runtime enforce its restrictions on every reachable launch path, including its child and both primary paths when available. Verify a separately authored child-only candidate under its own reachability and restriction checks.

### Consequences

- Authors can opt in to Antigravity’s main selector while preserving the current default for existing sources. The new source flag is a contract at first publication, and the change to template-visible `field_map` needs a release note.
- Retain the verified legacy deployment as the first rollback target, and pin a compatible compiler and source pair before port publication. For rollback use the previous compiler/source pair or retained deployment generation. Confirm release timing against tagged releases and separately communicate the change to source-install adopters.
- No use of description markers in the compiler. The migration reads the existing Boolean overrides and checks them against the eligible legacy inventory.

### Amendment to ADR-0019

This decision supersedes one determination in ADR-0019's "Compiler contract", in the **Antigravity** paragraph. "`.agents/agents/{name}.md` with `subagent: true` and `mainAgent: false`" becomes "with `subagent: true` and `mainAgent` from the optional Boolean source field, defaulting to `false`". Everything else in that paragraph and in ADR-0019 stands, including the "Tool restrictions" section and Confirmation 2. `docs/src/subagents.md` ("Antigravity and Pi") repeats the old constant and changes with it.

### Affected callers and contracts

- `crates/weaft-hosts/src/capability.rs`: the `ANTIGRAVITY_AGENT_FIELDS` row.
- `crates/weaft-targets/src/antigravity.rs`: `validate_artifact` gains the boolean check. `RoleFlags` stays for `subagent`.
- `crates/weaft-cli/tests/host_targets_cli.rs`: retain the false-default assertion and add eligible true, false and invalid fixtures.
- `crates/weaft-cli/tests/snapshots/compile_tests__template_context_flat_project.snap`: the serialized Antigravity `field_map` changes from `const` to `top_level`.
- `crates/weaft-cli/tests/determinism.rs`: must stay green.
- `crates/weaft-lint/src/rules/extended_content.rs`: `ANTIGRAVITY_AGENT_TYPES` already types `mainAgent` as Boolean. No change.
- `crates/weaft-lint/tests/host_targets_cli.rs`: lints native files and is unaffected.
- `docs/src/subagents.md` and `CHANGELOG.md`.

### Confirmation

Gathered in research: the documented default is `mainAgent: true` (research: research.md, "Api: Antigravity 3", rated High). The old renderer's derivation rule (research: research.md, "Code G8 (b)"). The current Const row and the `RoleFlags` behavior, both read from the code.

Checks that remain for implementation:

1. Build an unrestricted flat fixture with explicit Antigravity selection and neighboring non-Antigravity hosts. Parse YAML to assert real Boolean false for absent and explicit false, Boolean true for explicit true, and `subagent: true` for all three. Use opposing description markers to prove marker independence.
2. Exercise malformed string, null, number and list independently through build, ZIP, preview, tokens and lint. A same-host earlier render error cannot suppress the diagnostic for a malformed later flag. Reverse fixture order and assert the same findings. Flat, package and compiled ZIP builds keep prior output when validation fails, and preview prints no body. A malformed later agent, independent render error and dropped sibling must retain the appropriate findings. Verify the typed error remains under rule downgrade or allowance. Tokens reports a later valid agent and exits nonzero when an earlier flag is invalid. Include skipped hosts, empty override maps and separate negative controls for tools, readonly and unsupported nonempty overrides. Test both Boolean values with and without an eligible Antigravity consumer in source lint.
3. Keep neighboring Claude, Codex and OpenCode output unchanged. Review the `host.kind.field_map` context snapshot and check byte determinism. Run existing emitted Antigravity lint on the built fixture.
4. After D8, D9 and D10, compare all 102 eligible port role identities with the pinned legacy set, including the 89 false and 13 true values. Verify excluded roles remain absent. Force re-import into a disposable checkout and verify both generated Boolean states and removal of the retired nested field. Install the candidate through D8’s intended release path in an isolated pinned CLI profile with a clean workspace and no direct agent copies. Verify all three uniquely named roles resolve to the installed package with their intended restrictions when invoked as harmless children. Apply the explicit-true role via `/agents` and launch it through `agy --agent <name>`. In both cases verify primary role identity, origin and restrictions. Keep the installed definition withheld when either reachable primary path lacks restriction evidence, even if the other route and child check passed. False and default cases must fail primary activation in both paths without silently resolving another definition. Keep installed parity unverified until role origin and runtime behavior are established. Restore the retained legacy generation in a disposable rollback rehearsal and verify its effective selector again.

## Pros and Cons of the Options

### 1. Explicit source field (1a `main_agent: false`)

- Good, because it reaches parity once the source declares the field.
- Good, because it is pure data, using an existing `FieldSource::TopLevel`.
- Good, because flagged agents cause no cross-host WLC003 noise, and nothing collides with D9's override guard.
- Neutral, because the 1b and 1c shapes give the same output with different diagnostics trade-offs (see the table).
- Bad, because the default needs a mapped fallback, and the port must migrate its existing nested values even though only 13 eligible agents require explicit true.

### 2. Derive from description markers (`FieldTransformSet`)

- Good, because it gives parity with zero source edits.
- Bad, because it fails the ADR-0002 justification gate: data can express the intent once the source carries it.
- Bad, because a description edit silently changes structural output. The marker list encodes one project's English conventions inside the compiler.
- Bad, because it adds a code transform per host, the sprawl that ADR-0002 asks review to challenge.

### 3. Keep `Const mainAgent="false"`

- Good, because it needs no change and matches ADR-0019 as accepted.
- Bad, because it breaks parity: in the port, the 13 agents users invoke cannot be the main agent on Antigravity.
- Bad, because it gives users no opt-in when they need a different value.

## Links

- Part of: [Design 0001](../design/0001-mozg-pipelines-port-support.md)
- Restricted-agent managed activation depends on: [ADR-0029](0029-antigravity-readonly-restrictions.md).
- Amends: ADR-0019, `../decisions/0019-antigravity-and-pi-targets.md` ("Compiler contract", Antigravity paragraph: supersedes the `mainAgent: false` determination only)
