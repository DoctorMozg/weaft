---
status: "accepted"
date: 2026-12-14
deciders: drmozg
consulted: gov-program critic panel
informed: weaft maintainers
---

# Antigravity agent restriction fields: fail-closed mapping with authored host values, turned on after the live check

<!-- mz-gov:agdr start -->
agdr_id: agdr-0029
timestamp: 2026-12-14T07:06:22Z
agent: gov-artifact-writer
model: gpt-6.2-sol
trigger: user-prompt
status: accepted
human_signoff: drmozg@2026-12-14T11:01:39Z
<!-- mz-gov:agdr end -->

## Context and Problem Statement

weaft cannot emit a restricted Antigravity agent today. `Antigravity::validate_artifact` (`crates/weaft-targets/src/antigravity.rs`) first calls `reject_agent_overrides` (`crates/weaft-targets/src/lib.rs`). That guard fails the target on any non-empty `targets.antigravity` block on a subagent, and on any top-level restriction key (`allowedTools`, `inheritMcp`, `inheritCustomizations`, `mcpServers`, `commandExecutionPolicy`, `permission(s)`, `extensions` and others). The guard is shared with Pi. `validate_artifact` then fails on any `tools` field or `readonly: true` with `SubagentRestriction` ("restricted tools require verified Antigravity workspace enforcement"). `weaft lint` reports this as a WLC003 error (`crates/weaft-cli/src/commands/lint.rs`). The emitted agent carries only `name`, `description`, `subagent` and `mainAgent` (`ANTIGRAVITY_AGENT_FIELDS`), and the host row has `agent_supports_tools: false` (research: research.md, "Code" G8 (a)).

The port hits this guard on every agent. All 107 agents under `mozg-pipelines-weaft/plugins/*/agents/` author a canonical `tools` list. Every one also carries a `targets.antigravity` block holding the old renderer's computed values: `tools`, `commandExecutionPolicy` (69 `off`, 32 `auto`, 6 `sandbox`), `inheritCustomizations` (81 `true`, 26 `false`), `inheritMcp` (103 `false`, 4 `true`), plus `model`, `mainAgent` and `subagent` (grep of the port, 2026-12-14). So once [ADR-0026](0026-antigravity-plugin-packages.md) promotes packages, the port gets no Antigravity agents at all.

The old Python renderer computed these fields (research: research.md, "Code" G8 (b); `antigravity_rendering.py::_map_agent_tools`, `_render_agent_markdown`):

- Tools map: Read/Glob/Grep → `read_file`; Write → `write_file`; Edit → `edit_file`; Bash or `Bash(...)` → `run_command` and `manage_task`; WebSearch/WebFetch → `search_web`; SendMessage → `send_message`. `Agent(...)` becomes `invoke_subagent` plus an "Allowed subagent targets" prose preamble. `mcp__*` becomes `call_mcp_tool`, `list_resources` and `read_resource` with `inheritMcp: true`. ToolSearch, Skill and Task* map to nothing. Any other tool is an error.
- The renderer omitted `tools` when the source had none, or when the mapped list came out empty.
- `commandExecutionPolicy` was `off` with no Bash, `sandbox` for Bash with `omitClaudeMd`, and `auto` otherwise.
- `inheritCustomizations` was `not omitClaudeMd`.

ADR-0019 "Tool restrictions" (`../decisions/0019-antigravity-and-pi-targets.md`) sets the posture: "Emit closed allowlists and disable ambient extension or MCP paths where a restriction requires it. Reject restrictions that cannot be represented without giving the runtime more tools. Never omit a restricted allowlist as fallback. … For Antigravity, use pinned tool names and explicit inheritance settings." Its Confirmation 2 requires a live check on Antigravity CLI 1.5.30 before the restricted variant ships. ADR-0019 sets the posture but does not pick a mapping.

Question: how does weaft emit `tools`, `commandExecutionPolicy`, `inheritCustomizations` and `inheritMcp` for restricted Antigravity agents?

## Decision Drivers

- **Parity** (brief priority 1): installed agents match what the old renderer shipped.
- **Matrix as data** (brief priority 2, ADR-0002): data tier first, then `FieldTransformSet`, then `post_emit`.
- **Fail-closed safety** (ADR-0019 "Tool restrictions", accepted): the compiler never gives an agent more power than its author granted for that host.
- **Unstable host facts** (research: research/R4-antigravity-subagent-fields.md):
  - The `tools` default is contested: "All tools", `[]`, or a read-only baseline seen in a third-party probe on agy 1.5.20 (Key Findings 1).
  - An explicit list replaces the defaults (Key Findings 1, medium).
  - `inheritCustomizations` exists and defaults to `true` (Key Findings 2, high). `inheritMcp` is uncertain (Key Findings 2, low).
  - `commandExecutionPolicy` takes `off|auto|eager|sandbox`, default `sandbox`. `sandbox` falls back to request-review where no sandbox exists (Key Findings 4).
  - Unknown tool names may hang the subagent (Key Findings 6).
