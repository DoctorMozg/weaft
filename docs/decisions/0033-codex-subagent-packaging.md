---
status: "accepted"
date: 2026-12-14
deciders: <pending human sign-off>
consulted: gov-program research (R9, R5)
informed: weaft maintainers
---

# Codex subagent packaging: role prompts in the package, dispatched by a built-in macro

<!-- mz-gov:agdr start -->
agdr_id: agdr-0033
timestamp: 2026-12-14T07:06:22Z
agent: gov-artifact-writer
model: gpt-6.2-sol
trigger: user-prompt
status: accepted
human_signoff: drmozg@2026-12-14T11:01:39Z
<!-- mz-gov:agdr end -->

Amended by [ADR-0046](0046-import-free-operations.md): `dispatch` is available in every rendered body.

## Context and Problem Statement

In package mode, a Codex subagent compiles to `.codex/agents/{name}.toml` *outside* the package (`PluginCell::PROJECT` on the Codex subagent cell, `crates/weaft-hosts/src/capability.rs`), with a WLP001 `outside-package` warning. The port produces 102 of those warnings (research: research.md, "Code: G7 Codex subagents" (a)). ADR-0013 §3 (`../decisions/0013-plugin-packages.md`) records this as the initial cell. A marketplace install of the package therefore carries no roles.

Codex 0.177.4 cannot load a role from a plugin. Roles come only from config layers: `[agents.<name>]` tables and `<config folder>/agents/*.toml`. The plugin manifest, a skill's `agents/openai.yaml` and the plugin-level `agents/` folder have no role surface. The upstream request (#18988) has no linked PR (research: research/R9-codex-roles-without-plugin-agents.md, "Key Findings 4", "5"; research.md, "Api: Codex 1, 2, 6"). The `spawn_agent` v2 tool takes `message`, `task_name`, `agent_type`, `model`, `reasoning_effort`, `service_tier`, `environment_ids` and `fork_turns`. It is `deny_unknown_fields` and has **no instructions field**. `agent_type` selects only a role that is already registered (research: R9, "Key Findings 1").

The old renderer shipped each role's **body** at `skills/<skill>/references/roles/<role>.md` for **every** skill of the package, a skills × roles cross product. It prepended `_CODEX_REVIEW_ISOLATION` for `omit_claude_md` roles and rewrote `Agent(<role>)` to "delegate to a Codex subagent using the {role} role prompt; read that prompt before spawning a new instance with fork_turns="none"…". It computed model and effort, but they reached Codex only as prose pins, never as `spawn_agent` arguments (research: R9, "Key Findings 8").

How do Codex subagent roles reach a marketplace-installed plugin that cannot carry agents? And, for a fold, where do the role files land, and how is the dispatch prose generated?

## Decision Drivers

