---
status: "accepted"
date: 2026-12-14
deciders: <pending human sign-off>
consulted: gov-program research (R4, R5), pipeline advisor
informed: weaft maintainers
---

# Canonical model tier and per-host alias maps

<!-- mz-gov:agdr start -->
agdr_id: agdr-0030
timestamp: 2026-12-14T07:06:22Z
agent: gov-artifact-writer
model: gpt-6.2-sol
trigger: user-prompt
status: accepted
human_signoff: drmozg@2026-12-14T11:01:39Z
<!-- mz-gov:agdr end -->

## Context and Problem Statement

Today a subagent's top-level `model` passes through verbatim to claude-code, cursor and opencode, and nothing else reads it. `CODEX_SUBAGENT_FIELDS` and `ANTIGRAVITY_AGENT_FIELDS` have no `model` row (`crates/weaft-hosts/src/capability.rs`), so WLC003 warns "weaft does not emit the authored `model` field" for both hosts (`crates/weaft-core/src/lint/represented.rs`). No host reads `effort`. The Python renderers did derive host values from the Claude pin. Antigravity got `model: pro|inherit|flash`, and Codex got a `.md` prose pin rewrite plus a computed reasoning effort (research: research.md, "Code G7 (b)", "Code G8 (b)"). Codex agent TOML accepts `model` and `model_reasoning_effort` (research: research.md, "Api: Codex 6").

So what canonical model value does a source carry? Which hosts derive a value from it, and which use an explicit native pin?

RFD-0003 (`../rfcs/0003-host-agnostic-model-tier-aliases.md`) asked this question. Its provenance is marked `executed`, but its frontmatter `state` is `discussion` and its "Determinations" section still reads "to be resolved in discussion". No canonical tier exists in `crates/`. **This ADR resolves RFD-0003's open determination.** It answers the vocabulary one-way door and the main implementation questions listed under "Open questions" (see "Relation to RFD-0003" below).

Scope: the subagent kind only. A skill's `model` is authored per host under `targets.<host>.model` (`FieldSource::TargetOverride`), so it is host-scoped already and is not touched here.

## Decision Drivers

- **P1, parity with the old renderers' installed output.** All 107 port agents use `model: opus|sonnet|haiku|fable`: 51 opus, 44 sonnet, 11 haiku and 1 fable. None uses `inherit` or a full ID. The old maps are keyed by Claude alias (research: research/R5-model-tier-vocabulary.md, "Key Findings 6").
- **P2, matrix-as-data in ADR-0002 tier order.** Prefer a data row over a `FieldTransformSet`, and that over `post_emit` (ADR-0002, `../decisions/0002-field-mapping-escape-hatch-tiers.md`, "Decision Outcome" 1-2).
- **One-way-door cost.** The vocabulary escapes into authors' files. RFD-0003 ("The irreversible decision vs the reversible implementation") rates it the highest-scrutiny part of the choice.
- **Churn ownership.** Codex accepts only concrete slugs, and those changed four times in 2026. The Claude and Antigravity aliases are resolved by the vendor and survived every 2026 retirement (research: research/R5-model-tier-vocabulary.md, "Key Findings 2-4", "Trend Analysis").
- **Honest diagnostics.** A value a host cannot take is dropped with a warning that names the artifact and the host. No silent drops.
- **Determinism.** Output is byte-identical (`crates/weaft-cli/tests/determinism.rs`).

## Considered Options

| Option | Canonical value | Per-host values | Origin |
| --- | --- | --- | --- |
| **0** Current compiler | top-level values including native `inherit` where supported | Existing passthrough. Codex and Antigravity omit unsupported fields under WLC003 and keep invocation and host defaults. No mapping upkeep. | status quo |
| **A1** Claude aliases canonical + matrix alias maps | `opus\|sonnet\|haiku\|fable`, reserved `inherit` | static map per host subagent cell; Claude passes through | old renderer's Claude-name-as-canonical tables (research: research/R5-model-tier-vocabulary.md, "Options compared" A1) |
| **A1-native** Antigravity alias fallback and explicit Codex pins | Claude aliases and reserved `inherit` | map Antigravity aliases, preserve current passthrough hosts and read only explicit Codex native overrides | port's existing native overrides and invocation-time selection for unpinned roles |
| **A2** Neutral fixed vocabulary in the matrix | `small/mid/strong/top` or `fast/balanced/strong` | map for every host, Claude included | RFD-0003 Option A |
| **B** Project `model_aliases:` in `weaft.yaml` over matrix defaults | project-defined | project table merged over defaults | RFD-0003 Option B; aider/LiteLLM pattern |
| **C** No aliases; per-host `targets.<host>.model` | host-native per artifact | authored per file | RFD-0003 Option C; Ruler/rulesync |

