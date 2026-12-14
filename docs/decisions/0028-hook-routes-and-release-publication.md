---
status: "accepted"
date: 2026-12-14
deciders: drmozg
consulted: gov-program critic panel
informed: weaft maintainers
---

# Hook event moves: identity-only host maps, per-handler `targets.<host>` overrides, a diagnostic for every move and drop

<!-- mz-gov:agdr start -->
agdr_id: agdr-0028
timestamp: 2026-12-14T07:20:15Z
agent: gov-artifact-writer
model: gpt-6.2-sol
trigger: user-prompt
status: accepted
human_signoff: drmozg@2026-12-14T11:01:39Z
<!-- mz-gov:agdr end -->

## Context and Problem Statement

[ADR-0027](0027-structured-hooks.md) compiles one Claude-shaped `hooks/hooks.json` per plugin through a host-global `HookDialect`. Its `event_map` holds name-identity rows only, and it leaves three things to this ADR: which events move to a differently named event, what happens to a source event with no row, and the diagnostic for a moved or dropped event ([ADR-0027](0027-structured-hooks.md) determination 4, "Ownership split").

The old renderers selected event moves by package and source event. `inventory.py` hard-codes the tables by package name (read this run, `claude-mozg-pipelines/src/mozg_pipelines/inventory.py`):

| Function | Package | Source event (group) | Host | Target |
| --- | --- | --- | --- | --- |
| `_hook_event_mappings` | mz-memory | `PostToolUse` (`AskUserQuestion`) | Codex | `UserPromptSubmit`, matcher removed |
| `_antigravity_hook_event_mappings` | mz-memory | `PostToolUse` (`AskUserQuestion`) | Antigravity | `PreInvocation` |
| same | mz-memory | `UserPromptSubmit` | Antigravity | `PreInvocation` |
| same | mz-memory | `SessionEnd` | Antigravity | `Stop` |
| same | mz-handoff | `Stop` | Antigravity | `None` (dropped) |

Every other package gets an empty table. A move must also appear in an allow-list: `_SUPPORTED_HOOK_EVENT_MOVES` in `rendering.py`, `_SUPPORTED_ANTIGRAVITY_HOOK_MOVES` in `antigravity_rendering.py`. Any other unmapped or unsupported event is a hard `RenderError`, and the `None` drop is logged at `info` level only (research: research.md, "Code: G2 Structured hooks" (b); code read this run). mz-knowledge's `PostToolUse(Write|Edit)` does not move. It only gets a matcher rewrite. So a pure per-host event map cannot reproduce the baseline (research: research.md, "Code: G2" (c)).

The research found no prior art for per-package moves. rulesync's per-tool, per-event override block replaces the shared handlers for that event across the whole project. Gemini's `SubagentStop → AfterAgent` fold is host-global. Gemini also passes unmapped events through silently, which is the anti-pattern honest diagnostics forbid (research: research/R3-hook-translation-prior-art.md, "Key Findings 1", "Key Findings 4", "What this means for D6 and D7").

How are event moves that differ per package, and not just per host, expressed, and what is reported?

### Which moves follow from host semantics

R3 suspected that the mz-handoff `Stop` drop has to do with script output, not a missing event. The table below checks every move against the hosts' documented events and the scripts involved:

