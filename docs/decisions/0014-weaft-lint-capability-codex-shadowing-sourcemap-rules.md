---
status: "accepted"
date: 2026-12-10
deciders: drmozg
consulted: gov critic panel
informed: weaft maintainers
human_signoff: "drmozg (2026-12-10)"
---

<!-- mz-gov:agdr start -->
agdr_id: agdr-2026_12_10_govern_lint_agnix_gaps
timestamp: 2026-12-10T04:32:32+04:00
agent: gov-artifact-writer
model: claude-opus-5-5
trigger: user-prompt
status: accepted
human_signoff: drmozg@2026-12-10T01:28:56Z
<!-- mz-gov:agdr end -->

# 0014. weaft-lint additions: capability, Codex config, shadowing and source-mapping rules

## Status

Accepted. Amends [ADR-0011](0011-standalone-weaft-lint-cli.md).

Amended by [ADR-0015](0015-claude-readonly-background-lint-suppression-codex-symlinks.md).

## Context and Problem Statement

[ADR-0011](0011-standalone-weaft-lint-cli.md) (accepted 2026-12-10) sets up `weaft-lint`, a
linter for host-native agent files. A comparison with agnix, the largest existing linter
(about 788 rules), listed seven places where weaft-lint can do better. ADR-0011 already
covers three of them:

| # | Item | ADR-0011 coverage |
|---|------|-------------------|
| 1 | Findings when a host cannot represent a feature, per host × kind × field | Partial: "capability rules" are named and read-side tables exist (Read-side data paragraph), but no rule family or fixture is defined |
| 2 | Severity follows consequence: hard host limit → `error`, advice → `warn` | Covered by Decision 8 |
| 3 | Codex sizing that matches the loader, including `.codex/config.toml` | Missing: Decision 9 models default settings only |
| 4 | Shadowing across host directories, per host | Partial: two fixtures (Cursor/Claude subagents, opencode `CLAUDE.md`), no rule family or precedence data |
| 5 | Token counts with a named tokenizer and disclaimer | Covered by Decision 8 (`cl100k_base`) |
| 6 | Lint compiled output and map findings back to the weaft source | Partial: `--emitted` (Decision 3) exists, no mapping back |
| 7 | Exit codes 0/1/2 | Covered by Decision 12 |