RFD-0003 Options D (literal fallthrough), E (structured capability hints) and F (prioritized list against a host roster) are not carried forward. D cannot tell a typo from a vendor ID. E adds a structured IR type that no surveyed tool or corpus file uses. F needs per-host model rosters, and the matrix has none. For Codex such a roster would churn as fast as the map it replaces.

## Decision Outcome

Chosen option: **A1-native, use canonical aliases for Antigravity fallback and require explicit native pins on Codex.** Compared with A1, both choices retain Antigravity's legacy mapping and can emit the port's 102 selected native Codex model and effort pairs. On an alias-only role A1 pins a concrete Codex model and takes precedence over invocation selection. A1-native leaves model choice to the caller or Codex defaults. It gives authors control over retired Codex slugs at the cost of an explicit override on every role that needs a predictable pin. The port already owns those overrides. For Antigravity an alias-only role still receives its mapped value. Option C would require native pins there too. Option 0 keeps passthrough and invocation defaults while leaving G7's explicit pins and G8's Antigravity field unrepresented. A2 requires a new compiler vocabulary. B adds a manifest contract and a project-wide lookup.

### Determinations

1. **Canonical value set (the one-way door).** A subagent's top-level `model` takes one of these:
   - a tier alias `opus | sonnet | haiku | fable`;
   - the reserved keyword `inherit`;
   - a vendor ID, which is any other string;
   - nothing (absent or YAML null).

   Validate the retained YAML node before constructing the typed render metadata and before host or plugin selection. Only YAML strings and YAML null are admitted. Plain Boolean and numeric scalars, sequences and mappings are parse errors with the source file and model value span even with a valid native override. Quoted Boolean and numeric text, including an empty quoted string, are strings at this boundary. Absent and YAML null mean no model. Keep the typed parser once raw validation has succeeded. Apply this at the shared public source loader so build, host ZIP, preview, lint, tokens and bundle-source reject malformed source consistently. Prior acceptance by bundle-source or a panic in another command is corrected at load time.

   The tier aliases follow Claude Code's subagent vocabulary (research: research.md, "Api: Claude Code 3.2"). New tiers are added only when Claude Code adds an alias, and each new tier gets a row in every mapped host. The source vocabulary is append-only. Vendor retirement changes its per-host mapping or produces the rejected-value diagnostic. Removing a source alias requires a superseding ADR and migration.
2. **Claude Code, cursor and opencode.** The row stays a plain passthrough (`FieldSource::TopLevel("model")`), with no map. This ADR does not change their output. This passthrough is for flat OpenCode output. Its package serializer retains its provider/model validation and omits bare aliases. This ADR adds no Cursor or OpenCode maps.
3. **Codex model selection.** The Codex field row reads only effective `targets.codex.model` for subagents and emits it to `.codex/agents/{name}.toml`. A valid pin beats the requested spawn model in a native role. With no native pin, leave the field absent and use Codex's invocation and configuration chain. An authored top-level alias or vendor ID continues to be checked as an unrepresented position on Codex. Top-level `inherit` or a missing model cannot create a Codex pin. Package references under [ADR-0033](0033-codex-subagent-packaging.md) consume the same effective native values and require a separate dispatch check.

