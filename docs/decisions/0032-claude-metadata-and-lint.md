---
status: "accepted"
date: 2026-12-14
deciders: drmozg
consulted: gov-program panel (pipeline_port_gaps)
informed: weaft maintainers
---

# Claude Code native fields as explicit field-map rows, and a diagnostic for every unread override key

<!-- mz-gov:agdr start -->
agdr_id: agdr-0032
timestamp: 2026-12-14T06:18:32Z
agent: gov-artifact-writer
model: gpt-6.2-sol
trigger: user-prompt
status: accepted
human_signoff: drmozg@2026-12-14T11:01:39Z
<!-- mz-gov:agdr end -->

## Context and Problem Statement

The Claude Code skill and subagent cells map only a few fields. `CLAUDE_SKILL_FIELDS` (`crates/weaft-hosts/src/capability.rs`) maps `name`, `description`, `targets.claude-code.allowed_tools` → `allowed-tools` and `targets.claude-code.model`. The Claude, opencode and codex skill cells all share it. `CLAUDE_SUBAGENT_FIELDS` maps `name`, `description`, `tools`, `model`, `readonly` → `disallowedTools` and `is_background` → `background`. The Claude cell is its only user (research: research.md, "Code — G6 Claude-specific fields").

The port keeps Claude-only fields under `targets.claude-code` in native casing. Skills carry `argument-hint` (55), `disable-model-invocation` (2) and `user-invocable` (1). Agents carry `effort` and `maxTurns` (107 each), `color` (68), `omitClaudeMd` (26), `memory` (3) and `isolation` (2). The counts come from a grep of `mozg-pipelines-weaft/plugins`, 2026-12-14. `map_fields` reads only keys that a field-map rule names, so the build drops every one of these fields. `omitClaudeMd` review isolation and turn limits are lost on Claude Code (GAPS.md G6).

None of these drops gets a diagnostic. WLC003 (`crates/weaft-core/src/lint/represented.rs`) reports a field only when the key is in `known_fields(kind)`, the set of keys that *some* host's map reads at an authored position. `argument-hint`, `effort`, `maxTurns`, port keys such as `t3_tools`, and every `targets.antigravity` key therefore stay silent. WLC005 (`lint/unknown_field.rs`) checks top-level keys only. Its module doc says "Override blocks stay open to host-specific keys." `lint/targets.rs::check_ids` validates host ids only (research: research.md, "Code — G5 Frontmatter templating / silent override drops").

Two questions follow. How are Claude-only skill and subagent fields emitted? And what reports a `targets.<host>.<key>` value that no map reads?

## Decision Drivers

- Parity with the old Python renderers' installed output (brief priority 1). Those renderers emitted these Claude fields, and `SourceFrontmatter` modelled `omitClaudeMd`, `memory` and `disable-model-invocation` (research: research.md, "Code — G6 (b)").
- Matrix as data, in ADR-0002 tier order (brief priority 2). The field map decides which keys a host reads and how it spells them.
- Frontmatter key casing is deliberate per host. Claude subagent keys are camelCase and skill keys are hyphenated (research: research.md, "Api: Claude Code 3.1", "3.2"; CLAUDE.md, "Repo-specific invariants").
- Honest diagnostics: a source value that a host does not read must be reported, naming the artifact and host, with a WL rule ID (given G6).
- Determinism: field order is field-map order, and output stays byte-identical across runs (`crates/weaft-cli/tests/determinism.rs`).
- The opencode and codex skill output must not change as a side effect (research: research.md, "Code — G6 (c)").
- A surface trade-off. Claude Code silently ignores unknown frontmatter keys. claude.ai uploads and the Skills API accept only `name`, `description`, `license`, `compatibility`, `metadata` and `allowed-tools`, and **hard-error** on anything else, `argument-hint` included (research: research.md, "Api: Claude Code 3.1"; given G20).

## Considered Options

