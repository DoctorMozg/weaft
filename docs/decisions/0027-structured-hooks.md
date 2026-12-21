---
status: "accepted"
date: 2026-12-14
deciders: drmozg
consulted: gov-program critic panel
informed: weaft maintainers
---

# Structured plugin hooks: one Claude-shaped `hooks/hooks.json` per plugin, per-host hook dialects as matrix data

<!-- mz-gov:agdr start -->
agdr_id: agdr-0027
timestamp: 2026-12-14T07:20:57Z
agent: gov-artifact-writer
model: gpt-6.2-sol
trigger: user-prompt
status: accepted
human_signoff: drmozg@2026-12-14T11:01:39Z
<!-- mz-gov:agdr end -->

Amended by [ADR-0041](0041-conditional-artifacts.md), which extends `when` to whole Markdown artifacts and hook documents.

## Context and Problem Statement

weaft ships no hooks. `ArtifactKind::Hook` exists (folder `hooks/`, `crates/weaft-hosts/src/kind.rs`), but `parse.rs::markdown_paths` keeps only `*.md`, so the port's `plugins/<p>/hooks/hooks.json` files are invisible and draw no diagnostic. Any `hooks/*.md` becomes a Hook artifact that `compile.rs::render` turns into `""` and every host drops (WLC001), because every Hook cell is `drop_cell` in `crates/weaft-hosts/src/capability.rs`. `examples/support-toolkit/hooks/ticket-ready.md` exists only to show that drop (research: research.md, "Code: G2 Structured hooks" (a); `examples/README.md`).

The parity baseline ships hooks on three hosts, from one Claude-shaped source per plugin (research: research.md, "Code: G2" (b)). The port has three hook plugins: mz-memory (4 events), mz-knowledge (`PostToolUse` with `Write` and `Edit` groups, each carrying a Claude-only `if` field, plus `SessionStart`) and mz-handoff (`SessionStart`, `Stop` with `timeout: 10`). Every command has the form `"${CLAUDE_PLUGIN_ROOT}"/scripts/<x>.sh` (read this run). The three hosts differ in file shape, path, events, matcher tool names, handler fields, defaults and command-path base:

| | Claude Code | Codex | Antigravity |
| --- | --- | --- | --- |
| File | `hooks/hooks.json`, auto-loaded | `hooks/hooks.json` | root `hooks.json`; `hooks/hooks.json` is not loaded and warns |
| Shape | `{"description"?, "hooks": {Event: [{matcher?, hooks: [handler]}]}}` | same, `description` is metadata | `{<group name>: {Event: …}}`; `SessionStart`, `PreInvocation`, `PostInvocation`, `Stop` take a flat handler list, `PreToolUse`/`PostToolUse` take matcher groups |
| Handler types | `command`, `http`, `mcp_tool`, `prompt`, `agent` | `command`, `mcp_tool` (`prompt`/`agent` parsed, skipped) | `command` only |
| Root variable | `${CLAUDE_PLUGIN_ROOT}`, quoted in shell form | `PLUGIN_ROOT`, plus `CLAUDE_PLUGIN_ROOT` "for compatibility" | none in hooks; cwd is the plugin root, use `./` |
| Edit tools in matchers | `Edit`, `Write` | `apply_patch`; `Edit`/`Write` accepted as aliases | `edit_file`, `write_file` |

Sources: research.md, "Api: Claude Code" 1.1–1.6, "Api: Codex" 4, "Api: Antigravity" Key Findings 2; research/R3-hook-translation-prior-art.md, "Key Findings 3", "5".

ADR-0013 §12 (`../decisions/0013-plugin-packages.md`) requires an own ADR for any promotion that adds executable content and lists "hooks … on claude-code/cursor/codex" and "every antigravity cell". ADR-0018 (`../decisions/0018-embedded-weaft-lint-and-extended-rules.md`, "Discovery and plugin dependencies") ends with "No hook emission matrix changes". [ADR-0026](0026-antigravity-plugin-packages.md) fixes the Antigravity hook cell's location (`hooks.json`, Native) and leaves to this ADR how hook sources become that file, including how several hook sources per plugin square with the `plugin_scope_invariants` rule that a Native plugin cell must not merge.

How are plugin hooks authored, represented in the IR and emitted per host?

## Decision Drivers

- **Parity** (brief priority 1): installed hooks on Claude Code, Codex and Antigravity behave like the old renderers' output for the three port plugins.
- **Matrix as data** (brief priority 2, ADR-0002 `../decisions/0002-field-mapping-escape-hatch-tiers.md`): per-host hook differences are data the compiler reads, before any `FieldTransformSet`, before any `post_emit`.
- **Honest diagnostics**: diagnostics name the source and host. Unsupported execution semantics reject publication, authored routes receive their diagnostic, and harmless cosmetic omissions warn. Nothing broken is emitted.
- **Determinism**: byte-identical output (`crates/weaft-cli/tests/determinism.rs`). This matters more than usual here, because Codex keys hook trust by hash and re-reviews on any change (research: research.md, "Api: Codex" 4, "Trust"; G33).
- **Closed kind set**: "Adding a kind is an ADR" (CLAUDE.md). Every stage matches `ArtifactKind` exhaustively, and `KindCapabilitiesTable` is a fixed `[_; 9]` array.
- **Low translation cost on the source host**: two of the three target hosts read the Claude shape almost unchanged.

## Considered Options

**Baseline and placement.** External rendering avoids enabling executable hooks in weaft but leaves a separate distribution path and missing native diagnostics. An explicit relative reference gives opt-in but adds a source key and path concerns; inline source hooks mix executable definitions with manifest metadata. Use one conventional contained JSON file. Compare a Markdown warning-and-drop transition with immediate or package-only error. Choose an error in the first structured-hook release, with instructions to remove or relocate inert Markdown and separately author JSON for intentional hooks.

