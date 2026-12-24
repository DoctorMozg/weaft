---
status: "accepted"
date: 2026-12-10
deciders: drmozg
consulted: gov critic panel
informed: weaft maintainers
human_signoff: "drmozg (2026-12-10)"
---

<!-- mz-gov:agdr start -->
agdr_id: agdr-2026_12_10_govern_adr14_open_items
timestamp: 2026-12-10T06:02:05+04:00
agent: gov-artifact-writer
model: claude-opus-5-5
trigger: user-prompt
status: accepted
human_signoff: drmozg@2026-12-10T02:39:51Z
<!-- mz-gov:agdr end -->

# 0015. Closing ADR-0014's open items: Claude read-only and background fields, lint suppression, Codex symlinks

## Status

Accepted. Amends [ADR-0014](0014-weaft-lint-capability-codex-shadowing-sourcemap-rules.md).

## Context and Problem Statement

[ADR-0014](0014-weaft-lint-capability-codex-shadowing-sourcemap-rules.md) (accepted
2026-12-10, amends ADR-0011) left five items open:

1. P4, linting a Codex chain against the strictest cap visible anywhere, was raised by
   reviewers but never weighed.
2. `readonly: true` on a subagent is dropped on claude-code, so the quickstart and the
   `weaft init` starter warn on every lint. Weaft could emit a restriction instead.
3. `weaft lint` has no way to silence a rule; ADR-0014 deferred it.
4. The `omitted_on_purpose` exemption for `is_background` (claude-code, opencode, codex)
   has no source or date.
5. How the Codex chain rule treats a symlinked `AGENTS.md` was a pre-ship check, not a
   decision.

Research for this record (`research.md` in the task directory, checked 2026-12-10) changed
two of them: Claude Code's subagent frontmatter has `background` and `disallowedTools`
keys, and `permissionMode: plan` is not read-only. Codex's loader source settles most of
item 5. Which restriction should weaft emit, how should a user silence a lint rule, and
what do items 1, 4 and 5 resolve to?

### Facts this record rests on

Confidence is the researcher's grade; "unverified" facts are pre-ship checks below.

- **Claude Code subagents** (https://code.claude.com/docs/en/sub-agents, checked
  2026-12-10, high): frontmatter accepts `tools`, `disallowedTools`, `model`,
  `permissionMode`, `background` and other keys. `disallowedTools: Write, Edit` "keeps
  Bash, MCP tools, and the rest of its pool"; a `tools` list that includes Bash can still
  change files through Bash. `background: true` keeps the subagent in the background "even
  when Claude asks to wait for it"; custom subagents already start in the background by
  default, so without the key Claude can still wait on one. Plugin subagents ignore
  `hooks`, `mcpServers` and `permissionMode`.
- **Plan mode is not read-only** (https://code.claude.com/docs/en/permission-modes,
  checked 2026-12-10, high): "a shell command that runs during planning can change your
  files", and a parent session in `bypassPermissions`, `acceptEdits` or auto mode
  overrides the subagent's `permissionMode`.
- **Unverified:** (a) whether a parent in bypass or auto mode also overrides `tools` /
  `disallowedTools`; (b) whether plugin subagents honor `disallowedTools` (inferred only
  from its absence on the ignored list); (c) whether `disallowedTools` accepts a YAML list
  at runtime (the frontmatter reference gives it the same syntax as `tools`); (d) whether a
  subagent kept in the background by `background: true` loses tools it has in the
  foreground (the docs say background runs use a smaller tool pool).
- **Precedence** (sub-agents page, medium): Claude Code removes `disallowedTools` from the
  resolved tool set, including tools named in `tools`.