- **(0) Current compiler.** Retain silent drops for unmapped native fields and unchanged mixed-host output. This avoids a source cutover but leaves the port’s tool hints, Claude agent settings and unread override evidence incomplete.
- **(A) Explicit rows in Claude-owned maps, emitted in native casing.** The Claude skill cell gets its own map, forked from the shared one as ADR-0008 forked opencode's. New rows go into it and into `CLAUDE_SUBAGENT_FIELDS`. This is the proposal's option.
- **(A-native) Explicit rows with native source keys.** Read current port spellings and emit them through the same explicit rows. Avoids 190 source-key renames, including for D11 conditional hints, but creates host spelling in shared vocabulary and future host mappings or diagnostics.
- **(B) Rows in the shared skill map.** Add the skill rows to `CLAUDE_SKILL_FIELDS` as it stands, shared by the Claude, opencode and codex cells.
- **(C) Generic passthrough.** Copy every unmapped key under `targets.<host>` verbatim into that host's frontmatter, after the mapped fields (GAPS.md G6's suggested shape).

Compare static coverage of every authored override with diagnostics only for effective built hosts, and reusing WLC003/WLC005 against a separate rule. Effective-only reports match the invoking build but leave excluded or inactive authored metadata silent. Reuse keeps known and unknown fields under their existing selectors. A disjoint rule for newly inspected positions would give users independent control, at the cost of splitting the same mistake across rule IDs depending on prior coverage. Adopt static coverage with the existing two IDs and actual error deduplication.

## Decision Outcome

Chosen option: **(A) explicit rows in Claude-owned maps, emitted in native casing, plus an unread-override diagnostic that covers every key at every override position.**

Both explicit Claude-owned maps keep emitted keys and casing in the field map (ADR-0002 item 1). Option A follows the existing snake_case source convention and the D11 conditional hint example. It leaves opencode and codex output unchanged and keeps WLC003 meaningful. (B) reads the resolved host’s own override block, so it does not copy authored Claude values into another host’s output. It exposes unintended reader positions on Codex and OpenCode, allowing authors to put Claude-only keys in those blocks and lint to treat them as supported. Forking preserves accurate host metadata and costs a short duplication of shared rows. A-native avoids 190 mechanical renames. If another host later reads one of these fields, that decision would need to choose a shared source spelling or support different spellings. Both spellings of `effort` are identical today. (C) gets parity with no matrix work, but it moves casing from the matrix to the author and emits any typo or stale key unchecked. It also leaves the diagnostic with nothing to report, because under passthrough every override key counts as "read" (claim C90). The cost of (A) is one row per field and a one-time rename of the port's keys. The diagnostic below makes that rename mechanical.

### Determinations

1. **Fork the Claude skill map.** The Claude Code skill cell (`capability.rs`, `CLAUDE_CODE.kinds` index 1) gets its own `&'static [FieldRule]`, holding the current shared rows followed by the new rows. The opencode and codex skill cells keep the shared map unchanged. The const names are an implementation choice. `CLAUDE_SUBAGENT_FIELDS` has a single user, so its rows are added in place. This follows ADR-0008's fork of `OPENCODE_SUBAGENT_FIELDS` and does not amend it.

2. **Rows added.** Each row is tier-1 data with `transform: false`. It is appended after the existing rows, so the existing keys keep their emission order and position. Values pass through verbatim as YAML nodes, `false` included. `user-invocable: false` is the only meaningful value of that key, since the default is `true`.

   | Cell | Canonical source | Emitted key |
   | --- | --- | --- |
   | Claude skill | `targets.claude-code.argument_hint` | `argument-hint` |
   | Claude skill | `targets.claude-code.disable_model_invocation` | `disable-model-invocation` |
   | Claude skill | `targets.claude-code.user_invocable` | `user-invocable` |
   | Claude subagent | `effort`, override-first (see 3) | `effort` |
   | Claude subagent | `targets.claude-code.max_turns` | `maxTurns` |
   | Claude subagent | `targets.claude-code.color` | `color` |
   | Claude subagent | `targets.claude-code.omit_claude_md` | `omitClaudeMd` |
   | Claude subagent | `targets.claude-code.memory` | `memory` |
   | Claude subagent | `targets.claude-code.isolation` | `isolation` |

   The set is what the port uses (GAPS.md G6). Other documented Claude fields are left out until a source needs them: skill `when_to_use`, `effort`, `context`, `paths`, and subagent `skills`, `autoCompactWindow`. Each later addition is one row with no new decision. `permissionMode`, `hooks`, `mcpServers` and `initialPrompt` must not be added for plugin agents, because Claude plugin agents ignore them (research: research.md, "Api: Claude Code 3.2"). WLC010 already reports them on emitted plugin agents.