agnix facts used below were checked against its repository on 2026-12-10 (main, v0.66.0;
rule pages v0.65.1; see this ADR's task research):

- Its rule pages carry evidence links, a "Verified On" date and a normative level (`MUST`,
  `SHOULD`, `BEST_PRACTICE`), e.g. CC-AG-023.
- Its HIGH / MEDIUM / LOW levels are detection certainty (HIGH: more than 95% true
  positives), not consequence.
- CC-AG-023 compares subagent names only inside one `.claude/agents/` tree.
- It has no tokenizer (tokens are estimated as characters / 4), and its Codex size rules
  compare against a constant `CODEX_BYTE_LIMIT = 32_768`; `project_doc_max_bytes` is only
  type-checked.

So ADR-0011's Positioning claim that rule specs carrying a source, a date and a basis are
specific to weaft is wrong. What is specific is tying the *default severity* to a hard
basis.

How do we record items 1, 3, 4 and 6 and the correction for later implementation without
rewriting the signed ADR-0011? Item 6 (mapping mechanism) and item 3 (which Codex config
to trust, in which order) have competing designs; items 1 and 4 have narrower choices,
weighed inline.

## Decision Drivers

- ADR-0011's dependency boundary stays: `weaft-lint` depends on `weaft-hosts` only and
  treats `HostCapabilities` as what weaft *emits*, not what hosts *accept*.
- Honesty (ADR-0005, ADR-0011 Decision 8): a finding states its basis; `error` only for
  documented host behavior; a new warning on today's projects only where it is true.
- Determinism and existing contracts: `weaft build` output stays byte-identical across runs
  (`tests/determinism.rs`), emitted bytes do not change for lint's sake, and a default
  `weaft build` writes the same tree as today.
- Codex sizing must not pass a chain Codex truncates, under the config the linter can see;
  code wins over docs where they disagree.
- `weaft` 0.1.0 has shipped; `weaft-lint` has not. A new `weaft build` output becomes a
  user-facing contract with the next `weaft` release, independent of ADR-0011's gate.

## Considered Options

**Record form.** (R1) Amend ADR-0011 in place and re-sign it: matches the request's wording
and keeps one document, but rewrites signed text and loses what changed. (R2) A new ADR
that extends ADR-0011 and names the decisions it amends: keeps the signed text and shows
exactly what changed, but a reader must read two documents. (R3) Supersede ADR-0011 with a
full rewrite: one current document, but it discards a signed record for four additions.
R2 is chosen; ADR-0011 gains an "Amended by ADR-0014" link only.

**Item 6, mapping `--emitted` findings to source:**

- A. Source map sidecar written by `weaft build --sourcemap`, read by `weaft-lint --emitted`
- B. Marker comments in emitted files naming the source artifact
- C. Recompute the mapping by re-running the compile pipeline (in `weaft-lint`, or as a
  `weaft lint --emitted` inside `weaft`)
- C2. `weaft` calls `weaft-lint` as a library on the files in `dist/`, with provenance from
  memory
- D. Path-only reverse mapping from `path_template` (`{name}` → artifact name)
- E. No mapping (status quo): findings name only the emitted path

**Item 3, Codex config precedence and trust:**

- P0. Status quo (ADR-0011 Decision 9): a configurable linter limit, no `.codex/config.toml`
- P1. Linter config overrides the repo `.codex/config.toml`
- P2. Repo `.codex/config.toml` overrides the linter config, which stands in for the user's
  own Codex config
- P3. Read `~/.codex/config.toml` and `$CODEX_HOME` as well
- Trust: T1 assume trusted · T2 assume untrusted · T3 a linter config switch

## Decision Outcome

Chosen: R2; A for item 6, because it maps merged files (`AGENTS.md`, `CLAUDE.md`) back to
source while linting the files actually on disk, without changing emitted bytes, adding a
`weaft-core` dependency to `weaft-lint`, duplicating its rules in `weaft` or giving
`weaft-lint` a library API to freeze (C's in-`weaft` variant lints what the source would
emit, not `dist/`; C2 needs the library API); P2 with T1 for item 3, because it follows Codex's own order
(user config < project config) and stays deterministic in CI.

### 1. Capability findings (item 1)

**Source projects (`weaft lint`, weaft-core).** `weaft::lint::tools_not_enforced`
(`crates/weaft-core/src/lint/tools.rs`, unreleased) becomes
`weaft::lint::field_not_represented`. For artifact A, selected host H and canonical field F
set on A, it warns when all hold:

1. H's cell for A's kind is `Native` and per-artifact: not merged, and not a JSON singleton
   (settings, MCP, whose content sits under the internal `__singleton` key). Markdown,
   `.mdc` and TOML cells are all in scope, so Codex TOML subagents keep today's `tools`
   warning.
2. **F is set on A** (present, and not an empty list, empty string or `false`; so
   `readonly: false` is not set) **and H's cell has no `field_map` rule emitting F.** Each
   field is judged on its own. Only a `TopLevel` or `TargetOverride` rule with
   `transform: false` counts as emitting F: a `Const` rule (opencode's `mode: subagent`)
   overwrites the author's value, and codex's `developer_instructions` transform discards
   it so the TOML framing can carry the rendered body. There is no equivalence between fields: `tools: [Read, Grep,
   Bash]` with `readonly: true` keeps the allowlist on Claude Code but loses the read-only
   promise, since Bash can write, so the dropped `readonly` is reported.
3. Some host in the registry (`capability::all()`, not only the selected targets) has a
   cell for the same kind that emits F, in any position (condition 5 is where position
   counts). A key in `fields` that no host emits goes to the
   sibling rule below instead.
4. F is not in H's cell's `omitted_on_purpose` list. This is new data in `capability.rs`,
   marked `#[serde(skip)]` so it never becomes a `{{ host.kind.* }}` template key. v1 has
   one entry: `is_background` on claude-code, opencode and codex subagents, because
   `CURSOR_SUBAGENT_FIELDS` is the only cell that maps it and it schedules rather than
   restricts. (`name` and `description` are structural, not in `fields`, so the rule never
   sees them.)
5. F is present for H where H reads it: a `TopLevel` F matches only `TopLevel` rules, a
   `TargetOverride` F only that host's `TargetOverride` rules. A skill with top-level
   `allowed_tools` is therefore not counted as handled by a host that reads the key only
   under `targets.<host>`.

**Sibling rule `weaft::lint::field_unknown`.** A key in `fields` (every top-level key
except `name`, `description`, `targets` and `kind`, per `ir.rs`) that no host's cell for
the kind emits, in any position, gets a `warn` naming the key and the nearest known key if
one is close (`read_only` → `readonly`). Such a key changes no output: templates see only
the typed `SkillMeta` / `AgentMeta` and render with strict undefined, so a warning cannot
flag a correct project. "Emits" here uses the same authored-value test as condition 2,
so a top-level `mode` or `developer_instructions` gets this warning, which names the host
that sets the value itself. The JSON singleton key `__singleton` is excluded. The rule runs
only for kinds some host's cell maps at least one field for (skills, subagents); for kinds
every host drops or maps no fields for (instructions, commands, hooks), extra keys stay
silent, since the `dropped` warning or the plain body is the whole story there. This closes
the fail-open gap for top-level typos and unsupported keys such as `disallowedTools`. Keys
under `targets.<host>` stay unchecked: those blocks are free-form YAML (`ir.rs`), so a typo
such as `targets.cursor.read_only` is silent in v1. Weighed for this rule: deferring it
leaves typos silent; `error` or `deny_unknown_fields` at parse time would fail projects
that build today, after 0.1.0 shipped; `warn` reports the typo and breaks nothing.
Per-rule suppression in `weaft lint` does not exist today and is deferred; until it
lands, moving a key under the `targets.<host>` that reads it silences a finding.

A subagent with `model` targeting codex warns too: the codex subagent cell maps no
`model`. Effect on today's projects: the quickstart `code-reviewer` (`tools`, `readonly`,
`is_background`; targets claude-code, cursor, agents-md) and the default `weaft init`
starter (`tools`, `readonly`; targets claude-code, cursor) each get two findings: `tools`
not represented on cursor (today's `tools_not_enforced` warning, kept) and `readonly` not
represented on claude-code (new). Both are true: each host enforces only one of the two
keys. This replaces the "no new warnings" driver for these two keys. `docs/src/subagents.md`,
which says "each target takes only the fields it understands", gains a sentence that weaft
warns when a restriction is dropped. The findings are `warn`; `--strict` does not escalate
this rule.

Rejected:
- Reporting every field with no rule: fires on every merged artifact.
- Keeping `tools_not_enforced` as it is: covers one field, where the comparison item is
  about every field.
- An allowlist of fields to check: stays silent when a new field is dropped, where the
  exception list warns until someone marks it intended.
- An equivalence group `{tools, readonly}` (a host that keeps either key satisfies both):
  hides the case above, where the kept `tools` list includes a tool that writes.
- Treating `readonly` as satisfied by `tools` when no write-capable tool is listed: needs a
  per-host table of which tools write. That table would be a second source of truth beside
  each host's own tool list, and it would go stale silently when a host adds a tool.

Severity `warn`:
the matrix under-claims by policy, so the finding says "weaft will not emit it", not "the
host rejects it". `Drop` cells keep the `dropped` warning.

**Native files (`weaft-lint`).** A read-side table in `weaft-lint`, keyed host × file kind ×
frontmatter key, records `accepted | ignored | rejected` with `source` and `checked_on`,
per ADR-0011's Read-side data paragraph. `ignored` for a selected host gives a finding;
`rejected` gives the host's documented failure. The rule fires only on files a selected
host reads (ADR-0011 Decision 5). Because Cursor also reads `.claude/agents/`, a Claude
subagent with `tools` is reported when `cursor` is selected; that is intended, since Cursor
runs it without the restriction.

**Severity follows consequence.** A key that *restricts* the agent widens what the agent
can do when ignored, but only when its value restricts: `tools` with a non-empty list,
`readonly: true`. `readonly: false`, an empty or null `tools` and other inert values never
get more than `warn`. For a restricting value the rule may default to `error` with
`basis: hard` only when a host source states the key is ignored or unsupported; a field
missing from weaft's matrix or omitted from host docs is not such evidence, and the rule is
then `recommendation` and `warn`. `allowed-tools` pre-approves tools on the hosts that
define it, so ignoring it adds prompts rather than widening access: `warn`. This
classification is checked against host sources before the rules ship. Other ignored keys
(`model`, `argument-hint`) are `warn`.

`weaft-lint` does not read `field_map`.

### 2. Codex chain sizing from config (item 3; amends ADR-0011 Decisions 9 and 11)

Loader facts, from `codex-rs/core/src/agents_md.rs` at commit `ec29bc2` (fetched
2026-12-10; line numbers not pinned, search for the quoted text):

- `project_doc_max_bytes` (default 32768) is one budget for the whole chain, decremented
  per file; `0` turns project docs off. The docs' "from each `AGENTS.md`" wording is wrong.
- Candidate order per directory: `AGENTS.override.md`, `AGENTS.md`, then each
  `project_doc_fallback_filenames` entry in config order. Configured names are trimmed of
  surrounding whitespace (`codex-rs/core/src/config/mod.rs`); names that are then empty,
  `.` or `..`, or contain `/`, `\`, `:` or NUL, are dropped (`agents_md.rs`), and the first
  candidate that exists as a regular file wins. `\` and `:` are rejected only under
  Windows path rules. The linter applies the trimming, and the rejected characters of the
  platform it runs on, as Codex on the same machine would; CI on Linux models Linux Codex.
- Separators (`"\n\n--- project-doc ---\n\n"` once, `"\n\n"` between later files) are added
  at render time and are **not** charged; the global `~/.codex/AGENTS.md` is not charged.
- An untrusted project loads no project docs.

Config-layer facts come from the Codex docs and PR #8359, not the loader file, and are
weaker: repo `.codex/config.toml` files are read for trusted projects only, from the
project root down to the working directory, closest wins; precedence is system < user <
profile < project < CLI; `project_root_markers` is read from pre-project layers. That a
repo `project_doc_max_bytes` reaches the loader is inferred from these, not seen in code;
it is checked against Codex before the rule ships.

The rule therefore:

- **Precedence (P2).** Per key, the closest repo `.codex/config.toml` between the chain root
  and the directory being sized wins; else the linter config's `[codex]` table
  (`project_doc_max_bytes`, `project_doc_fallback_filenames`; amends Decision 11), which is
  how a user states values from their own `~/.codex/config.toml`; else the defaults.
  - P0 is simple and already decided; it is rejected because it gives wrong answers for
    every repo that sets the keys.
  - P1's case is a CI-wide override, like Codex's `-c`; P2 cannot express that. P1 is still
    rejected: it ranks a stand-in for user config above project config, the reverse of
    Codex, and can pass a chain Codex truncates.
  - P3 would match a developer's own Codex exactly on their machine; it is rejected
    because user config is outside the repo, so results would depend on the machine. A
    user who wants it copies the values into the `[codex]` table.
- **Trust (T1).** The rule assumes the project is trusted and says so in its help. T2 is
  the safe reading for an untrusted checkout and never raises a finding Codex would not
  act on, but the rule would then never fire. T3 would
  let a user who knows the project is untrusted silence the rule, at the cost of one more
  config key frozen at the gate; with no user asking, T1 alone ships, and T3 can be added
  later without breaking anyone.
- `project_doc_max_bytes = 0` → no chain finding.
- **Where chains are checked.** When `codex` is selected, the rule sizes the chain for every
  directory that holds a chosen candidate file (`AGENTS.override.md`, `AGENTS.md` or a
  fallback) and for every directory that holds a `.codex/config.toml`, since a lower cap
  there applies to the inherited chain even without a local file. A fallback file found
  this way counts as a checked file for ADR-0011's empty-run rule.
- **Fallback filenames never select a host.** They are not added to the discovery table,
  so host selection under ADR-0011 Decisions 2, 4 and 5 is unchanged: a repo whose only
  Codex file is a fallback still needs `codex` in the config.
- Charges the raw byte length of each chosen non-whitespace-only file; separators and the
  global file are not counted. This corrects the earlier comparison note that suggested
  counting separators.
- `project_root_markers` stays `[".git"]`: the linter does not read pre-project layers.
- Under `--emitted`, only `.codex/config.toml` files inside `<dir>` are read, the same bound
  as the chain; the linter config is still found from the working directory.
- A `.codex/config.toml` that fails to parse gives a `warn` finding (`basis:
  recommendation`; Codex's behavior is not verified) and the next layer applies. A file
  that parses but holds an invalid recognized value (`project_doc_max_bytes = -1`, a
  non-list `project_doc_fallback_filenames`) gives the same `warn` for that key only, and
  that key falls back to the next layer; the file's other keys still apply.
- `weaft build` keeps its fixed 32768 hard cap: it cannot see the user's Codex config. The
  two tools can disagree on one `AGENTS.md`; `weaft-lint`'s help says why. Codex CLI
  overrides and system or profile layers stay invisible to the linter.

### 3. Shadowing as a rule family (item 4)

ADR-0011's discovery table gains a precedence column: for each host, the order in which it
resolves instruction files in one directory and subagent directories, each entry with
`source` and `checked_on`. Weighed: the status quo (ADR-0011's two fixtures, no rule family)
covers two cases and nothing else; a second table would duplicate the paths the discovery
table already lists; precedence hard-coded in rule code would have no `source` or
`checked_on`. The column is chosen. The matrix cannot answer this: Cursor
and opencode instructions are `Drop` there. Two rules read it:

- **Same-name subagent** in two directories one selected host reads for the same project
  root (Cursor: `.cursor/agents/` and `.claude/agents/` under one nearest `.git`); sibling
  workspaces in one scan are never compared. agnix's CC-AG-023 compares only inside one
  `.claude/agents/` tree.
- **Instruction-file shadowing**: two instruction files in one directory that one selected
  host resolves to one (opencode: `AGENTS.md` over `CLAUDE.md`), reported per host. Codex
  override shadowing stays in the chain rule.

ADR-0011's two shadowing fixtures become cases of these rules. Entries without a host source
start as `warn` (`basis: recommendation`). Which host reads `CLAUDE.md` versus `AGENTS.md`
is checked against host sources before the rules ship.

### 4. Source map for `--emitted` (item 6; amends ADR-0011 Decisions 3, 12 and 15)

- **Opt-in.** `weaft build --sourcemap` writes `<out>/.weaft/<host>.sourcemap.json` for each
  host that emitted at least one file. A plain `weaft build` writes the same tree as today,
  so `build_antigravity_only_emits_zero_files`, the `built N files` line and the `dist/`
  trees in `README.md` and `docs/src/quickstart.md` are unchanged. The sidecar is a sibling
  of the host directories, so copying `dist/<host>/` into a repo never carries it. Only
  `build` writes it; `preview` and `weaft lint`, which share `merge_and_check`, do not.
  `--sourcemap` with `--plugin` (ADR-0012 item 12; this clause ships with that flag, not
  before it) is an error rather than a merge with the
  previous map: a filtered build would overwrite the map with a partial one, and merging
  needs the old map to be current. A `weaft build` without `--sourcemap` deletes the
  sidecar of each host it builds, so a stale map is not left behind.
- **What is mapped.** Every file `merge_and_check` returns. Manifest singletons (settings,
  MCP servers, ignore) list `weaft.yaml` as their `source_path`. Copied skill `assets/` are
  not mapped; the map is written after the asset copy, and a path an asset overwrote is
  left out, so its entry is never stale on arrival.
- **Format.** `{"version": 1, "files": [{"path", "fnv1a64", "sources": [{"artifact",
  "kind", "source_path"}]}]}`. `path` is relative to `<out>/<host>/`; `source_path` is
  relative to the project root (the directory of `weaft.yaml`), which the writer computes
  because `Artifact.source_path` is joined from the manifest path as passed; both use `/`.
  `fnv1a64` is a hand-written FNV-1a 64-bit hash of the emitted bytes as 16 lowercase hex
  digits, pinned by the standard FNV-1a test vectors; no hash crate is added. `kind` and the
  `sourcemap` summary values are open sets: a reader treats an unknown `kind` as an opaque
  string and an unknown status as "no mapping", so new artifact kinds need no version
  bump. No timestamps and no `--out` path, so builds into two
  `--out` directories give identical sidecars. Sources are listed in section order. Line
  ranges per section are left out of v1: no v1 rule reports lines in a merged file's body,
  and a range can be added later as a new key.
- **Where the type lives.** One serde type shared by writer and reader, in `weaft-hosts`
  once ADR-0011's extraction lands; if this ships first, it starts in `weaft-core` and moves
  with the extraction. `weaft-lint` imports it through its `hosts` module, which amends
  ADR-0011's Read-side data paragraph by one item. A committed v1 example sidecar is read by
  a separate test-only struct with `deny_unknown_fields`, as ADR-0011 Decision 12 does for
  JSON output, so a meaning change without a version bump fails a test.
- **Provenance through merge.** Provenance follows each emitted item, not the per-path
  `path_meta` map, which keeps one record per path: `merge_and_check` records the artifacts
  of each merged path in section order; for a replaced file the last writer wins, as for
  the bytes. `post_emit` keys by path, so reordering keeps the data.
- **Reader.** `weaft-lint --emitted <host> <dir> --sourcemap <file>` (amends Decision 3);
  there is no implicit lookup, so nothing outside `<dir>` is read unless named. A finding in
  a mapped file gets an optional `sources` array in JSON (`artifact`, `source_path`) and a
  `from <source_path>` text suffix. In v1 every finding in a merged file is treated as
  whole-file and lists every source of that file; a single-source file lists its one
  source. A file whose hash does not match gets no `sources`.
- **Failing soft.** The JSON summary gains `sourcemap`: `none` (no flag), `used`,
  `unreadable` (missing or unparseable) or `unsupported` (unknown `version`), plus
  `sourcemap_stale`, the count of files whose hash did not match. Exit codes never change,
  so an older `weaft-lint` reading a newer sidecar keeps working without mapping. The
  production reader ignores unknown keys, so additive keys stay in version 1 without a
  bump; each such addition also updates the strict test-only struct and the committed
  example in the same change. A breaking change bumps `version`; readers accept only
  versions they know (amends Decision 12).
- **Plugin collections.** Under `--emitted`, ADR-0012's widened `plugins/<plugin>/<layout
  path>` files are listed as skipped in the summary in v1, like TOML agents today; matching
  them is follow-up work tied to ADR-0012 item 9.
- **Freeze.** The sidecar ships with the next `weaft` release behind `--sourcemap`, marked
  unstable in `--help` until ADR-0011's release gate. ADR-0011 Decision 15's freeze list
  adds: the sidecar path and format, `--sourcemap` on both tools, the `[codex]` config
  table, the JSON `sources` array and the `sourcemap` / `sourcemap_stale` summary fields,
  and its compatibility baseline adds the committed sidecar example and a config example
  with a `[codex]` table. After the gate, `weaft` follows the same rule for the writer as
  ADR-0011 Decision 15 sets for `weaft-lint`: a breaking change to the sidecar or
  `--sourcemap` needs a minor version bump and a deprecation window of at least two minor
  releases, and `weaft-lint` keeps
  reading sidecar version 1 for at least two minor releases after a version 2 appears.
  Before the gate, if `--sourcemap` is dropped it stays one release as a no-op with a
  warning.

### 5. Positioning correction (amends ADR-0011 Positioning)

Replace the claim that rule specs carrying a source, a date and a basis are specific to
weaft with: agnix rule pages also carry evidence links, "Verified On" dates and normative
levels. Against the agnix checks reviewed (its certainty levels, CC-AG-023, the Codex size
rules and its token estimate), weaft-lint differs in default severity tied to a hard basis,
subagent shadowing across host directories, Codex sizing from the loader and repo config, a
named tokenizer, and checks of weaft's own output mapped back to source. agnix's `XP-*`
cross-tool rules were not reviewed in full, so capability rules may overlap with them.

### Consequences

- Good, because the comparison items become checkable rules with fixtures, and
  `weaft-lint` still depends on `weaft-hosts` only.
- Good, because Codex sizing matches the loader for repos that set `project_doc_max_bytes`
  or fallback filenames, where a constant limit is wrong in both directions.
- Good, because a finding in a merged `AGENTS.md` names the artifacts that produced it.
- Bad, because `weaft build` gains an opt-in output and a versioned format, a contract
  shared by two separately versioned binaries.
- Bad, because the Codex config semantics rest on one loader commit plus docs and a PR;
  trust, user-level config and CLI overrides stay invisible, and `weaft build` and
  `weaft-lint` can disagree on the Codex cap.
- Bad, because the read-side key table, the discovery precedence column and
  `omitted_on_purpose` grow with each host and need dated sources to stay honest.
- Bad, because the starter's `readonly` warning on claude-code cannot be silenced while
  keeping `readonly` for Cursor, even when `tools` lists only read tools. The finding's
  help says so and names the choice: keep both keys and accept the warning, or move
  `readonly` under `targets.cursor` once the Cursor cell reads it there.
- Neutral: items 2, 5 and 7 need no new work beyond ADR-0011.
- Amends ADR-0011: Decision 2 (a precedence column in the discovery table), Decisions 3,
  9, 11, 12 and 15, Decision 10 (`from <source_path>` is relative to the weaft project
  root, not the linter root, and is labelled as such), the Read-side data paragraph (one
  import) and Positioning. Host selection in Decisions 4 and 5 is unchanged.
- Code that changes: `lint/tools.rs` (renamed and widened; its codex case stays), a new
  `field_unknown` pass in `lint/`,
  `lint_quickstart_warns_only` in `cli_tests.rs` (its substring check fails on stderr
  containing `plugin`, `hook`, `ignore` or `command`, so the new messages must avoid those
  words or the test changes),
  `capability.rs` (`omitted_on_purpose`), `docs/src/subagents.md`, `README.md` (the
  subagent table, the lint row and the `weaft lint` demo text, lines 165-210, which present
  the `tools`/`readonly` split as clean), the scaffold comment in `init.rs`, `EmittedFile` in
  `weaft-targets` and the `merge_and_check` callers in `commands/build.rs`, `lint.rs` and
  `preview.rs` (provenance), `--sourcemap` in `build.rs`, `weaft-hosts` or `weaft-core`
  (sidecar type), and the seam with ADR-0012 items 9-10 (`EmittedSpec`,
  `TaggedSpec`, `merge_and_check`), which whichever lands second builds on.
- Door class: two-way until ADR-0011's release gate. Before it, the only things users can
  see are the unstable `--sourcemap` flag, the sidecar deletion on a plain build, the
  `field_not_represented` and `field_unknown` lint codes in `weaft`, and the new README and
  `docs/src/subagents.md` text, all cheap to change. At the gate the freeze-list additions above become one-way.

### Confirmation

- `field_not_represented`: the quickstart and a default `weaft init` project each produce
  exactly two findings (`tools` on cursor, `readonly` on claude-code) and no `is_background`
  finding; a subagent with `tools` only warns on cursor, opencode and codex and is clean on
  claude-code; `readonly: true` alone warns on claude-code, opencode and codex and is clean
  on cursor; `tools` with `readonly: false` behaves as `tools` alone; an empty `tools` list
  gives no finding; `is_background: true` warns on no host (the `omitted_on_purpose`
  case); a project targeting only
  claude-code with `readonly: true` warns (other hosts come from the registry); a
  subagent with `read_only: true` gets one `field_unknown` warning suggesting `readonly`,
  and `disallowedTools` gets one too; the quickstart and starter produce no
  `field_unknown`; a
  `TargetOverride` field for opencode does not warn on cursor; an opencode subagent with
  `mode: primary` and a codex subagent with top-level `developer_instructions` each get one
  `field_unknown` warning and no `field_not_represented`; a command with an extra key gets
  no `field_unknown`; a skill with top-level
  `allowed_tools` targeting claude-code gets a `field_not_represented` warning there
  (claude-code reads it only under `targets.claude-code`) and no `field_unknown`; an
  agents-md skill, a merged instruction and a project with MCP servers produce none; `{{
  host.kind.omitted_on_purpose }}` in a template is an undefined-variable error.
- `weaft-lint` with `hosts = ["cursor"]` on `.cursor/agents/x.md` with `tools: [Read]`
  gives the table's finding with its source, `error` only if that source documents the key
  as ignored; the same file with `tools: []`, `tools:` (null) or `readonly: false` on a host
  that ignores `readonly` gives at most `warn`; the same file under `.claude/agents/` is reported only when `cursor` is
  selected; `allowed-tools` on an ignoring host is `warn`.
- Codex chain: a repo `.codex/config.toml` with `project_doc_max_bytes = 4096` makes a 5 KiB
  chain an error that 32 KiB would pass; `= 0` gives no finding; a nested
  `.codex/config.toml` overrides the root one for its subtree; a child directory with only a
  `.codex/config.toml` lowering the cap below the inherited chain is an error; a repo value
  beats the linter `[codex]` value, which beats the default; a fallback `TEAM.md` is picked
  when no `AGENTS.md` exists and is charged; a repo with `codex` selected whose only Codex
  file is `TEAM.md` is not an empty run; a fallback naming a directory is skipped; names
  `..` and `a/b` are ignored; with no config, a repo whose only Codex file is a fallback
  selects no `codex` rules; two files summing exactly to the cap are clean (separators not
  counted); under `--emitted`, a `.codex/config.toml` above `<dir>` is not read; an
  unparseable `.codex/config.toml` warns and the next layer applies;
  `project_doc_max_bytes = -1` warns and the next layer's cap applies while the same file's
  fallback list still applies.
  A fallback `" TEAM.md "` is trimmed and picks `TEAM.md`; on Linux and macOS a fallback
  `team:notes.md` is picked and charged, on Windows it and `a\b.md` are ignored.
- Before the Codex rule ships (a release-gate condition): its config handling is checked
  against Codex itself: a repo `project_doc_max_bytes` above 32 KiB, a nested
  `.codex/config.toml` whose fallback list differs from an ancestor's while the competing
  files sit in the ancestor, fallback names with `:` on POSIX, and a symlinked `AGENTS.md`
  (the linter's regular-file check follows symlinks until this shows otherwise). A mismatch that affects a
  `basis: hard` finding fixes the rule or lowers that case to `warn`; any other mismatch is
  recorded in the rule's help.
- Shadowing: ADR-0011's two fixtures pass as cases of the new rules; two sibling
  workspaces (each with its own `.git`) that both define `.claude/agents/x.md` give no
  same-name finding.
- Source map, on a dedicated fixture project targeting codex and claude-code with two
  instructions and one skill (the quickstart has no codex target), whose `AGENTS.md` is
  within `weaft build`'s 32 KiB cap but over a 4 KiB limit set in the linter config's
  `[codex]` table (weaft does not emit `.codex/config.toml`, and under `--emitted` only
  files inside `<dir>` are read):
  - `weaft build --sourcemap` into two different `--out` directories gives byte-identical
    sidecars containing no `--out` path, and `tests/determinism.rs` gains this case;
  - the sidecar's `source_path` values equal the literal project-relative paths (e.g.
    `instructions/a.md`), not merely match between builds;
  - the fixture build's sidecar, not only the committed example, deserializes into the
    test-only struct;
  - the Codex chain error on the merged `AGENTS.md` lists both instructions in `sources`;
  - a claude-code skill with a frontmatter finding lists its one source;
  - editing one byte of the emitted `AGENTS.md` drops its `sources` and sets
    `sourcemap_stale: 1`;
  - a sidecar with `"version": 99`, a truncated sidecar and no `--sourcemap` give the same
    findings and exit code without `sources`, with `sourcemap` `unsupported`, `unreadable`
    and `none`;
  - `--sourcemap --plugin x` exits with an error; an antigravity-only `weaft build
    --sourcemap` writes zero files; a plain `weaft build` output is unchanged; after a
    mapped build for two hosts, a plain `weaft build --target claude-code` removes only the
    claude-code sidecar;
  - the `fnv1a64` helper matches the published FNV-1a 64-bit vectors (`""` →
    `cbf29ce484222325`, `"a"` → `af63dc4c8601ec8c`);
  - a v1 sidecar with an extra top-level key and an extra key per file entry reads as if
    the keys were absent.
- The committed v1 sidecar example deserializes into the test-only struct; the frozen JSON
  v1 consumer struct includes the optional `sources` array and the two summary fields.

## Pros and Cons of the Options

### A. Source map sidecar (opt-in)

- Good, because emitted bytes, snapshots and Codex byte budgets are unchanged.
- Good, because merged files list every contributing artifact.
- Good, because `weaft-lint` keeps its `weaft-hosts`-only dependency.
- Neutral, because opt-in keeps today's output tree at the cost of a flag before linting.
- Bad, because it adds a versioned format shared by two binaries.

### B. Marker comments

- Good, because the mapping travels with the file.
- Bad, because it changes emitted bytes: snapshots, the hard 32 KiB Codex budget and
  user-visible files all change. JSON outputs cannot carry comments (TOML can, but
  `--emitted` skips TOML anyway).

### C2. In-process library call

- Good, because it lints the files on disk with provenance from memory: no sidecar format
  shared by two binaries.
- Bad, because `weaft-lint` would need a public library API, another contract to freeze,
  and `weaft-cli` would depend on `weaft-lint`; mapping would exist only inside `weaft
  build`, not for a `weaft-lint` run in a separate CI job. It is the fallback if the
  sidecar proves costly.

### C. Recompute from source

- Good, because no new file or format; as `weaft lint --emitted` inside `weaft`, nothing is
  shared between two binaries.
- Bad, because `weaft-lint` would need `weaft-core`, which ADR-0011 rules out; inside
  `weaft` it lints what the source *would* emit, not the `dist/` on disk, and duplicates
  `weaft-lint`'s native-file rules in a second tool.

### D. Path-only reverse mapping

- Good, because it needs nothing new: `{name}` substitution is reversible.
- Bad, because merged `AGENTS.md` and `CLAUDE.md`, where mapping matters most, cannot be
  split back into artifacts.

### E. No mapping

- Good, because nothing to build or freeze.
- Bad, because a finding in a merged `AGENTS.md` leaves the user to search every source
  artifact; item 6 is not delivered.

### P0-P3 and T1-T3

Weighed under Decision Outcome §2.

## More Information

- Depends on: [ADR-0011](0011-standalone-weaft-lint-cli.md) (amends Decisions 3, 9, 11, 12,
  15, the Read-side data paragraph and Positioning)
- Related: [ADR-0012](0012-plugin-collections.md) (shares `EmittedSpec`, `TaggedSpec` and
  `merge_and_check`; `--plugin`; widened paths)
- Depends on: [ADR-0005](0005-budget-honesty-soft-tokens-versus-hard-bytes.md) (budget
  honesty)
- Depends on: [ADR-0008](0008-host-wire-format-fidelity.md) (field fidelity)
- Sources: `codex-rs/core/src/agents_md.rs` at `ec29bc2`
  (<https://raw.githubusercontent.com/openai/codex/ec29bc2/codex-rs/core/src/agents_md.rs>);
  Codex PR #8359 (<https://github.com/openai/codex/pull/8359>); Codex advanced config docs
  (<https://learn.chatgpt.com/docs/config-file/config-advanced>); agnix rule CC-AG-023
  (<https://agent-sh.github.io/agnix/docs/rules/generated/cc-ag-023>), validation rules
  (<https://github.com/agent-sh/agnix/blob/main/knowledge-base/VALIDATION-RULES.md>) and
  source (<https://github.com/agent-sh/agnix>), checked 2026-12-10.
- Assumptions: record form (new ADR) and scope (only the missing parts of items 1-7) were
  chosen without asking; the user confirms or changes them at sign-off.

## Provenance / Links

- Task: `.mz/task/2026_12_10_govern_lint_agnix_gaps/` (six discuss iterations; `discussion_6.md` aggregate PASS)
- Branch: `claude/weaft-v0-1-spec-pKbqm` at `661efaa` (artifact uncommitted at sign-off)
- Extends: [ADR-0011](0011-standalone-weaft-lint-cli.md); seam with [ADR-0012](0012-plugin-collections.md) items 9, 10 and 12
- Pull request: none yet

---

## Codex `0.173.0` Live Parity Confirmation Amendment (2026-12-13)

<!-- mz-gov:agdr start -->
agdr_id: agdr-2026_12_13_adr0014_codex_parity
timestamp: 2026-12-13T03:13:35Z
agent: document-worker
model: gemini-4-neon-medium
trigger: orchestrate-unit:U3e_Governance_Rfcs_Adrs
status: proposed
human_signoff: PENDING — requires drmozg approval
<!-- mz-gov:agdr end -->

The Codex config pre-ship checks required by §Confirmation (`:470-476`) were executed live on **`2026-12-12T23:39:42Z`** against **`codex-cli 0.173.0`** in isolated scratch repositories via `codex debug prompt-input "ping"` (`U3a_Probe_Parity_Hosts`) and integrated in `U3c_Lint_Contract_Codex` (`review-0010` PASS):

| Pre-ship Check (ADR-0014 `:470-476`) | Observed `codex-cli 0.173.0` Behavior | Matches `weaft-lint` (`rules/codex.rs`)? |
| --- | --- | --- |
| Repo `project_doc_max_bytes` above 32 KiB | `40,955`-byte `AGENTS.md` truncated at 32 KiB without repo config (`len=32,864`, `has_END=False`); loaded in full (`len=41,050`, `has_END=True`) with `.codex/config.toml` setting `project_doc_max_bytes = 65536`. | **Yes** (`WLB004`, `checked_on: "2026-12-12"`). |
| Nested `.codex/config.toml` fallback list vs ancestor files | (2a) Ancestor `AGENTS.md` beat nested fallback `TEAM.md`. (2b) With no `AGENTS.md` and competing ancestor fallbacks (`ROOT_FB.md`, `NESTED_FB.md`), running from `sub/` loaded `NESTED_FB.md` (effective `cwd` fallback list applied to ancestor directories). | **Yes** (matches endpoint-effective fallback walk). |
| Fallback filename containing `:` on POSIX | `project_doc_fallback_filenames = ["team:notes.md"]` loaded `team:notes.md`. | **Yes**. |
| Symlinked `AGENTS.md` | Regular-file symlink loaded its target; dangling `AGENTS.override.md` was skipped in favor of `AGENTS.md`; looping symlink and unreadable (`chmod 000`) targets dropped all project docs (see [ADR-0015](0015-claude-readonly-background-lint-suppression-codex-symlinks.md) amendment). | **Yes** (`WLX005` promoted to `Severity::Error` / `Basis::Hard` in `U3c`, `checked_on: "2026-12-12"`). |

- **Outcome:** No behavioral discrepancies were found across the four Codex checks; no `WLB004` downgrade or discrepancy caveat is needed.
- **Sign-off:** `human_signoff: PENDING — requires drmozg approval`.
