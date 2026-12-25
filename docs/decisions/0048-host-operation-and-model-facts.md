---
status: "accepted"
date: 2026-12-25
deciders: drmozg
---

# Keep each host's operation and model facts in its capability entry

<!-- mz-gov:agdr start -->
agdr_id: agdr-0048
timestamp: 2026-12-25T04:14:52Z
agent: gov-artifact-writer
model: claude-opus-5-6
trigger: automation
status: accepted
human_signoff: drmozg@2026-12-25T04:37:38Z
<!-- mz-gov:agdr end -->

## Context and Problem Statement

weaft keeps what it knows about a host in one `HostCapabilities` constant per host (ADR-0003), and prefers data over code for host differences (ADR-0002). Two files don't follow this. `weaft-hosts/src/operations.rs` answers "what is this tool called here", "where do rules live here" and "does this operation work here" by matching on the host's id. `weaft-core/src/profiles.rs` does the same for models: which model names a host accepts, which field holds the reasoning effort, whether `inherit` is written out. Two more tool names sit in `weaft-core/src/render/operations/register.rs`. In all, thirteen functions compare host ids.

Two things follow from that:

- To learn what these files know about Codex, a reader has to search them for `"codex"`.
- Someone adding a host gets no hint that these files exist. The matches end in `_ => None` or `_ => false`, so the new host builds and quietly reports its tools as unverified and rejects every model.

Where should these facts live, so that they can be read and filled in next to the rest of the host's data, with output unchanged?

## Decision Drivers

- Loose coupling and one clear responsibility per module.
- A host's tool names, locations, operation support and model rules can be read in that host's file.
- Forgetting a tool name, a location or the model rules for a new host is a compile error, not a silent default.
- Rendered files, `weaft targets` output, diagnostics and the `host.*` values templates see stay byte-identical.
- Little churn: the registry, the `Target` trait and their callers already pass `&HostCapabilities` around. This one is the author's, not from the request, and it decides between A and D.
- The allowed imports in `crates/weaft-cli/tests/layering.rs` stay as they are.

## Considered Options

- A. Two plain-data fields on `HostCapabilities`, filled in each host's own file
- B. Separate tables keyed by host, next to the code that reads them
- C. A trait with one implementation per host
- D. A new type that holds `HostCapabilities` together with the two sets of facts
- E. Leave the matches as they are

## Decision Outcome

Chosen option: "A. Two plain-data fields on `HostCapabilities`". A and D both put the facts in the host's file and make the compiler ask for them. D separates them more cleanly, but the registry, the `Target` trait and their callers would have to switch to the new type. A gives up that separation for a much smaller change.

The new types live in private modules under `capability/` and are re-exported from it, so they join the public API of `weaft-hosts`:

```rust
pub struct OperationProfile {
    pub tools: NativeTools,
    /// Names for prose where they differ from the callable tool.
    pub tool_labels: &'static [(&'static str, &'static str)],
    pub locations: Locations,
    /// Lifecycle calls, such as `parallel` or `wait`, the host covers outside a subagent.
    pub adapted_agent_calls: &'static [&'static str],
    /// Session events the host documents and weaft hasn't verified.
    pub unverified_events: &'static [&'static str],
}

/// One slot per tool operation; a host can't leave one out.
pub struct NativeTools {
    pub read_file: Option<&'static str>, // "Read"
    pub shell: Option<&'static str>,     // "Bash"
    // ... search_text, edit_file, web_search, web_fetch, send_message,
    //     tool_search, task_create, delegate_worktree, spawn_agent
}

pub struct ModelRules {
    pub names: ModelNames, // Any, AnyButInherit, ProviderPath, DatedTable
    pub reads_role_model: bool,
    pub writes_inherit: bool,
    pub flagship: Option<&'static str>,
    pub effort: Option<EffortRules>,
}

pub struct EffortRules {
    pub field: &'static str,
    pub values: EffortValues, // Listed(&[...]) or DatedTable
    pub reads_legacy_field: bool,
}
```