4. **Antigravity `model` map** (agent cell, emitted into `.agents/agents/{name}.md`):

   | Canonical | Antigravity `model` | Source |
   | --- | --- | --- |
   | `fable` | `pro` | `antigravity_rendering.py` l.76-81 |
   | `opus` | `pro` | same |
   | `sonnet` | `inherit` | same |
   | `haiku` | `flash` | same |
   | `inherit` | `inherit` | native value |
   | absent | field omitted | the documented default is `inherit`, so this behaves the same as the old renderer's explicit `inherit` |

   Targets are limited to `inherit | flash | pro`. Google staff confirmed those three on CLI v1.4.2. `flash_lite` appears on only one official page and is not used until a live check passes (research: research/R4-antigravity-subagent-fields.md, "Key Findings 3"). The old renderer's second Antigravity map, the `gemini-4-*` prose pins, is out of scope. It belongs to the template `{{ host.* }}` / `fragments/h.j2` route of the minor decision M2 (research: research/R5-model-tier-vocabulary.md, "Notes affecting every option").
5. **Effort.** For Claude Code, top-level `effort` uses its five values `low | medium | high | xhigh | max` (research: research.md, "Api: Claude Code 3.2").
   - **Codex `model_reasoning_effort`.** Emit only an explicitly authored effective `targets.codex.model_reasoning_effort`, independently of the model pin. Leave it absent when that override is absent. An automatic tier-derived value would be predictable, but the legacy renderer computed effort without emitting it and 37 of the selected port roles already choose a different value. A top-level effort remains unrepresented on Codex.
   - **Antigravity.** There is no effort field: staff said on 2026-10-19 that there is "not yet a separate parameter" (research: research/R5-model-tier-vocabulary.md, "Key Findings 4"). An authored `effort` is not emitted, and WLC003 reports it. Once D12 admits top-level `effort` on Claude Code, that position is known and the existing WLC003 check applies on Antigravity. `effort` is deliberately **not** listed in `omitted_on_purpose`, because the drop is a current host gap and not a documented permanent absence.
   - **Claude Code.** weaft never emits a "default" effort. Claude's documented defaults conflict between Claude Code and the API (research: research/R5-model-tier-vocabulary.md, "Key Findings 1"). Whether and how Claude Code emits an authored `effort` row is decided by [ADR-0032](0032-claude-metadata-and-lint.md), not here. The host retains its default when effort is absent.
6. **Mapped-value outcomes.** The lookup distinguishes absence, an admitted value and rejection. Canonical alias and effort values are case-sensitive. Antigravity rejects unsupported canonical strings, including empty or wrongly cased aliases. Native overrides are validated against their host's contract. A top-level model rejected by the typed parser never reaches the map. Retain the artifact without the rejected field so host defaults can apply. Claude Code, Cursor and flat OpenCode keep their existing passthrough behavior. The alias, native pin and explicit effort vocabularies are source contracts. Changing the no-authored-effort default later is a behavior change requiring review.

   One pure core lookup checks the selected value and returns its mapped value or rejection. Core lint (`weaft_core::lint::run` / `collect`) runs this lookup for the declared defaults before and independently of artifact rendering, with its normal host, unit and plugin selection. It reports one Capability finding per rejected effective field (`model-value-unmapped`, WL ID assigned at implementation) with the source position, value, host, plugin and artifact. Lint rule config and strict handling apply to it normally. CLI source lint uses those core findings and does not rely on a successful dry-run target. Compile uses the same lookup for the resolved build parameters. Build, ZIP and preview make the pure lookup for all independently resolvable selected artifacts before render or host validation, retaining structured results in that host’s diagnostic set. An unrelated failure cannot hide findings from later independently selected artifacts. When rendering reaches a dependency role under [ADR-0033](0033-codex-subagent-packaging.md), resolve its pin values on first reach and immediately retain any finding with source and beneficiary identity. A path claim in the conservative inventory does not by itself trigger a lookup. An invalid unit parameter configuration yields its parameter error without lookups that need an unresolved value. Report all retained findings and any independent error before host publication or withholding. Deduplicate identical findings by source, rule, host and field. WLC003 still owns unrepresented positions. A shadowed canonical value is outside this host’s effective lookup and does not independently produce this rule. Any public Rust mapping API change needs the relevant workspace minor bump and downstream migration notes.
