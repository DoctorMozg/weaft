---
status: accepted
date: 2026-12-15
deciders: drmozg
---
# Portable operations in weaft

<!-- mz-gov:agdr start -->
agdr_id: agdr-0038
timestamp: 2026-12-15T11:11:29Z
agent: gov-artifact-writer
model: gpt-6.2-sol
trigger: automation
status: accepted
human_signoff: drmozg@2026-12-15T16:01:42Z
<!-- mz-gov:agdr end -->

Extended by [ADR-0043](0043-project-template-imports.md): the root `weaft.yaml` can declare `template_imports`, which bind selected helpers as bare names in every prose body. Explicit imports in a template still take precedence.

Amended by [ADR-0046](0046-import-free-operations.md): operations work as bare calls, so the explicit import is optional.

## Context and decision drivers

Mozg repeats vendor choices in templates, agent metadata and scripts. A host may support subagents while a particular reviewer is excluded. We need deterministic output for seven hosts, explicit loss of behavior and no runtime dependency for Markdown.

## Considered options and tradeoffs

1. The current approach of project macros alone is easy to revise but cannot validate package reachability or handler contracts.
2. Putting every workflow in Rust enables uniform checks but ties releases to project policies and still cannot prove live availability.
3. Split responsibilities. This costs integration tests across renderers but keeps one authority for each fact.

## Decision outcome

Choose option 3. The matrix records native, adapted, prose, unsupported or unverified support by context. Rust resolves references and guarantees. MiniJinja formats instructions and call blocks. Keep T3 routing, retry and memory policies in project templates. Ship reusable task, planning and context macros. Keep native overrides for host-specific behavior.

**API.** Opt in through explicit imports from `weaft/ops.j2`. Preserve `ask`, `host.supports` and ADR-0033 `dispatch`. Treat published names and meanings as versioned source contracts. `supports` tests verified native or equivalent adapted capability. `available` tests eligible, addressable artifacts or declared configuration after filtering, without claiming live access. Share the inventory across build, preview, lint, tokens and library rendering. Reject ambiguous references and cycles. Preserve existing RenderCtx construction. Inventory-dependent calls without a supplied inventory fail with a diagnostic. Mark unavailable runtime evidence explicitly.

**Guarantees.** Use `delegate` with the same role graph as dispatch, including dependency copies. A query alone never pulls a role into a package. Validate reached references before publication. Report explicit compatible fallbacks with source and target. Fail unmet requirements. Sequential work may replace concurrency when authorized. Inline work cannot replace independent review. A confirmation block instructs the agent to wait for an affirmative human reply. Silence stops the workflow. Prose cannot satisfy mandatory enforcement, isolation or receipt of a result.

**Models.** Extend ADR-0030 with opt-in `model_tier` and project mappings for light, standard, advanced, flagship and inherit. Preserve legacy pins. Resolve user request, invocation, native override, role profile and project mapping in that priority order, subject to host constraints. This order expresses intent. Reject known conflicts at build time. Before dispatch, compare late requests against installed pins, inherited constraints and the actual launch schema. If the requested selection cannot be verified or enforced, stop before spawning. Resolve effort separately. Share the result across metadata, prose and launch. Require explicit flagship selection. Never infer native agent access from the chat picker or silently substitute another provider.

**Hooks.** Amend ADR-0027 §11 only for explicitly selected portable command adapters. Preserve native JSON, ADR-0024 variants and ADR-0028 route and publication checks. Generate deterministic wrappers from bundled templates. Raw variants avoid generated code but duplicate protocol conversions. Keep input data separate from executable text. Use a versioned JSON contract and host-specific responses. Start with observed successful agent edits, one handler call per distinct normalized in-workspace Markdown destination in first-seen order. Ordering and deduplication apply within one successful tool event per handler. Coalesce equivalent matchers. Reject overlapping routes where one invocation cannot be guaranteed. Use the final destination for moves. Exclude deletions and external edits. Reject ambiguous outcomes. Combine returned context in order and report failures. Never map prompts to answers or stop attempts to session end. Require an explicit eligible replacement or drop for changed semantics. Reject impossible timeout or failure guarantees. Require separate approval for new dependencies and unverified executable routes before shipping.

## Consequences and confirmation

Integrate SGO-93 and SGO-95 as they land. Leave downstream migration separate. Existing sources retain their output. Stable publication requires explicit sign-off. Consumers can pin the last compatible release until they migrate. Breaking source or handler changes require a major version and a migration guide. To roll back, disable installed routes, revert declarations and imports, reinstall clean prior packages or native variants and recheck trust. Recover persistent handler effects separately from backups.

Directory, ZIP and filtered builds must collision-check and ship wrappers, handlers and helpers at the declared installed paths with working launchers and modes. Test the installed command in each form before publication, including overlapping matchers and late requests against pinned roles.

Check all seven hosts with triage-ticket and an advisor fixture, including T3 on and off on the three primary hosts. Compare CLI results, existing snapshots, missing roles, denied approvals and pin conflicts. Replay packaged knowledge, memory and handoff hooks for moves, duplicates, failures, timeouts and recursion. Require pinned host evidence before claiming runtime equivalence. Source review and baseline tests alone establish no such guarantee.

## Provenance / Links

- [SGO-97](https://linear.app/sgonai/issue/SGO-97)
- Branch `SGO-97-portable-operations` from `9876871`.