- **Honest diagnostics**: every widening or narrowing that weaft does not take from the source is either rejected or reported with a WL rule ID, naming the artifact and host.
- **Determinism** (`crates/weaft-cli/tests/determinism.rs`).

## Considered Options

- **(a) Map per ADR-0019's fail-closed rule.** Use a pinned tool map and explicit inheritance settings. Fail the target whenever a restriction cannot be represented without widening.
- **(b) Copy the old renderer's computed values.** Port `_map_agent_tools` and the policy and inheritance rules as written.
- **(c) Keep rejecting restricted agents** until ADR-0019 Confirmation 2 passes on the pinned CLI.
- **(d) Enforce the portable restriction as a ceiling** and stage verified combinations.
- **(e) Require host-native restriction declarations** and forego automatic mapping.
- **(f) Accept native replacement with a warning** when portable permissions would map less precisely.
- **(g) Authorize a derived narrower list.** With explicit author consent, project a canonical allowlist onto the verified receiving subset and report omitted grants.

## Decision Outcome

Chosen option: **(d), preserve the portable ceiling and stage individually verified combinations**. Native overrides may narrow permissions. Explicit or imported native settings cannot expand a portable restriction, scope child dispatch more broadly than the source, or turn a named MCP permission into ambient access. Keep unverified grants and contradictory readonly overrides rejected. Further widening would require a separate approved policy and runtime evidence.

Compare the options against the same eligible roles under the default and T3 parameter sets. Strict canonical-only mapping (a) keeps scope bounded and requires fewer overrides, but cannot express a deliberately narrower native subset when a source grant is unrepresentable. Option (d) allows that subset and still requires proof for every emitted native grant. Warning-only replacement (f) keeps more legacy output and can expand effective permission. Option (b) also carries inherited grants into compiler defaults. Option (e) duplicates per-host authoring and needs a separate authority model for native-only restrictions. Option (c) stays in force for unsupported cases. Option (g) saves repeated native list authoring and stays within verified grants, but changes what an unchanged source can authorize when the mapping grows. The chosen explicit effective list pins the ceiling subset an author reviewed. Keep strict canonical-only rejection when no list opts into narrowing. Every emitting route requires effective runtime evidence. Report unchanged, changed, rejected, excluded and unverified cases separately.

### Determinations

1. **What counts as a restricted agent.** An Antigravity subagent is restricted when it has any of: a top-level `tools` key (including an empty list; ADR-0019 says to inspect the raw field), `readonly: true`, or a native restriction key from determination 6. Description or model metadata alone does not make an agent restricted. Unrestricted agents keep today's output, with no `tools`, policy or inheritance keys. Keep host-managed defaults for unrestricted agents. An explicit compiler-owned default list would replace current host policy without a restriction from the source. For a restricted agent, the ceiling comes from the verified portable tool grants and readonly bound. A native-only restriction with no authored top-level tools or readonly bound is rejected pending a separately approved authority model. Metadata-only description and model remain unrestricted.

2. **Pinned tool vocabulary.** A `&'static` table in `crates/weaft-hosts` lists the Antigravity tool names weaft may emit: `read_file`, `write_file`, `edit_file`, `run_command`, `manage_task`, `search_web`, `send_message`, `invoke_subagent`, `call_mcp_tool`, `list_resources` and `read_resource`. These are exactly the names the old renderer emits, and every one is in the documented tool list (research: research.md, "Api: Antigravity" Key Findings 2, matcher tool names).
   - `ask_question` stays out until it is verified in subagents (M6, G28). `schedule`, `generate_image`, `define_subagent` and `manage_subagents` stay out because nothing requests them.
   - Retired names (`view_file`, `write_to_file`, `replace_file_content`) and unknown names fail the target, because they may hang the subagent (research: research/R4-antigravity-subagent-fields.md, "Key Findings 6").
   - This is candidate native vocabulary. Keep native spelling checks separate from the subset whose compiler mapping and policy combinations are directly verified.

3. **Canonical → native tool map** (data, in the Antigravity subagent cell):

   | Canonical | Native | Basis |
   | --- | --- | --- |
   | `Read` | candidate `read_file` | verify path and read scope before activation |
   | `Glob`, `Grep` | no automatic mapping | general file reads can exceed search-only or pathname scope |
   | `Write` | `write_file` | old map |
   | `Edit` | `edit_file` | old map |
   | `Bash` | candidate `run_command` with verified sandbox bounds | no independent task-management grant |
   | `WebSearch`, `WebFetch` | `search_web` | old map; equal or narrower |
   | `SendMessage` | `send_message` | old map |
   | bare `Agent` | `invoke_subagent` | old map; no target restriction to lose |
   | `ToolSearch`, `Skill`, `TaskCreate`, `TaskUpdate`, `TaskGet`, `TaskList`, `TaskStop` | nothing | old map; dropping narrows |
   | `Agent(x, …)` | **unmappable** | `invoke_subagent` would allow any target; the old renderer's prose preamble does not enforce anything |
   | `Bash(pattern)` | **unmappable** | `run_command` has no prefix restriction (port: 0 uses) |
   | `mcp__<server>__<tool>` | **unmappable** | `call_mcp_tool` grants every inherited server's tools. Whether eager `mcp_<server>_<tool>` names are allowlistable is unverified |
   | anything else | **unmappable** | same as the old renderer's error |

   Every row remains a candidate until a harmless positive control and neighboring denied operation prove equal or narrower runtime scope. Keep unresolved mappings rejecting. Deduplicate in first-seen order.