- **Parity** (brief priority 1): a marketplace-only install contains every role prompt the old renderer shipped, and a dispatching skill can reach it.
- **Matrix as data** (brief priority 2, ADR-0002): placement is a cell layout. Per-host dispatch text and model/effort values come from matrix data, not from post-emit rewriting such as the old `_AGENT_CALL` regex.
- **One source of truth**: the role's explicit effective Codex overrides supply its model and effort per [ADR-0030](0030-model-aliases-and-codex-pins.md).
- **Honest diagnostics**: an unknown role or an unreachable role file is an error or a named warning, never silently wrong prose.
- **Determinism**: output is byte-identical across runs and platforms (`crates/weaft-cli/tests/determinism.rs`).
- **Runtime robustness on real clients**: the exposed `spawn_agent` schema varies by client and preset (#32587: only `task_name`, `message`, `fork_turns` were exposed). A role registered in config wins over spawn-time model and effort (research: R9, "Key Findings 2", "7").

## Considered Options

Packaging (from the ledger):

- **(a)** Keep project-scope `.codex/agents/*.toml` with WLP001 (today).
- **(b)** Fold each role into the package as a role-prompt file, with per-host dispatch prose.
- **(c)** Both: emit the project TOML and the folded file. Prose uses `agent_type` when the role is listed under "Available roles", and (b) otherwise.

Within (b) and (c), where role files land:

- **L1. Per dispatching skill**: `skills/<skill>/references/roles/<role>.md`, only for skills that dispatch the role.
- **L2. Every skill**: the same path in every skill of the package (the old renderer).
- **L3. One shared package folder**: `roles/<role>.md` at the package root, one copy per role.

Within (b) and (c), how dispatch prose is generated:

- **P1. Author body templates over `{{ host.* }}`**: the port's `fragments/h.j2` `agent`/`model` macros, as today.
- **P2. Frontmatter declaration** (the [ADR-0031](0031-conditional-frontmatter.md)/[ADR-0032](0032-claude-metadata-and-lint.md) route): a skill lists the roles it dispatches, and the compiler generates the prose or the files from that list.
- **P3. A compiler built-in macro**, auto-imported like `ask` (`crates/weaft-core/src/templates/ask.j2`). It renders host-specific dispatch prose from matrix data and the role's [ADR-0030](0030-model-aliases-and-codex-pins.md) overrides.

| Criterion | (a) | (b) | (c) |
| --- | --- | --- | --- |
| Marketplace-only install has roles | no | yes | yes |
| Instruction channel | native `developer_instructions` | `message` text | native if the TOML is installed, else `message` |
| Model/effort source | role TOML | per-call `model`/`reasoning_effort`, if exposed | TOML wins over spawn args when present |
| Behavior depends on files outside the package | yes | no | yes (a stale TOML overrides) |
| Matches old renderer | no | yes | superset |

| Criterion | L1 per dispatching skill | L2 every skill | L3 shared folder |
| --- | --- | --- | --- |
| Copies in the port | one per (skill, dispatched role) | 585 (skills × roles over 10 plugins) | at most one per role and beneficiary, after host selection and dependency resolution |
| Needs to know which skill dispatches which role | yes | no | no |
| Roles reachable from prose that names a role without a macro | only if detected | yes, by convention in the skill dir | yes, all own roles present |
| Path from a skill | skill-relative | skill-relative | package-relative (`../../roles/` from the skill dir) |
| Clash with author companions ([ADR-0021](0021-skill-companion-package-files.md)) | `references/roles/` shares the companion namespace | same | separate folder |

## Decision Outcome

Chosen options: **(b) fold roles into the package**, placed by **L3 (one shared `roles/` folder per package)**, with dispatch prose from **P3 (a built-in dispatch macro)**.

**(b) over (a) and (c).** (a) fails parity: a marketplace-only install has no roles at all. (c) adds nothing a marketplace user receives, since the TOML sits outside the package. It also makes runtime behavior depend on whatever `.codex/agents/` the user happens to have. Codex applies the role after the spawn args, so a stale TOML from an older build silently overrides the requested model and effort (research: R9, "Key Findings 2"). It also turns the prose into a two-branch conditional that depends on the model reading the `agent_type` schema description. And the outside-package TOML is exactly what masks a missing role in testing (brief advisor tip). (b) gives one runtime path, fully inside the package. It is also the pattern published plugins use: obra/superpowers keeps role prompts as files and dispatches with `fork_turns:"none"` plus explicit `model` and `reasoning_effort` (research: R9, "Key Findings 6").

**L3 over L1 and L2.** L2 duplicates 107 role bodies into 585 files, and one role edit rewrites up to 15 files per plugin. L1 needs a reliable map from skill to dispatched role, but the port names roles mostly in prose ("dispatch `pipeline-coder`"). Only 3 sites use the `h.agent` macro, so detection would be a fragile text scan or a source migration. A skill whose dispatch went undetected would ship without its role, a regression against L2. L3 places each eligible own role and reached dependency copy once per beneficiary. Authored macro calls identify nested dependency edges, and the layout keeps generated files out of the author-owned companion namespace that [ADR-0021](0021-skill-companion-package-files.md) fills. The cost is a package-relative path instead of a skill-relative one. The path from a package skill is fixed by the plugin-scope skill layout `skills/{name}/SKILL.md`, so the macro derives it from matrix data.

**P3 over P1 and P2.** P1 already shows the second-source problem. A second model table in `h.model` can diverge from the role's explicit native override as the role or provider changes. The role path is also weaft's plugin-scope layout, which templates do not see (ADR-0013 §2 keeps plugin-scope fields out of `{{ host.* }}`). P2 puts a compiler-only key in frontmatter, which is a one-way source key. [ADR-0032](0032-claude-metadata-and-lint.md) makes the field map the only place that decides frontmatter keys, and [ADR-0031](0031-conditional-frontmatter.md) chose override blocks over generated frontmatter. P2 would also have to inject compiler-written prose into the body after render (ADR-0002's lowest tier), and the dispatch site in the body would still not say how to spawn. P3 follows the `ask` precedent. One auto-imported macro reads matrix data and the role's effective [ADR-0030](0030-model-aliases-and-codex-pins.md) overrides, validates the role name at render time, and leaves the author in control of where dispatch prose appears.

**Nested dispatch.** Pass a runtime-resolved installed roles directory as an allowed input. This keeps output relocatable and supports lazy role reads. A bounded packet with all nested prompts and validated pins avoids filesystem access but repeats instruction text and grows with the dependency closure. A root-owned review wave keeps all child calls at one layer. Pass only declared tasks or review artifacts between waves, preserving role isolation and rejoining results at the original workflow gates. This requires migrating the port's orchestration instead of just relocating prompts. The examined Codex v1 versions default to depth one, and v2 child tool exposure can depend on the child model, so use entry-skill orchestration by default for the reviewed Codex port flows. Keep runtime-anchor nesting only for explicitly qualified runtimes. Qualify the available live child capacity and schedule each logical wave in bounded batches. Wait for the full expected role or item set before the gate. A capacity refusal leaves the wave incomplete until verified completion, even if the entry skill can produce a partial summary. A child needing unsupported depth or missing tools stops. Deferring both options would leave review flows unavailable on even supported installs.

**Unavailable launch controls.** An explicit fallback to defaults would run at potentially different cost and capability. Stop a dispatch when a valid pin or fresh-history argument cannot be applied. A role without an authored pin keeps host selection. A validated role descriptor plus author-owned prose could avoid duplicate pin tables but would add a template data contract and distribute policy across templates. Keep one compiler macro for the same checks at each site.

### Determinations

1. **Codex subagent plugin cell.** In package mode, the Codex subagent plugin-scope entry changes from `Project` to a fold into a package reference file. The layout is `roles/{name}.md`, the format is `PlainMarkdown`, and there is no frontmatter. The file holds the subagent's rendered body, the same text the project-scope TOML carries in `developer_instructions`. The disposition is a new `PluginDisposition` data variant, so `weaft targets` shows it as a fold to a reference file and never as `native`. The variant name is an implementation choice. The file goes through emit, budgets, the sourcemap, ZIP inventory and the collision gate like any other emitted file. Folded plugin roles emit no outside-package TOML. A role-only unit is a local dependency source and does not qualify for a standalone package or index entry. Report a role with no eligible beneficiary as unrepresented. A beneficiary needs an otherwise present package and normal WLP005/WLP007 validation.
2. **Project scope is unchanged.** Without `plugins_dir:`, Codex subagents stay Native at `.codex/agents/{name}.toml`, and [ADR-0030](0030-model-aliases-and-codex-pins.md) adds `model`/`model_reasoning_effort` only when the corresponding native overrides are authored. A fixture with no native pins keeps its existing TOML.
3. **No compiler-written preamble.** weaft does not reproduce `_CODEX_REVIEW_ISOLATION`. Review isolation is author content: the port's isolated agents already include `fragments/review-isolation.md.j2` on non-Claude hosts, and it renders the Codex isolation instructions in the normal render stage. Migrate its fresh-history wording to the exposed-schema policy in determination 4 and keep the unavailable-isolation gate. Update the Codex package branches of D5's `references/branch_review_wave_b.md`, `shared/blinded_lenses.md` and the binding `shared/question_review.md` to use the installed folded prompt form without `agent_type`. Migrate the questioner, answerer and fresh grader to the same folded prompt route on Codex packages. Keep their separate evidence boundaries, including a qualified questioner for a no-questions result. Preserve exact allowed inputs and require independent evidence of qualifying isolation for any `qualified` receipt. Fresh history alone is ambient isolation. Preserve the native route's existing rules. Without qualifying isolation, keep blind and design dimensions incomplete under the orchestrator's current final coverage parser; do not bank or reuse them on retry.
4. **Dispatch and supported runtimes.** Auto-import `dispatch(role)` in skills, D2 companions, D5 renderable package Markdown and subagents. Preserve the existing `ask` import scopes and the `agent` context. Claude and Antigravity keep native dispatch. On a host without a supported route the macro reports unavailable dispatch and keeps the existing capability-drop diagnostic. On Codex v1 require explicit `fork_context: false`; on v2 use `fork_turns: "none"` and `task_name`. In both use `message`. Project scope selects the native role with `agent_type`; when it is unavailable the dispatch stops. Package scope passes the complete installed role prompt instead and omits `agent_type`. A skill or companion resolves the installed package's roles directory from its own containing skill root, and passes the verified installed package root as an explicit allowed input to the child. Use it to resolve the compiled role path and package-relative resources, including in D5 shared/reference procedures and later qualified hops. A child does not need implicit shell-variable expansion in a Read-opened file. Compilation stores package-relative paths only.

   Use the independently resolved effective D10 overrides as requested model and effort. Absent or compile-rejected values follow D10's outcome. If a valid pin cannot be supplied, the provider rejects it or fresh-history control is unavailable, stop and report it. A mandatory isolation check reports `isolation: unavailable` and retains its review gate. Ambient instructions and settings can still apply. A configured Codex `default` role can override requested pins when `agent_type` is omitted. Guarantee only the selected prompt and requested pins unless the tested runtime configuration confirms effective metadata. D14's 0.173.0 floor covers installation. Claim dispatch support per exposed schema, authentication surface, child model tool exposure and nesting depth only after pinned checks. Record unavailable nested routes at default depth and require the migrated entry-skill waves to run there while retaining freshness and exact-input controls. For `github-scan-prs`, lift its fetcher, scorer and triage sequencing into the entry skill on the default-depth route. Pin admitted capacity for each claimed runtime and batch both reviewer and scanner calls. Never treat a missing completion as passed coverage.
5. **Role resolution.** Consult host-eligible own roles first, then eligible declared local dependencies. Report missing, excluded or ambiguous roles with file, caller and host. Use a qualified local dependency identity consistent with the project marketplace when needed. `--plugin` limits publication, not eligibility of a reached dependency role. Resolve parameters and diagnostics in that role's source unit. Leave unrelated excluded artifacts unrendered. Carry beneficiary identity separately from diagnostic origin. Keep diagnostics for reached roles visible under `--plugin A` in directory build, preview and lint, even when source B is excluded from publication. Host ZIP continues to reject `--plugin` under ADR-0017. The targeted unfiltered ZIP carries the same reached-role diagnostics and beneficiary-keyed copies as the unfiltered directory build. Report B's source and A's beneficiary context. In lint run the reached role checks and apply the configured rule without dropping it only because B is not selected for publication. Emit copied roles under the beneficiary's checked package root. Give each shipped workflow an inventory of required package-relative files. Migrate literal plugin-root references in folded roles and procedures to the explicit root handoff. Reuse audited vendored resources, such as mz-dev-git's shared reviewer protocols, or inline them at render time. If a role needs an unavailable runtime file, hold the dependent flow until the owner supplies an attributed packaged copy or revised source. A source unit's relative template resolution remains distinct from the installed beneficiary's path. Do not assume an out-of-package dependency is installed.
6. **Package inventory and fields.** Before rendering, inventory potential role paths from each otherwise eligible package's own roles and declared eligible local dependency closure. Excluded packages supply conservative claims without rendering them. For selected packages ship own roles and dependency copies reached through rendered dispatch sites, including nested sites. Deduplicate repeated source identities, reject cycles in the resulting package call graph and report actual destination collisions naming both source owners. Qualification disambiguates lookup. Owner-qualified output paths could admit both roles at the cost of a deeper path convention and runtime lookup rules. Keep flat paths and fail when both sources actually claim one package destination. Copies participate in package path, budget, ZIP, source map and gate accounting. Keep filtered index omission.

   Prepare the effective D10 view for independently selected roles before rendering. Resolve a dependency role’s values on first reach through the same resolver and immediately retain findings with its original source and the beneficiary. A conservative path claim does not trigger value diagnostics. The macro reads declared native Codex pin positions and the output path consumes `name`. Keep existing diagnostics for unrepresented top-level model, effort and role description. The folded role has no description reader. [ADR-0032](0032-claude-metadata-and-lint.md) reports each authored `targets.codex.description` and `targets.codex.when.<param>.description` as unrepresented, including inactive branches. Native project descriptions follow [ADR-0031](0031-conditional-frontmatter.md). Supply the same lookup scope through direct render, tokens and template-budget lint callers. A macro invocation without required role context fails with source attribution. Tokens counts rendered source bodies, not multiple dependency copies.
7. **Release.** Stage migrated dispatch sites, reference files and metadata together. Replacing the installed port output requires observed C78 dispatch on the intended pinned install route and rehearsal of owner-controlled restoration. Manifest installation alone is insufficient. Keep the verified old generation active until both pass. If any required branch, PR, scanner or worker route remains unavailable, mark the capability and hold the affected cutover. The published port may claim a narrower scope only with separate approval and verified behavior for that scope. The retained installable generation uses matching source and compiler. Reinstall or version-bump through the owner under ADR-0013 §12 and verify old external paths and side files are gone, including installed-cache restoration tests. Freeze `dispatch(role)` at shipment and use the applicable minor release for the public disposition and render input changes with downstream caller migration.

   On the port's direct Codex worker and non-Claude T3 finish paths through `mz-orchestrate/scripts/codex.sh`, collect the complete read-only review-unit report before returning the `ORCH-RESULT` envelope, including for a blocked review. Preserve BLOCKED and its notes. The controller saves the full report and uses its existing final-coverage parser and retry logic. Only valid completed receipts can be reused. A transported partial report cannot pass the shipment gate by itself.
8. **Hosts.** Only the Codex plugin cell changes. Claude Code keeps native package agents and Antigravity follows D8 and D9.

### Amendments to existing records

- **ADR-0012 §3: extended for derived Codex package copies.** Each role source retains its single owning plugin. Only the reached, rendered reference may appear under another package’s output root, with source and beneficiary tracked separately.
- **ADR-0013 §3: supersedes one determination.** The codex row "subagents `.codex/agents/{name}.toml` + warning" (outside the package) becomes "subagents `roles/{name}.md` inside the package (reference prompt)" in package mode. The other rows stand.
- **ADR-0013 Q-noslot: supersedes the Codex half of the rejection.** "Folding codex subagents into skills was not chosen: … it changes what the artifact is" is reversed for Codex. With the dispatch macro the role stays a delegated, freshly spawned agent. Only its instruction channel changes, from `developer_instructions` to the opening `message`. The Claude instructions → skill rejection stands.
- **ADR-0013 §2: extended.** `PluginDisposition` gains the reference-file variant.
- **ADR-0013 §6: narrowed in effect.** Two plugins with same-named Codex subagents no longer clash at project scope in package mode, because each role lives in its own package. The rule stands for every other case.
- **ADR-0013 §12: applied.** This is a package shape change for Codex (new `roles/` files, no outside-package TOML). It ships with release notes and the installed-owner recovery check. Issue the one-release §12 `shape_changed` notice (WLP008) only if an earlier public release shipped package scope. This is the own ADR §12 expects for promoting Codex subagents.
- **Render contract (compile.rs auto-imports): extended** by one built-in macro beside `ask`. No accepted ADR records `ask` as a determination (ADR-0007 mentions only its registration). ADR-0007's loader root, `fragments/` table and strict rendering are unchanged.

### Consequences

- Marketplace installs can reach their local role prompts and eligible dependency roles without a parallel project TOML install. Eligible role paths are source-mapped and one-copy per destination.
- User-message instructions have different precedence from native role developer instructions. Ambient configuration remains relevant, and compatible fresh-history and pin controls are prerequisites for claimed dispatch parity.
- Port prose dispatch sites need migration. Project mode remains the native role route. Restoring an installed generation uses the supported owner reinstall and smoke check, while retiring a public macro, disposition or render input requires a versioned downstream migration. Later Codex plugin-role promotion requires ADR-0013 §12 review.

### Confirmation

Tagged Codex 0.173.0 and 0.177.4 source exposes v1 and v2 with distinct launch shapes. Both can apply the configured default role when no agent type is supplied. The named port workflows include review-branch dispatching branch-reviewer, review lenses in mz-base and github-pr-scanner dispatch from a role body. The existing emitter places Codex roles outside collections.

1. Inventory and migrate default and T3 dispatch sites, including plain prose, package-root references such as `branch_review_wave_b.md` and named review flows. Move required waves to the entry skill with bounded handoffs unless nested runtime support is qualified. Build a fresh install generation and check real package role outputs, matched D10 pins, no external role TOMLs and no legacy dependency side-file references. Verify old packages restore via the retained compatible renderer/source or compiler/source pair through the owning install route.
2. Test project mode with an unpinned quickstart role and a separate pinned configuration. Test role-only packages with complete and incomplete metadata and with or without a marketplace block. Confirm role-only source eligibility does not itself cause WLP005 or WLP007, while a real beneficiary does. Update current collision, clean-host publication and filtered checks where affected.
3. Test A's skill and companion reaching an own role then a B dependency role using B's parameters and D10 pins. Test own and dependency roles excluded by host settings, qualified and ambiguous references, cycles and repeated imports. With `--plugin A` keep B's unrelated semantic error unrendered while a required B-role error points at B. Exercise a D10 rejected advisory on a reached B role. In filtered directory build, preview and lint the finding retains both beneficiary and source identity. In a separate unfiltered host ZIP, assert the source and beneficiary attribution, the role copies under expected packages and the full applicable index. Seed an archive and assert a role-resolution failure preserves it. Give the reached role a direct and a conditional authored description override and B’s unrelated sibling a different unread override. Filtered lint reports the reached role’s exact description WLC003 override paths with A and B attribution and omits the sibling finding. In separate valid pin controls, confirm direct and conditional model and effort values are dispatched without unread findings. Verify package ZIP and preview output carry plain Markdown roles. Test a synthetic excluded-beneficiary destination collision under filtered directory build, preview and lint, with no marketplace index and the expected conservative inventory. Verify ADR-0017 still rejects the combination of host ZIP and `--plugin`.
4. Compare bytes and sourcemaps across clean builds. Verify no compiled absolute paths. Check tokens and budget lint use the same rendered dispatch text without counting package copies, and direct render errors identify missing lookup context.
5. **Marketplace-only installed check (C78).** Pin each claimed version, schema and authenticated surface independently. Install A without a checkout, project role TOMLs or separate B install. Exercise installed `review-branch` and `github-review-pr` and the separate `github-scan-prs` entry from the beneficiary-only install. For the scanner, use a nonempty PR set larger than the qualified child capacity and verify fetch, the full scoring set across batches and triage handoff. Run branch review below six available slots and require each applicable reviewer to complete before the gate. Run installed `review-branch unit:<path>` through each claimed worker route, including direct Codex and the T3 finish wrapper at the actual worker depth. Supply `mz-orchestrate/scripts/codex.sh` from the pinned Claude-side controller package in the corresponding candidate T3 generation. Check and record this launcher origin separately from the installed Codex beneficiary. The worker side still has only the marketplace-installed A, with no checkout, native role TOMLs or separate B installation. Exercise the wrapper's BLOCKED envelope with its full report, controller ingestion and persistence, final-coverage parser and retry. The first attempt completes all code lenses with a valid `not-required` receipt and leaves blind or design evidence ambient or unavailable. Verify findings survive, the retry reuses code-lens coverage and freshly attempts missing dimensions, and shipment remains blocked while mandatory coverage is absent. Check the folded design-question path actually reaches a qualified questioner, answerer and fresh grader, including a separately qualified no-questions case. Preserve the native dispatch path in a separate control. Verify required packaged protocol reads without a source checkout or ambient path. Verify root-owned waves at default v1 depth and test qualified nested dispatch separately with the actual two- and three-hop requirements and child tool exposure. With an unavailable nested path, require a qualified root-owned flow or retain the gate. Verify installed origin, B's prompt sentinel, task schema and independently check no history inheritance. Repeat with a conflicting configured default role and compare requested and effective model and effort. Test the advisor's actual provider, an effort-only request and a load-valid pin rejected by the spawn catalog. Test hidden single pin field, unavailable native role selection and unavailable fresh-history argument. Assert stop and required isolation-gate behavior. When reverting, restore a prior generation through its owner and verify active cache, role prompt and dispatch execution.

## Pros and Cons of the Options

### (a) Project-scope TOML + WLP001

- Good, because the role gets the native `developer_instructions` slot and native model and effort.
- Good, because it needs no change.
- Bad, because a marketplace-only install has no roles, which fails parity.
- Bad, because a project checkout's TOML hides the gap in testing.

### (b) Fold into the package + dispatch prose (chosen)

- Good, because the package includes the prompts a verified marketplace-only runtime needs.
- Good, because the whole runtime path is inside the package and comes from one build.
- Bad, because instructions travel as `message` text and depend on the model following the dispatch prose.
- Bad, because model and effort depend on client schema exposure.

### (c) Both, prose prefers TOML when listed

- Good, because users who install the TOML get the native slot.
- Bad, because the TOML is outside the package, so marketplace users get nothing more than (b).
- Bad, because a selected stale or foreign role can override model and effort at runtime (role applied after spawn args).
- Bad, because the prose has two branches, and the native branch depends on the model reading the "Available roles" text.
- Bad, because WLP001 stays and testing must cover both paths.

### L1 Per dispatching skill

- Good, because each skill carries only what it dispatches, at a skill-relative path.
- Bad, because it needs dispatch detection. The port names roles in prose, so detection is either a text scan or a source migration, and a miss ships a skill without its role.
- Bad, because `references/roles/` sits in the author's companion namespace ([ADR-0021](0021-skill-companion-package-files.md)).

### L2 Every skill (old renderer)

- Good, because it needs no detection and matches the old layout path for path.
- Bad, because the port grows by 585 role copies, and one role edit touches every skill of the plugin.

### L3 Shared package folder (chosen)

- Good, because there is one copy per reached role per package and the destination is a plain cell layout.
- Good, because generated files stay out of the companion namespace.
- Bad, because nested dispatch needs the resolved package directory passed explicitly from the initial skill.

### P1 Author templates over `{{ host.* }}`

- Good, because it needs no compiler change, and the port already has `h.agent` and `h.model`.
- Bad, because a second model table can diverge from authored native overrides.
- Bad, because templates cannot see the plugin-scope role path (ADR-0013 §2), and role names are not validated.

### P2 Frontmatter declaration

- Good, because the dispatched set is explicit, which would enable L1.
- Bad, because it adds a one-way, compiler-only frontmatter key, against [ADR-0032](0032-claude-metadata-and-lint.md)'s map-only rule.
- Bad, because generating body prose from it means a post-render injection, and the dispatch site in the body still says nothing about how to spawn.

### P3 Built-in dispatch macro (chosen)

- Good, because it reuses the `ask` precedent: matrix data plus one auto-imported macro.
- Good, because it reads the role's effective native overrides and the cell layout, and it validates role names under strict rendering.
- Bad, because it widens the template contract by one macro name.
- Bad, because existing prose dispatch sites must call it to benefit.

## More Information

- Claims backed: C77 (packaging choice), C78 (marketplace-only verification, Confirmation 5).
- Research: research/R9-codex-roles-without-plugin-agents.md; research.md, "Code: G7", "Api: Codex 1, 2, 6".
- Upstream: openai/codex #18988 (plugin agents), #66861 (portable agents), #32587 (schema without model or effort).

## Links

- Part of: [Design 0001](../design/0001-mozg-pipelines-port-support.md)
- Depends on: [ADR-0021](0021-skill-companion-package-files.md)
- Depends on: [ADR-0022](0022-render-markdown-companions.md)
- Depends on: [ADR-0025](0025-plugin-level-files.md) (renderable package resources)
- Depends on: [ADR-0030](0030-model-aliases-and-codex-pins.md)
- Amends: ADR-0013 §3 (`../decisions/0013-plugin-packages.md`): supersedes the Codex subagent `Project` cell in package mode
- Amends: ADR-0013 Q-noslot (`../decisions/0013-plugin-packages.md`): supersedes the rejection of folding Codex subagents
- Amends: ADR-0013 §2, §6 (`../decisions/0013-plugin-packages.md`): extends `PluginDisposition`; narrows the Codex subagent clash case