**Payload.** Reuse Hook identity with a validated typed document and accounted extension keys. Opaque passthrough has lower parser cost but cannot verify handler shapes, restrictions or dialect equivalence.


The decision has four axes. Each lists the options the ledger and research name.

**Representation**

- **R1. Existing `ArtifactKind::Hook`** carrying a structured payload (the proposal).
- **R2. A new kind** for structured hook files, leaving `Hook` as is.

**Source format**

- **S-a. Claude-shaped JSON**: `plugins/<p>/hooks/hooks.json`, the file Claude Code itself loads.
- **S-b. weaft-neutral YAML**: canonical event names and per-host override blocks, in the style of rulesync's `.rulesync/hooks.json` (research: research/R3-hook-translation-prior-art.md, "Key Findings 1").
- **S-c. Markdown with frontmatter**: one `hooks/<name>.md` per hook, the shape `parse.rs` already reads.

**Where per-host differences live**

- **T1. Hook-dialect data per host**, read by one generic engine.
- **T2. A per-host `FieldTransformSet`** for the Hook kind.
- **T3. `post_emit`** rewriting the emitted file.

**Codex hooks pointer**

- **P-explicit.** The Codex manifest always declares its hooks file.
- **P-default.** Rely on Codex's default discovery of `hooks/hooks.json`.

| Criterion | S-a Claude JSON | S-b neutral YAML | S-c Markdown |
| --- | --- | --- | --- |
| Port parity, source edits | none: the port's 3 files are the source | rewrite 3 files to canonical names | split 3 files into ~11 `.md` files |
| Translation on Claude / Codex | identity / small | full map both ways | full map both ways |
| Prior art | input of every one-way converter (Gemini migrate, agy import, Cursor, Codex `/import`) | rulesync, the one many-host compiler | none found |
| New weaft vocabulary | none | canonical event set to own and version | per-hook frontmatter schema |
| Hand-checkable with host tools | unextended documents parse directly; validate emitted JSON after D7 keys are stripped | no | no |
| Fit with Claude's own file | is the file | parallel file | parallel files |

## Decision Outcome

Chosen options: **R1 + S-a + T1 + P-explicit**. Hooks are a structured artifact under the existing Hook kind. The source is one Claude-shaped `hooks/hooks.json` per plugin. Each host's differences are a hook dialect in the capability matrix, applied by one generic engine. The Codex manifest names its hooks file explicitly.

**R1 over R2.** A new kind adds a tenth slot to every host's `KindCapabilitiesTable`, an arm in every exhaustive match, a new `host.supports.<kind>` key in the template context (pinned by `compile_tests__template_context_flat_project.snap`) and a new rule surface. In exchange, it would keep alive a `Hook` kind whose only current behavior is producing a drop warning. No host has a Markdown hook format to justify keeping both. The typed structured payload can reuse the singleton transport without exposing an unchecked generic route, as `McpServer` shows: `parse.rs::mcp_singleton` packs one JSON-shaped document under `SINGLETON_KEY` with an empty body, and a `merge: false` cell emits it as one file.

**S-a over S-b and S-c.** S-a retains the current source format and translates least: identity on Claude Code, and on Codex it can reuse verified native fields where predicates and execution semantics survive, because Codex sets `CLAUDE_PLUGIN_ROOT` and accepts `Edit`/`Write` (research: research/R3-hook-translation-prior-art.md, "Key Findings 5", "What this means for D6 and D7"). An unextended source can be checked directly with Claude. With D7 metadata, validate the emitted, stripped Claude document. A companion would keep raw validation at the cost of an additional identity and discovery contract. S-b's strength is a host-neutral vocabulary, the rulesync design. weaft would have to own and version about 35 canonical event names, while two of its three hook hosts already speak the Claude names. S-b's per-tool override blocks also replace shared handlers per event rather than adding to them (same research, "Key Findings 1"), and they are [ADR-0028](0028-hook-routes-and-release-publication.md)'s question in any case. S-c has no precedent and splits one file the host loads as a unit into many artifacts that would then have to be merged back, which collides with the no-merge rule below.

**T1 over T2 and T3.** rulesync's per-tool config (`supportedEvents`, event-name tables, supported hook types, matcher-less events, `projectDirVar`, flat versus grouped) maps almost one to one onto the dialect fields in determination 4 (research: research/R3-hook-translation-prior-art.md, "What this means for D6 and D7"). Those differences are tables, so ADR-0002's justification gate rules out a code tier: data can express them. T2 would put the same tables into per-host Rust closures that review must count and challenge. T3 runs after serialization, on bytes, and is reserved for cross-artifact concerns (ADR-0002, "Decorator, not rewrite"). One file per plugin is not cross-artifact.

**P-explicit over P-default.** weaft writes the Codex manifest at `.codex-plugin/plugin.json`, the Legacy format (ADR-0013 Amendment 2026-12-12 §2; [ADR-0034](0034-manifest-and-marketplace-metadata.md) owns the path). There, a top-level `hooks` key is read on every version checked, and `hooks/hooks.json` is also discovered by default when the key is absent (research: research/R1-codex-manifest-hooks.md, "Key Findings 4"). Both options load hooks today. Declaring the file costs one key and survives any future change to Legacy default discovery, which the docs already call a "compatibility fallback" (same research, "Risks and Uncertainties"). `extensions["com.openai"].hooks` is not the right key: it applies only to a root Agent Plugins manifest, from Codex 0.175.0, and weaft does not write one (same research, "Key Findings 4", "Implications for D6/D14").