| Move | Host fact (global) | Why the move itself is per package |
| --- | --- | --- |
| Codex: mz-memory `PostToolUse(AskUserQuestion)` → `UserPromptSubmit` | Codex's documented hookable tools include `Bash`, `apply_patch`, MCP tools and `spawn_agent`. Hosted tools are not hookable, and no question tool is listed (research: research.md, "Api: Codex" 4). Whether Codex has a hookable question tool at all is `<unconfirmed: research.md "Api: Codex" 4>`. If it has none, the group can never fire on Codex. | The move changes what is captured. `journal-capture.sh` journals question and answer pairs from `tool_input`/`tool_response`. The Codex replacement (`_CODEX_USER_PROMPT_JOURNAL`, a [ADR-0024](0024-per-host-script-variants.md) variant) journals **every** user prompt from `.prompt`. That is the plugin's substitute behavior, not an equivalent event. |
| Antigravity: mz-memory `PostToolUse(AskUserQuestion)` → `PreInvocation` | Antigravity **has** `ask_question` and `PostToolUse` (research: research.md, "Api: Antigravity" 2, 4). [ADR-0027](0027-structured-hooks.md)'s `matcher_map` already translates `AskUserQuestion` → `ask_question`, which yields a candidate `PostToolUse(ask_question)` identity route. | The documented names establish a candidate identity translation, and the old renderer chose a different one. Whether Antigravity's `PostToolUse` payload for `ask_question` carries the answer is `<unconfirmed: research.md "Api: Antigravity" 2>`, which is a plausible reason for that choice. |
| Antigravity: mz-memory `UserPromptSubmit` → `PreInvocation` | Antigravity has no `UserPromptSubmit`. `PreInvocation` is the nearest event, and it fires before **every** model call with `invocationNum` on stdin (research: research.md, "Api: Antigravity" 2). | The firing frequency changes, from once per prompt to once per model call. It only works with a script that gates on `invocationNum == 0` and reads `.lastUserInput`, which is a [ADR-0024](0024-per-host-script-variants.md) variant (`memory-prompt-inject.sh` is on the old renderer's Antigravity patch list). |
| Antigravity: mz-memory `SessionEnd` → `Stop` | Antigravity has no `SessionEnd`. `Stop` is the nearest end-of-work event (same section). | The firing frequency changes, from once per session to every agent stop (`<unconfirmed: research.md "Api: Antigravity" 2>` for Antigravity's exact `Stop` cadence). `memory-capture.sh` is on the old renderer's Antigravity patch list. |
| Antigravity: mz-handoff `Stop` → dropped | Antigravity **has** `Stop`, and rulesync maps `stop → Stop` (research: research/R3-hook-translation-prior-art.md, "Key Findings 1"). | The script, not the event, is Claude-only. `handoff-stop.sh` reads `stop_hook_active`, `agent_id` and `transcript_path`, counts Claude `compact_boundary` lines in the transcript, and prints `{decision: "block", reason}`. Antigravity's `Stop` takes `decision: "continue"` (research: research.md, "Api: Antigravity" 2). The old renderer patched `handoff-session.sh`, `handoff-facts.sh` and `lib/handoff.sh` but not `handoff-stop.sh` ([ADR-0024](0024-per-host-script-variants.md), Context). It dropped the handler instead. |

R3's suspicion holds for the cause: the drop is about the script's input/output contract. It does not hold for the fix. A [ADR-0024](0024-per-host-script-variants.md) variant could only replace the script, for example with a host-valid Stop response that lets the execution loop terminate. The hook would still fire on every stop, so installed behavior would differ from the baseline, which has no `Stop` hook. Parity needs the handler removed from the Antigravity `hooks.json`, and that is this ADR's mechanism.

Conclusion: three of the five moves start from a host-global fact (an event or tool the host lacks). None of the five is a rename that keeps meaning. Each one changes what fires, when, or with what payload, and each one is paired with a per-package script decision. The host knows the nearest event. Only the author knows whether their script can live there.

## Decision Drivers

- **Parity** (brief priority 1): all five moves above, and no others. mz-knowledge and every handler without a move must compile as [ADR-0027](0027-structured-hooks.md) specifies.
- **Matrix as data** (brief priority 2, ADR-0002 `../decisions/0002-field-mapping-escape-hatch-tiers.md`): host facts go in `HookDialect` data, and nothing package-specific goes into the matrix or into code.
- **Honest diagnostics** (G6, C97): every moved or dropped event is named, with plugin, event and host. Nothing is passed through silently, and no handler is put on an event with a different meaning without the author knowing.
- **One place to read a hook's behavior**: an author or reviewer should see a handler's per-host route next to the handler.
- **Determinism and Codex trust** (M7, G33): routes are a pure function of the source and the dialect. Codex re-reviews hooks when the hash changes, so output has to be stable.
- **Source-format cost**: new `plugin.yaml` keys are one-way (G32, ADR-0012 item 6, `../decisions/0012-plugin-collections.md`). [ADR-0027](0027-structured-hooks.md)'s source stays a Claude-shaped file.

## Considered Options

- **(a) Host-global maps plus a per-handler `targets.<host>` override** in `hooks/hooks.json`.
- **(d) Hook-local companion.** Keep native Claude JSON and store route metadata next to it, with event, exact matcher and handler identity selectors.
- **(0) No new weaft hook output.** Keep the separate legacy renderer.
- **(b) Host-global maps only.** Every move is a matrix row, and an event with no row drops with a warning.
- **(c) Per-package mapping tables in `plugin.yaml`**, keyed by event (the old renderer's model), or by event and matcher.

| Criterion | (a) per-handler override | (b) global maps only | (c) `plugin.yaml` tables |
| --- | --- | --- | --- |
| Port moves reproduced | 5 of 5 | 2 of 5 as global rows (Antigravity `UserPromptSubmit`, `SessionEnd`). Codex `AskUserQuestion` only via a matcher-keyed row that encodes one plugin's semantics. Antigravity `AskUserQuestion` conflicts with the native `ask_question` row. The handoff `Stop` drop is impossible without dropping `Stop` for every plugin. | 5 of 5 |
| Granularity | handler (a group's matcher is carried along) | host | package and event (event + matcher in the variant) |
| Where the route is read | next to the handler | the matrix | a second file |
| New source surface | one reserved handler key, `targets`, in `hooks.json` | none | a new `plugin.yaml` key (one-way, sign-off under ADR-0012 item 6) |
| Global semantic changes | none: the matrix only renames | every plugin's handler moves onto a different-meaning event | none |
| `claude plugin validate` on the raw source | may warn on `targets` `<unconfirmed: research.md "Api: Claude Code" 1.4>` | unchanged | unchanged |
| Prior art | none direct; nearest is rulesync's per-tool block (replaces, project-wide) | rulesync, Gemini, Cursor | old renderer only |

## Decision Outcome

Choose **(a)** with host-owned route eligibility. Inline metadata keeps the route next to the affected handler and supports the five baseline move and drop candidates without a manifest key. A hook-local companion preserves raw Claude validation and can express the same choices. It adds a discovery rule and requires stable identities for multiple handlers in a group, with selectors that can drift on rename or matcher edits. Its resolved routes still need the same validation. Validate the stripped Claude output. Global routes would change other packages. Manifest tables move executable details into a second schema. Keeping today's compiler avoids new execution behavior but leaves separate packaging and missing compiler checks.

Separately compare three admission policies. Allowing every documented event skips checks on matcher scope and execution phase. A split policy could require eligible pairs for plain moves while admitting complete native replacements on additional pairs after receiving-schema validation and package-specific review. That would reduce registry upkeep and let authors choose independent native behavior earlier, while shifting cross-event trigger and failure checks out of the compiler contract. Choose host-owned, action-specific eligible pairs for both moves and replacements. Add only pairs with a reviewed receiving contract. The registry never routes an author's handler automatically, and the producer separately qualifies the exact packaged script.

### Determinations

1. **Override syntax** (C55). A handler may declare one action at `targets.<host>`. `{"event": "<host event>"}` moves it while retaining all effective controls. `{"drop": true}` withdraws it explicitly. `{"replace": {"event": "<host event>", "matcher": "<native matcher>", "handler": {...}}}` replaces its contribution with one complete typed native command handler. A replacement may stay on the same event. It never implicitly retains the source matcher, command or handler fields. Omit the native matcher only for a verified unscoped route.

   For example, a Codex scoped-write candidate is `{"replace":{"event":"PostToolUse","matcher":"apply_patch","handler":{"type":"command","command":"\"${CLAUDE_PLUGIN_ROOT}\"/scripts/frontmatter-normalize.sh","timeout":30}}}`. The command resolves to the matching D4 script variant in the installed package. This example is a shape illustration. The compiler validates the declaration under the receiving event and applicable pair. Before publication, qualify the shipped script against D6's producer gate, including effective predicates, invocation count, timeout, failure and side effects.
2. **Validation phases.** The source loader validates registered host IDs and closed objects, even for excluded plugins. The host action object has exactly one member: string `event`, boolean `drop` equal to true, or object `replace`. A replacement contains exactly string `event`, object `handler` and optional string `matcher`. Reject unknown members, misplaced controls, duplicates and nested compiler route metadata at source load. Validate the native command handler with the receiving host's supported field rules during host admission. A matcher that matches all tools counts as unscoped under the receiving event's grammar. A well-formed route to a Drop cell yields an unread finding without assuming that host has an event registry. For a selected emitting host, validate the event, pair, action, receiving matcher domain and all native fields. Use D6's hard host-local error for an unverified route. Strip compiler metadata on every host, including Claude.
3. **Routing and controls.** Resolve the explicit host action first, then verified identity. If neither resolves, fail the target. Plain moves require equivalent trigger and matcher domains, timeout and failure behavior. Carrying a matcher across domains or moving to an unscoped event requires a complete admitted replacement, including a native matcher wherever required. A same-event move with unchanged controls is a no-op. Replacements receive the same D6 compiler declaration and path checks. Before publishing a protocol-changing route, the producer qualifies the exact shipped command and script under the receiving event as D6 specifies. Preserve declaration order without assuming execution order for concurrent handlers.
4. **Dialect data.** Store action-specific eligible source/destination pairs and matcher domains separately from D6's identity event lookup. Record required runtime evidence and advisory hints with eligibility. Keep both identity and an authored transition available when different handlers share a source event. Candidates include Codex PostToolUse to UserPromptSubmit, Antigravity PostToolUse and UserPromptSubmit to PreInvocation and SessionEnd to Stop. A same-event replacement must also qualify. A recognized event alone is insufficient. The Stop hint states its cadence is unverified. Registry data never selects a different event by default.
5. **Diagnostics** (C56). Compare a default-on configurable advisory with mandatory named route accounting. Suppressible delivery reduces noise for authors who already declared the change, but a lint `off` or allowance can hide a withdrawal from the build reader. Choose an always-delivered, non-failing route notice in build, host ZIP, preview and compiler lint. Give it a stable diagnostic code and name the plugin, source event and matcher, host and destination or withdrawal. Render it once through the command diagnostic channel independently of rule levels and allowances. Neither strict mode nor a configured error turns an admitted route notice into a failure. A missing or unverified route fails with D6's nonconfigurable host-local error and any qualified hint. Build, host ZIP, preview and lint use D6's output preservation and continuation behavior.
6. **D4 variants and rollout.** A D4 script guard can preserve verified effects while invoking the script on a broader event set. A D7 replacement needs review of this difference and sufficient event input. Keep scoped Antigravity SessionStart and mz-knowledge's conditional writes as negative fixtures until an equivalent, verified replacement or deliberate drop qualifies. Withhold the real host until every selected handler is resolved. Keep the mz-handoff Antigravity Stop explicit drop.
7. **Release and withdrawal.** The route grammar, diagnostics and default failure become public at first shipment. Retiring an admitted route or changing these authoring contracts after shipment requires a versioned source and installed-package migration. Deleting an override can restore identity; withdrawing an otherwise routable handler requires a declared drop or intentional deletion of the source handler. Restore matched routes, variants and compiler or the pinned D4 fallback. Use D6's contained directory writes, producer qualification and clean-profile Codex migration and D8's Antigravity owner checks. Verify prior and current origins, ordinary trust and absent withdrawn registrations. Follow ADR-0013 §12. Recover already modified user files separately through history or backup.

### Port source changes

The four legacy handler annotations express five intended changes. That inventory alone does not cover scoped SessionStart or conditional writes. Record each held handler along with the port's approved replacements and drop. Pair routes and scripts for default and T3. The port's `tools/build.sh` stages the two variants in separate fresh roots and records both build outcomes even if the first fails. Compare publishing each qualified host's default/T3 pair with publishing a synchronized port generation. Per-host promotion preserves separate marketplace roots and avoids delaying clean hosts, at the cost of users switching hosts between revisions from the same published variant. The port release exposes one shared source revision for every configured host and both variants. Choose synchronized promotion for that release. An independently successful compiler target is available for local use in staging. A held host in either variant retains the prior full published generation.

The release invocation uses a pinned compiler, source and complete configured host, package and marketplace-index inventory, with fixed default and T3 settings. It owns both staging destinations and rejects forwarding flags that could change release scope, output type, destination or the T3 parameter. Nonpublishing filtered or ZIP builds and one-variant commands remain available with caller-owned scratch destinations. Move published output to `dist/releases/<generation>/` with both variants and indexes under the same generation. Only the release wrapper updates the active generation selector. Readers resolve it once for the pair. Migrate installer, marketplace and README consumers from `dist/default` and `dist/t3` to the active release paths. Keep the old paths independent from published files, with no links into the release location. The README direct T3 command uses a scratch path. D4 parity and runtime qualification read the exact candidate staging roots through the nonpublishing build path. Verify the inventory and effective variant before exposing the completed pair together through one generation boundary. Apply the full [ADR-0027](0027-structured-hooks.md) determination 9 evidence contract to both members of the exact staged pair. Evidence reused from a nonpublishing build must still match that full contract for both release candidates, including the packaged command, selected script and helper bytes, receiving event, pinned runtime and installed origin. Nonmatching evidence holds the generation. Recovery retains or restores a complete generation. Do not publish by overwriting the default and T3 trees in place. The port maintainer owns restoring them after pinned force imports. Fixtures that lose an expected drop or script variant must fail the migration check.

### Consequences

- Port maintainers own the reviewed routes alongside the D4 script variants. Unverified routes can block host output until the author verifies an alternative.
- The emitted Claude file retains its native validator shape. Raw source has a reserved weaft key and may not validate directly in Claude.
- Compiler admission and installed behavior need separate evidence. Obtain D8 activation evidence and verify the host version and package origin.

### Affected code and records

- D6's parser validates the reserved route block. Its map stage resolves precedence, verifies native controls, strips the block and returns typed failures or route diagnostics.
- Add event and transition data to D6's dialect, with template-visible shape unchanged. Register rule metadata and regenerate the reference. Use D12's known versus unknown rule distinction for well-formed unread route positions, with hook-specific source attribution.
- The choice extends D6's route and diagnostic contracts. ADR-0002's data precedence and the closed plugin manifest stand.

### Confirmation

Evidence from source and docs covers the pinned renderer's route tables and scripts and the receiver event contracts. Antigravity PreInvocation runs per model call. A script gate controls effects on particular calls. [Antigravity hooks](https://antigravity.google/docs/hooks/), [Codex hooks](https://learn.chatgpt.com/docs/hooks)

- Verify explicit move, drop, same-event replacement and unchanged identity bytes. Move one handler among several sharing a matcher. Reject recognized but ineligible events, unsupported handler types, implicit scoped-to-flat carry and lost controls. Verify well-formed Drop-host moves and drops. Reject a misplaced `matcher` beside a plain `event`, extra action or replacement members, and nested compiler metadata in selected, excluded and Drop-host cases. Treat an explicit all-tools matcher as unscoped on an event that honors tool matchers. Reject a scoped-looking matcher on Codex UserPromptSubmit and test the qualified unscoped route with the matcher omitted. The source loader rejects closed-envelope violations; a well-formed `handler: {}` can reach host admission and fails on a selected receiver for its missing command. A missing `type` is permitted only when the receiving schema defaults it to command and a valid command is present. On Drop hosts a structurally valid payload is unread; malformed source still fails.
- Build admitted default and T3 fixtures and verify Claude equals source minus compiler metadata. Keep original Antigravity scoped SessionStart and unresolved mz-knowledge predicates as negative fixtures. Check effective fields, timeout and failure behavior, registrations, invocation counts, output and workspace effects on allowed, excluded, mixed and repeated paths.
- Check build, host ZIP, preview and compiler lint for one named notice for each admitted withdrawal with the route rule or category disabled and an allowance present. In compiler lint also verify strict and error-level settings cannot escalate a route notice. Separately check attempts to suppress a hard route failure. A later clean host proceeds. Existing files, index, ZIP and sidecar survive for the failed host and preview has no body.
- On pinned installed Codex in a clean profile, verify one active origin, ordinary approval, persistence and capture. Test prompt journaling separately from the legacy mz-memory `SessionEnd` command and its `memory-capture.sh` maintenance behavior. The retiring Codex hook dispatcher supplied `MZ_MEMORY_CURATOR_BACKEND=codex` and honored `MZ_MEMORY_COMPRESS=0`. The reviewed port-owned Codex command or D4 variant takes over this behavior. For the lifecycle route compare the maintenance-enabled default with both overrides unset and enough fixture state to trigger both workers, and opt-out with only `MZ_MEMORY_COMPRESS=0` set. Verify the Codex backend remains selected and no accidental Claude fallback occurs. Qualify the exact selected script or an explicit reviewed D4 adaptation for each event before publication. The lifecycle check observes compression and curation with maintenance enabled and observes neither with the documented opt-out.
- In the pinned Antigravity profile send two successive prompts in the same conversation, each with multiple model calls. On the initial valid call of each prompt, observe each expected journal write and prompt-injection response once. Record the common conversation ID, counters and both scripts’ effects. Treat `invocationNum == 0` as the legacy candidate gate. The semantics of its reset must be shown, and the route remains withheld if the pinned runtime and script cannot reliably distinguish the intended first call of each prompt. Assert later calls produce only a host-valid no-op, independent of how often the scripts launch. Later calls and missing, invalid or negative counters must exit zero with a JSON object containing no injection or termination instruction and cause neither hook failure nor workspace effects. This is an explicit correction if the pinned legacy fallback treated them as zero. Withhold the affected route if the pinned runtime cannot identify the intended call for both prompts. Verify Stop cadence and effects, and absence of the handoff Stop. Exercise the qualified D8 install owner.
- Rehearse withdrawal and restoration with matched script variants, normal trust, intact unrelated registrations and an all-dropped generation. Fail stale-output reuse and verify the no-hook manifest and sidecar. Force-import and reapply audited routes and variants for both port modes. A missing drop or script variant must fail the migration check. Exercise the documented build wrapper with an early held host, then with both variants successful. Verify both staging attempts occur, held-host failure preserves the previous pair and indexes, and only the complete checked release exposes a new generation. Exercise filtered hosts and plugins, ZIP, custom destination, one-variant and conflicting T3 flags. Run the former direct README command targeting `dist/t3` against the cutover layout. Its results cannot change the active generation, either variant or their indexes. Verify both legacy reader paths were migrated, and rehearse recovering the first cutover from complete legacy trees as well as a later generation. With the same script bytes but a changed command or pinned runtime, require the evidence reuse check to hold the complete release. Interrupt promotion and verify recovery exposes one complete pair, then restore the previous pair together.
- Verify byte and diagnostic determinism. Hookless existing collections keep their output.

## More Information

- C55 is backed by inline source routes and host-owned eligibility. C56 is backed by source-attributed diagnostics for moves, replacements and explicit drops.
- C54 records the legacy per-package and per-event choices. Script adaptation and Antigravity rollout remain with [ADR-0024](0024-per-host-script-variants.md) and [ADR-0026](0026-antigravity-plugin-packages.md).

## Links

- Part of: [Design 0001](../design/0001-mozg-pipelines-port-support.md)
- Depends on: [ADR-0027](0027-structured-hooks.md)