3. **`effort` on Claude subagents.** [ADR-0030](0030-model-aliases-and-codex-pins.md) records Claude's top-level effort vocabulary and leaves the Claude Code row to this ADR. Codex reads only its native `model_reasoning_effort` override. The Claude row therefore uses [ADR-0031](0031-conditional-frontmatter.md)'s override-first source. It reads `effort` from the effective `targets.claude-code` block first and falls back to the top-level `effort`. The port's existing `targets.claude-code.effort` keeps working, and top-level `effort` remains the fallback for Claude Code. weaft emits no default effort, matching [ADR-0030](0030-model-aliases-and-codex-pins.md) Determination 5.

4. **Canonical source keys are snake_case; casing lives in the row.** The rows read `argument_hint`, `max_turns`, `omit_claude_md` and so on, and emit the native spelling. This matches the existing `allowed_tools` → `allowed-tools` row (CLAUDE.md, "Frontmatter key casing is deliberate") and [ADR-0031](0031-conditional-frontmatter.md)'s mapping table, which already names `targets.claude-code.when.t3.argument_hint`. Another host could reuse that source spelling if it later maps the same field. Once these rows exist, the port's native-cased keys (`argument-hint`, `maxTurns`, …) become unread keys. Determination 6 reports each one and names the key to use instead.

5. **All override reads use the effective block.** The admitted Claude rows read D11’s effective override block. D11 owns condition validation and admitted shapes, so `when.<param>` variants apply to these verified rows. This is how the five T3-only `argument-hint` values are expressed.

6. **Unread-override diagnostic.** `weaft lint` reports every key at an override position that the host's resolved cell does not read at that position. The check walks all valid authored host blocks on lint-selected artifact sources, including inactive conditional values and hosts absent from the effective invocation. Resolve using the applicable project or package scope to identify readers.
   - **Positions.** These are `targets.<host>.<key>` and, per [ADR-0031](0031-conditional-frontmatter.md) item 7, `targets.<host>.when.<param>.<key>`, whatever the param's current value. `when` itself is reserved and is not reported.
   - **Read test.** Drop and Pending placements have zero override readers. For a [ADR-0033](0033-codex-subagent-packaging.md) folded Codex role, the dispatch macro reads the native `model` and `model_reasoning_effort` positions specified by [ADR-0030](0030-model-aliases-and-codex-pins.md), including their valid conditional positions. The role has no description reader. Under the existing base WLC003 policy report a set description and, under the override-position rule, report each direct or conditional description occurrence. For a placement that runs the field mapper, a key is read when a row in the effective cell reads that canonical key at the override position. An override-first row counts as read at both positions ([ADR-0031](0031-conditional-frontmatter.md) item 7). Keys in `omitted_on_purpose` are skipped, as WLC003 skips them now.
   - **Rule IDs, split by what is known.** A key known at either authored position in the registry (`known_fields`) keeps **WLC003** `field-not-represented`. An example is `targets.antigravity.model` before [ADR-0030](0030-model-aliases-and-codex-pins.md) lands. A name unknown at both authored positions gets **WLC005** `field-unknown`, extended from top-level keys to override positions. Examples are `t3_tools`, a typo, or a native-cased `maxTurns`. The message names the full path (`targets.<host>.<key>`), the artifact and the host. No new rule ID is allocated, and both rules keep their `escalates: false` column in `crates/weaft-hosts/src/rules.rs`.
   - **Presence, not truthiness.** At override positions a key is reported whenever it is present, including `false`, `null` and empty values. An override block is explicit per-host intent, and `user-invocable: false` would otherwise vanish without a finding. This expands only override coverage. Keep existing top-level result identities, host attribution and applicability under WLC003 and WLC005, including the historically recognized skill `allowed_tools` name. A newly introduced override-only position does not make that key known at the top level. An existing top-level row or the existing top-level known-name policy still determines the base result. Known top-level names used in a wrong override position still use WLC003. The top-level WLC003 `is_set` filter is unchanged.
   - **Migration help.** If the authored key equals the `emitted` key of a row in that host's cell, the help names the canonical key. For example: "`claude-code` reads `max_turns` and emits it as `maxTurns`." Otherwise, the existing edit-distance suggestion runs over the host's override-position keys.
   - **Coverage and deduplication.** A dropped artifact retains WLC001 where applicable and receives per-key source findings for unconsumed authored values. An inactive host block is checked against its scoped capability. Unknown host IDs and malformed structures keep their D11 or target-validation diagnostics. D9 and the Pi guard carry the source identity (unit or plugin, file, artifact kind and name), host ID and exact covered authored leaf components through the target error, compile driver and CLI lint adapter. D9 Antigravity failures are mandatory in flat and package lint. The leaf-aware transport ships with the existing rejection predicate before live permission admission. Keep typed path components so a literal dotted key cannot equal a nested path. Pi retains its configurable adapter. Lint applies rule configuration to configurable findings first, then suppresses a per-key advisory only when a retained error covers the same identity and visibly identifies that leaf. If a configurable Pi guard finding is off or downgraded, or compilation stops before reaching a second source, each independent per-key finding follows its own rule configuration. A merged contributor or dependency role reached under [ADR-0033](0033-codex-subagent-packaging.md) is in the lint source set even if its owning plugin is outside the publication filter. Keep the source identity and beneficiary context for that artifact. Unrelated siblings from excluded plugins stay outside the lint source set. Build, preview and host ZIP compilation reject guard failures. A source ZIP under ADR-0017 is compiled with its paired runtime after extraction. The source packer does not run host guards.
   - **Rule configuration.** WLC003 retains existing known-key selector identity including base-only fields authored as overrides. WLC005 extends to globally unknown override names. Both retain non-escalating default metadata; configured rule levels and allowances can affect the new occurrences and lint exit status. Document WLC003 and WLC005 coverage and regenerate the rule reference. There is no reclassification of existing top-level occurrences. Position-aware reclassification could make wrong positions more precise, but it merges findings under one selector and can silently change CI or make prior allowances impossible to express. Keep the override-only expansion so existing top-level policy remains independently configurable.