`Locations` has the same shape as `NativeTools`: one slot per path and scope. `HostCapabilities` gets `operations: OperationProfile` and `models: Option<ModelRules>`, `None` for a host where weaft can't set a subagent's model. Both are `#[serde(skip)]`, like `kinds` and `package`, so templates don't see them.

How the existing answers map onto this:

- **Dated values keep one source.** Antigravity's model names and Codex's effort values stay in `model_aliases.rs` (ADR-0030, ADR-0039), which field mapping reads too. `DatedTable` only says "look it up there". The lookup is `lookup_override`, as today, which takes only the host's own names: Antigravity accepts `pro` and rejects the alias `opus`. It passes any value through when a host has no table, so the new code rejects the value in that case, and a test requires a table for every host marked `DatedTable`.
- **Model support follows from the model rules.** `support` for `model`, `model_tier` and `reasoning_effort` inside a subagent reads `models` where it matched ids.
- **The existing tool fields stay.** `ask_user` still comes from `ask_user_primitive`. `subagent` comes from the `spawn_agent` slot, which only Codex fills, and then from `subagent_tool`. Codex can't use `subagent_tool`, because templates and `weaft targets` show it. A filled `spawn_agent` also makes `delegate` and `subagent` adapted instead of native.
- **Worktree delegation follows from its slot.** A filled `delegate_worktree` means native support, and it promises the behavior the template describes for Claude Code. The field's comment says so.
- **The OpenCode exception keeps its exact scope.** `for_reference` checks the model of a role placed inline in a plugin only on OpenCode. It will ask for `ProviderPath` rules and inline placement, which among weaft's own hosts holds for OpenCode alone.

What stays code, because it is a rule over facts and not a fact about one host: the order of checks in `support`, `ask_support`, `bundled_file_support`, the tier precedence in `profiles.rs`, and the parser for `provider/model#variant`.

What stays keyed by host id elsewhere and is outside this decision: the wording in `ops.j2` and `dispatch.j2` for arguments, launch modes and delegation, the Codex setup in `render/install.rs`, the dated tables, `FIELD_DEFAULTS` and `OVERRIDE_FIRST` in `capability/fields.rs`, hook routes, package validation and a few checks in lint, overrides and the build command. A new host may still need edits there; searching for `host.id` and the host names finds them. `render/dispatch/run.rs` holds a second copy of the Codex effort field name, and that one moves to `EffortRules.field`.

### Consequences

- Good, because tool names, locations, operation support and model rules are read and filled in beside the rest of a host's data. A new host doesn't compile until every tool, location and model rule has an answer, even if the answer is `None`.
- Good, because `operations.rs` and `profiles.rs` keep only rules, which can be read and tested without knowing the hosts.
- Bad, because `HostCapabilities` grows from 26 fields to 28 and now also holds facts about operations and models. Keeping each set in its own type and module limits that.
- Bad, because hosts with few known tools carry a run of explicit `None`s.
- Bad, because three short lists still hold operation names as strings, and an entry left out of them compiles. Tests check that each name is a known operation of the right group and appears once. The slot types get no `Default` and no all-`None` constant, since either would undo the compile error.
- Bad, because the compiler can't ask when a host is built from another with `..`. `PI_SUBAGENTS` is the only one, and it will set both fields itself.
- Rust callers of the published `weaft-hosts` crate break if they build a full `HostCapabilities` literal or call `operations::location`, which takes the host instead of its id. After 0.2.0, each new slot or rule variant is a breaking change for them too.
- A Rust caller who copies a host under a new id, as in `HostCapabilities { id: "custom", ..CODEX }`, now keeps Codex's tool names and model rules. Today they are lost with the id. This is the intended meaning of a copy, but it is a change. The CLI, templates and `weaft.yaml` don't change.
- Easy to undo in the source, because no file format or output depends on it. Only release candidates carry these APIs today. Once 0.2.0 is final, making or reverting the change needs a new 0.x minor version (ADR-0011, ADR-0020).

### Confirmation