7. **Registry tables.** Keep existing `FieldSource` alternatives and serialized row shapes. Normal field-map rows identify the supported positions. The generic map stage uses a table associated with host, kind and canonical field to resolve the value after D11 selection. The maps and their dates remain capability data behind the registry, separate from templates, transforms and `post_emit`. The new supported rows appear in template-visible `host.kind.field_map` in its existing serialization shape. Verify the affected context snapshots. [ADR-0031](0031-conditional-frontmatter.md) owns its own selection API compatibility.
8. **Staleness.** The Antigravity map records a source URL and review date. Ship updates if a native alias changes. Codex slug retirement is handled by editing the authored pins. Record the supported Codex version and native effort vocabulary as deterministic release data. Narrowing that accepted effort set requires a release note and migration decision. The assigned WL ID follows the existing rule identity policy. [ADR-0039](0039-codex-reasoning-effort-admission.md) defines that effort vocabulary and its supported version range.
9. **Native overrides.** Read [ADR-0031](0031-conditional-frontmatter.md)'s effective host block. Antigravity uses the canonical fallback only when the native override is absent. Codex `model` and `model_reasoning_effort` are independent override-only rows. A model-only override leaves effort absent and an effort-only override leaves model absent. Validate native values separately from alias and canonical-effort lookup. A Codex model override accepts a nonempty model identifier with no surrounding whitespace, including provider-specific values absent from the registry’s alias table. Native effort follows the supported Codex config’s own vocabulary. Pin the config version and its enum in the release fixture; enable a native-only value such as `ultra` only under a checked runtime that accepts it. [ADR-0039](0039-codex-reasoning-effort-admission.md) supersedes the two preceding sentences. Provider-specific model/effort compatibility is checked by the provider. [Codex configuration reference](https://learn.chatgpt.com/docs/config-file/config-reference) Native Antigravity model overrides must be `pro`, `flash` or `inherit`; Antigravity does not gain an effort field. An invalid override omits the field with the mapped-value diagnostic and does not reveal or emit the canonical fallback. Antigravity collection checks depend on [ADR-0026](0026-antigravity-plugin-packages.md) package placement and [ADR-0029](0029-antigravity-readonly-restrictions.md) validation. Use [ADR-0029](0029-antigravity-readonly-restrictions.md)’s metadata-only override validation before permission admission. The restriction guard still rejects permission-bearing fields until their own native representation is qualified.

### The port's explicit advisor pin

The port already pins `pipeline-advisor` to `gpt-6.2-astra` and `high`. Keep those authored values at the pinned port revision. The old renderer had no Codex native model for the role. Codex 0.173.0's bundled catalog lists 6.2 Astra. Availability of 6.3 Astra can depend on the account. Verify actual provider launch before shipping the port. No compiler tier-to-Codex model table is needed. [Codex models](https://learn.chatgpt.com/docs/models)

### Relation to RFD-0003

| RFD-0003 open question | Answer here |
| --- | --- |
| Vocabulary shape (cost tiers, capability tiers, or structured hints) | an existing vendor vocabulary: Claude Code's aliases (Determination 1) |
| Vocabulary evolution | append-only, tracking Claude Code aliases (Determination 1) |
| Stale-mapping validation | `source` and `checked_on` on each table; updated in a weaft release (Determination 8) |
| Resolution site and seam | `map` stage, registry value tables over existing field rows (Determination 7) |
| Two `FieldSource` paths | subagent Antigravity override-first and Codex override-only read through existing rows; skill model remains as before |
| Per-host behavior for hosts without a mapped field | claude-code, cursor and opencode unchanged; pi and agents-md unchanged (no row, WLC003 as today); no new Cursor or OpenCode maps |
| `inherit` reservation | reserved; native on Claude and Antigravity, the Codex field comes only from its native override (Determinations 3-4) |
| Error policy | drop the value with a warning, not a hard error and not a silent fallthrough (Determination 6) |
| User extensibility (Option B) | not adopted (see Consequences) |

When this ADR is accepted, RFD-0003's "Determinations" section should point to it. Any corresponding RFD edit follows its own status vocabulary.

### Amendments to existing records

- **ADR-0019** (`../decisions/0019-antigravity-and-pi-targets.md`), "Compiler contract", Antigravity paragraph. This **extends** it: `.agents/agents/{name}.md` also carries `model` from the Antigravity map. The `subagent: true` / `mainAgent: false` determinations are untouched. `mainAgent` is [ADR-0035](0035-antigravity-main-agent.md)'s decision, and restriction fields are [ADR-0029](0029-antigravity-readonly-restrictions.md)'s.
- **ADR-0002** is not amended. Registry value tables stay in the preferred data tier.
- **ADR-0013** §3 (Codex subagents stay at Project scope) is unchanged. Packaging is [ADR-0033](0033-codex-subagent-packaging.md)'s decision, and D13 can consume the same selected native overrides.