7. **No passthrough.** There is no rule, flag or field-map variant that copies unmapped override keys into output, for any host (claim C73).

### Claims backed

- C72: Claude Code native fields are explicit `field_map` rows in forked Claude skill and subagent maps, emitted in native casing (Determinations 1, 2, 4).
- C73: There is no generic passthrough (Determination 7).
- C74: Every `targets.<host>.<key>` that the host's map does not read produces a diagnostic, `targets.antigravity` included (Determination 6).
- C90: Generic passthrough is rejected because it bypasses field-map casing and weakens WLC003 (Decision Outcome; option (C)).

### Affected callers and contracts

- `crates/weaft-hosts/src/capability.rs`: the forked Claude skill map, new rows in `CLAUDE_SUBAGENT_FIELDS`, and the Claude skill cell's `field_map` reference.
- `crates/weaft-core/src/lint/represented.rs`: the override-position loop drops the `known.contains(key)` gate and the `is_set` gate for overrides, routes unknown keys to WLC005, and adds the help text. `lint/unknown_field.rs` changes its module doc, and its `edit_distance` helper is reused. `lint/mod.rs` keeps `known_fields` and `authored_position`.
- `crates/weaft-core/src/lint/` unit tests (`field_test_support`), including any WLC003 test that expects an override key known to no host to stay silent. Such tests change on purpose.
- Rule documentation: WLC003 and WLC005 descriptions in `docs/src/lint-config.md` and the generated rule reference, regenerated with `WEAFT_LINT_BLESS=1 cargo test -p weaft-lint rules_reference`.
- Pinning tests that must stay byte-identical: `compile_tests__safe_deleter_claude_code.snap`, `compile_tests__code_reviewer_claude_code.snap`, the codex and opencode skill snapshots, `package_tests__install_fixture_dist.snap`, `determinism.rs`, and unrelated template-context lines. The two Claude skill and subagent context snapshots add the new field-map rows after the existing rows. No compiler fixture under `examples/` uses these keys. The only hit is the native `examples/installed-config/.claude/skills/workflow/SKILL.md`, which the standalone linter reads, not the compiler.
- `crates/weaft-cli/tests/registry_consistency.rs` and the `plugin_scope.rs` tests: no change, because no cell disposition, layout or host is added.