**Complete native documents.** Another compiler option is one typed native hook document per host, selected and packaged at the same stable destination. It would eliminate cross-host translation uncertainty and reuse native validators and the old renderer's shapes. It can reach host-specific parity faster for complex cases, but it duplicates shared registrations and gives up the compiler's common intent and cross-host control checks. Every supported native document grammar still needs parsing and version verification. Keep the shared source with D7 native replacements on the handlers that need them. Consider a separate whole-document contract only if independent native sets become a recurring source need.

### Determinations

For controls a host cannot express, compare a D7-authored native replacement, a D4 script guard, and withholding. A native replacement needs source edits and checks of effective events and failure policies. A script guard can preserve tested effects while changing the invocation set. Withhold the target until the translation is verified or the author supplies a validated D7 alternative.

1. **Source file** (C49, C53). A unit declares hooks in one canonical contained `hooks/hooks.json` relative to its root, including `plugins/<p>/hooks/hooks.json` in package scope. It is parsed as structured data for the existing Hook kind. Use the Claude Code plugin shape: a JSON object with a required `hooks` object (event name → array of matcher groups `{matcher?, hooks: [handler, …]}`) and an optional `description` (research: research.md, "Api: Claude Code" 1.1). Parse errors name the file and the JSON path:
   - not valid JSON, no `hooks` object, an event value that is not an array, a group without a `hooks` array, or a handler without `type`, or a command handler without a nonblank string command: **source-load error**, including units later excluded by `--plugin`. Claude Code itself fails to load a file without the `hooks` wrapper.
   - an event name outside Claude Code's documented set, or a handler key outside Claude's documented keys for its `type`: **warning**. Claude's event list grows between releases, and ADR-0018 already treats unknown events and keys as advisory (WLH001).
   - Decode before conversion to generic storage. Reject duplicate JSON members at any object depth, including duplicate event, matcher, predicate and route keys. Reject ill-typed recognized optional controls such as matcher, condition, timeout, interpreter and async settings, and malformed D7 routes, even in excluded units. Preserve absence as distinct from invalid input. Advisory schema lint never repairs or admits invalid controls.
   - Require a regular canonical file in the owning unit. Reject a linked `hooks` directory or declaration leaf, including sibling links, during source loading.
   - The file is structured data. It is never rendered, so `{{`, `{#` and `${…}` in commands mean nothing to minijinja (G25).