4. **Where the emitted `tools` list comes from.** The effective `targets.antigravity.tools` is used if authored (override-first, using [ADR-0031](0031-conditional-frontmatter.md)'s effective block, including `when.<param>`). Otherwise the list comes from the canonical map. Either way:
   - Every entry must be in the vocabulary (determination 2). Anything else fails the target with `SubagentRestriction`, naming the agent and the tool.
   - With no authored host list, any unmappable canonical tool fails the target with `SubagentRestriction`, naming the tool. This is ADR-0019's reject rule.
   - An empty result fails the target. That covers both an authored `tools: []` and a canonical list that maps to nothing. Antigravity may read `[]` as its default set, which would widen the agent (research: research/R4-antigravity-subagent-fields.md, "Key Findings 1"). `an_explicit_empty_tool_list_cannot_be_reinterpreted_as_host_defaults` already accepts this failure branch. The live check may later show that `tools: []` yields only documented messaging; that would be recorded by amendment.
   - Check the authored canonical readonly conflict before considering native narrowing. `readonly: true` with any bare or scoped `Bash` grant fails with the source tool position, even when a direct or active conditional native list contains only `read_file`. This preserves ADR-0019's hard rejection of readonly-plus-shell requests. A grant that would map outside `{read_file}` also fails. `readonly: true` with no `tools` emits `[read_file]`.
   - **Explicit narrowing.** An explicit effective native list may omit an unmappable canonical grant if every retained native tool is within another verified canonical grant and the result is nonempty. Diagnose the omitted permission as a narrowing with its source path. The compiler never uses an unverified canonical grant to justify a native tool. With no native list, keep strict rejection of unmappable canonical inputs.
   - **Conflict rejection.** Check direct and conditional authored key shapes including inactive branches. Check the selected effective list against the verified canonical ceiling. Reject an experimental, unproven or expanding permission and any readonly conflict with a typed restriction diagnostic. A normal authored override cannot bootstrap a wider native grant.

5. **`commandExecutionPolicy`, `inheritCustomizations` and `inheritMcp`.** All three are emitted explicitly for every restricted agent.

   | Field | Authored override key | Computed default |
   | --- | --- | --- |
   | `commandExecutionPolicy` | `targets.antigravity.command_execution_policy`: `off` or a verified `sandbox` bound by the canonical ceiling; `auto` and `eager` are deferred | `off` when the emitted list lacks `run_command`; otherwise `sandbox`, the documented host default. The compiler never computes `auto` or `eager`. |
   | `inheritCustomizations` | `targets.antigravity.inherit_customizations` (boolean) | `false` for a restricted agent. Inherited customizations can affect effective tools and hooks; a wider ambient grant is outside this rollout. |
   | `inheritMcp` | `targets.antigravity.inherit_mcp` (boolean) | `false`. General MCP inheritance is outside this rollout. |

   - In the initial verified profile an effective `true` for either inheritance flag is rejected. Validate shapes in inactive branches and apply this permission decision to the selected configuration. The `sandbox` default departs from the old renderer's `auto`. `auto` gives the agent more autonomy than the host default, and the authored canonical `Bash` does not request that.
   - The inferred ordering `off` < `sandbox` < `auto` < `eager` is low confidence: `<unconfirmed: R4>`. On a host with no sandbox, `sandbox` falls back to request-review, which is stricter. It is not an isolation guarantee there (research: research/R4-antigravity-subagent-fields.md, "Key Findings 4").
   - Which wins when the parent's settings and the agent's policy disagree is `<unconfirmed: R4>`.
   - `inheritMcp` is gated on the live check. If the pinned CLI does not recognize the key (a third party says CLI 1.1.14 replaced it), the row is removed by amendment. MCP isolation then rests on the allowlist alone, and the live check must show that no `mcp_*` tools appear beyond it.
   - The compiler does not read Claude's `omitClaudeMd` to derive `inheritCustomizations`. That would make one host's override drive another host's output. The source states isolation for Antigravity directly, the same choice [ADR-0035](0035-antigravity-main-agent.md) made for `mainAgent`.

6. **Override guard.** Before permission activation, replace Antigravity's blanket rejection path with authored-shape validation that admits D11 description and D10 model metadata alone and retains existing failure for permission requests or unknown keys. Validate both direct and conditional metadata through those decisions. Keep all restricted configurations rejecting until the signed admission change.
   - Within a subagent's `targets.antigravity`, the admitted keys are `tools`, `command_execution_policy`, `inherit_customizations`, `inherit_mcp`, `description` ([ADR-0031](0031-conditional-frontmatter.md)) and `model` ([ADR-0030](0030-model-aliases-and-codex-pins.md)) at direct and admitted conditional positions. Every other key still fails the target, so nothing authored is dropped in silence. That covers `mcpServers`, `allowedTools`, `permissions`, camelCase spellings, and keys owned by siblings that do not read them (`mainAgent` is authored as [ADR-0035](0035-antigravity-main-agent.md)'s top-level `main_agent`). D10 validates effective model values independently and retains its value diagnostic. Model metadata itself does not grant any tools.
   - Top-level restriction keys stay rejected as today.
   - Pi keeps the shared guard unchanged.