### Compatibility and migration

- **Output.** Claude skill and subagent files gain keys only where a source authors them. Other hosts keep their field mappings. Claude templates that enumerate `host.kind.field_map` can also render differently when the new rows appear.
- **New findings.** Projects with stray override keys get new WLC003/WLC005 warnings from `weaft lint`. `weaft build` output and exit status do not change: these rules are lint findings and do not escalate under `--strict`.
- **Port migration.** The port renames its native-cased keys under `targets.claude-code`, for 190 changed Claude occurrences in the pinned port revision (`4c2c86b27a7968af8ea7fef66eab043b53bd6fc9`): 55 `argument-hint`, 1 `disable-model-invocation`, 1 `user-invocable`, 107 `maxTurns` and 26 `omitClaudeMd`. Color, memory, isolation and effort already use their canonical spelling. The second disable-model-invocation in the workspace-init source belongs to Antigravity and follows its own contract. `effort` needs no rename. Until the rename, each old key gets a WLC005 finding whose help names the replacement. The port’s `t3_tools` stays unread until the D11 migration. Teach the force importer to rename only the generated Claude target keys. Detect collisions between canonical and old spellings before replacing the generated plugin tree, and verify prior output survives a rejected regeneration. Preserve upstream native keys that other-host isolation derivation reads. Pin and check a compiler revision with D10/D11/D12 support before replacing output. Verify default and T3 builds from reviewed migrated sources that retain curated host and T3 conditions after regeneration. Retain a compatible prior compiler, source and installed generation. Apply ADR-0013 item 12 to changed packages, including migration notice, fresh staging and version or reinstall procedure. Rehearse restoring the active marketplace generation and its reviewer controls. Use a verified legacy install or hold isolation-dependent reviews if those controls are unavailable.
- **One-way door.** The canonical keys (`max_turns`, `omit_claude_md`, …) become source format once shipped (given G32). Emitted keys follow the host's documentation and can track it.

### Consequences

- Good, because every Claude field the port uses reaches Claude Code, with casing fixed in one table.
- Good, because opencode and codex output and their snapshots are untouched.
- Good, because the override-position silence closes. `t3_tools`, typos and every `targets.antigravity` key get a finding with a rule ID, artifact and host.
- Good, because it reuses WLC003 and WLC005 with their current meanings ("this host drops a known field" and "no host knows this field"), with no new ID.
- Bad, because Claude skills that carry `argument-hint`, `disable-model-invocation` or `user-invocable` are rejected by claude.ai uploads and the Skills API. weaft output stops being upload-safe for those skills. The keys are emitted only when authored, and `weaft lint` with `lint.profiles: [portable]` already reports them on emitted skills through WLA001 (ADR-0018; `crates/weaft-lint/src/rules/portable.rs`). weaft does not strip the keys for an upload target. Defer a separate upload-safe target until there is a consumer. WLA001 is a warning by default. An upload workflow that gates on exit status sets `WLA001: error`.
- Bad, because the port must rename 190 Claude key occurrences, and authors must learn that `targets.claude-code` keys are snake_case while the emitted file is camelCase or hyphenated.
- Bad, because each new Claude field needs a matrix row before it can be emitted. Authors can't reach a new Claude feature on their own.
- Neutral: mapping does not validate values. Embedded WLS008 can report invalid values for its recognized Claude fields, and the portable profile separately checks upload restrictions. A `color` outside Claude's eight values or an `isolation` other than `worktree` is emitted, and Claude Code ignores it. `omitClaudeMd` requires Claude Code v2.1.271 or later on delegated agents. Claude ignores it on a main agent launched through `--agent` (research: research.md, "Api: Claude Code 3.2").

### Confirmation