2. **Representation** (C48). The parser yields one `ArtifactKind::Hook` artifact per `hooks/hooks.json`. The parsed document is packed under `SINGLETON_KEY` in `frontmatter.fields`, as `Artifact::from_singleton` does for `McpServer`. The body is empty, the name is the fixed `hooks`, and `source_path` is the real file path, so diagnostics and the sourcemap point at it. No `ArtifactKind` is added. `kind.rs`'s folder mapping (`hooks` → `Hook`) is unchanged.
3. **Other files in `hooks/`.** A `hooks/*.md` file is a **build error** naming the file and pointing at `hooks/hooks.json`. Markdown hooks have no host meaning, and keeping them as silently dropped artifacts would leave two hook representations. Any other file under `hooks/` gets a warning naming it and saying it is not shipped. Scripts belong under the plugin-level `scripts/` that [ADR-0025](0025-plugin-level-files.md) ships. `examples/support-toolkit/hooks/ticket-ready.md` is replaced by a `hooks/hooks.json`, which keeps that example's purpose: a flat project's hook drops with WLC001 on every host (determination 6). Reject Markdown that resolves to Hook through a kind override. Only the canonical contained JSON path can supply a structured artifact. Existing inert Markdown requires removal or relocation on upgrade. The migration does not turn it into executable output.
4. **Hook dialect: host-global matrix data** (C50). Each host's hook translation is a `HookDialect` const in `crates/weaft-hosts/src/capability.rs`, referenced from `HostCapabilities` and marked `#[serde(skip)]` like `kinds` and `package`, so the template context stays byte-identical. Its fields:

   | Field | Claude Code | Codex | Antigravity |
   | --- | --- | --- | --- |
   | `event_map`: source event → host event | identity over Claude's events | identity over Codex's 14 events | identity for `SessionStart`, `PreToolUse`, `PostToolUse`, `Stop` |
   | `flat_events`: events whose handlers sit directly under the event, unscoped by default | none | none | `SessionStart`, `PreInvocation`, `PostInvocation`, `Stop` |
   | `matcher_map`: tool-name token → host token | none | `Edit`, `Write` → `apply_patch` | `Write` → `write_file`, `Edit` → `edit_file`, `Bash` → `run_command`, `Read` → `read_file`, `AskUserQuestion` → `ask_question`, `WebSearch` → `search_web` |
   | `handler_types`: kept handler types | all five | `command` | `command` |
   | `handler_fields`: kept handler keys | all of Claude's | `type`, `command`, `timeout`, `statusMessage`, `async` | `type`, `command`, `timeout` |
   | `defaults`: source defaults to preserve | native | verified per event | verified per event, including native unscoped matcher |
   | `command_root`: rewrite of the plugin-root prefix | none | none | `"${CLAUDE_PLUGIN_ROOT}"/` and `${CLAUDE_PLUGIN_ROOT}/` → `./` |
   | `envelope`: top-level shape | `{"description"?, "hooks": …}` | `{"description"?, "hooks": …}` | `{"<plugin name>": …}` |

   Value sources: Claude and Codex events, handler types and variables (research: research.md, "Api: Claude Code" 1.2, 1.4, 1.6; "Api: Codex" 4). The old Codex renderer kept `type, command, timeout, statusMessage, async, commandWindows, additionalContextLimit` and rewrote `Write`/`Edit` to `apply_patch` (research: research.md, "Code: G2" (b)). `commandWindows` and `additionalContextLimit` are not Claude handler keys, so a Claude-shaped source never carries them. Antigravity's flat and grouped events, `./` cwd and matcher names come from research.md, "Api: Antigravity" Key Findings 2, and its tool-name tokens from the old renderer and rulesync's table (research: research/R3-hook-translation-prior-art.md, "Key Findings 1"). Antigravity defaults to 30 seconds and the old renderer used 15. Carry the effective source timeout when the target can represent it. A reviewed D7 native replacement may author 15 explicitly. The group name is the plugin name, as the old renderer did; any name is valid (research: research.md, "Api: Antigravity" Key Findings 2).

   **Ownership split with [ADR-0028](0028-hook-routes-and-release-publication.md).** This ADR defines the `event_map` field and its name-identity rows. Which events move to a differently named event (the old renderer's `UserPromptSubmit` → `PreInvocation` on Antigravity, or the per-package `PostToolUse(AskUserQuestion)` → `UserPromptSubmit` on Codex), the policy for a source event with no row, and the diagnostic for a moved or dropped event (C56) are [ADR-0028](0028-hook-routes-and-release-publication.md)'s. Action-specific D7 transition eligibility is separate dialect data. It leaves D6's identity lookup intact.
5. **Translation and diagnostics.** Require verified trigger, matcher, timeout, async, interpreter and failure behavior for each admitted event on pinned host versions. Translate verified exact tool lists to Codex's native syntax only when the match set is preserved. Unverified regex, constrained SessionEnd, nonleading plugin-root commands or changed command failure behavior reject the selected host without a validated D7 alternative. For flat Antigravity events, a scoped source matcher needs equivalent receiving behavior. The port's scoped SessionStart remains unverified and fails translation. A D4 script guard can preserve tested effects but may change invocation behavior. Record that distinction and require evidence of both before approving a D7 replacement.

   Unsupported handler types, unmapped events and unverified execution controls fail the selected host by default. Explicit, validated D7 drops and moves receive the route diagnostic. Omit confirmed cosmetic metadata only, with a warning. The port's scoped writes are held until equivalent predicates or a reviewed host-specific alternative is verified. Compare invocation counts, responses and workspace effects on allowed, excluded, mixed and repeated paths. The Antigravity mz-handoff Stop is an explicit authored drop.

   Keep source order and repetition. Strip D7 compiler keys and deduplicate only proven translation-induced equivalence. A valid empty result warns and contributes no hook file, manifest pointer, package, ZIP member or sidecar entry. Preview and lint share the result. Keep the conservative excluded-plugin collision inventory without translating its hook. Tokens ignores hook documents.

   [ADR-0040](0040-codex-package-hook-role-inventory.md) amends this rule for Codex collection role inventory.

   After shared source loading, reject selected-host translation failures with a hard typed package error. Name the host, plugin, file and JSON path where available. Directory build and lint collect it, continue across later clean hosts and fail overall independently of configurable lint levels. Preserve the failed host's existing files, marketplace index, sourcemap and ZIP and print no preview body. Only directory build checks stale output, against its actual resolved `--out` host destination and selected units before package-presence pruning or writes. Before a directory target that carries hooks makes its first write, verify actual writer destinations, including hook files, scripts, manifest, index and sidecar, under the invocation's resolved output roots and their assigned package paths. Reject linked or nonregular destinations and any path that can resolve into an excluded package or unrelated tree. Carry the verified containment through the writes with no-follow, root-relative operations, or use a fresh owned stage and a contained publication operation. A stale or unsafe destination withholds that target before any writes and leaves later clean hosts eligible. Preview, lint and host ZIP have no reused directory destination; they check planned translation without a filesystem stale scan.

6. **Hook cells** (C51). The Hook kind's plugin cells become:

   | Host | Plugin cell | Project cell |
   | --- | --- | --- |
   | claude-code | `PluginCell::native("hooks/hooks.json", true)` | Drop (unchanged) |
   | codex | `PluginCell::native("hooks/hooks.json", true)` | Drop (unchanged) |
   | antigravity | `PluginCell::native("hooks.json", true)`, as [ADR-0026](0026-antigravity-plugin-packages.md) determination 2 sets it | Drop (unchanged) |
   | cursor, agents-md, opencode, pi | `DROP` (unchanged, M4, C52) | Drop |

   The three Hook cells get `format: SerFormat::Json`. `namespaced: true` scopes this fixed logical name to its package on all three hosts, including D8. Exact and ancestor file collisions still fail. Test two hook-bearing packages and a real path collision in build and preview, filtered and unfiltered. Project-scope hooks (Claude's `.claude/settings.json` `hooks`, `.codex/hooks.json`) are not promoted: a flat project's `hooks/hooks.json` keeps the existing WLC001 drop on every host. That would be a separate promotion.

   Today `resolve_package` (`crates/weaft-core/src/pipeline/resolve.rs`) copies the project cell's `disposition` into the result for a `PluginDisposition::Native` plugin cell. A Hook cell is Drop at project scope, so the hook would resolve to Drop. `resolve_package` must return `Disposition::Native` for a Native plugin cell. Every existing Native plugin cell already has a Native project cell, so no current output changes. [ADR-0026](0026-antigravity-plugin-packages.md)'s Antigravity hook cell needs the same fix.
7. **One file per plugin, no merge** (resolves [ADR-0026](0026-antigravity-plugin-packages.md)'s flag). The merge invariant holds by construction: a plugin has at most one hook source (determination 1), so it yields at most one Hook artifact, and the Native cell writes one file. `plugin_scope_invariants` stays as is, including "Native plugin cell must not merge". Hooks a host loads from elsewhere (skill frontmatter `hooks`, plugin agents' `hooks`, which Claude ignores per WLC010) are frontmatter fields under field maps, not Hook artifacts. Per-handler or per-package source additions are [ADR-0028](0028-hook-routes-and-release-publication.md)'s and land inside this one file.
8. **Manifests** (C57). When a Codex package has a hooks file, `.codex-plugin/plugin.json` declares it with a top-level `"hooks": "./hooks/hooks.json"`. That is the Legacy manifest key, with behavior checked on the specific Codex releases named in the research (research: research/R1-codex-manifest-hooks.md, "Key Findings 4"). `hooks` joins Codex's documented manifest keys list ([ADR-0026](0026-antigravity-plugin-packages.md) determination 5). The Claude manifest does not declare `hooks/hooks.json`: Claude loads it automatically and the directory portal warns when it is listed (research: research.md, "Api: Claude Code" 1.1). The Antigravity manifest has no hooks field, and root `hooks.json` is found by convention. If [ADR-0034](0034-manifest-and-marketplace-metadata.md) ever moves Codex to a root Agent Plugins manifest, the declaration must move to `extensions["com.openai"].hooks` and Codex 0.175.0 becomes the floor for hooks. That move is [ADR-0034](0034-manifest-and-marketplace-metadata.md)'s to record.
9. **Hook scripts and file modes.** Hook commands name scripts that ship through [ADR-0025](0025-plugin-level-files.md)'s plugin-level `scripts/` and [ADR-0024](0024-per-host-script-variants.md)'s host variants. Destination names stay fixed, so the dialect needs no per-script table. Modes follow [ADR-0021](0021-skill-companion-package-files.md) determination 7: every file under `scripts/` and every `*.sh` ships 0755, and `hooks/hooks.json` and `hooks.json` ship 0644. This ADR adds no exec-path rule. A hook that invokes a file outside that rule directly, such as `"${CLAUDE_PLUGIN_ROOT}"/shared/tool`, ships 0644, and embedded WLH002 reports it (determination 10). The compiler checks declared routes, native schema, path and mode evidence. A protocol-changing translation requires an explicit D7 replacement. The package producer owns a separate prerequisite for publication: qualify the exact packaged command and script variant on the pinned receiving event, including input, response, failure and effect checks. Bind the recorded evidence to the exact packaged command, the selected script and any invoked helper bytes, the pinned receiving event and runtime, and the installed origin. Repeat qualification if any of these inputs changes, including a new command with unchanged script bytes. An incompatible opaque script can pass compiler declaration checks and must fail the producer's publication check. This applies to every producer and to the port's D4 adaptations in particular (C59).

10. **Lint** (C104). `weaft-lint` discovery classifies the emitted hook file on all three hosts as `FileKind::HookConfig`: package `hooks/hooks.json` for Claude and Codex (`PACKAGE_HOOKS`, `crates/weaft-lint/src/discovery.rs`, already present, and it already honors a Codex manifest's top-level `hooks` key through `reads_hook`), and root `hooks.json` for Antigravity ([ADR-0026](0026-antigravity-plugin-packages.md) determination 7). Embedded lint runs WLH002 and WLH003 over emitted hooks on all three hosts, because each has a known runtime root: the plugin root for `${CLAUDE_PLUGIN_ROOT}` on Claude and Codex, and cwd for `./` on Antigravity. Add native command extraction for Codex Legacy and Antigravity flat and grouped events. Resolve documented Codex plugin-root aliases and Antigravity plugin-relative paths. An unqualified Codex relative path has no verified plugin root. Embedded lint uses planned inventory and mode, and native/emitted lint uses filesystem evidence. Keep native advisory WLH001's current host coverage. Revisit after primary-source schemas and native malformed-file fixtures are available. Compiler hard source and translation validation still covers the new package hosts. Each check needs ADR-0018's per-rule primary source and checked date.
11. **Executable content and Codex trust** (C102, G33). This ADR is ADR-0013 §12's own ADR for the claude-code and codex hook cells, and it shares the Antigravity one with [ADR-0026](0026-antigravity-plugin-packages.md). weaft writes hooks.json from the author's data and never generates a script or wrapper of its own. Codex does not trust plugin hooks on install, keys trust by hash and re-reviews after a change (research: research.md, "Api: Codex" 4). Approval stability requires the same pinned runtime, install identity, full fingerprinted bundle, declaration position and trust state. A dialect or packaging change that affects a handler’s identity or bytes can trigger a trust review for the affected install. Ship the relevant change notice under ADR-0013 §12. For Codex qualify the documented manual plugin install path. Codex’s public directory does not accept plugins with hooks (research: research.md, "Api: Codex" 2). weaft emits the hooks anyway, since installed-output parity is the goal, and the release notes say so.
12. **Withdrawal and release.** Publish from a fresh stage. A selected reused package with a stale discoverable hook fails before writing, including when the new plan emits no package. A checked ownership inventory could support automatic replacement but would require reliable ownership and atomic publication. Preserve unrelated and excluded paths. A build omitting the hook does not withdraw an installed hook. ADR-0017 source ZIP generation uses shared source loading and fails before publication on duplicate members, malformed JSON or now-invalid inert Markdown. Valid source ZIPs retain the raw JSON, including D7 keys; the paired runtime compiler handles host admission and strips those keys from emitted hooks. Test the extracted source with its compatible runtime. Pair source and compiler at rollout to avoid silent hook loss with an older loader.

   Activate Codex native packages in a clean profile when an existing profile has legacy bridge registrations. Keep the original verified profile and its pinned bundle as fallback. The legacy installer expects a root manifest and separately owns global hooks and registry state. A second profile costs setup and requires a verified fallback. Qualifying a same-owner Codex bridge would need Legacy manifest and global registry compatibility. Native takeover in place would need explicit transfer and interruption recovery. Defer both until qualified. Before public activation, rehearse one native origin with ordinary trust, remove it through the native owner, and restore one baseline origin by returning to the original profile. Verify unrelated entries survive. Exercise edited-group refusal and owner-controlled split-write recovery in a disposable legacy profile before using that state as a fallback. Follow D8's same-owner bridge or clean-profile recovery for Antigravity.

   Verify hookless, all-filtered and hooks-only cases. Restore paired source and compiler or the D4 pinned renderer and source. Follow ADR-0013 §12 for release notice and reinstall or version bump where required. Restoration of registration does not recover data a hook already changed. Require D4's effect controls and restore user data from history or backup when needed. The authoring and installed contracts become one-way once shipped.

   **Release posture.** The first hook release notes call out inert Markdown migration and newly recognized executable JSON. If this lands in the first release with package mode, it is not a shape change and raises no `WLP008`, as with [ADR-0026](0026-antigravity-plugin-packages.md) determination 8 and the ADR-0013 opencode amendment §4. Otherwise it is a breaking shape change under ADR-0013 §12, with a `WLP008` naming each host and the `hooks` kind.
13. **Scope of the change** (C7, C36, consequence). Hook files become the third package file class, after skill companions ([ADR-0021](0021-skill-companion-package-files.md)) and plugin-level files ([ADR-0025](0025-plugin-level-files.md)). The change touches the source format (a JSON file under `hooks/`, `hooks/*.md` rejected), the capability matrix (`HookDialect`, three Hook plugin cells), resolve (determination 6), the map stage (the engine), the Codex package writer (the `hooks` key) and lint. It adds no `ArtifactKind` and no `plugin.yaml` key.

### Amendments to existing records

- **ADR-0013 §3: extended.** The claude-code and codex rows gain hooks in the package at `hooks/hooks.json`. The Antigravity row is [ADR-0026](0026-antigravity-plugin-packages.md)'s and points at this ADR for hook content. **§10: extended.** The Codex manifest gains `hooks` (determination 8). **§12: satisfied** for hooks on claude-code and codex. Cursor hooks stay among §12's later candidates (M4).
- **ADR-0018 "Discovery and plugin dependencies": amended (supersedes one determination).** "No hook emission matrix changes" is superseded for plugin scope by determination 6. The rest of that paragraph stands: discovery, working-directory evidence and command-form parsing. Its scoping of hook behavior checks to Claude and Cursor dialects is extended for WLH002 and WLH003 on emitted hooks (determination 10). WLH001 stays as it is pending discussion.
- **ADR-0004 decision item 1: extended.** The `hooks/` folder still signals the Hook kind, now through `hooks/hooks.json` instead of Markdown. Item 3 ("prose-bearing kinds keep frontmatter-plus-body files") no longer covers hooks, which are config, like the manifest singletons of item 2.
- ADR-0002 is **not** amended. Determination 5 applies its tier 1.

### Consequences

- Good, because the port keeps the Claude-shaped source and documents host exceptions in D7 routes and D4 script variants.
- Good, because the per-host differences sit in one table per host that review can read, and a new host's hooks are a new const rather than new code.
- Good, because an unverified behavior change fails that host. An admitted move or withdrawal draws [ADR-0028](0028-hook-routes-and-release-publication.md)’s mandatory notice, while a cosmetic omission draws the declared advisory. Gemini's migrator passes unmapped events through silently, which is the failure this avoids (research: research/R3-hook-translation-prior-art.md, "Key Findings 4").
- Good, because the source stays checkable with `claude plugin validate`, and the Claude output is the source re-serialized.
- Bad, because the source vocabulary is Claude's. A hook that only makes sense on another host, such as Antigravity's `PreInvocation`, has no source name except through [ADR-0028](0028-hook-routes-and-release-publication.md)'s moves, and a future event Claude lacks must be expressed the same way.
- Bad, because unverified predicates can withhold the host until a verified equivalent, explicit replacement or explicit drop is ready.
- Bad, because `hooks/*.md` becomes a build error. Any existing source using it must be migrated (only `examples/support-toolkit` in this repo).
- Bad, because hook output is executable content users install. A dialect change re-triggers Codex trust review for every user.
- Neutral, because Claude output key order is `serde_json`'s sorted order, not the author's. The port's files are already sorted.

### Affected code and tests

- `crates/weaft-core/src/parse.rs`: read `hooks/hooks.json` in plugin and project units, reject `hooks/*.md`, warn on other files. `markdown_paths` is no longer used for the `hooks` folder.
- `crates/weaft-core/src/ir.rs`: none beyond reusing `SINGLETON_KEY` for a file-backed artifact.
- `crates/weaft-core/src/pipeline/resolve.rs`: `resolve_package` returns `Disposition::Native` for Native plugin cells (determination 6). Its unit tests gain a project-Drop / plugin-Native case.
- `crates/weaft-core/src/pipeline/map.rs`: the dialect engine. `crates/weaft-core/src/lint/`: the new findings. `crates/weaft-hosts/src/rules.rs`: rule entries and `RULES_REFERENCE` regeneration.
- `crates/weaft-hosts/src/capability.rs`: `HookDialect` type and three consts, `hook_dialect` on `HostCapabilities` (`#[serde(skip)]`), Hook cells for claude-code, codex and antigravity. `crates/weaft-hosts/src/capability/plugin_scope.rs`: `plugin_scope_cells_match_adr_0013_and_0019` gains `("claude-code" | "codex", K::Hook) => native("hooks/hooks.json", true)` and the Antigravity arm from [ADR-0026](0026-antigravity-plugin-packages.md). `plugin_scope_invariants` is unchanged and passes.
- `crates/weaft-targets/src/codex.rs` and `package.rs`: the Codex manifest's `hooks` key, emitted only when the package holds a hooks file.
- `crates/weaft-cli/src/commands/{pipeline,build,package,gate}.rs`: hook files flow through `EmittedFile`, the sourcemap, ZIP inventory and the collision gate like any emitted spec.
- `crates/weaft-lint/src/discovery.rs`: no change for Claude and Codex. Antigravity per [ADR-0026](0026-antigravity-plugin-packages.md).
- `examples/support-toolkit/hooks/`, `examples/README.md` and `examples/verify.py`: the Markdown hook is replaced by `hooks.json`. Snapshots: `compile_tests.rs` and `package_tests.rs::install_fixture_dist_golden` are unchanged unless a fixture gains hooks; `examples/plugin-collection` has none. `registry_consistency.rs` is unaffected, because no host is added and order is unchanged.

### Confirmation

Gathered by research and code reading, with no build run: current Hook handling (`kind.rs`, `parse.rs::markdown_paths`, `compile.rs::render`, all Hook cells `drop_cell`). `resolve_package` copies the project disposition. The `McpServer` singleton precedent (`parse.rs::mcp_singleton`). The port's three hook files. The host file shapes and fields (research: research.md, "Api: Claude Code" 1, "Api: Codex" 4, "Api: Antigravity" 2). Codex Legacy manifest hooks loading at 0.173.0, 0.174.0, 0.175.0 and 0.177.4 (research: research/R1-codex-manifest-hooks.md, "Key Findings 4"). Prior art for dialect fields (research: research/R3-hook-translation-prior-art.md).

Checks for implementation, through normal entry points:

- `weaft build --manifest-path <port>`, default and `--param t3=true`, selecting claude-code, codex and antigravity:
  - claude-code: `plugins/<p>/hooks/hooks.json` for mz-memory, mz-knowledge and mz-handoff equals the source re-serialized with compiler-only D7 keys stripped. `claude plugin validate` passes on each package with no hooks warning, and `.claude-plugin/plugin.json` has no `hooks` key.
  - codex: a proven equivalent matcher and supported guard produce `hooks/hooks.json` and the Legacy manifest pointer. The current mz-knowledge case without an equivalent condition withholds that host and reports the source path. A different execution condition requires an explicitly authored and verified D7 alternative. Packages without surviving hooks have no `hooks` key.
  - antigravity: supported unscoped fixtures emit flat SessionStart and Stop under the plugin name, and commands start with `./scripts/`. The original port's scoped SessionStart fails and names the matcher. The authored mz-handoff Stop drop is diagnosed and absent. Run D4's no-op tests against separately verified event registrations.
  - On Unix, `stat` shows 0755 on `scripts/*.sh` and 0644 on the hook files.
- Error and warning fixtures: a `hooks.json` without the `hooks` wrapper fails `weaft build`, naming the file. A `hooks/x.md` fails it, pointing at `hooks.json`. A valid HTTP handler builds on Claude Code; on Codex and Antigravity it fails unless the author explicitly drops it. An unverified Antigravity command with a mid-string plugin-root token fails. Test linked source directories and leaves, including sibling and external links. A flat project's `hooks/hooks.json` draws WLC001 on every host and writes nothing.
- On a clean admitted target, native/emitted and embedded lint each prove WLH002 and WLH003 on missing or nonexecutable and computed command cases, with valid executable and literal controls. Exercise Codex root aliases and the unknown-root relative case, and Antigravity flat and grouped forms.
- Assert comma-list normalization, near matches, unscoped events, constrained SessionEnd, effective timeout and fail-closed behavior when a benign handler returns failure without output. Verify actual registration, invocation count, JSON result and effects for allowed and excluded port fixtures.
- Cover the CLI token loop, lint dry-run and rule configuration, and both embedded and native hook-command lint. Valid hooks contribute no body-token row.
- In a two-host build and lint fixture the first host's hard failure remains with warning rules disabled, the later clean host proceeds and the overall exit fails. The prior failing host tree, index, ZIP and sidecar survive and preview has no body. Exercise a stale hooks-only unit in a reused custom `--out` and prove that tree cannot affect a destination-free preview or lint or a fresh host ZIP. For source ZIP, check raw bytes and D7 keys are retained and validate admission after extraction with the paired compiler. Malformed source withholds the archive. Test a linked package destination and linked hook leaf in a selected hook-bearing directory build, with an excluded sibling and a later clean host. Assert failed-host output, sidecar and unrelated trees are unchanged. Verify direct, unlinked publication succeeds. Pair a declaration with an incompatible script and a declaration with the verified D4 variant. Both valid declarations compile. Require the producer qualification to fail for the incompatible shipped script and pass only after observing the verified variant under its receiving event. Rehearse Claude Code installed-hook withdrawal and recovery in the owner profile.

- `crates/weaft-cli/tests/determinism.rs`: a two-plugin fixture with hooks, giving two-build byte identity, sourcemap identity and no absolute paths across all three hosts.
- Host checks, still to run: Codex (pinned release, 0.173.0 or later) with a manually installed mz-handoff package lists the hooks in `/hooks` for trust review, then fires `SessionStart`. Check identical reinstall and a fingerprinted bundled-file change with an identical declaration; record approval and subsequent firing. An Antigravity CLI session fires `SessionStart`, and `agy plugin validate --strict` passes on each hook package. Whether IDE and App surfaces fire plugin hooks is contested and not weaft's to fix (research: research.md, "Api: Antigravity" Key Findings 2, "Surfaces").
- Neighboring behavior: `weaft build --manifest-path examples/plugin-collection` is byte-identical to before (no hooks). Claude and Codex manifests for plugins without hooks are byte-identical. Project-scope output for every host is unchanged apart from `support-toolkit`'s replaced hook source.

## Pros and Cons of the Options

### R1. Existing `ArtifactKind::Hook` (chosen)

- Good, because no kind, table slot or template key is added, and the `McpServer` singleton gives a working pattern for a structured payload.
- Good, because the folder signal `hooks/` keeps its meaning.
- Bad, because the kind's meaning changes from Markdown to JSON, and `hooks/*.md` sources break.

### R2. New kind

- Good, because the existing `Hook` kind and its `.md` behavior stay untouched.
- Bad, because it widens every exhaustive match and the fixed `[_; 9]` table, changes the template context snapshot, and needs ADR-level sign-off for a kind whose predecessor has no host meaning.
- Bad, because two hook representations would coexist, one of which can only ever produce a drop warning.

### S-a. Claude-shaped JSON (chosen)

- Good, because the port retains the same base format and are the input every one-way converter uses.
- Good, because translation is identity on Claude Code and small on Codex.
- Good, because host tooling can check the source.
- Bad, because the vocabulary is one vendor's, and non-Claude events need [ADR-0028](0028-hook-routes-and-release-publication.md)'s moves.

### S-b. weaft-neutral YAML

- Good, because no host is privileged, which matches rulesync, the most complete prior art.
- Good, because per-host override blocks are part of the format.
- Bad, because weaft must own and version a canonical event set, and every host, Claude included, needs a full map.
- Bad, because the port's three files must be rewritten and can no longer be checked with host tools.

### S-c. Markdown with frontmatter

- Good, because `parse.rs` already reads the shape.
- Bad, because there is no prior art, and hooks have no prose body to justify Markdown.
- Bad, because one host file becomes many artifacts that must be merged back, against the no-merge rule.

### T1. Hook-dialect data (chosen)

- Good, because it is ADR-0002 tier 1, and the fields have direct prior art in rulesync's per-tool config.
- Good, because a host's whole hook contract is one reviewable table.
- Bad, because the engine needs a few fixed algorithms (token-wise matcher rewrite, flat-event lift, group merge) that the field_map engine does not have.

### T2. Per-host `FieldTransformSet`

- Good, because the transform seam already exists in the map stage.
- Bad, because table lookups become per-host code, against ADR-0002's justification gate.
- Bad, because transforms see one artifact's fields, while hooks need whole-document reshaping (envelope, flat events, merge).

### T3. `post_emit`

- Good, because it can do any reshaping.
- Bad, because it is the last tier, meant for cross-artifact concerns. It rewrites serialized bytes, and every `post_emit` is a no-op today.

### P-explicit (chosen)

- Good, because it is read on every Codex version checked and does not depend on Legacy default discovery staying in place.
- Bad, because it adds one manifest key, the only Codex manifest content that depends on another emitted file.

### P-default

- Good, because the manifest stays unchanged.
- Bad, because hooks then depend on a discovery rule Codex calls a compatibility fallback, and docs and source already disagree about default discovery for the other manifest format.

## More Information

- Claims backed: C7 (consequence: source format, matrix, emit, package writers, lint), C36 (hook files are the third package file class), C48, C49, C50, C51, C53, C57 (reworded per R1: the Legacy `.codex-plugin/plugin.json` declares top-level `"hooks": "./hooks/hooks.json"`; `extensions["com.openai"].hooks` applies only to a root Agent Plugins manifest from Codex 0.175.0), C104.
- Related minor decisions applied here: M4 (only claude-code, codex and antigravity get hook cells), M5 (runtime installers `codex_hooks.py`, `hooks_install.py` and `$CODEX_HOME` stay outside the compiler), M7 (sorted, no absolute paths).
- Siblings not decided here: event moves and unmappable-event policy ([ADR-0028](0028-hook-routes-and-release-publication.md)), script variants and `injectSteps` ([ADR-0024](0024-per-host-script-variants.md)), the Antigravity package and its hook cell location ([ADR-0026](0026-antigravity-plugin-packages.md)), the Codex manifest path ([ADR-0034](0034-manifest-and-marketplace-metadata.md)), plugin-level `scripts/` ([ADR-0025](0025-plugin-level-files.md)), the mode rule ([ADR-0021](0021-skill-companion-package-files.md)).

## Links

- Part of: [Design 0001](../design/0001-mozg-pipelines-port-support.md)
- Depends on: [ADR-0024](0024-per-host-script-variants.md)
- Depends on: [ADR-0026](0026-antigravity-plugin-packages.md)
- Depends on: [ADR-0034](0034-manifest-and-marketplace-metadata.md) for the Codex Legacy manifest format.
- Amends: ADR-0013 §3, §10, §12 (`../decisions/0013-plugin-packages.md`): adds hook cells for claude-code and codex, the Codex manifest `hooks` key, and is §12's own ADR for hooks
- Amends: ADR-0018 "Discovery and plugin dependencies" (`../decisions/0018-embedded-weaft-lint-and-extended-rules.md`): supersedes "No hook emission matrix changes" for plugin scope; extends WLH002/WLH003 to emitted Codex and Antigravity hooks
- Amends: ADR-0004 decision items 1 and 3 (`../decisions/0004-v2-source-project-layout.md`): `hooks/` now holds a JSON config file, not Markdown