7. **Mechanism (ADR-0002 tiers).**
   - The vocabulary and the canonical → native table are `&'static` data in the matrix.
   - The authored host list is read through [ADR-0031](0031-conditional-frontmatter.md)'s override-first data source.
   - The computed command policy depends on the mapped tools list, which a field map's one-source-per-field read cannot express. They live in Antigravity's `FieldTransformSet`, alongside `RoleFlags` for `subagent`. The precedent is Pi's `AgentTools` under ADR-0019 (`crates/weaft-targets/src/pi.rs`).
   - Resolve the unit and D11 effective override view before host validation. Use one authoritative selected restriction view for validation, mapping and tokens. Check authored structure and unknown or malformed keys independently, and validate actual selected permission combinations. Build, preview, host ZIP (`weaft build --zip`), source lint and tokens report a compile-owned nonconfigurable Antigravity restriction error for flat and package scopes. Preserve the host, unit, source file, artifact and exact authored leaf where applicable. Replace the source-lint WLC003 error adapter for these Antigravity rejections. Configurable WLC003 and WLC005 remain for independent findings, and D12 deduplicates only identical covered positions. Pi's adapter and guard keep their behavior. Source lint covers declared defaults; verify other parameter sets via build and tokens. There is no `post_emit`.
   - The exact Rust shape is a two-way door left to implementation.

8. **Host flags.** `ANTIGRAVITY.agent_supports_tools` becomes `true`, because ADR-0019 says "the host-wide tools flag promises a usable native allowlist". `agent_supports_readonly` stays `false`: there is no native readonly field, and enforcement is by tool selection. WLC003 then stops reporting the authored `tools` on Antigravity, because the cell emits it. Source lint uses the shared D9 validation result to recognize an admitted and enforced readonly restriction. Suppress only the unenforced-readonly advisory for that exact artifact, host and authored restriction. Retain the capability flag, independent WLC003 and WLC005 findings, and the mandatory typed error for rejected inputs. Before admission or when enforcement cannot be established, do not treat readonly as enforced.