1. Before any code moves, tests record today's answers for all seven hosts and for Pi with subagents, which the current `targets --operations` snapshot doesn't cover:
   - support for every operation, inside and outside a subagent;
   - every tool name, tool label and location, with `tool` and `tool_label` checked separately for Antigravity;
   - the result or exact error of `resolve` and `for_reference` for: a role model without a tier, tier `inherit` with and without a pin, a flagship model, all four sources of an effort value set at once, and accepted and rejected model and effort values, including an alias such as `opus` on Antigravity;
   - the fields and dispatch pins a profile writes, and OpenCode roles in a project and in a plugin.

   The recorded answers must not change with the move. Only the calls to `location` may, for its new signature.
2. The old and new binaries give the same stdout, stderr, exit status and files over the recorded command set and the test suite's own CLI calls. The existing `template_context_flat_project` snapshot, which prints `{{ host }}`, stays unchanged.
3. A test fails if `operations.rs`, `profiles.rs` or `register.rs` compares a host id.
4. The "New host" steps in `CLAUDE.md` name both fields, the places above that still need edits, and the search that finds the rest. `CLAUDE.md` and `docs/src/capability-matrix.md` say that skipped fields aren't visible to templates. `CHANGELOG.md` and the "Rust callers" section of `docs/src/port-migration.md` describe the API change.

## Pros and Cons of the Options

### A. Fields on `HostCapabilities`

- Good, because it follows `kinds`, `package` and `hook_dialect`, which already hold structured facts that templates don't see. `kinds` also has one slot per kind for the same reason.
- Good, because callers already hold the struct. Besides `location`, only the internal `native_tier` and its caller in dispatch change.
- Bad, because every new area of host knowledge makes this struct larger.

Lists of name pairs were considered in place of slots. They are shorter, but a forgotten tool or a typo would compile, which is the problem this decision is meant to fix.

### B. Tables keyed by host

Its strongest form keys each table by a closed `HostId` enum, so a missing host is a compile error too.

- Good, because `capability` learns nothing about operations or models, and each table sits beside its only reader.
- Good, because `FIELD_DEFAULTS` and the dated model tables already work this way.
- Bad, because these facts stay away from the rest of the host's data. Constants in each host's file would fix that, but then only the join by id differs from A.
- Bad, because the enum is a second list of hosts to keep in step with the registry.

### C. A trait per host

- Good, because required methods in each host's file would meet the first three drivers.
- Good, because a host could express a difference that data can't.
- Bad, because nothing here needs that: every difference found is a name, a list or a choice among a few rules. ADR-0002 uses code only where data falls short.
- Bad, because callers hold `&HostCapabilities`, so each host would also need a trait object in that struct or a lookup by id.

### D. A type around `HostCapabilities`

- Good, because `HostCapabilities` stops growing and each set of facts has a clear owner. Code that needs only capabilities can keep borrowing them.
- Bad, because the registry, `Target::capabilities()` and the render, lint and profile code that starts from them must switch to the new type. A default `capabilities()` method would spare callers that need nothing else, but it is still the larger change.

### E. Leave it

- Good, because it keeps the Rust API, and could still get the tests from confirmation step 1 plus a checklist in `CLAUDE.md`.
- Bad, because a new host may need arms in up to thirteen functions, and only the checklist would say so.

## More Information

- Extends [ADR-0002](0002-field-mapping-escape-hatch-tiers.md) (data before code) and [ADR-0038](0038-portable-operations.md) (portable operations) to these facts, and changes neither.
- Builds on [ADR-0003](0003-single-source-host-registry.md) (one host registry).
- Leaves [ADR-0030](0030-model-aliases-and-codex-pins.md) and [ADR-0039](0039-codex-reasoning-effort-admission.md) as they are.
- Part of SGO-218.

## Provenance / Links

- **Branch**: SGO-218-m10-host-facts
- **Decision recorded**: 2026-12-25T04:37:38Z
- **Human sign-off**: drmozg@2026-12-25T04:37:38Z