### Consequences

- Good, because source aliases stay the same and the Antigravity mapping preserves legacy field values. The native overrides depend on D11, D12 and D9.
- Good, because WLC003 continues to report unsupported positions, while mapped fields have their own diagnostics.
- Good, because the port's existing Codex keys become supported and no `weaft.yaml` key is needed. The admitted model and effort vocabulary becomes an author-facing contract.
- Good, because maps are matrix data with dated sources. Resolution never enters templates or `post_emit`.
- Bad, because authors own native Codex pins and update them when provider availability changes. Roles without pins use Codex's selection chain.
- Bad, because source values that previously slipped through the typed parser now fail at load time. Quote a vendor model identifier if the plain YAML scalar would parse as Boolean or numeric.
- Neutral, because the old renderer folded Codex roles into skills and rewrote prose pins. A native pin is a new available launch behavior, with the port's existing overrides supplying its values.
- Neutral, because an authored top-level effort is represented on Claude Code through D12. Other hosts keep their defaults and the unrepresented-field diagnostic where applicable.
- Neutral: Antigravity `pro` may route to Flash on individual accounts. One unanswered user report says so (research: research/R4-antigravity-subagent-fields.md, "Key Findings 3"). weaft emits the documented value, and runtime routing is the host's concern.

### Confirmation

Observed during research:

- All 107 source agents have native overrides for Codex and Antigravity. Current previews select 102 Codex agents and emit zero Antigravity agents for the collection. Of the 102 selected Codex agents, 37 authored native effort values differ from the proposed default table. Quickstart’s explicit Antigravity preview rejects its restricted reviewer.
- The existing preview exits 101 when a disposable source fixture uses bare `model: true`, at typed reconstruction in `ir.rs:506`. A sequence exits 1 during source parsing even with a valid native override.
- Codex 0.173.0 lists `gpt-6.2-astra` in its bundled catalog. Antigravity CLI 1.5.30 accepted legacy packages with `pro`, `flash` and `inherit` under strict validation. This establishes parse acceptance; effective routing remains unverified.

Checks left for implementation:

1. Build an unrestricted flat fixture for Codex, Antigravity and Claude with every alias, no overrides, omitted and explicit effort, and missing model versus `inherit`. Pin each host's fields. The alias-only role maps on Antigravity, passes through on Claude Code and omits model and effort on Codex. Keep quickstart and existing snapshots as neighboring behavior.
2. After D11 and D12, compare the 102 host-selected Codex port agents against their actual native model and effort overrides. Check independent model-only, effort-only and paired cases. Verify Antigravity collection parity after D8 and D9, and package-only Codex dispatch under D13. Pin absence of WLC003 on represented positions.
3. Build (directory and ZIP), preview and lint fixtures exercise null, empty, non-string, mixed-case, unknown, missing and explicit values. Assert exact counts, rule IDs, filters, strict behavior and successful emission with only a rejected mapped field absent. Load through the public API and through build, host ZIP, preview, lint, tokens and bundle-source. Check bare booleans, integers, floats, sequences and mappings fail with source spans before selection, with and without native overrides, including an excluded plugin. Quoted Boolean and numeric text load as strings. An empty quoted string loads and is rejected only by a consumer whose value contract disallows it. YAML null and missing values both load as absence. Test a valid provider-specific native model, a verified native-only effort, an invalid native override and a shadowed invalid canonical value. A direct public core-lint call must report a rejected effective value. In build, ZIP, preview and lint, put an unrelated same-host render or restriction failure between two independently rejected values and verify all three findings. Reverse artifact order and keep the same outcome. The failing host must leave its prior output untouched.
4. Review the mapped-field and template context snapshots, verify deterministic output, and ship mapped Rust API changes under the applicable minor bump.
5. Exercise Codex native role launch with conflicting file, spawn, configured default and parent model choices. Repeat with an alias-only role and with `inherit` or no top-level value, each without a native override. Test explicit native effort without a model and request a different spawn model. Confirm file-versus-invocation effort precedence with the effective launch metadata. Verify actual fable-model launch on the intended provider before shipping. Separately validate Antigravity files under the supported CLI and compare effective routing when available for omitted, `inherit`, `pro` and `flash`.