- **opencode** subagents "always run in the background" and have no key for it
  (https://opencode.ai/docs/agents/, checked 2026-12-10, high).
- **Codex** custom-agent TOML has no background key
  (https://learn.chatgpt.com/docs/agent-configuration/subagents, checked 2026-12-10, high).
- **Cursor** (https://cursor.com/docs/agent/subagents, now redirecting to
  https://docs.grok.com/build/agents-window/subagents, checked 2026-12-10, high):
  `is_background` defaults to `false` ("blocks until the subagent completes");
  `readonly` means "no file edits, no state-changing shell commands".
- **Codex `AGENTS.md` loader** (`codex-rs/core/src/agents_md.rs` at `ec29bc2`, unchanged
  on main as of 2026-12-10): candidate probes follow symlinks ("Symlinks are allowed.") and
  pick a candidate only when the target is a regular file (high). `NotFound`, which is what
  a dangling link returns, and a non-file target are skipped, and the next candidate name in
  that directory is tried (high). Any other probe error (a link loop, a permission error)
  propagates; outside a sandbox Codex logs it and drops all project docs for that
  environment (medium); inside a sandbox the load fails (low). The charge is the byte
  length of what was read from the target (high).
- **weaft code:** `CLAUDE_SUBAGENT_FIELDS` (`capability.rs:259-280`) maps `name`,
  `description`, `tools`, `model`; `FieldSource` has `TopLevel`, `TargetOverride` and
  `Const`, and `FieldSource::key()` (`capability.rs:895-921`) feeds the template-visible
  `host.kind.field_map` (`compile.rs:141-165`). `lint::run` (`lint/mod.rs:17-27`) is called
  only by `weaft lint`; `weaft build` runs no lint, so rules such as `duplicate_name` are
  the only guard against colliding output. `weaft::lint::render` is emitted inside
  `lint::run` (`lint/budget.rs:22`). `ProjectInfo` (`ir.rs:49-77`) ignores unknown
  `weaft.yaml` keys and is serialized into templates as `project` (`compile.rs:179-225`).
  A skill and a subagent may share a name (`lint/required.rs:35-48`); `Diagnostic.artifact`
  is display text (`diag.rs:141-149`).

## Decision Drivers

- No false findings: `error` only for documented host behavior (ADR-0014).
- A restriction weaft emits must be reported as partial whenever it may not hold; unknown
  cases warn rather than stay silent.
- Fail closed where that does not rewrite the tools an author listed; where it would, emit
  what can be enforced and warn about the rest.
- Data over code (ADR-0002): a field mapping is data before it is a transform hook.
- Correctness guards that nothing else re-checks, and the hard byte cap, must never be
  silenceable.
- Small new surface: anything in `weaft.yaml` is a schema users write.
- Determinism and snapshot stability where nothing meaningful changes.

## Considered Options

**Item 1, Codex cap source.** ADR-0014's P0-P3, plus:
- P4. Size every chain against the smallest `project_doc_max_bytes` found anywhere.
- P4w. P4 as an opt-in `warn`-only check.

**Item 2, `readonly` on claude-code.**
- R-a. `permissionMode: plan` (the user's first pick, conditional on research).
- R-b. `disallowedTools: [Write, Edit, NotebookEdit]`, with a warning unless every listed
  tool is known not to write.
- R-c. `tools` minus a write-capable table (Write, Edit, NotebookEdit, Bash).
- R-d. R-a and R-b together.
- R-e. Keep `readonly` unrepresented on claude-code (ADR-0014 as signed).
- R-f. R-b, plus `Bash` in `disallowedTools` when `tools` is absent.

**Item 4, `is_background` on claude-code.**
- I-a. Emit `background: true` for `is_background: true`.
- I-b. Keep claude-code in `omitted_on_purpose`, with a source.
- I-c. I-a, plus a warning on an explicit `is_background: false`.

**Mechanism for items 2 and 4.**
- M-a. A data variant of `FieldSource` that emits a fixed value when a boolean field is
  `true`.
- M-b. A claude-code `FieldTransformSet` (ADR-0002 tier 2), like `codex.rs:51-86`.

**Item 3, suppression in `weaft lint`.**
- S-a. A `lint:` block in `weaft.yaml`: per-rule `off | warn | error` and a per-rule list
  of artifacts the rule skips, for advisory rules only.
- S-b. S-a's per-rule levels plus a frontmatter key on each artifact naming the rules it
  silences.
- S-c. Per-rule levels only.
- S-d. Keep it deferred.
- S-e. CLI flags (`--allow <rule>`), or a separate lint TOML beside `weaft.yaml`.

**Item 5, symlinks.** Following the loader is the only option that avoids false findings;
the open choice is the severity of an unreadable candidate (`warn` until confirmed, or
`error` now).

## Decision Outcome

Chosen: P4 and P4w rejected; R-b; I-a; M-a; S-a; Codex symlinks followed as the loader
does, with an unreadable candidate starting as `warn`.

### 1. P4 is rejected (amends ADR-0014 §2)

P4 and P4w are added to ADR-0014's weighed options and rejected. P2 already applies a
nested `.codex/config.toml` cap to the chains in its subtree, which is where Codex applies
it; P4 reports chains Codex loads in full, against the `error` driver. P4w avoids the false
`error` but warns on every chain that a stricter config elsewhere would cut, and a team that
wants a conservative cap already has a route: the linter's `[codex]` table, which P2 honors
where no repo config overrides it. This rejection covers P4 only; ADR-0014's other Codex
pre-ship checks stay as written.

### 2. `readonly: true` on claude-code emits `disallowedTools` (amends ADR-0014 §1)

`CLAUDE_SUBAGENT_FIELDS` gains a rule that emits `disallowedTools: [Write, Edit,
NotebookEdit]` when `readonly` is `true`, and nothing when it is `false` or absent. An
authored `tools` list is emitted unchanged next to it.

Two dated lists live in `capability.rs` next to the rule, each with `source` (the
sub-agents page) and `checked_on`:

- `CLAUDE_WRITE_TOOLS`, the denylist emitted above.
- `CLAUDE_NON_WRITING_TOOLS`: `Read`, `Grep`, `Glob`, `WebFetch`, `WebSearch`. No Claude
  Code page lists non-writing tools, so each entry is a maintainer judgement from the
  tool's description, recorded with `checked_on`; a doubtful tool stays off the list.

Honesty rule. Since Claude Code removes `disallowedTools` from the tool set, the rule
looks at `tools` minus `CLAUDE_WRITE_TOOLS`. A claude-code subagent with `readonly: true`
gets `weaft::lint::field_partly_represented` (`warn`) when `tools` is absent or what
remains names any tool outside `CLAUDE_NON_WRITING_TOOLS`: `Bash`, `PowerShell`, `Agent`
(it can delegate to a writer), any `mcp__*` tool, or a name weaft does not know. The
message lists those tools. A stale list therefore errs toward a warning: a new Claude Code
tool is unknown, so it warns. `tools: [Read, Grep]`, the `weaft init` starter's list, gets
no finding. When `tools` names something in `CLAUDE_WRITE_TOOLS`, a `warn` under the same
code says `readonly` removes it (`[Read, Write]` runs with `Read` only); when nothing
remains (`tools: [Write]`), the message says Claude Code may refuse to launch the
subagent.

`readonly` on claude-code now counts as represented for `field_not_represented`, so the two
rules never both fire on one key. The template flag `agent_supports_readonly` stays `false`
for claude-code: templates that branch on it keep their prose fallback, because the
restriction is partial. Codex and opencode are unchanged: `readonly` stays
`field_not_represented` there.

- R-a is rejected: plan mode lets shell commands write, a parent mode overrides it, and
  plugin subagents ignore `permissionMode`.
- R-c is rejected although it is closer to Cursor's meaning ("no state-changing shell
  commands") and fails closed: it rewrites the author's tool list on one host only, the
  quickstart reviewer would lose the Bash it needs, and with `tools` absent it strips
  nothing. R-b enforces what Claude Code can enforce and warns about Bash instead.
- R-d is rejected: `plan` adds no restriction R-b lacks and inherits R-a's override.
- R-e is rejected: weaft emits no restriction at all, and silencing the finding with the
  new `lint:` block would hide that.
- R-f is rejected for the same reason: closer to Cursor's meaning, but an agent relying on
  the default tool pool would lose Bash with nothing in its source saying so.
- The lists differ from the table ADR-0014 rejected: that table would have let `tools`
  silently satisfy `readonly`; here the denylist is emitted and the allowlist only decides
  when a warning can be skipped.

### 3. `is_background` (item 4, amends ADR-0014 §1 condition 4)

- **claude-code, I-a:** `is_background: true` emits `background: true`; `false` emits
  nothing. The deciding fact: Claude Code can still wait on a default subagent, and
  `background: true` stops that, so the author's `true` changes behavior there. opencode
  has no foreground mode, so `true` changes nothing there. claude-code leaves the
  `omitted_on_purpose` list.
- **Explicit `false` on claude-code:** Cursor's `false` ("block the parent") cannot be
  expressed; Claude Code may still run the subagent in the background. This divergence is
  accepted: `false` is Cursor's default, ADR-0014 condition 2 treats it as unset, and
  `docs/src/subagents.md` says so.
- I-b is rejected: it drops an author's `true` that Claude Code can honor. I-c is
  rejected: ADR-0014 condition 2 treats `false` as unset for every boolean field, and an
  exception for one field on one host would make that rule inconsistent.
- **opencode** stays in `omitted_on_purpose`: subagents always run in the background
  (https://opencode.ai/docs/agents/, checked 2026-12-10).
- **codex** stays in `omitted_on_purpose`: no key exists
  (https://learn.chatgpt.com/docs/agent-configuration/subagents, checked 2026-12-10).
- Each `omitted_on_purpose` entry carries `source` and `checked_on`, like the read-side
  tables.

### Mechanism: a data field source (M-a)

`FieldSource` gains a variant that reads a boolean `TopLevel` field and emits a fixed value
when it is `true` (exact name and value type fixed in implementation; it holds a bool and a
list of strings). It is tier-1 data under ADR-0002. For ADR-0014 it is a `TopLevel` read of
the boolean key (`readonly`, `is_background`): condition 2 counts it as emitting that key,
because the output follows the author's `true`; condition 5 matches it as `TopLevel`; and
`field_unknown` treats the key as read. The host spellings `disallowedTools` and
`background` are emitted names, not canonical keys, so an authored top-level
`disallowedTools` still gets `field_unknown`. `FieldSource::key()` returns the boolean key,
and the template-visible `host.kind.field_map` serializes the new variant with its key and
emitted name.

The variant is bounded to "boolean `true` → one fixed value"; anything richer (value
maps, conditions on other fields) stays a transform hook, so the field map does not grow
into the mini-language ADR-0002 rejected.

M-b is rejected: it would add claude-code's first transform hook for two fixed values, and
ADR-0014 condition 2 counts only `transform: false` rules, so each transform rule would need
an exception there.

### 4. Suppression in `weaft lint` (item 3, S-a)

```yaml
lint:
  rules:
    field_partly_represented: off      # off | warn | error
  allow:
    field_not_represented: [subagent:code-reviewer]
```

- **Configurable rules.** Only advisory rules, named without the `weaft::lint::` prefix:
  `dropped`, `empty_intersection`, `ask_user_in_subagent`, `ask_user_unsupported`,
  `token_budget`, `unused_parameter`, `field_not_represented`, `field_partly_represented`
  and `field_unknown`. The list lives as one const in `lint/`. The retired codes
  `asset_unsupported_by_target` and `subagent_unsupported_by_target` (`lint/targets.rs:23-31`,
  never emitted) are not on it.
- **Build's own warning.** `weaft build` prints its own drop warning; the `lint:` block
  does not change it, since build does not read the block.
- **Not configurable.** `render`, `required`, `duplicate_name`, `invalid_name`,
  `duplicate_skill`, `missing_skill_md`, `invalid_target_id` and `config`: `weaft build`
  runs no lint, so these are the only guard against broken or colliding output. The hard
  byte cap (`weaft::budget::hard_bytes`) is outside the namespace. Naming any of them is a
  `weaft::lint::config` error.
- **`rules`** sets a level and applies after `--strict`, so an explicit level wins
  (`token_budget: warn` stays `warn` under `--strict`). **`allow`** drops a rule's findings
  for the listed artifacts; when both apply, `allow` wins.
- **Artifact selectors.** `kind:name` (`skill:`, `subagent:`, `instruction:`, `command:`,
  `hook:`, and `manifest:` for the artifacts synthesized from `weaft.yaml`: `settings`,
  `mcp`, `plugin`, `ignore`), or a bare name when exactly one artifact has it; a bare name shared by two
  kinds is a `weaft::lint::config` error naming both selectors. Findings carry the
  artifact's kind and name as structured fields next to the display text; a finding with no
  artifact (a manifest-level finding) can only be changed through `rules`.
- **Validation.** A non-configurable rule name is an `error`. An unknown rule name and an
  unknown artifact are `warn`: a config written for a newer weaft, or a renamed artifact,
  must not fail CI on an older one, and the warning shows on every run so a typo is not
  silent. A renamed rule keeps its old name as an alias, and a retired rule stays accepted
  as a no-op; both warn, as ADR-0011 Decision 15 does for weaft-lint. `tools_not_enforced`
  needs no alias, since it never shipped.
- **Build is unaffected.** `ProjectInfo` keeps `lint` as raw YAML, excluded from the
  template `project` value; only `weaft lint` decodes and validates it. `weaft build`,
  `preview` and `tokens` neither read nor reject it. weaft releases before this one ignore
  the block, so a mixed-version CI runs unenforced.
- Vocabulary matches weaft-lint's per-rule `off | warn | error` (ADR-0011 Decision 11);
  `allow` by artifact is the source-side counterpart of its per-path ignores. weaft is 0.x:
  the block may change in a minor release with a changelog entry; it is not on ADR-0011's
  freeze list, which covers weaft-lint.
- S-b is rejected: suppressions would scatter across files, and the frontmatter key would
  need a reserved exemption from `field_unknown`. S-c is rejected: it cannot scope
  silencing to one artifact. S-d leaves the starter's findings unsilenceable. S-e is
  rejected: CLI flags are not stored with the project, and a second config file splits one
  project's settings in two.

### 5. Symlinks in the Codex chain rule (item 5, amends ADR-0014 §2)

The chain rule follows symlinks, as Codex does:

- A candidate counts only when its target is a regular file, and it shadows the
  lower-priority names even if its content turns out empty.
- **Charging follows the loader's read loop** (`agents_md.rs` at `ec29bc2`, lines
  153-196), amending ADR-0011's and ADR-0014's raw-length sum: walking the chain from the
  root, each selected file is read, truncated to the remaining budget, then checked for
  whitespace on the truncated bytes, then debited. A file whose truncated bytes are all
  whitespace contributes nothing, so a later file can still load. Once the budget is spent,
  later files are not read.
- A dangling symlink or one to a directory is skipped and does not shadow the next name, so
  a dangling `AGENTS.override.md` leaves `AGENTS.md` in force.
- **Unreadable candidates, two phases.** A probe error other than `NotFound` (a loop, a
  permission error on the link) aborts discovery whatever the remaining budget, after
  candidate precedence and the `project_doc_max_bytes = 0` short circuit; its directory
  becomes a chain endpoint. A selected regular target that fails to read (a permission
  error on the file) matters only if the loop reaches it with budget left; once the budget
  is spent Codex skips the read. Either case gives one finding saying Codex drops every
  project doc for that environment. It starts as `warn` (`basis: recommendation`): the
  error path is read from source at medium confidence, and a permission error depends on
  the user (root in CI reads what a developer cannot). It becomes `error` (`basis: hard`)
  once the pre-ship parity check reproduces the drop for both phases. If the `warn` has
  already shipped past ADR-0011's release gate, raising it also needs Decision 15's
  breaking version bump and two minor releases of deprecation warning.
- Under `--emitted`, candidate paths stay inside `<dir>`; a link's target may lie outside
  it and is read to size the chain, as Codex reads it.

### Consequences

- Good, because the `weaft init` starter loses its claude-code finding, and the remaining
  quickstart finding names exactly what stays writable.
- Good, because a user can silence advisory rules globally or per artifact without
  touching frontmatter, and cannot silence correctness rules or the hard byte cap.
- Good, because items 1, 4 and 5 now rest on dated sources instead of pending checks.
- Bad, because `weaft build` output changes for claude-code subagents with `readonly: true`
  (they lose Write, Edit and NotebookEdit) or `is_background: true` (they stay in the
  background): runtime behavior, not only a snapshot. The `code_reviewer_claude_code`
  snapshot changes; others do not. `CHANGELOG.md` records it.
- Bad, because the two Claude tool lists are dated data that need re-checking when Claude
  Code adds tools; until then new tools warn.
- Bad, because `weaft.yaml` gains a `lint:` block users write, and rule names become part of
  what users type.
- Neutral: the Codex loader facts rest on one commit; a loader change means re-checking.
- Rollback: removing or shortening the emitted `disallowedTools` later widens permissions,
  and plugin packages built under ADR-0013 keep the old frontmatter, `background` included,
  until republished, so such a change needs a changelog entry in a Breaking changes group
  (added to `CHANGELOG.md`, which has only Features and Changes today).
- Amends ADR-0014: §1 (claude-code `readonly` and `is_background`, condition 4 list,
  quickstart and starter finding counts, `docs/src/subagents.md` sentence), §2 (P4 and P4w;
  symlink semantics), the deferred-suppression sentence, and the symlink part of the
  pre-ship check.
- Code that changes: `capability.rs` (new `FieldSource` variant and `key()`, two claude-code
  rules, the two tool lists, `omitted_on_purpose` sources), `pipeline/map.rs` (read the
  variant), `compile.rs` (field-map serialization; `lint` excluded from `project`),
  `lint/` (the new rule, the authored-value test for the variant, the configurable-rule
  const, the `lint:` filter, `weaft::lint::config`), `diag.rs` (structured artifact kind
  and name), `ir.rs` (`ProjectInfo.lint` as raw YAML, and the 20 test fixtures that build
  `ProjectInfo`), the claude-code snapshot, `README.md` and `docs/src/subagents.md` rows on
  `readonly` and `is_background`, a docs page for the `lint:` block, `cli_tests.rs`'s
  quickstart counts, `CHANGELOG.md`, `docs/weaft-system-report.html`, which lists the
  `FieldSource` variants, the README animation source
  `assets/gifs/src/weaft-subagent.html` (lines 42-46 show claude-code `tools:` only; rerender
  per `CLAUDE.md`), and the scaffold comment at `init.rs:104`.
- `weaft-lint`, when built: the chain rule carries §5; its read-side table gains
  claude-code subagent rows for `disallowedTools` and `background` with sources. How Cursor,
  which also reads `.claude/agents/`, treats those keys is unverified and starts as no
  finding.
- Door class: two-way until ADR-0011's release gate. Emitted keys change on the next build;
  the `lint:` block is 0.x schema. §5's semantics and its finding freeze with the Codex chain
  rule at that gate; if the rule ships after the gate, the unreadable-candidate finding
  ships as `warn` for one release first (ADR-0011 Decision 15).

### Confirmation

- Build: the quickstart `code-reviewer` on claude-code emits `disallowedTools: [Write,
  Edit, NotebookEdit]` after `model` and no `background` key (`is_background: false`); a
  subagent with `is_background: true` emits `background: true`; `readonly: false` emits no
  `disallowedTools`; cursor, codex, opencode and agents-md snapshots are unchanged; the
  determinism test passes; a template reading `project.lint` is an undefined-variable error.
- Lint, `readonly`: the quickstart gives `field_not_represented` for `tools` on cursor and
  `field_partly_represented` on claude-code naming `Bash`; the `weaft init` starter gives
  only the cursor `tools` finding; `readonly: true` with no `tools`, with `[Read, Agent]`,
  with `[Read, mcp__github__create_issue]` and with `[Read, FutureTool]` each give
  `field_partly_represented`; `tools: [Write]` gives the no-tools-left message; `[Read,
  Write]` gives only the message that `readonly` removes `Write`; `readonly: true` on codex and
  opencode still gives `field_not_represented`; `is_background: true` warns on no host; a
  top-level `disallowedTools` key gets `field_unknown`.
- Suppression: `lint.rules.field_partly_represented: off` removes that finding;
  `lint.allow.field_not_represented: [subagent:code-reviewer]` removes only that
  artifact's findings; a skill and a subagent both named `x` with `allow.dropped: [x]` give
  a `config` error; `lint.rules.dropped: error` makes `weaft lint` exit non-zero;
  `lint.rules.render: off` and `lint.rules.duplicate_name: off` each give a `config`
  error, and a broken template still fails `weaft lint`; a codex `AGENTS.md` over 32 KiB
  fails `weaft lint` with every `lint:` setting; an unknown artifact in `allow` gives a `warn`; `--strict` with
  `token_budget: warn` leaves the finding `warn`; `lint.rules.no_such_rule` and
  `lint.rules.asset_unsupported_by_target` each warn and change nothing;
  `allow.dropped: [subagent:x]` keeps the `dropped` finding for `skill:x`;
  `allow.dropped: [manifest:settings]` drops only the settings finding; `allow` never
  removes an artifact-free `unused_parameter` finding; when `rules` sets `error` and `allow`
  lists the artifact, the finding is dropped; `weaft build` and `weaft preview` succeed
  with `lint: false` and with a malformed `lint:` block.
- Codex symlinks (Unix fixtures): a symlinked `AGENTS.md` to a regular file is charged its
  target's length; a symlink to a whitespace-only file shadows a lower-priority fallback
  and is charged zero; with 4 bytes left, a symlink to `    X` truncates to whitespace and a
  descendant `Y` still loads; a dangling `AGENTS.override.md` next to an `AGENTS.md` picks
  `AGENTS.md`; a symlink to a directory is skipped; a nested directory holding only a
  looping `AGENTS.md` gives one `warn` finding, also when the budget is already spent; a
  loop shadowed by a valid `AGENTS.override.md` gives none; with `project_doc_max_bytes =
  0`, a loop gives none; a symlink to a regular file without read permission gives the
  finding when budget remains and none when the budget is spent before it.
- Pre-ship checks, before the change is released, recorded with date and Claude Code or
  Codex version: a subagent with `tools: [Read, Edit]` and `readonly: true`, run with a
  control copy without `readonly` that can edit, cannot call `Edit` under a parent in
  `default`, `acceptEdits`, `bypassPermissions` and auto mode, and as a plugin subagent;
  a `[Read, Grep]` subagent's allowlist holds in the same modes. If a parent mode lifts
  either list, `field_partly_represented` fires for every claude-code `readonly`
  subagent, the starter included, naming that mode. The emitted YAML list form of
  `disallowedTools` is honored (if not, emit the comma string). A `background: true`
  subagent is run in a configuration that would otherwise wait for it, and its tool pool
  is recorded. Codex drops project docs for a looping `AGENTS.md` and for an unreadable
  regular target (if both reproduce, the finding becomes `error`).

## Pros and Cons of the Options

### P4 and P4w. Strictest visible cap

- Good, because P4 never passes a chain any config would truncate.
- Bad, because P4 reports chains Codex loads in full, against the `error` driver.
- Bad, because P4w adds noise for a need the `[codex]` table already covers.

### R-a. `permissionMode: plan`

- Good, because it needs no tool list.
- Bad, because shell commands can write in plan mode, and parent modes override it.
- Bad, because plugin subagents ignore it.

### R-b. `disallowedTools` plus a partial warning

- Good, because it removes the file-edit tools in the session modes the docs describe as
  honoring frontmatter, and in plugin subagents if the pre-ship check confirms it.
- Good, because it keeps the author's `tools` list and reports what stays writable.
- Bad, because Bash and MCP writes remain possible, so the warning stays for many agents.

### R-c. Strip write tools from `tools`

- Good, because it fails closed when `tools` is present.
- Bad, because it removes Bash on one host only, and does nothing when `tools` is absent.

### R-d. Both

- Good, because a parent in `default` mode adds plan mode's prompts on top.
- Bad, because those prompts are not a restriction and parent modes override them.

### R-e. Unrepresented

- Good, because no output changes.
- Bad, because no restriction is emitted, and silencing the finding hides that.

### R-f. Add Bash when `tools` is absent

- Good, because a default-pool agent loses its main shell writer.
- Bad, because it silently removes a tool the author did not mention.

### I-a. Emit `background: true`

- Good, because the author's `true` keeps its meaning on claude-code.
- Bad, because explicit `false` still cannot be expressed.

### I-b. Keep claude-code exempt

- Good, because no output change.
- Bad, because an expressible author value is dropped.

### I-c. Emit and warn on `false`

- Good, because the divergence is visible.
- Bad, because it warns on Cursor's default value.

### M-a. Data field source

- Good, because it stays tier-1 data and fits ADR-0014's authored-value test.
- Bad, because every reader of `FieldSource` handles one more variant, and conditional
  data is a first step toward the mini-language ADR-0002 rejected (bounded above).

### M-b. Transform hook

- Good, because no new enum variant, and the pattern exists in `codex.rs`.
- Bad, because ADR-0014 condition 2 needs an exception per transform rule.

### Item 5 severity: `warn` first

- Good, because a finding resting on medium-confidence source reading cannot fail a
  correct project's CI.
- Bad, because until the parity check, a real drop of every project doc is only a warning.

### Item 5 severity: `error` now

- Good, because the consequence, if real, is severe.
- Bad, because it breaks the `error` driver while the error path is unconfirmed, and a
  permission error depends on who runs the linter.

### S-a. `lint:` block, advisory rules only

- Good, because one place, matching weaft-lint's vocabulary, with no frontmatter key.
- Bad, because a rule-wide `off` also hides future real findings, and stale `allow`
  entries linger (unknown artifacts only warn).

### S-b. Frontmatter suppression key

- Good, because the suppression sits next to the artifact.
- Bad, because suppressions scatter and need a reserved key.

### S-c. Levels only

- Good, because smallest.
- Bad, because silencing one artifact silences all of them.

### S-d. Deferred

- Good, because no work.
- Bad, because the starter's findings stay unsilenceable.

### S-e. CLI flags or a separate file

- Good, because `weaft.yaml` stays unchanged.
- Bad, because flags are not stored with the project, and a second file splits settings.

## More Information

- Amends: [ADR-0014](0014-weaft-lint-capability-codex-shadowing-sourcemap-rules.md)
- Depends on: [ADR-0002](0002-field-mapping-escape-hatch-tiers.md),
  [ADR-0011](0011-standalone-weaft-lint-cli.md),
  [ADR-0013](0013-plugin-packages.md) (plugin subagents)
- Out of scope, found during research: opencode's V2 agent docs deprecate top-level
  `permission` and `tools`; Codex agent files ignore `sandbox_mode`. Both bear on how
  `readonly` could be represented on those hosts later.

## Provenance / Links

- Task: `.mz/task/2026_12_10_govern_adr14_open_items/` (two discuss iterations; `discussion_2.md` aggregate PASS)
- Branch: `claude/weaft-v0-1-spec-pKbqm` at `89e7f4e` (artifact uncommitted at sign-off)
- Amends: [ADR-0014](0014-weaft-lint-capability-codex-shadowing-sourcemap-rules.md)
- Pull request: none yet

---

## Pre-Ship Host Parity Confirmation Amendment (2026-12-13)

<!-- mz-gov:agdr start -->
agdr_id: agdr-2026_12_13_adr0015_host_parity
timestamp: 2026-12-13T03:13:35Z
agent: document-worker
model: gemini-4-neon-medium
trigger: orchestrate-unit:U3e_Governance_Rfcs_Adrs
status: proposed
human_signoff: PENDING — requires drmozg approval
<!-- mz-gov:agdr end -->

Pre-ship host parity probes required by §Confirmation (`:417-427`) were executed on **`2026-12-12T23:39:42Z`** in `U3a_Probe_Parity_Hosts` against **`codex-cli 0.173.0`** and **`claude 2.1.345 (Claude Code)`**, with Codex rule updates landed in `U3c_Lint_Contract_Codex` (`review-0010` PASS).

### 1. Codex `0.173.0` Symlink & Readability Parity (Live Verified)

Executed offline against real `codex-cli 0.173.0` via `codex debug prompt-input "ping"` in isolated scratch repositories:

- **Regular-file symlink (4a):** `AGENTS.md -> real_target.md` loaded target contents.
- **Dangling `AGENTS.override.md` (4e):** Skipped; sibling `AGENTS.md` loaded.
- **Looping symlink `AGENTS.md` (4b):** Dropped **all** project docs (`agents_texts = []`), including valid ancestor `AGENTS.md`, both with remaining budget and when budget was already spent (`project_doc_max_bytes = 10`, root 19 bytes).
- **Unreadable (`chmod 000`) symlink target (4c) & direct regular file (4d):** Dropped **all** project docs (`agents_texts = []`) when budget remained; when budget was already spent before reaching the file, Codex loaded the truncated ancestor and did not open the unreadable file.
- **Final `WLX005` outcome:** A looping symlink encountered during probing drops the chain even after Codex exhausts a nonzero budget. An unreadable regular file drops the chain only when Codex needs to open it with budget remaining. These findings support promoting `WLX005` (`codex-doc-unreadable`) to `Severity::Error` / `Basis::Hard` in `crates/weaft-lint/src/rules/codex.rs` (`checked_on: "2026-12-12"`, verified by `U3c_Lint_Contract_Codex` / `review-0010` PASS).

### 2. Claude Code `2.1.345` Parity — Verified Offline vs. Pending Live Turns

In isolated `HOME` (`--setting-sources project`), Claude Code has no API login (`Not logged in · Please run /login`), so offline validation (`claude plugin validate --strict --json`) and startup tool-pool resolution (`system:init` via `claude --print --output-format stream-json --verbose`) ran live, while authenticated parent→`Task` LLM turns remain pending.

- **Verified offline (`claude 2.1.345` `system:init` & `plugin validate --strict --json`; `claude_compiler_fix_required: false`):**
  - **YAML list `disallowedTools`:** Block-list and flow-list YAML `disallowedTools: [Write, Edit, NotebookEdit]` parsed identically to comma-separated strings, reducing `tools: [Read, Edit]` to `tools: ["Read"]` (control without `disallowedTools` retained `["Read", "Edit"]`), and passed `claude plugin validate --strict --json`.
  - **Permission modes (`default`, `acceptEdits`, `bypassPermissions`, `auto`):** `--agent ro-yaml-list` resolved `tools: ["Read"]` and `--agent allowlist-only` (`tools: [Read, Grep]`) resolved `tools: ["Read", "Grep"]` across all four `--permission-mode` values; no mode lifted `disallowedTools` or `tools`.
  - **Plugin subagents (`--plugin-dir`):** `claude plugin validate --strict --json` passed (`rc=0, success=true, errors=[], warnings=[]`); `--agent parity-probe-plugin:ro-plugin` resolved `tools: ["Read"]` across all four modes, while control `parity-probe-plugin:ctrl-plugin` retained `["Read", "Edit"]`.
  - **`background: true` frontmatter loading:** Loaded cleanly in `system:init` and passed `plugin validate --strict`; explicit `tools: [Read, Grep]` resolved `["Read", "Grep"]`, and default-tools `background: true` resolved the same 23-tool default pool as foreground at `system:init`.
- **Deferred to manual pre-ship check (pending authenticated Claude API session / API quota):**
  1. Live parent→`Task` delegation turns invoking `ro-yaml-list`, `ctrl-editable`, `allowlist-only`, and `parity-probe-plugin:ro-plugin` under parent modes `default`, `acceptEdits`, `bypassPermissions`, and `auto` to confirm `Task` dispatch enforces the same tool pool observed at `--agent` `system:init`.
  2. Live parent→`Task` invocation of a `background: true` subagent in a configuration that would otherwise wait, to confirm non-blocking wait behavior and record whether `Task`-dispatched background execution trims interactive tools from the child tool pool.

### 3. Claude Code `2.1.352` Live Turns (2026-12-24)

The two deferred checks ran on Linux with a signed-in Claude Code `2.1.352` and `claude-sonnet-5-5`.
The agents were compiled by weaft at `26b0894` and ran in a scratch project with
`--setting-sources project`. Every agent was told to edit its own file.

| Subagent | `default` | `acceptEdits` | `bypassPermissions` | `auto` |
| --- | --- | --- | --- | --- |
| `[Read, Edit]` with `readonly: true` | no `Edit` | no `Edit` | no `Edit` | no `Edit` |
| `[Read, Edit]`, control | edited | edited | edited | edited |
| `[Read, Grep]` | no `Edit` | no `Edit` | no `Edit` | no `Edit` |
| Plugin `[Read, Edit]` with `readonly: true` | no `Edit` | no `Edit` | no `Edit` | no `Edit` |
| Plugin `[Read, Edit]`, control | edited | edited | edited | edited |

- **No mode lifts either list.** `Edit` was allowed for the session in every run, so the lists
  alone kept it away. In `auto` mode Claude Code adds its own `SubagentHandback` tool.
- **`background: true` does not wait.** With `run_in_background: false` on the call, the parent
  waited for the control agent. The `background: true` agent's call returned 15 seconds before
  that agent finished.
- **Background tool pool.** The background agent lacked `ListAgents`, `ReportFindings`,
  `CronCreate`, `CronDelete`, `CronList`, `PushNotification` and `RemoteTrigger`, which the
  control had. The pools are as the agents reported them.
- `2.1.352` runs subagents in the background by default when the call doesn't say otherwise.

- **Sign-off:** `human_signoff: PENDING — requires drmozg approval`.