Observations gathered by research (code reading, nothing executed): the two Claude maps and their users in `capability.rs`; `read_canonical` passing override values verbatim, `false` included (`crates/weaft-core/src/pipeline/map.rs`); the `known.contains` and `is_set` gates in `represented.rs`; WLC005's top-level-only scope in `unknown_field.rs`; WLA001's six-key allowlist in `portable.rs`; the port's key spellings and counts.

Checks left for implementation:

- `weaft build --manifest-path <port>` after the rename. `pipeline-test-runner` on Claude carries `effort: low`, `maxTurns: 8` and `color: yellow`, after the existing keys. A skill with `argument_hint` emits `argument-hint`. The same skills on codex and opencode carry none of these keys.
- `weaft build --manifest-path <port> --param t3=true`. The five T3 skills emit their `when.t3.argument_hint` value.
- `weaft lint --manifest-path <port>` before the rename. Each `targets.claude-code.maxTurns` gets WLC005 with help naming `max_turns`. `t3_tools` gets WLC005. `targets.antigravity.<key>` values that the Antigravity agent map does not read get a finding in a project-scope fixture. A `user-invocable: false` under the wrong spelling is reported.
- Core lint fixtures cover known-elsewhere and known-as-top-level-only keys retaining WLC003, globally unknown keys using WLC005, exact and category rule config, false and inactive conditional keys, disabled hosts, and dropped cells retaining WLC001 plus unread-key evidence. Pair otherwise identical emitting and Drop/Pending occurrences. Test top-level `argument_hint`, `user_invocable: false` and existing `allowed_tools: [Read]` with split WLC003/WLC005 levels and allowances. Pin the prior WLC003 identity, host attribution and exit status for existing top-level `allowed_tools`, and check simultaneous WLC005 findings under split selectors and per-rule allowances. Exercise emitting Antigravity skills, rejected agents in same-named artifacts in separate plugins, selected and excluded plugins, inactive and unreached guards, WLC003 off and downgraded, and Pi. Check each retained error displays its covered leaf. Distinguish literal dotted keys from nested components, and exercise inactive leaves and an earlier top-level rejection. Check flat and selected-package Antigravity lint with D9 admission off and WLC003 off, downgraded and allowed. The hard error retains its source attribution. Build, preview and host ZIP reject. Extract a source ZIP and run the paired compiler to verify the guard there.
- Neighbouring behaviour: keep unrelated emitted snapshots and deterministic output. Review the intentional Claude rows in the serialized capability context snapshot, and compile a fixture with a valid Claude override and the same canonical keys authored in the Codex and OpenCode blocks. Assert the latter two omit them and report WLC003. Direct Cursor `targets.cursor.globs` keeps its current lint behavior. D11 reports deferred conditional Cursor globs through its validation rule. `weaft lint` with `lint.profiles: [portable]` reports WLA001 on an emitted Claude skill with `argument-hint`.
- Use a pinned Claude-compatible port revision for a Claude-targeted confirmation. Verify all nine typed values, effort at each authored position and precedence when both exist, both variants of the five hints, and unsupported-compiler rejection before output replacement. Parse positive Claude frontmatter to confirm Boolean false and integer `maxTurns` stay typed. Run the force importer in a disposable checkout, checking collision rejection preserves the prior tree and other-host derivation. Restore the matched source and compiler, confirm the retained artifact hash and reinstall the earlier package through the marketplace release procedure. Verify its active origin and expected reviewer behavior. Run whole-port checks once the sibling decisions are available. For installed parity, pin a Claude build at or above v2.1.271 and use otherwise identical delegated agents with omitted, false and true `omitClaudeMd` in a disposable project. Invoke the installed namespaced plugin agent and record its resolved definition, package and version. Seed distinct authored, startup and residual markers. Put the startup nonce only in the project instruction file, keep it out of delegate inputs and collect evidence before fixture file reads. Confirm the startup marker disappears only for true. Use a staged task exceeding the low turn cap and require the host's partial-stop signal at that cap. An otherwise identical higher-cap or uncapped control must progress farther. Keep the separate main-agent `--agent` control to verify its project marker remains. Exclude older builds from parity and verify the release gate rejects one. Legacy memory/preload handling remains a source-level port rule. Its installed confirmation includes the memory and reviewer checks below.