## Pros and Cons of the Options

### A1: Claude aliases canonical + matrix alias maps

- Good, because the source aliases stay valid and the legacy Antigravity mapping is preserved.
- Good, because claude-code needs no map: the canonical token is the native value, which Claude resolves per provider (research: research/R5-model-tier-vocabulary.md, "Key Findings 1").
- Good, because the per-host map is capability data (P2).
- Good, because it has the lowest one-way-door cost: abandoning it later leaves sources valid for Claude.
- Bad, because weaft owns the churn in the Codex column.
- Bad, because the vocabulary follows one vendor. If Anthropic adds a line (as `fable` came in 2026), every mapped host needs a new row.

### A1-native: Antigravity aliases and explicit Codex pins

- Good, because it preserves Antigravity fallback and the port's explicit Codex choices without a compiler-owned Codex model catalog.
- Good, because an alias-only Codex role still permits invocation-time model selection.
- Bad, because authors explicitly pin each Codex role that needs a fixed model or effort and handle retired slugs in source.

### A2: Neutral fixed vocabulary (RFD-0003 Option A)

- Good, because the name states intent without naming a vendor.
- Bad, because it brings no parity gain: all 107 files must be rewritten, and claude-code now needs a map too.
- Bad, because the one-way-door cost is high. It is a weaft-owned vocabulary that no surveyed tool ships (research: research/R5-model-tier-vocabulary.md, "Key Findings 5").
- Bad, because weaft owns the neutral vocabulary and mappings for more hosts. Stable vendor aliases can still limit slug churn.

### B: Project `model_aliases:` over matrix defaults (RFD-0003 Option B)

- Good, because a Codex rename needs no weaft release (the aider precedence pattern).
- Neutral, because with A1 defaults underneath it has the same parity as A1.
- Bad, because a new `weaft.yaml` key is a one-way door that needs ADR sign-off, the analogue of G32 for `plugin.yaml`.
- Bad, because project aliases are invisible to someone who reads only the agent file.

### C: No aliases, per-host `targets.<host>.model` (RFD-0003 Option C)

- Good, because it needs no compiler alias catalog; the supported override keys still form a source contract.
- Bad, because the author must maintain each role’s chosen host values. The existing port already supplies many of them.
- Bad, because it is blocked on Antigravity: `reject_agent_overrides` rejects non-empty `targets.antigravity` subagent overrides.
- Bad, because it keeps the silent-portability problem RFD-0003 names: authors must know every host's slugs.

## More Information

- RFD-0003, `../rfcs/0003-host-agnostic-model-tier-aliases.md`: the question this ADR resolves.
- ADR-0002, `../decisions/0002-field-mapping-escape-hatch-tiers.md`: the tier order.
- ADR-0015, `../decisions/0015-claude-readonly-background-lint-suppression-codex-symlinks.md`: the M-a data-variant precedent.
- ADR-0019, `../decisions/0019-antigravity-and-pi-targets.md`: the Antigravity contract and the pinned CLI.
- Claims backed: C65, Antigravity `model` from the canonical tier through a matrix alias map (Determinations 1, 4, 7), and C76, the Codex subagent map gains `model` and `model_reasoning_effort` from explicit effective native overrides (Determinations 3, 5, 9). The human-guided choice revises C76's original proposal of a Codex alias table.

## Links

- Part of: [Design 0001](../design/0001-mozg-pipelines-port-support.md)
- Depends on: [ADR-0031](0031-conditional-frontmatter.md) for the effective override view.
- Depends on: [ADR-0029](0029-antigravity-readonly-restrictions.md) for the preactivation Antigravity metadata guard.
- Amends: ADR-0019 (`../decisions/0019-antigravity-and-pi-targets.md`), "Compiler contract", extends the Antigravity agent frontmatter with `model`
- Resolves: RFD-0003 (`../rfcs/0003-host-agnostic-model-tier-aliases.md`), "Determinations"
