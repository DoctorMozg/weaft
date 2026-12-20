---
status: "accepted"
date: 2026-12-17
deciders: drmozg (signed 2026-12-17T14:32:19Z)
consulted: pipeline advisor (codex gpt-6.2-astra), pipeline-researcher, pipeline-web-researcher
informed: weaft maintainers
---

# Codex reasoning effort: admit the pinned catalog's shared values

<!-- mz-gov:agdr start -->
agdr_id: agdr-0039
timestamp: 2026-12-17T13:25:32Z
agent: gov-artifact-writer
model: claude-opus-5-5
trigger: user-prompt
status: accepted
human_signoff: drmozg@2026-12-17T14:32:19Z
<!-- mz-gov:agdr end -->

## Context and Problem Statement

[ADR-0030](0030-model-aliases-and-codex-pins.md) D9 says Codex native effort "follows the supported Codex config's own vocabulary. Pin the config version and its enum in the release fixture; enable a native-only value such as `ultra` only under a checked runtime that accepts it." D8 asks weaft to record that vocabulary as deterministic release data.

That enum does not exist. At every tag checked, `codex-rs/core/config.schema.json` defines `ReasoningEffort` as `{"type": "string", "minLength": 1, "description": "A non-empty reasoning effort value advertised by the model."}`. The tags checked are `rust-v0.173.0`, `rust-v0.177.4` and `rust-v0.178.0`. The Rust type keeps named variants plus `Custom(String)` for values "this client does not know yet", and its parser accepts any non-empty string (research: research.md, "OpenAI Codex CLI effort vocabulary" 1). The only versioned vocabulary upstream ships is the bundled model catalog, `codex-rs/models-manager/models.json`, where each model lists its own `supported_reasoning_levels`.

The implementation unit for ADR-0030 (D10D11, SGO-93) shipped a closed `low | medium | high` table, described as "the values every bundled model advertises". Review flagged the table as an unapproved substitution for D9's enum, and the unit's spec required that substitution to be governed first. The table also leaves out `xhigh`, which every bundled model lists (research: research.md, "Code" 1). Keeping that table is weighed below as option (f).

So which values may an authored `targets.codex.model_reasoning_effort` carry into `.codex/agents/<name>.toml`? From what evidence, and how is that evidence refreshed?

## Decision Drivers