- Treat the candidate package as ready for managed reviewer activation only when its exact deployment installation route, package generation, active resolved origin and pinned runtime pass the installed controls. Require the authored marker in every delegated variant, with startup-marker presence in the baseline and absence only for the intended control. Check that the low turn cap stops work that the higher-cap control completes. On missing or failed evidence, retain the verified legacy installation or keep the isolation-dependent review gate incomplete.
- In disposable projects, record the planner's effective tools with project memory enabled and disabled and test allowed reads and expected denied writes with harmless fixtures. Claude can add Read, Write and Edit outside the memory directory when memory is enabled. Withhold managed activation of any memory and tool combination that exceeds authored restrictions until a verified narrower configuration is available. Observe which generated and pre-existing memory are loaded and written during launch and survive a package rollback. Preserve pre-existing user data when handling memory. A package rollback cannot remove persisted project memory or copies shared through version control. [Claude Code subagent memory](https://code.claude.com/docs/en/sub-agents#enable-persistent-memory)

## Pros and Cons of the Options

| Criterion | A, canonical keys | A-native, native keys | B, shared map | C, passthrough |
| --- | --- | --- | --- | --- |
| Claude parity | yes | yes | yes | yes |
| Codex and OpenCode overrides | unchanged | unchanged | also accept the new Claude keys | host-local passthrough where supported; other formats need a policy |
| Emitted casing | field map | field map | field map | author |
| Unread-key diagnostic | retained | retained | retained | every key counts as read |
| Port source churn | 190 renames | no renames | 190 renames | no renames |

### (A) Explicit rows in Claude-owned maps

- Good, because the field map stays the only thing that decides emitted keys and casing (ADR-0002, ADR-0008).
- Good, because the fork has precedent (ADR-0008 forked opencode's map), and no other host's output moves.
- Good, because explicit rows give the diagnostic a closed set of read keys to check against.
- Bad, because every field costs a row and source keys need renaming.
- Bad, because the shared and forked skill maps can drift. A fix to a shared row must be applied in both places.

### (B) Rows in the shared skill map

- Good, because it is the smallest diff: one map, no fork.
- Bad, because opencode and codex skill files can gain `argument-hint`, `disable-model-invocation` and `user-invocable` when the source authors those keys under their own overrides. That is the output change research warns against (research: research.md, "Code — G6 (c)").
- Bad, because WLC003 then reports nothing for these keys on codex and opencode, since the map claims to read them there.

### (C) Generic passthrough

- Good, because it reaches parity with zero matrix work and no source rename. The port's native keys work as written.
- Good, because a new Claude feature works the day Claude ships it.
- Bad, because casing moves from the matrix to the author. A snake_case or misspelled key is emitted as written, against the casing invariant.
- Bad, because nothing is ever "unread", so the diagnostic loses its target, and typos and stale keys such as `t3_tools` reach the output (claim C90).
- Bad, because it would emit keys that claude.ai rejects and keys that plugin agents ignore, with no row to attach a warning or exclusion to.
- Bad, because a passthrough needs per-host rules for non-YAML formats (Codex TOML, `.mdc`) and for keys that collide with mapped ones. That is code-tier logic under ADR-0002.

## More Information

- ADR-0008 (`../decisions/0008-host-wire-format-fidelity.md`) is the precedent for forking a shared map. It is **not amended**.
- ADR-0002 (`../decisions/0002-field-mapping-escape-hatch-tiers.md`): every new row is tier-1 data. No amendment.
- ADR-0018 (`../decisions/0018-embedded-weaft-lint-and-extended-rules.md`): the embedded WLA001 under `portable` is the mitigation for claude.ai rejection. No amendment.
- WLC005's documented scope widens from top-level keys to override positions. This is a rule-scope change recorded here, not an amendment to ADR-0016's ID scheme.

## Links

- Part of: [Design 0001](../design/0001-mozg-pipelines-port-support.md)
- Depends on: [ADR-0031](0031-conditional-frontmatter.md)
- Depends on: [ADR-0030](0030-model-aliases-and-codex-pins.md)
- Depends on: [ADR-0029](0029-antigravity-readonly-restrictions.md) (diagnostic transport before permission admission)