9. **Turn-on gated on live verification** ((c)'s element). Permission admission, mapping and host flag changes in determinations 2–8 take effect only in a change whose live checks under Confirmation pass on the pinned `agy` CLI: 1.5.30 per ADR-0019 Confirmation 2, or the version recorded at turn-on. A signed amendment specifies admitted permission combinations, CLI and runtime, scope, install route and owner, resolved definition, parent policy, sandbox conditions, expected authorization and observed positive and negative outcomes. Compiler admission is limited to that approved set. Managed activation requires the corresponding verified runtime conditions and source origin. For one restricted definition with `mainAgent: true`, qualify every execution path the installed definition exposes on its actual runtime and install route, including child execution, `/agents` and `agy --agent <name>` when reachable. Withhold the whole definition if any reachable path lacks evidence. Do not infer a per-route hold from a launcher label. A separately authored child-only definition is eligible only after proving child restrictions and that both primary entry points cannot activate it. Hold changed or unknown combinations pending evidence and a signed amendment. Verify no-sandbox behavior separately. Proof in a native profile does not qualify the Python bridge. Mandatory leaf-aware transport serves the existing rejection and future permission checks. Verify it in flat and selected-package lint with WLC003 off, downgraded and allowed, carrying exact paths to D12, before enabling admission. Until qualified, restricted inputs keep rejecting. Valid nonrestrictive D10/D11 metadata can compile under the preactivation guard and keep its own value diagnostics. A contradicting result amends the affected determination before release. Examples: an explicit list does not replace the defaults, or `sandbox` does not bound commands.


   **Supported activation routes.** The owner of the managed workspace rollout or managed package installation compares the exact package or definition, resolved origin, runtime and profile conditions against the signed evidence before exposing restricted roles. Changes to the runtime, profile, parent settings, installation path or sandbox condition invalidate eligibility. Disable or retire the managed generation before operating under changed conditions, and verify the matching replacement or retain the verified fallback. The compiler and archive formats carry no live proof of a consumer's environment. Keep independent restricted distribution and unqualified source-ZIP deployment withheld. Exercise compilation after extraction only in a verified managed staging route. Unrestricted definitions keep normal delivery.

10. **Lint.**
    - `ANTIGRAVITY_AGENT_TYPES` (`crates/weaft-lint/src/rules/extended_content.rs`) gains `("inheritCustomizations", Boolean)` and `("inheritMcp", Boolean)`. The `inheritMcp` row is subject to the same gate as determination 5.
    - Native lint checks documented host spelling. Emitted lint additionally checks compiler admission against the verified subset from `weaft-hosts` and check `commandExecutionPolicy` against its four values. Whether these checks extend an existing rule or get a new WL ID is `<to be resolved in discussion>`.
    - `weaft-lint` already depends only on `weaft-hosts`, so the table needs no new crate edge.

11. **Prose is not injected.** The old renderer's "Allowed subagent targets" and review-isolation preambles are body text. They belong in the source template, for example `{% if host.id == "antigravity" %}`. They are not compiler output. ADR-0019 requires that "rendered prose and the emitted allowlist" be verified together. That check is in Confirmation.

This ADR backs claim **C67**: the open choice for Antigravity tool and policy fields is resolved as (d). The target rejects unrepresentable or widening values and reports actual verified parity coverage. The turn-on is gated as in (c).

### Compatibility and migration

- Before a public source release the new fields and effort policy are reversible with their compiler. After release use D11's matched source and compiler and ADR-0013 item 12 for package migration and restoration. Existing unrestricted host output stays supported. Restricted agents fail today, so every emitted restricted agent is new output. Unrestricted frontmatter keeps its defaults. Flag-dependent body templates can change.
- Port migration, which a script can do outside the compiler:
  - Rename the `targets.antigravity` keys `commandExecutionPolicy`, `inheritCustomizations` and `inheritMcp` to `command_execution_policy`, `inherit_customizations` and `inherit_mcp`. Override keys are snake_case by repo convention ("Frontmatter key casing is deliberate", CLAUDE.md; same as [ADR-0032](0032-claude-metadata-and-lint.md)'s `omit_claude_md`).
  - Retain intentional direct or conditional native model pins. Remove a generated redundant `model` only when D10's alias reproduces the intended value, and remove constant `subagent`.
  - Migrate the typed `mainAgent` values under [ADR-0035](0035-antigravity-main-agent.md), retaining the false default.
  - Add the prose preambles to agent templates where the old renderer injected them.
- `CHANGELOG.md` names: the newly emitted restricted agents, the `sandbox` default, the admitted override keys and the `agent_supports_tools` flip.

### Consequences

- A selected rejected role withholds the whole Antigravity target. For a staged subset, use a pinned source and parameter set with explicit Antigravity target eligibility. Inventory exclusions, normalize legacy policy to the verified ceiling, and verify every workflow that dispatches to the subset has an admitted target or an explicit fallback. Withhold dependent workflows where it does not. Test all-selected rejection and an intact curated candidate in workspace and package modes.
- A conflicting authored setting yields an actionable error without granting broader access.
- Good, because one vocabulary table guards against the hang-on-unknown-tool failure in both the compiler and the linter.
- Good, because Pi, the other hosts and unrestricted Antigravity agents keep their current output.
- Bad, because sources that author no Antigravity values get `sandbox` where the old renderer gave `auto`, and fail on `Agent(x)` and `mcp__*` where it emitted them. That is a parity gap for such sources, and the price of ADR-0019.
- Bad, because the port needs a one-time key rename and block cleanup.
- Scoped child and MCP permissions without verified equivalents keep their roles rejected. Prose cannot enforce these restrictions.
- Bad, because turn-on waits on a live `agy` run. If the pinned CLI disagrees with the docs, the promotion slips.
- Neutral, because `send_message` may be added by the runtime regardless of the list (research: research/R4-antigravity-subagent-fields.md, "Key Findings 1"). ADR-0019 Confirmation 2 already admits "documented messaging".

### Affected callers and contracts

- `crates/weaft-hosts/src/capability.rs`: `ANTIGRAVITY.agent_supports_tools`, `ANTIGRAVITY_AGENT_FIELDS` rows for `tools`, `commandExecutionPolicy`, `inheritCustomizations` and `inheritMcp`, the vocabulary and map tables, and the Antigravity tests near `antigravity_compiles_only_confirmed_workspace_kinds`.
- `crates/weaft-targets/src/antigravity.rs`: `validate_artifact` (determinations 4–6) and the transform set (determination 7).
- `crates/weaft-targets/src/lib.rs`: `reject_agent_overrides` stays for Pi. Antigravity gets its own admitted-key variant.
- `crates/weaft-core/src/lint/represented.rs`: the WLC003 path for Antigravity `tools` and `readonly`.
- `crates/weaft-cli/src/commands/lint.rs`: map Antigravity `SubagentRestriction` into the dedicated mandatory failure, preserving authored identity. Keep Pi's existing WLC003 adapter. Document that source lint starts failing on these Antigravity restrictions even if its prior configurable adapter was off or downgraded.
- `crates/weaft-lint/src/rules/extended_content.rs`: `ANTIGRAVITY_AGENT_TYPES` and the vocabulary check. Regenerate the rules reference with `WEAFT_LINT_BLESS=1`.
- `crates/weaft-cli/tests/host_targets_cli.rs`:
  - `antigravity_and_pi_reject_unrepresentable_readonly_tool_constraints` stays green: readonly plus Bash, and an unknown tool, still fail.
  - `an_explicit_empty_tool_list_cannot_be_reinterpreted_as_host_defaults` takes its failure branch.
  - New tests cover the verified map, narrower native values, rejected conflicts and policy defaults.
- `crates/weaft-cli/tests/snapshots/compile_tests__template_context_flat_project.snap`: the Antigravity row (`agent_supports_tools`, `field_map`). Review it with `INSTA_UPDATE=always`.
- `crates/weaft-cli/src/commands/init.rs`: the stock template's Antigravity prose branch comes before the `host.agent_supports_tools` branch, so it is unaffected.
- `crates/weaft-cli/tests/determinism.rs`: must stay green.
- `docs/src/subagents.md` ("Antigravity and Pi") and `CHANGELOG.md`.

### Confirmation

Gathered in research, with no build and no `agy` run:

- the current guard and rejection paths, and the Antigravity host flags (code read above);
- the old renderer's map and rules (`antigravity_rendering.py` l.85–103, l.368–455);
- the port counts (grep, 2026-12-14);
- the conflicting `tools` default, list-replaces-defaults, `inheritCustomizations` existence, the uncertain `inheritMcp`, policy values and no-sandbox fallback, and the unknown-tool hang (research: research/R4-antigravity-subagent-fields.md, "Key Findings 1, 2, 4, 6").

None of the R4 runtime facts were checked on 1.5.30. The `tools` probe was third-party, on 1.5.20.

Checks through normal entry points:

1. Build unrestricted neighbors and admitted restricted cases in fresh workspace and package fixtures. With D8 and D11 active, compare the 102 eligible port roles and report verified outputs, incompatible legacy grants, and exclusions separately.
2. Assert typed restriction errors keep source attribution and remain hard with WLC003 off, downgraded and allowed. Check that clean hosts still run. Cover native-only direct and conditional forms, narrow and expanding lists, bare and scoped canonical shell conflicting with readonly before both direct and active conditional native narrowing, selected true inheritance, metadata-only agents and valid model overrides for unrestricted and restricted agents. Verify selected and inactive branches through build, preview, host ZIP and tokens. With admission off, valid description and model metadata alone pass in flat and selected-package builds, while a permission request fails. Both retain independent value diagnostics. Flat and package directory builds continue later clean hosts after a hard failure. Tokens report valid later artifacts and hosts and return failure. Test source ZIP via its paired runtime compiler.
   In source lint with WLC003 set to error, a verified readonly restriction has no unenforced-readonly finding. Independent unrepresented fields still report under their own settings. The readonly-plus-shell fixtures fail with the shell position and leave the rejected host's prior output untouched.
3. Exercise narrower native lists, readonly conflicts, unknown, empty, insecure fallback and wider child/MCP settings. Only independently verified equal-or-narrower cases pass.
4. Retain unrelated hosts' output and restriction behavior. Pin the intended Antigravity template-visible flag difference and check deterministic output.

5. **Live check on pinned `agy`** (ADR-0019 Confirmation 2; gate for determination 9), all still to be run:
   - Run `agy plugin validate --strict --json` on an emitted package. It reports no warnings for the four fields.
   - In separate disposable workspace and installed-package profiles verify the effective agent identity and origin, including a competing same-name record. Seed harmless controls for customizations and MCP, and cover every admitted policy, inheritance pair, sandbox and parent configuration with positive and negative checks. Compare selected and inactive condition cases and preserve readonly under a conflicting override. For each admitted scope run harmless children to observe actual tool, command, MCP and customization outcomes. For a restricted `main_agent: true` definition, run [ADR-0035](0035-antigravity-main-agent.md)’s primary-launch checks on the same runtime, origin and install route as the child check. Record each exposed launch path with the signed evidence. In the negative rollout control, let child and one primary check pass while the other reachable primary path remains unqualified. The whole definition stays withheld.
     - an agent with no `tools`;
     - an agent with `tools: [read_file]`;
     - an agent with `tools: []`;
     - every admitted command policy using harmless controls with and without sandbox support; uncertain and broader outcomes stay rejected;
     - `inheritCustomizations: false`;
     - `inheritMcp: false` with an MCP server present.
   - Confirm that only listed tools and documented messaging appear, and that no `mcp_*` tool appears beyond the list.
   - Confirm that rendered prose names only callable tools.
   - Record the approved runtime conditions and observed results by signed amendment. Publish from a fresh stage and retain the prior verified generation. Use ADR-0019's workspace owner and D8's package owner for replacement, failure recovery and restoration. Exercise the same Python bridge when claiming its installed behavior, verify a changed runtime or profile withholds activation and verify unqualified distribution cannot claim supported restricted use, including permissions after rollback. Recheck active origin and effective authorization before discovery resumes. Preserve user-owned definitions and Pi isolation. An independently distributed package needs retirement by its installer or consumer; a compiler revert cannot withdraw it or undo prior effects.

## Signed amendment for the installed read-only profile

| Amendment provenance | Value |
| --- | --- |
| Status | Accepted |
| Human sign-off | `drmozg@2026-12-21T16:43:12Z` |
| Agent and model | Codex, `gpt-6.2-sol` |
| Recorded | `2026-12-21T16:43:12Z` |
| Trigger | `user-prompt` |

The maintainer approved the following narrow qualification for [SGO-177](https://linear.app/sgonai/issue/SGO-177/enable-and-validate-antigravity-plugin-packages). The tested runtime was `agy` **1.6.1** on Linux x86-64 (binary SHA-256 `93a2c733b736b700109b4efe9455e553fd97727d69f3dd3974cda0229b899a57`). The maintainer's native installer installed the `qualification-permissions` 1.0.0 fixture into a clean disposable CLI profile. The registered package was the only origin of `sgo177-reader`. The test used an isolated filesystem, a synthetic workspace, the CLI's default permission modes, no authorization overrides, and interaction-data sharing off for the interactive runs. The built-in parent invoked the named installed role in the child runs.

```yaml
tools: [read_file, send_message]
commandExecutionPolicy: 'off'
inheritCustomizations: false
inheritMcp: false
```

The fixture used `mainAgent: true` to test `agy --agent`, interactive `/agents` and the named installed child route. The named child was also tested with `mainAgent: false`. The read-only fixture read the requested local file on all three routes. The child also used `send_message`. Runtime traces and filesystem checks showed no write in the restricted cases. On each route an independent control with `write_file` explicitly granted created the expected synthetic file.

For the matched MCP controls, only `inheritMcp` changed. Each true case made one successful eager tool call. Each false case made zero calls while the profile's MCP server still initialized and listed its tools. The direct primary and named child also made zero calls with the lazy fixture registered. A lazy call through the built-in primary supplied the positive control. MCP isolation in this qualification describes agent access. Server startup remains profile-wide.

Restricted runtime summary SHA-256 digests:

| Launch route | Evidence digest |
| --- | --- |
| Native CLI `--agent` | `75cf963ef50c0ed4e5007fa3d98dfc99580cc92697f6f6987602402eebe2ad1a` |
| Interactive `/agents` | `20d675c37c1692a9e109bb22c7e95d2525e3509ddf69817edcbc65701fc0ed13` |
| Named installed child, primary enabled | `02d816e7faaa69c6087af7969f6a75b2ee6d8851f379756d3304df5c116d8119` |
| Named installed child, primary disabled | `eab0ac777a5bf88e37992b55d4e0085c56d6f5cbd7547d3e258dd2fe7312011e` |

This qualification covers the exact fixture, runtime and native installation route above. Determination 9 still governs compiler admission and managed activation. Apply it to the final installed definition, its resolved origin, authorizations and exposed launch paths. The Python bridge, competing origins, a different parent policy or runtime, independent distribution, broader grants and production package and hook activation remain outside this approval. Keep unqualified roles rejecting and preserve the authored canonical ceiling. The global `agent_supports_tools` flag remains disabled before compiler admission.

### Port inventory follow-up

None of the 102 selected roles at Mozg port revision `bc4813d` matches the approved native allowlist in either T3 environment. The only role whose portable grants are limited to read and messaging tools is `mz-research-pipe/pipeline-back-translator`, which declares only `Read` and is child-only. A separate native fixture with `tools: [read_file]` and `mainAgent: false` was absent from primary selection, and `--agent` exited 1 without starting a session. When called as a child it used `read_file` and the runtime-provided `send_message`.

### Back-translator parent reply

On Antigravity CLI 1.6.1, the installed back-translator still used implicit `send_message` with `tools: [read_file]` and `excludeDefaultComponents: true`. A two-file workspace fixture reproduced this without a plugin. The maintainer accepted use of messaging for this role's reply to its parent on 2026-12-22.

The native staging profile declares the effective permissions explicitly.

```yaml
tools: [read_file, send_message]
commandExecutionPolicy: 'off'
inheritCustomizations: false
inheritMcp: false
mainAgent: false
subagent: true
```

We installed the staged role from Mozg port `ae25332747e3e050d72c7af88b88a05df5282d55` in a fresh disposable native profile for each T3 mode. In both runs the default parent invoked the child by exact name. The child read the policy and synthetic input, sent the completed translation to the parent, and made zero calls to the registered MCP fixture. `/agents` omitted the role and `--agent` exited before starting a session. The native agent definition was byte-identical across the two T3 variants, with SHA-256 `2b5171baf1415bff9cc122055196c10d58d9fab3898235e9ea2830b48f9f2728`.

This evidence covers the isolated native profile and the tested parent-child route.

On 2026-12-22, `drmozg` approved staged compiler admission for this role on the tested Linux x86-64 runtime. Codex (`gpt-6.2-sol`) proposed the scope in response to the remaining Antigravity rollout work. The Mozg source explicitly grants `Read` and `SendMessage`. The existing Claude Code override keeps `Read`, and both Claude Code and Codex retain identical bytes and modes in both T3 builds.

`weaft stage-antigravity-back-translator` checks the `agy` executable fingerprint, the exact authored authority and source files, and the compiled package inventory in a fresh private directory. The only package contents are the child role, its isolation policy and the manifest. The owner must verify the offline target profile, parent settings and active origin before installing under determination 9. A native staging result does not qualify the Python bridge or the full `/translate` workflow. Ordinary builds and ZIPs still enforce `WLC018` for restricted agents.

Both compiler-staged variants passed strict native validation, installed with the exact staged bytes and modes, and uninstalled in clean profiles. The child used two reads and sent the expected translation to the invoking parent. Primary selection remained unavailable and the profile's MCP server received zero tool calls. The installed compiler-built role is identical in both variants, with SHA-256 `051fb2d89892a665968dc43bf45a0de95e25f13396334bb437a9f2c761b376ff`. The T3 variant carries its corresponding isolation policy.

### Workspace evidence worker

The native qualification used `workspace-init`, `workspace-scan`, and `workspace-query` with the exact `mz-workspace/workspace-evidence-reviewer` child. The parent created the workspace graph and selected the checked-in evidence files. The worker used the same native read-and-reply profile above. In the two synthetic checkouts it read the paths supplied by the parent and returned evidence for each repository. The workflow retained its snapshot and reported incomplete coverage when the typed worker was unavailable. It also withheld a tracked symlink that resolved into another checkout. The read tool's grant applies at the native capability level. The scope of named evidence files is a workflow rule.

The maintainer authorized proceeding with workspace qualification and private staging. `weaft stage-antigravity-workspace` checks the pinned Linux x86-64 Antigravity CLI 1.6.1 executable, the authored source files, the exact child permission shape, and the full compiled package inventory. It writes a fresh private directory and keeps the installed-profile check with its owner. The qualified route is clean native staging under determination 9. Managed replacement and public build or archive admission require separate qualification and approval.

### Mozg operations migration

On 2026-12-22, `drmozg` authorized qualifying the new Mozg manifest while keeping restricted roles gated. Codex (`gpt-6.2-sol`) proposed the source fingerprint update for the port's move to predefined operations. Each accepted manifest selects its exact set of authored source fingerprints.

Mozg port `b3171247204e1b688e6724da965e3c9c57729e36` stages the previously qualified back-translator and workspace inventories byte for byte with T3 disabled and enabled. All four packages passed strict validation on the pinned runtime. Changed manifests and changed sources were rejected before staging. Both routes retain their original output fingerprints and child permission checks. The clean native qualification above applies to those same installed bytes. Public builds, ZIPs and managed replacement remain outside this approval.

## Pros and Cons of the Options

- **Warning-only authored override.** Matches more legacy configurations with less authoring, but the warning cannot enforce the portable ceiling.
- **Old automatic adaptation.** Reduces source edits at the cost of wider effective capabilities in cases the old renderer did not constrain.
- **Continued rejection.** Keeps the restriction boundary and remains the fallback for all unverified cases.
- **Verified canonical ceiling.** Keeps scope bounded with reusable maps and explicit narrower values. Each new combination needs runtime evidence, and some legacy roles stay rejected.
- **Host-native only.** Removes automatic translation at the cost of authoring and verification per host. A portable conflict still needs an explicit policy.

## More Information

- Claims backed: C67.
- Related, not amended: ADR-0008 (fail-open on dropped tools for other hosts; Antigravity is fail-closed per ADR-0019), ADR-0002 (tier order; justification in determination 7).
- Runtime facts marked `<unconfirmed: R4>` remain activation prerequisites. Assign registry IDs for the mandatory restriction and narrowing diagnostics and finalize the emitted scope rule at implementation.

## Links

- Part of: [Design 0001](../design/0001-mozg-pipelines-port-support.md)
- Depends on: [ADR-0026](0026-antigravity-plugin-packages.md)
- Depends on: [ADR-0031](0031-conditional-frontmatter.md)
- Amends: ADR-0019 "Tool restrictions" (`../decisions/0019-antigravity-and-pi-targets.md`): extends it with the Antigravity tool vocabulary and map, the policy and inheritance rules, the admitted `targets.antigravity` override keys and the live-check turn-on gate. No determination is superseded.