- **Evidence and reproducibility (owner's priority).** The admitted set must trace to pinned, hashed upstream files, verified against their bytes, and it must rebuild byte-identically.
- **Compatibility across the pinned catalogs.** At `rust-v0.177.4`, Codex refuses to spawn a subagent role when the role's model does not advertise the effort the role requests. `ensure_reasoning_effort_supported` returns "Reasoning effort `{requested}` is not supported for model `{model}`", and `child_config.rs` propagates that error. Models absent from the catalog skip the check (research: research.md, "OpenAI Codex CLI effort vocabulary" 3).
- **Honest diagnostics** (ADR-0030 D6). A held value omits only the field, keeps the role, and says why. D6 already rules out emitting an unaccepted value with only a warning.
- **Matrix as data and a stable public API** (ADR-0002, ADR-0030 D6). The set stays a dated `ValueTable`. A public type change costs a minor version bump and migration notes.
- **Migration.** Widening needs nothing. Narrowing needs a release note and a migration decision (ADR-0030 D8).

## Considered Options

- **(a) Intersection.** Admit the values every model in the pinned catalogs advertises.
- **(b) Union.** Admit any value that at least one model in the pinned catalog advertises.
- **(c) Per-model.** Check the value against the catalog entry of the role's effective native `model`. Fall back to another rule when the model is absent, inherited or not in the catalog.
- **(d) Open pass-through.** Admit any non-empty string without surrounding whitespace, as the Codex `model` override already does, and let Codex validate.
- **(e) Hold all.** Admit nothing until upstream ships a tagged enum.
- **(f) Keep the shipped table.** Keep `low | medium | high` as a fixed list, with no rule behind it.

| Driver | (a) | (b) | (c) | (d) | (e) | (f) |
| --- | --- | --- | --- | --- | --- | --- |
| Traces to hashed upstream files | yes | yes | yes | no | n/a | no rule |
| Compatible with every pinned-catalog model | yes | no | yes for catalog models; the fallback decides the rest | no | yes, nothing emitted | yes |
| Needs a Codex model catalog in the matrix | no | no | yes | no | no | no |
| No public API change | yes | yes | only with a private selector | yes (new private policy) | yes | yes |
| Values reachable by authors | 4 | 7 | up to 7 per model | any | 0 | 3 |
| Narrowing exposure on refresh | yes | low | per model | none | none | none |

## Decision Outcome

Chosen option: **(a) Intersection.** Options (a), (b) and (c) all trace to the same hashed files, so the evidence priority does not separate them. The tie breaks on compatibility. Under (a), every admitted value is advertised by every model in the pinned catalogs, hidden models included.

The other options lose for these reasons:

- **(b)** emits values that the pinned catalog lists as unsupported for some of its own models. One example is `persistent` on any model other than `gpt-6.3-astra`.
- **(c)** can be exact for catalog models, but only by putting a Codex model catalog in the matrix, which ADR-0030 chose not to carry. That cost decides it. A public API change would come on top unless a private selector avoids it.
- **(d)** gives up the evidence priority.
- **(e)** waits for an enum that upstream moved away from.
- **(f)** keeps a list with no rule behind it.

This is a reversible data choice. Widening can ship in any release. Narrowing is the gated direction (D6, ADR-0030 D8), and it reaches packages already published only once their authors rebuild. Every later move from (a) widens the admitted set:

- **(b)** is data only.
- **(c)** also needs the catalog in the matrix and possibly a minor bump.
- **(d)** gives up weaft's diagnostics for unknown values.

Starting at (b) and retreating later would be a gated narrowing.

The pipeline advisor recommended (b), because union gives effort-only overrides a fixed meaning and leaves the pairing of model and effort to the provider. ADR-0030 D9 keeps that principle: "Provider-specific model/effort compatibility is checked by the provider." This ADR reads that sentence as covering models weaft has no evidence for, such as provider-specific models outside the catalog. For pairings inside the bundled catalog, weaft holds the evidence, so it enforces them. The owner chose (a) for that guarantee.

A hybrid is deferred: the intersection as the default, plus a per-role opt-in for a value the role's own model supports. D5 routes any admission beyond the intersection through a new decision with a runtime check.

### Determinations

1. **Evidence source.** The vocabulary evidence is `codex-rs/models-manager/models.json` at pinned `openai/codex` release tags. For each catalog, weaft records:
   - the tag name;
   - the annotated tag object SHA, and the commit it peels to;
   - the file's git blob SHA-1;
   - its sha256.

   `config.schema.json` at the same tags is recorded only as evidence that no enum exists. The Rust `ReasoningEffort` variants (`none`, `minimal`, `low` … `persistent`) are not the vocabulary. They are a client parser's list, and they include values no bundled model advertises. This determination replaces D9's "pin the config version and its enum".

2. **Admission rule.** Admit exactly the effort strings that appear in `supported_reasoning_levels[].effort` of every entry in `models[]`. The check runs on every distinct catalog shipped by a stable release from the ADR-0034 floor (`rust-v0.173.0`) up to the pin.
   - Hidden models count. A role can pin a hidden slug such as `codex-auto-review`, and Codex validates it like any other. Today a visible-only intersection gives the same set, since `gpt-5.5` is visible and lacks `max`.
   - Matching is case-sensitive and the mapping is identity.
   - Effort-only and paired overrides are checked by this rule. A model-only override leaves effort absent, as ADR-0030 D9 says. The effective native model is not consulted.

   Because the range starts at the floor, effort admission never moves the ADR-0034 floor.

3. **Pinned release and the supported-version record.** The pin is `rust-v0.177.4`:

   | Field | Value |
   | --- | --- |
   | Tag object | `14cc20e95e9a22439fdd9a5ae1a52a6b3269263e` |
   | Commit | `50c90d2e9294930c2a5ee77eb106498f1e2a096e` |
   | Catalog blob | `4a770ec93bc3850a64b7335cd47bcae47e129a5e` |
   | sha256 | `46a084eb29fd60c0c70794695f30cf0a427f02622e5c5888001bd010de64d8cb` |
   | Models | 15 |

   The stable releases from 0.173.0 to 0.177.4 ship only two distinct catalogs:
   - blob `56e0f43c…` (14 models), used through 0.177.1;
   - blob `4a770ec9…` (15 models), used from 0.177.2 on.

   Both give **`low | medium | high | xhigh`**, and so does 0.178.0 (research: research.md, "Orchestrator verification, floor-to-pin range").

   This floor-to-pin range is the "supported Codex version" record that ADR-0030 D8 asks for, scoped to effort. The ADR-0034 floor stays where it is and is not changed here. The candidate pins:
   - **`rust-v0.173.0` (the floor).** Pro: it needs one catalog only. Con: it lacks the newest bundled model, `gpt-6.3-astra`.
   - **`rust-v0.177.4` (chosen).** Pro: [ADR-0033](0033-codex-subagent-packaging.md) checked this version, and its catalog bytes match the latest release. Con: two catalogs to verify.
   - **`rust-v0.178.0`.** Pro: it is the latest release, with the same catalog bytes as 0.177.4. Con: no other weaft record has checked it.

4. **Held values.** Every other value is held: `max`, `ultra`, `persistent`, unknown strings, the empty string, and values with surrounding whitespace. For a held value:
   - Only `model_reasoning_effort` is omitted. The role is still emitted.
   - WLC017 reports it once per effective leaf, with the source path, the value, the host and the pinned release.
   - The message says the value is outside weaft's accepted Codex effort vocabulary for that release. It does not claim that Codex rejects the value.
   - With the field omitted, Codex picks the effort through its own inheritance and defaults. weaft does not guarantee that the inherited effort suits the role's model.

5. **Native-only values and D9's checked runtime.** Catalog evidence does not count as the "checked runtime" that D9 asks for. A value that only some models advertise stays held under this ADR. Admitting one later takes a new decision with a runtime check on the provider that accepts it. Upstream already rewrites `ultra`, and maps `persistent` to `"disabled"`, before the request. So these behave as modes, not as effort levels (research: research.md, "OpenAI Codex CLI effort vocabulary" 3, Trends).

6. **Refresh and narrowing.**
   - **The script.** A committed refresh script owns the catalog evidence. It is `scripts/codex-effort-catalog.sh`, written in bash with `git`, `curl` and `jq`. For each stable tag from the floor to the pin, it:
     1. resolves the tag object with `git ls-remote` and checks it against the recorded SHA;
     2. peels the tag to its commit and resolves `codex-rs/models-manager/models.json` in that commit's tree, to get the blob ID;
     3. fetches the raw bytes and checks that both `git hash-object` and sha256 match the recorded values;
     4. writes the catalog fixture from those bytes: the identifiers, the checked tag list and the per-model lists.

     In check mode it regenerates the fixture and diffs it against the committed one.
   - **What the fixture holds.** The catalog fixture holds upstream-derived data only. The port's effort counts move to a separate fixture, recorded from port commit `4c2c86b27a7968af8ea7fef66eab043b53bd6fc9`.
   - **When it runs.** CI runs only the offline test, which asserts that the Rust table equals the catalog fixture's intersection, with no hand-added values. Check mode needs the network. It runs by hand whenever the catalog fixture changes, and in the D10D11 repair, and its output is recorded in that unit's evidence. Committing the raw catalogs would let an offline test hash them. That is not done, because it adds about 0.7 MB per distinct catalog on every refresh.
   - **Moving the pin.** This is a weaft release change. If the set widens, a changelog line is enough.
   - **Narrowing.** Narrowing follows ADR-0030 D8: a release note and a migration decision before the release. That decision can keep the old pin for one more release, accept the narrowing, or amend D2's model scope in a new ADR. Narrowing affects new builds only. The release note tells authors to rebuild and republish affected Codex packages, and `weaft lint` on their source lists the affected roles. A narrowed value never drops a role. It gets a WLC017 warning, which never escalates under `--strict`, and Codex's default effort applies.

7. **Data shape.**
   - `CODEX_REASONING_EFFORTS` stays a `ValueTable` with the same fields. Its `source` names the pin tag and sha256, and its entries become the four values.
   - WLC017 gets the release name only for this row. `mapped_value_findings` resolves the table through the existing public `weaft_hosts::model_aliases::tables()` and adds the release clause when exactly this table matches. Antigravity `model` (two tables) and Codex `model` (no table) keep their exact current text.
   - `RejectedField` and `MappedValue::Rejected` are public types. Neither changes, so no minor bump is needed.
   - The message is built in that one place, so the exact-text deduplication in `weaft lint` still holds. Build, preview, host ZIP and lint share this path.
   - When ADR-0033 package dispatch lands (D13), it will consume the same `lookup_override` result. No dispatch code reads the effort today.

### Supersedes and amends

- **ADR-0030 D9.** This ADR supersedes one sentence of D9: "Native effort follows the supported Codex config's own vocabulary. Pin the config version and its enum in the release fixture; enable a native-only value such as `ultra` only under a checked runtime that accepts it." The rest of D9 stands.
- **ADR-0030 D8.** This ADR clarifies D8. The "native effort vocabulary" that D8 records as release data is the D2 intersection over the D3 floor-to-pin range, and that range is the supported-version record for effort.
- **ADR-0030 status.** ADR-0030 stays accepted with its signature. It gains a one-line pointer to this ADR at D8 and at D9.
- **ADR-0034.** Not amended. Its floor is an input to D2.
- **[Design 0001](../design/0001-mozg-pipelines-port-support.md):**
  - add this ADR to the "Models" bullet, the decision index, and the line 97 group row that cites ADR-0030;
  - recompute its recorded hash for ADR-0030 (`1c5641592a5d`) after the pointer edit;
  - add a dated line under "Revisions".
- **Changelog.** The Unreleased section gains one line naming the admitted set (`xhigh` added) and the effort range 0.173.0 to 0.177.4.

### Consequences

- Good, because every value weaft emits is advertised by every model in every bundled catalog from the floor to the pin.
- Good, because the evidence is checked against upstream tags and bytes by a committed script. A refresh is a script run, a fixture swap and a test.
- Good, because the port is unaffected. Its source at `4c2c86b2` authors 107 native efforts: 11 `low`, 78 `medium` and 18 `high`. All of them are admitted.
- Good, because `xhigh` becomes available, which widens the shipped table at no migration cost.
- Good, because no public Rust type changes and effort admission never moves the ADR-0034 floor.
- Bad, because `max` and `ultra` are held even for models that accept them, such as `gpt-6.2-sol`. An author who needs one gets a warning and Codex's default or inherited effort, not the value.
- Bad, because new values start on one model and reach the intersection late or never. `persistent` exists only on `gpt-6.3-astra`.
- Bad, because a future catalog model without `xhigh` would shrink the set and trigger D8's migration path. `gpt-5.5` already lacks `max`.
- Neutral, because the guarantee covers the bundled catalogs, not the user's runtime. See Assumptions.

### Confirmation

Observed while drafting (research.md, "Orchestrator verification" and "floor-to-pin range"):
- The raw catalogs at every stable tag from 0.173.0 to 0.177.4, and at 0.178.0, were downloaded, hashed with `sha256sum` and `git hash-object`, and reduced with `jq`. The intersection is `low, medium, high, xhigh` everywhere.
- The tag objects and peeled commits come from `git ls-remote`.
- The cross-family reviewer recomputed the hashes and intersections independently.

Checks for the implementation (the D10D11 repair):

1. **Table contents.** The table admits exactly `low`, `medium`, `high` and `xhigh`. `max`, `ultra`, `persistent`, `Low`, `""` and `" low "` are held. An absent value stays absent.
2. **Fixture evidence.** The refresh script runs in check mode against the floor-to-pin range and passes. The tag objects, blobs and sha256 all match, and the regenerated catalog fixture equals the committed one. The run is recorded in the unit's evidence. Also:
   - The offline test computes the intersection from the fixture and asserts that it equals the table.
   - The hand-inserted `persistent` goes away.
   - Every assertion in `agent_fields_cli.rs` (about lines 1735-1866) that pins the 0.173.0 tag, hash, model count or the three-value set moves to the new fixture.
3. **Build and lint.** `weaft build`, then `weaft lint`, on a Codex fixture:
   - Effort-only and paired overrides emit `xhigh`.
   - A model-only override emits its authored `model` with effort absent.
   - Lint reports no WLC017 for any of these valid cases.
   - A role with `ultra` is emitted without the field and gets exactly one WLC017, whose message names the pinned release.
   - The Antigravity `model` WLC017 message stays byte-identical to today's.
4. **Port inventory.** The port inventory test reads the separate port fixture and stays green: 107 efforts recorded from commit `4c2c86b2`, all admitted.
5. **Determinism and docs.** Determinism and snapshot tests pass. The `model_aliases.rs` evidence comment and `docs/src/rules/wlc017.md` describe this rule.
6. **Live check before the port ships.** Run it on the pinned Codex, in the style of ADR-0013 and ADR-0014. From a parent session at `medium` effort with no invocation-level effort override, spawn generated roles by `agent_type`:
   - one with `xhigh` and no model pin;
   - one with `xhigh` paired with a bundled model;
   - a negative control, `max` paired with `gpt-5.5`, which must fail with "Reasoning effort … is not supported for model …".

   Record the Codex version, whether the bundled or a remote catalog was active, and each child's effective model and effort from runtime evidence. When ADR-0033 package dispatch lands, its checks include an admitted `xhigh` and a held effort that keeps ADR-0033's attribution.

### Assumptions

- **The guarantee is scoped to the bundled catalogs.** A user's Codex may run a later version, a remote or account-specific catalog, or a provider model outside the catalog. Models outside the catalog are not checked at spawn. ADR-0030 notes that model availability can depend on the account. A runtime that advertises fewer levels for a bundled slug than the pinned catalogs do would reject an admitted value at spawn. Confirmation check 6 exercises the common path and the refusal it relies on. It cannot cover every account.
- **Only the spawn path was checked.** Nobody checked how the main Codex session, as opposed to subagent spawns, treats an unadvertised effort. weaft emits only subagent role files, so this ADR depends only on the spawn path.

## Pros and Cons of the Options

### (a) Intersection

- Good, because every admitted value is advertised by every model in the pinned catalogs.
- Good, because the set is a mechanical function of hashed files.
- Good, because the data change is small: add `xhigh`, then update `source` and `checked_on`.
- Good, because a later move to (b), (c) or (d) is a widening.
- Bad, because values that most models accept (`max` on 14 of 15, `ultra` on 11 of 15) are held.
- Bad, because the set can narrow when a new model drops a value, which triggers D8's migration path.

### (b) Union

- Good, because it traces to the same hashed files as (a).
- Good, because authors can use every value any bundled model supports, including `max`, `ultra` and `persistent`, and effort-only overrides keep a fixed meaning.
- Good, because the set only widens as models are added.
- Bad, because the pinned catalog itself lists some admitted values as unsupported for some models. For example, `persistent` works only with `gpt-6.3-astra`, so weaft would emit roles that Codex refuses to start.
- Bad, because it admits values that upstream rewrites before the request (`ultra`, `persistent`), so the emitted value is not what runs.
- Neutral, because the Rust `ReasoningEffort` variants are a wider list still. They add `none` and `minimal`, which no bundled model advertises, and they fail for the same reason.

### (c) Per-model

- Good, because it traces to the same hashed files and is exact for roles that pin a catalog model.
- Good, because it recovers `max` and `ultra` for the catalog models that accept them.
- Bad, because effort-only overrides, inherited models and provider-specific models need a fallback, which is (a) or (b) again. It counts as a widening only if that fallback keeps the current intersection.
- Bad, because it puts a Codex model catalog in the matrix, which ADR-0030 declined, and that catalog churns with every model release.
- Bad, because it couples the effort lookup to the model override. `lookup_override` takes no model today, so this needs either a public API change and a minor bump under ADR-0030 D6, or a new private selector.

### (d) Open pass-through

- Good, because it matches the schema and the way the Codex `model` override is treated.
- Good, because it never narrows and needs no refresh.
- Bad, because typos and unsupported values reach the emitted file, and Codex finds them only at spawn, outside weaft's diagnostics.
- Bad, because it gives up the evidence priority entirely.

### (e) Hold all until a tagged enum exists

- Good, because it follows the literal wording of D9.
- Good, because it has no narrowing exposure, no fixture to refresh and no evidence claim to defend.
- Bad, because it drops the authored efforts of all 102 port roles selected for Codex.
- Bad, because upstream moved from a closed enum to an open string plus a per-model catalog, so an enum is unlikely to return (research: research.md, Trends).

### (f) Keep the shipped `low | medium | high` table

- Good, because it is already implemented, and it covers every value the port uses.
- Good, because it has no narrowing exposure: it is a fixed list.
- Bad, because no rule produces it. Its own stated rule ("every bundled model advertises") also admits `xhigh`, so the list and its rationale disagree.
- Bad, because it can never follow upstream without another decision.

## More Information

- Amends: [ADR-0030](0030-model-aliases-and-codex-pins.md) D8 and D9 (see "Supersedes and amends").
- Depends on: [ADR-0031](0031-conditional-frontmatter.md) (effective host block), [ADR-0033](0033-codex-subagent-packaging.md) (package dispatch will use the same lookup), [ADR-0034](0034-manifest-and-marketplace-metadata.md) (Codex floor 0.173.0).
- Part of: [Design 0001](../design/0001-mozg-pipelines-port-support.md).
- Upstream sources:
  - `https://raw.githubusercontent.com/openai/codex/rust-v0.177.4/codex-rs/models-manager/models.json`
  - `…/codex-rs/core/config.schema.json`
  - `…/codex-rs/protocol/src/openai_models/catalog_selection.rs`
  - `…/codex-rs/core/src/agent/child_config.rs`
  - the [Codex config reference](https://learn.chatgpt.com/docs/config-file/config-reference)
- Tracking: SGO-93.

## Provenance / Links

- **Commit**: 4bbc2c7
- **Branch**: orchestrate/2026_12_15_orchestrate_port_adrs/SGO-93_S4_Fields
- **PR**: none open at record time; the S4 shipment PR will carry it.
- **Decision recorded**: 2026-12-17T14:34:23Z
- **Human sign-off**: drmozg@2026-12-17T14:32:19Z
