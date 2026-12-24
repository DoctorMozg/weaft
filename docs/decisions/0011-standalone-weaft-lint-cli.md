---
status: "accepted"
date: 2026-12-10
deciders: drmozg
human_signoff: "drmozg (2026-12-10)"
---

<!-- mz-gov:agdr start -->
agdr_id: agdr-2026_12_10_govern_weaft_lint_cli
timestamp: 2026-12-10T00:01:24+04:00
agent: gov-artifact-writer
model: claude-opus-5-5
trigger: user-prompt
status: accepted
human_signoff: drmozg@2026-12-09T23:43:41Z
<!-- mz-gov:agdr end -->

# 0011. Standalone `weaft-lint` CLI for host-native agent files

## Status

Accepted.

Amended by [ADR-0014](0014-weaft-lint-capability-codex-shadowing-sourcemap-rules.md).

Amended by [ADR-0020](0020-release-distribution.md).

Amended by [ADR-0037](0037-mit-license.md). See also [Corrections (2026-12-24)](#corrections-2026-12-24).

## Context

`weaft lint` checks weaft *source projects*: a `weaft.yaml` plus templated skills and
agents. Its passes (`required`, `targets`, `layout`, `ask_user`, `unused`, `budget`) are
free functions in `crates/weaft-core/src/lint/` over the source IR (`Project`,
`Artifact`, `ArtifactMeta`). A repo that hand-writes `.claude/skills/*/SKILL.md`,
`.claude/agents/*.md`, `.cursor/rules/*.mdc`, `AGENTS.md`, `CLAUDE.md` or prompt files
gets nothing from it. We want a linter for those files that works in any repo with no
`weaft.yaml`, and we want every rule specified before it is implemented.

Forces:

- **Prior art.** agnix (Rust, MIT/Apache-2.0, v0.66.0 on 2026-12-09, about 788 rules)
  already lints this file set with prefixed rule IDs (`CC-*`, `CUR-*`, `AS-*`, `AGM-*`,
  `XP-*`), a `.agnix.toml`, and text/JSON/SARIF/GitHub output. skilllint, skillsaw and
  cclint cover parts of it. `claude plugin validate` ships with Claude Code and validates
  skills, agents and commands, with `--strict`, `--json` and exit codes 0/1/2.
- **Hosts disagree on validity.** The Agent Skills spec (agentskills.io) requires `name`
  (1-64 chars, `a-z0-9-`, must match the directory), `description` (1-1024 chars) and
  allows six keys. Claude Code makes every field optional, accepts about 18 extra keys,
  ignores unknown keys, lets `name` differ from the directory, and caps
  `description` + `when_to_use` at 1,536 chars in the listing. Cursor `.mdc` rules have
  `description`, `globs`, `alwaysApply` and no `name`. AGENTS.md has no frontmatter and
  no required sections.
- **Hosts degrade differently on bad input.** Claude Code skips a subagent whose YAML is
  invalid, but loads a skill with no metadata and a rule unscoped. A parse failure is
  therefore not always a hard host failure.
- **Most size limits are advice, not limits.** The 500-line SKILL.md and `.mdc` guidance,
  the 5,000-token instruction guidance and the 200-line CLAUDE.md target are
  recommendations. Codex `project_doc_max_bytes = 32768` (cumulative from the project root
  to the working directory) and the 4 MiB CLAUDE.md skip are hard. ADR-0005 requires the
  tool to say which is which.
- **Host churn.** Cursor's docs now redirect to xAI's Grok Build. Gemini CLI was replaced
  by Antigravity CLI on 2026-06-18. Claude Code's skill schema gained several keys in
  2026. A closed, hard-coded key set goes stale.
- **Reusable code.** `capability.rs`, `kind.rs`, `budget.rs`, `tokens.rs` and `serfmt.rs`
  in weaft-core (about 2,100 lines) form a closed group: they import only each other.
  Everything else in weaft-core (parsing, IR, compile, lint) is tied to weaft source
  projects. `Diagnostic` has no file path, line, column or `Serialize`.
  `serde_yaml_ng::Value` keeps no source positions; only parse errors carry a location.
- **Two layouts.** Hosts read files at installed paths (`.claude/skills/...`,
  `.cursor/rules/...`). `weaft build` writes to `dist/<host-id>/` using each host's
  `path_template` (`dist/cursor/rules/<n>.mdc`, `dist/claude-code/skills/<n>/SKILL.md`),
  which has no `.claude/` or `.cursor/` prefix.
- **The host matrix is emit-side.** `HostCapabilities` records what weaft *writes* per host
  and under-claims by policy (validated 2026-05, no per-field source). It drops kinds hosts
  do read (claude-code `Command`, cursor and opencode `Instruction`), models agents-md
  skills as frontmatter-less `AGENTS.md` sections, and sets `supports_tool_allowlist:
  false` for hosts whose spec allows `allowed-tools`. Read as "what the host accepts", it
  would raise false findings.
- **Distribution.** weaft is not on crates.io (`README.md:74`).
- **Priorities** stated by the decider: adoption outside weaft users, and CI integration.

### Options considered

**Positioning** (the decider chose P3):

| | Non-weaft adoption | CI integration | weaft-specific value | Cost |
| --- | --- | --- | --- | --- |
| P1. Build nothing; point users at agnix and `claude plugin validate` | best today (permissive, 788 rules, more file kinds) | json/github/SARIF exist | none | none |
| P2a. Capability rules beside agnix, as a separate tool | users run two tools | two configs, two outputs | capability and shadowing rules | small catalogue |
| P2b. Capability rules upstreamed into agnix | one tool (agnix) | agnix's outputs | rules, but semantics and releases set by agnix | small, plus upstream negotiation |
| P3. Full general linter with its own catalogue | one tool for repos inside the v1 file set | one binary; json/github, SARIF deferred | capability and shadowing rules, checks weaft's own output, severity tied to a cited basis | large catalogue tracking host docs |

- P1 leaves weaft with no linter for files it does not compile and nothing that reads its
  host capability matrix.
- P2a is small and covers a gap we believe no other tool fills (portability and shadowing
  across hosts), but adopters wire two tools into CI. P2b gives users one tool but puts
  the rules' semantics and release timing in agnix's hands and depends on agnix accepting
  them. Building on agnix crates couples weaft to a fast-moving external API.
- **On the two stated priorities alone, P1 is at least equal to P3**: agnix is permissive,
  covers more file kinds (hooks, `.mcp.json`, Copilot, Codex TOML, Gemini) and already has
  SARIF. **P3 is chosen for the weaft-specific value**: one config and one rule vocabulary
  for the user, capability and shadowing rules, a check of weaft's own output, and rule
  specs that carry a source, a date and a basis, with `error` only for hard host behavior.
  Against P2a, only the first item is unique to P3; a separate P2a tool could do the rest.
  This is the decider's call against the advisor's P2 recommendation. "One tool" holds only for
  repos whose agent files fall inside the v1 discovery table; repos with hooks, MCP,
  Copilot, Codex TOML or Gemini files still need a second linter until those kinds land.
- Forking agnix's permissive catalogue as P3's base was not chosen: its rules use its own
  IDs, config and severities, which P3 would have to rename and re-source anyway, and the
  fork would track agnix rather than host docs. Its catalogue is a checklist for v1
  coverage (see Decision 15), not code to vendor.
- A staged P2-first rollout was not chosen: a partial linter would still leave adopters
  running agnix. The way back: if the coverage checkpoint in Decision 15 shows the
  catalogue is not kept current, retiring rule IDs shrinks the tool toward P2a without
  breaking configs. The costs accepted: overlap with agnix, a catalogue that must track
  host docs, and AGPL weakening adoption against permissive competitors.

**Packaging:**

1. **New `weaft-lint` crate and binary, plus a new shared `weaft-hosts` crate** (chosen).
   Good: the linter does not pull in the compiler (no minijinja, parsing or IR); publishing
   it publishes only the small host crate, not weaft-core; the host registry stays single
   (ADR-0003); `weaft-hosts` and `weaft-lint` can take their own licence and version.
   Bad: one more crate; a refactor that touches every import of the five modules (33 files).
2. `weaft-lint` depends on all of `weaft-core`. Good: no refactor. Bad: publishing
   `weaft-lint` publishes weaft-core's whole API; minijinja comes along.
3. Shared lint engine in weaft-core for both tools. Good: one set of semantics. Bad: the
   inputs differ (templated source vs final host files), the existing passes depend on
   `Project`, and it would change `weaft lint`.
4. A second `[[bin]]` in `weaft-cli`, or a `weaft lint --native` mode. Good: cheapest.
   Bad: installing pulls the whole compiler; `--native` puts two linters with different
   inputs behind one command.
5. Separate repository. Good: independent cadence. Bad: the host registry would be copied
   or published anyway; moving there later stays possible.

**Rule authoring:** declarative user-authored rule files (YAML/regex) would let key sets
change without a release. Rejected for v1 because the valuable rules are cross-file and
capability-aware (chains, shadowing, profiles), which a regex DSL expresses badly. Rule
logic is Rust; per-host key sets and enum values are data tables.

**Licence** (the decider chose L1):

- **L1. AGPL-3.0-only plus the commercial option, like the rest of weaft** (chosen). Good:
  one licence model across the project, and the linter feeds the same commercial offering.
  Bad: weaker adoption against MIT/Apache competitors such as agnix.
- L2. MIT/Apache-2.0 for the two new crates only. Good: best for adoption and embedding.
  Bad: competitors can embed weaft's host registry and rules freely; two licence models in
  one workspace.
- L3. Develop under AGPL, decide at the release gate. Good: keeps the option open. Bad:
  leaves a frozen contract undecided until the last step.

The decider is the sole author of the five moved modules, and contributions are accepted
under a CLA (`LICENSE-COMMERCIAL.md`) that permits the dual-licence arrangement, so a later
relicence stays possible if that CLA is extended to cover it.

**Smaller choices:** TOML config because it matches Cargo, ruff and agnix and avoids
YAML's implicit typing in a file that will be frozen (YAML would match `weaft.yaml`, and
both allow comments); one config at
the root because it is simplest to freeze; inferring hosts from matched paths with no
config because it avoids findings for hosts the repo does not use.

## Decision

We will add two workspace crates. `crates/weaft-hosts` takes `capability.rs`, `kind.rs`,
`budget.rs`, `tokens.rs` and `serfmt.rs` out of weaft-core unchanged; weaft-core,
weaft-targets, weaft-cli and the new linter depend on it, and every import is updated.
No re-export shim is kept, per the project rule against compatibility layers; nothing
outside the workspace imports these modules today (ADR-0010 calls weaft-core's root
re-exports "published API", but weaft-core has never been on crates.io and no in-repo code
uses those re-exports); weaft-targets' `pub use` of `all` and `by_id` is removed too.
A git consumer pinned to an old commit is unaffected; one tracking the branch must update
import paths. `crates/weaft-lint` produces a `weaft-lint` binary that lints
host-native agent files in any repository and depends on `weaft-hosts`, not weaft-core.
`weaft lint` and its passes keep their behavior.

Door class: accepting this ADR is a two-way door (the extraction can be moved back, and
the binary ships only as a git preview). Two steps are one-way: the first crates.io
release, which Decision 15 gates, and the first outside contribution merged into either
new crate without a relicence grant, which Decision 14 gates.

**Read-side data.** The linter treats `HostCapabilities` as what weaft emits, not as what
hosts read. It reads from `weaft-hosts` only host ids, the hard byte caps and token
budgets with their ADR-0005 basis, the `ask_user_*` fields, and `path_template` (for
`--emitted` only). A rule that uses an `ask_user_*` field cites the host behavior it relies
on in its own spec. Everything a rule needs about what a host *accepts* (kinds read,
frontmatter keys, allowed values, tool allowlists) lives in read-side tables in
`weaft-lint`, each entry with a `source` and `checked_on`. `.agents/skills/*/SKILL.md` is
checked against an Agent Skills spec table, not the agents-md Skill cell. One module in
`weaft-lint`, `hosts`, is the only importer of `weaft_hosts` and exposes just these fields;
a test fails if any other module imports `weaft_hosts`.

1. **Root and walk.** The root is the nearest ancestor of the working directory that
   contains `.git`, else the working directory; `--root` overrides it. The walk skips
   `.git`, `node_modules`, `target`, `vendor`, `.venv`, `dist` and any path prefix listed
   under `exclude` in the config; the skip names apply only outside host directories
   (`.claude/`, `.cursor/`, `.opencode/`, `.agents/`), so a skill named `dist` is still
   linted. `.git` counts whether it is a directory or a file (worktrees, submodules). The
   walk is recursive to any depth, so a monorepo's nested `.claude/` or `AGENTS.md` is
   found; a subdirectory holding its own `.git` (a submodule or nested repo) is not
   entered. `.gitignore` is not read in v1: repos often ignore
   `.claude/` itself, and reading it well needs the `ignore` crate, which needs approval.
2. **Discovery.** A discovery table, kept as data in `weaft-lint`, maps installed paths to
   a file kind and the hosts that read it: `.claude/skills/*/SKILL.md`,
   `.claude/agents/**/*.md`, `.claude/commands/**/*.md`, `.claude/rules/**/*.md`,
   `CLAUDE.md`, `.claude/CLAUDE.md`, `CLAUDE.local.md`, `AGENTS.md` and
   `AGENTS.override.md` at any depth, `.cursor/rules/**/*.mdc`, `.cursor/agents/*.md`,
   `.opencode/skills/*/SKILL.md`, `.opencode/agent/*.md`, `.agents/skills/*/SKILL.md`
   (the shared Agent Skills path).
   Each entry is either **primary** (the path belongs to one host: `.claude/` and
   `CLAUDE.md` to claude-code, `.cursor/` to cursor, `.opencode/` to opencode;
   `AGENTS.md` and `.agents/skills/` to agents-md, the generic profile;
   `AGENTS.override.md`, read only by Codex, to codex) or a **cross-host
   reader** (Cursor reading `.claude/agents/`, opencode falling back to `CLAUDE.md`, Claude,
   Codex, opencode and Cursor reading `AGENTS.md`, Codex and others reading
   `.agents/skills/`), each with a `source` and `checked_on`. Codex `.codex/agents/*.toml` is out of v1.
   If nothing is found, `weaft-lint` exits 2 unless `--allow-empty` is passed. The JSON
   summary lists every file checked.
3. **Emit layout.** `weaft-lint --emitted <host> <dir>` lints a weaft build output
   directory: it matches the host's `path_template` entries from `weaft-hosts` relative to
   `<dir>`, so weaft's own output is checked with the same rules, with no second copy of
   the layout. Supported emitted kinds are Markdown skills, Markdown subagents, `.mdc`
   rules and instruction files; a merged `AGENTS.md` that holds skills and instructions is
   linted as an instruction file. Emitted TOML agents and JSON settings are listed as
   skipped in the summary, not silently ignored. Under `--emitted`, `<dir>` is the walk
   root and bounds every Codex chain: nothing above it is walked or counted. The config is
   still found from the working directory's root as usual.
4. **Explicit paths.** A path argument is classified by matching the discovery table
   against the path's suffix. A path that matches no entry is a `prompt` file; prompt rules
   have no host and always run. Shell-expanded globs (`weaft-lint prompts/*.md`) satisfy
   "explicit path or glob" on POSIX shells; on Windows, where the shell does not expand
   them, pass a directory, which is walked. Globs inside the config wait for a glob crate.
5. **Hosts and profiles.** The config lists target hosts (`hosts = ["claude-code",
   "cursor"]`). A rule fires only on files read by a selected host and only if it applies
   to that host. An opt-in `portable` profile enforces the open Agent Skills spec. Profiles
   are a separate namespace from host ids: the config selects them with `profiles =
   ["portable"]` and the CLI with `--profile portable`; an unknown profile id exits 2. With no
   config, or a config without a `hosts` key, the target hosts are those with a matched **primary** entry; a cross-host reader
   entry never selects a host, it only adds findings when that host is already selected. A
   repo whose only agent files are `AGENTS.md` and `.agents/skills/` gets the generic
   `agents-md` rules, not Codex's byte cap. Codex's only primary path in v1 is
   `AGENTS.override.md` (its `.codex/` agents are TOML), so a repo without one gets Codex
   rules only when `codex` is listed in the config. `antigravity` (formerly `gemini-cli`)
   is not selectable until its layout is researched.
6. **Host ids.** Config uses the ids from `weaft_hosts::capability::all()`. weaft-lint keeps
   an alias table: a renamed host's old id stays accepted with a deprecation warning for at
   least one minor release, and stays accepted after that, since ids are never reused.
   Tests check both directions: every selectable id and discovery
   host is in `all()`, every alias resolves to an id in `all()`, and every id in `all()` is selectable or on an explicit
   not-selectable list. Adding a host gains a step in `CLAUDE.md`: update weaft-lint's
   discovery table.
7. **Rules.** Rules are Rust code written by maintainers. Each has a stable ID, a default
   severity, the hosts and file kinds it applies to, and a spec written first: trigger,
   `basis: hard | recommendation | heuristic`, `source` URL, `checked_on` date, one
   passing and one failing example. The specs are the `insta` fixtures and generate the
   rules reference page in `docs/src/`. The cost of Rust rules: every rule-logic change
   needs a release. The v1 catalogue is broad: schema and quality rules
   for every supported kind, cross-host shadowing rules and budget rules. Rule IDs use a
   namespace distinct from agnix (`CC-`, `CUR-`, `AS-`, `AGM-`, `XP-`), skilllint (`SK`,
   `AS`, `FM`) and `weaft::lint::*` <to be fixed before first release: exact scheme, e.g.
   `WL0001` plus a kebab-case alias>.
8. **Severity honesty (ADR-0005).** Only a rule with `basis: hard` may default to `error`.
   `recommendation` and `heuristic` rules default to `warn` and say so in their help. A
   test enforces this and that every spec has a source and date. A YAML parse failure is
   a rule like any other, with a basis per kind and host: `hard` for Claude Code subagents
   (documented: the host skips them) and under `portable`; `recommendation` for Claude
   skills and rules (they load degraded) and for Cursor and opencode files until a host
   source documents what they do with invalid YAML. Under `portable`, `hard` means a documented rejection by claude.ai upload
   or the Skills API, such as a key outside the six spec keys; spec rules without such a
   rejection (e.g. `name` must match the directory) are `recommendation`. The
   severity test checks labels only; whether a `hard` label is true is checked in review
   against the rule's cited source and its failing example. Token counts carry the `cl100k_base` approximation disclaimer.
9. **Codex chain.** The rule models Codex's default settings (`project_root_markers =
   [".git"]`, no `project_doc_fallback_filenames`, global `~/.codex` instructions not
   counted) and says so in its help; it reports the repo-local chain, which is a lower
   bound on what Codex loads. Semantics follow the Codex loader source
   (`codex-rs/core/src/agents_md.rs` at commit `ec29bc2`, 2026-12-09, fetched 2026-12-10;
   excerpt kept in the task research), which is more specific than the docs. For each directory containing an `AGENTS.md` or `AGENTS.override.md`, the chain
   starts at the nearest ancestor holding a `.git` (file or directory), or is that
   directory alone if none exists, independent of the linter root. Each directory
   contributes at most one file, picked by existence: `AGENTS.override.md` if present,
   even if empty (it then shadows `AGENTS.md` and adds nothing), else `AGENTS.md`. The rule
   sums the bytes of the selected files against a configurable limit defaulting to 32768,
   charging a file only if it has non-whitespace content, as Codex does; a whitespace-only
   file still shadows but costs nothing. Paths of chain files above the root are reported
   relative to the root (`../AGENTS.md`). The chain follows what
   is on disk, not the walk: a file under `exclude` is not reported on but still counts and
   still shadows. Codex truncates the file that crosses the cap and skips the rest with a
   warning, so exceeding it loses instructions: `basis: hard`.
10. **Locations.** YAML parse errors use `serde_yaml_ng`'s error location. For a finding on
    a frontmatter key, a line scanner over the frontmatter block finds the line of a plain
    or quoted top-level key; nested values report their top-level key's line; outside that
    subset the finding has no line. Lines are file lines: parse-error and scanner lines are
    offset by the frontmatter's start. Column is reported only when exact. Paths in output are
    relative to the root.
11. **Configuration.** One TOML file at the root <name to be fixed before first release,
    e.g. `weaft-lint.toml`> with `version`, `hosts`, `profiles`, `exclude`, per-rule
    `off | warn | error`, and per-path ignores as prefixes. Inline suppression comments are
    deferred; they would be the hardest contract to change.
12. **Output and exit codes.** `--format text | json | github`. JSON carries a `version`.
    A frozen v1 consumer fixture lives in the repo: a strict Rust struct for v1 with
    `deny_unknown_fields`, plus committed example outputs for a clean run, a run with
    findings (with and without `line`/`column`) and a tool error. A test deserializes the
    committed examples and every JSON snapshot into it, which checks key names, types and
    optional fields. The struct is test-only, separate from the type that writes JSON, and
    the committed examples are never regenerated from the writer. Changing the struct
    means a new version; a v2 would be opt-in (`--format json --json-version 2`) with v1
    kept for at least two minor releases (see 15). Findings are sorted by path, line, column and
    rule ID in every format. No JSON-Schema validator crate is needed. `github` emits escaped
    `::error`/`::warning` commands and also the text log, since GitHub drops annotations
    past 10 per level per step. SARIF is deferred: it needs a new crate, and code scanning
    needs GitHub Advanced Security on private repos, while `json` and `github` work
    everywhere. Exit codes: 0 when no finding is an error, 1 when at least one is, 2 for
    tool or config failure. Warnings alone exit 0 unless `--strict`. An unknown rule ID or
    host id in config exits 2; a retired one does not (see 15).
13. **Dependencies.** Only crates already in `[workspace.dependencies]`. A glob matcher,
    the `ignore` crate or a SARIF crate needs separate approval.
14. **Versioning and licence.** `weaft-hosts` and `weaft-lint` have their own versions,
    not `version.workspace`. Both start AGPL-3.0-only with the commercial option. A
    permissive licence stays possible only with a contributor licence grant for both
    crates, in place before the first outside contribution is merged. The current CLA covers
    the commercial dual licence, not a permissive relicence, so until it is extended no
    outside pull request touching either crate is merged. This work adds
    `.github/pull_request_template.md` with that rule, since the repo has none. Merging one
    without the extension makes AGPL permanent for those crates.
15. **Release gate.** Until the first crates.io release, install is a preview:
    `cargo install --git <repo> --rev <sha> weaft-lint`, and every contract may change;
    `--version` and the README say so. Publishing
    `weaft-hosts` and `weaft-lint` needs its own explicit approval, a check that
    `cargo install` works from the packaged crates, and a committed compatibility baseline:
    an example config and the v1 JSON consumer fixture that later releases must keep
    passing. The gate also requires: every discovery and read-side table entry cites a host
    doc in `source`; a minimum v1 catalogue (schema rules for every discovered kind, the
    Codex chain, cross-host shadowing, `portable`) with a dated coverage comparison
    against agnix's rules for the v1 file kinds; and a decision on prebuilt binaries, since
    without them non-Rust CI needs a Rust toolchain. The coverage comparison is repeated
    six months after release; if the catalogue has fallen behind host docs for the kinds it
    covers, that is the trigger to retire rules toward P2a. The rule-ID scheme and the config file name are settled in a follow-up ADR, and
    RFD-0002, RFD-0004 and RFD-0005's changes to the moved modules are settled or rejected,
    before this gate. `weaft-lint` depends on `weaft-hosts` with an exact version (`=`), and
    any breaking `weaft-hosts` change bumps its 0.x minor version.
    weaft-core is not published by this decision. `weaft-hosts` is published as a 0.x
    support crate with no Rust API stability promise; the frozen contract is the CLI, its
    config and its output. The first release freezes: package and binary names, CLI flag
    names and `--format` values, rule-ID scheme, config file name and keys, profile ids,
    no-config host inference, host ids and aliases, JSON schema version 1 and exit codes.
    Released versions stay AGPL; a later relicence applies only to later versions (see 14).
    After it:
    - rule IDs are never reused; a retired ID stays accepted as a no-op with a deprecation
      warning, permanently;
    - new rules, new discovery entries and changes to the walk (skip list, root detection,
      reading `.gitignore`) ship as `warn` for at least one release, including
      findings on a host that a new entry newly selects, and are listed in the changelog
      because they can fail `--strict` runs;
    - promoting a default to `error`, changing a hard limit, removing a config key or
      changing exit semantics is a breaking change; changing a heuristic budget is a
      changelog entry;
    - a breaking change bumps the 0.x minor version (the major after 1.0) and is preceded
      by a deprecation warning for at least two minor releases.

## Consequences

- People who never use the weaft compiler get one linter for the agent files they already
  have, without a `weaft.yaml`, and weaft gets a check of its own output.
- weaft-core shrinks to parsing, IR, compile and lint; `weaft-hosts` becomes the home of
  the host registry. `CLAUDE.md`'s note that capability lives in core to avoid a
  core/targets cycle is updated: the order becomes cli → targets → core → hosts.
- The extraction touches every import of the five modules across weaft-core,
  weaft-targets and weaft-cli and their tests. It changes no behavior; the existing test
  suite pins that.
- weaft maintains two lint surfaces with different inputs and two `Diagnostic` types.
  Where a check exists in both (budget, ask-user in a subagent, skill layout), semantics
  can drift.
- Competing head-on with agnix commits maintainers to tracking host changes across the
  full catalogue. `source`, `checked_on` and data-table key sets make this findable and
  cheap per change, but it is the main ongoing cost.
- Budget values and host data in `weaft-hosts` now change linter findings, so compiler
  work on them needs a linter changelog entry. `CHANGELOG.md` gains per-crate sections
  for `weaft-hosts` and `weaft-lint`, since they version on their own.
- `--emitted` is a third reader of `path_template` placeholders, after `emit()` and
  `skill_asset_dir`; a new placeholder (RFD-0005's `{plugin}`) must update all three.
- With two binary packages, `cargo install --git <repo>` needs a package name.
- Host ids become part of users' config files; the alias table absorbs renames.
- RFD-0005 may add a plugin placeholder to path templates and change `ArtifactKind`;
  RFD-0002 option C adds an `ArtifactKind` variant; RFD-0004 adds a capability field. All
  three now change `weaft-hosts`. weaft-lint reads budgets only through
  `KindCapabilitiesTable::get(kind)` and never depends on slot order, and these changes
  should settle before `weaft-hosts` is first published.
- The compiler's `{{ host.* }}` template context (`HostView` in `compile.rs`) flattens
  `HostCapabilities`, so data the linter alone needs (discovery, aliases, rule key sets)
  lives in `weaft-lint` or in separate `weaft-hosts` tables, never as new
  `HostCapabilities` fields, to keep it out of users' templates.
- The alias table protects only linter configs; a host rename still breaks compiler
  projects that name the old id in `targets:`.
- weaft-lint may flag weaft's own output: the compiler writes Cursor `globs` as a YAML
  list, and opencode subagents still use the Claude field map, which ADR-0008 says is
  wrong. Each disagreement is fixed in the emitter or the rule and tracked.
- AGPL weakens adoption against MIT/Apache competitors; the decider accepts this.
- Users may confuse `weaft lint` (source projects) with `weaft-lint` (host files); the
  README and quickstart say which is which.
- Docs to update when it lands: `README.md` (feature list, install, the distinction above),
  `CLAUDE.md` (crate list, dependency order, host-addition steps, commands),
  `docs/src/capability-matrix.md`, a rules reference in `docs/src/` with a `SUMMARY.md`
  entry, `README.md:55`, `docs/weaft-system-report.html`,
  `.claude/agent-memory/mz-dev-pipe-pipeline-planner/weaft-architecture.md` ("core
  depends on nothing"), `.claude/agent-memory/mz-dev-pipe-pipeline-coder/artifactkind-naming.md`,
  the file paths cited by RFD-0002, RFD-0004 and RFD-0005 (and the `lib.rs:26` line ADR-0010
  cites), the module doc of `tests/registry_consistency.rs`, and
  `assets/gifs/weaft-lint.gif` (it shows `weaft lint`), renamed together with its source
  `assets/gifs/src/weaft-lint.html` and its `README.md` reference (the untracked
  `.impeccable/config.json` names the source page). Plain-text references to weaft-core as the home of the
  moved modules (`crates/weaft-targets/src/lib.rs:365`, the `exhaustive_enums` comment in
  `Cargo.toml`, the description in `crates/weaft-core/Cargo.toml`) are updated by hand,
  since `cargo doc` does not catch them. The budget and tokenizer disclaimers stay.

### Assumptions

- Host formats were checked against current docs on 2026-12-10 for Claude Code, Cursor /
  Grok Build, AGENTS.md and Codex. Not verified: opencode subagent frontmatter (taken from
  ADR-0008), whether Cursor `globs` may be a YAML list, whether a plain `.md` in
  `.cursor/rules` is read (the Grok Build surfaces disagree), and the agnix rule catalogue
  in full. Rules touching these start as `warn`. The Codex chain semantics rest on the
  loader source at one date; a Codex change there can make the rule wrong until re-checked.
- The discovery table's opencode paths and its list of hosts reading `.agents/skills/`
  come from weaft's own templates, not host docs. If they are wrong, files go unlinted
  silently; each entry's `source` must cite a host doc before first release.
- The spec example tests prove the implementation matches its spec, not that the spec
  matches the host. For an `error`-default rule, the failing example must trace to the
  cited source.

### Confirmation

- Extraction: `cargo test` for the whole workspace passes before and after moving the five
  modules, with no test changed except import paths; weaft-core no longer contains them;
  `RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps` passes, so no intra-doc
  link points at the old paths.
- Walk and discovery: a fixture tree with one file per discovery entry plus copies under
  `node_modules/` and `dist/`; `files_checked` in the JSON summary equals the expected
  list, including when started from a subdirectory. An empty repo exits 2, and 0 with
  `--allow-empty`.
- Emit layout: `files_checked` lists exact paths and kinds, and a deliberately invalid
  emitted skill produces its expected finding. After `weaft build` of the quickstart, `weaft-lint --emitted <host>
  dist/<host>` runs for each quickstart target (claude-code, cursor, agents-md);
  `files_checked` includes at least one `.mdc` for cursor and one `SKILL.md` for
  claude-code; there are no error findings. Hosts the quickstart does not target are
  covered by their own fixtures.
- Explicit paths: `weaft-lint prompts/x.md` in a repo with no host files runs prompt rules;
  `weaft-lint some/dir/.cursor/rules/a.mdc` gets cursor rules.
- Profiles (`portable` selected by `profiles = ["portable"]` and by `--profile portable`;
  `profiles = ["nope"]` exits 2): a SKILL.md with an `argument-hint` key is clean under
  `claude-code` and an error under `portable`; a SKILL.md whose `name` differs from its directory is clean under
  `claude-code` and a warning under `portable`. A `.mdc` with `alwaysApply: false`, no
  `description` and no `globs` (the documented manual rule) is clean under `cursor`; a
  `.mdc` with `alwaysApply: true` and `globs` warns that `globs` is ignored; a `.mdc`
  without `name` is clean.
- Host inference: a repo with only `.claude/` files and a root `AGENTS.md` over 32 KiB has
  no Codex finding and exits 0 with no config; with `hosts = ["codex"]` it exits 1. A repo
  whose only files are `AGENTS.md` and `.agents/skills/x/SKILL.md` selects `agents-md`
  alone. A skill directory named `.claude/skills/dist/` is linted. A worktree whose `.git`
  is a file is found as the root.
- Read-side data: `.claude/commands/x.md` under `claude-code` and
  `.agents/skills/x/SKILL.md` with `allowed-tools` under `agents-md` produce no capability
  finding; a test fails if any `weaft-lint` module other than `hosts` imports `weaft_hosts`.
- Shadowing: with `hosts = ["cursor"]`, the same subagent name in `.cursor/agents/` and
  `.claude/agents/` is reported; with `hosts = ["opencode"]`, `CLAUDE.md` next to
  `AGENTS.md` is reported.
- Codex chain: two files each under the cap whose chain exceeds it is an error; an
  override that shrinks the chain clears it; an empty override shadows an oversized
  `AGENTS.md` beside it, so there is no finding; a nested repo with its own `.git` starts
  its chain there, not at the outer root; under `--emitted`, an oversized `AGENTS.md`
  above `<dir>` is not counted; a 20 KiB whitespace-only root `AGENTS.md` above a 20 KiB
  child `AGENTS.md` is clean; a repo whose only Codex file is `AGENTS.override.md` selects
  `codex` with no config; sibling directories `a/` and `b/`, each under the cap but over it combined,
  are clean; a small `AGENTS.override.md` under `exclude` still shadows an oversized
  `AGENTS.md` in the same directory, so there is no finding.
- Exit codes: a repo with no `weaft.yaml` and one `.claude/agents/x.md` with unparseable
  YAML exits 1 and prints the rule ID; the same with the parse rule `off` exits 0 (a
  file that fails to parse gets no other frontmatter findings); a SKILL.md
  with unparseable YAML is a warning and exits 0, and 1 with `--strict`; an unknown rule
  ID in config exits 2; a retired ID warns and exits 0.
- Specs: every rule has a passing and a failing example that behave as specified, a
  source and a date; an `error` default implies `basis: hard`.
- Output: `insta` snapshots of `json` and `github` with messages containing `%`, `:`, `,`
  and newlines; the built binary is run on the clean, findings and tool-error fixtures,
  and each stdout is deserialized into the frozen v1 consumer struct with assertions on
  `version`, the exit code, finding count, rule IDs, paths and lines; findings appear in
  the documented sort order; a
  finding on a frontmatter key (plain and quoted) points at that key's file line, and a
  YAML parse error on the third frontmatter line reports file line 4.
- Registry: the two-way host id check in Decision 6.
- `cargo test`, `cargo clippy --all-targets -- -D warnings` and `cargo fmt --check` pass,
  and the existing `weaft lint` tests in `crates/weaft-cli/tests/cli_tests.rs` pass with
  only import changes.

## Links

- Depends on: [ADR-0003](0003-single-source-host-registry.md) (single-source host registry)
- Depends on: [ADR-0005](0005-budget-honesty-soft-tokens-versus-hard-bytes.md) (budget honesty)
- Depends on: [ADR-0007](0007-skill-directory-layout.md) (skill directory layout)
- Depends on: [ADR-0008](0008-host-wire-format-fidelity.md) (host wire-format fidelity)
- Related: [RFD-0002](../rfcs/0002-generalized-ask-gates.md),
  [RFD-0004](../rfcs/0004-conditional-phase-file-inclusion.md),
  [RFD-0005](../rfcs/0005-project-as-plugin-collection.md),
  [ADR-0010](0010-q3-pluginidentity-disposition.md) (plugin kinds that touch `ArtifactKind`)
- Prior art: <https://github.com/agent-sh/agnix>, <https://agentskills.io/specification>

## Provenance / Links

- **Commit**: c3750e3 (at sign-off; implementation pending)
- **Branch**: claude/weaft-v0-1-spec-pKbqm
- **PR**: none open at record time
- **Decision recorded**: 2026-12-09T23:44:33Z
- **Human sign-off**: drmozg@2026-12-09T23:43:41Z

---

## D15 Release-Gate Closure Amendment (2026-12-13)

<!-- mz-gov:agdr start -->
agdr_id: agdr-2026_12_13_adr0011_d15_release_gate
timestamp: 2026-12-13T03:13:35Z
agent: document-worker
model: gemini-4-neon-medium
trigger: orchestrate-unit:U3e_Governance_Rfcs_Adrs
status: proposed
human_signoff: PENDING — explicit drmozg publish approval required before cargo publish
<!-- mz-gov:agdr end -->

This amendment records the status of every Decision 15 release-gate item, including the [ADR-0014](0014-weaft-lint-capability-codex-shadowing-sourcemap-rules.md) §4 freeze-list additions. It was written on 2026-12-13 against `9ed29c8`. The table was brought up to date on 2026-12-24.

### Decision 15 Checklist Status

| D15 Requirement | Status on 2026-12-24 | Evidence / Notes |
| --- | --- | --- |
| Frozen JSON v1 consumer fixture | **Verified** | `crates/weaft-lint/tests/fixtures/json-v1/{clean,emitted-sourcemap,findings,tool-error}.json` checked against strict `deny_unknown_fields` consumer tests (`U3c`, `review-0010` PASS). |
| Frozen v1 sourcemap fixture | **Verified** | `crates/weaft-lint/tests/fixtures/emitted-sourcemap/.weaft/{claude-code,codex}.sourcemap.json` and `crates/weaft-cli/tests/sourcemap_tests.rs` (`review-0010` PASS). |
| Committed `weaft-lint.toml` v1 config baseline | **Verified** | `crates/weaft-lint/tests/fixtures/config-baseline/weaft-lint.toml` exercised by `crates/weaft-lint/tests/config_baseline.rs` (including `[codex]`, `hosts`, `profiles`, `exclude`, rule overrides, and path ignores; `U3c`, `review-0010` PASS). |
| Host-doc URLs on all discovery & key-table entries | **Verified** | Populated on every entry in `crates/weaft-lint/src/discovery.rs` and `crates/weaft-lint/src/rules/tables/keys.rs` (`U3b_Lint_Sources_Agnix`). |
| v1 rule catalogue + dated `agnix` comparison | **Verified** | Generated reference in `docs/src/lint-rules.md` (`rules_reference` passes) and dated comparison in `docs/src/lint-agnix-comparison.md` (`agnix v0.66.0` baseline; **6-month revisit checkpoint: `2027-06-13`**). |
| Rule-ID scheme & config filename ADR | **Settled** | [ADR-0016](0016-lint-rule-ids-and-config-name.md) accepted and signed (`drmozg@2026-12-11T04:42:02Z`): `WL*` IDs and `weaft-lint.toml`. |
| RFCs touching `weaft-hosts` | **RFD-0004 and RFD-0005 settled; sign-off pending for RFD-0002** | [RFD-0002](../rfcs/0002-generalized-ask-gates.md) records Option B as executed, with no changes to `weaft-hosts`. Option C remains deferred. [RFD-0004](../rfcs/0004-conditional-phase-file-inclusion.md) is settled by [ADR-0047](0047-reference-companion-files.md), which adds no capability field. [ADR-0012](0012-plugin-collections.md) resolves [RFD-0005](../rfcs/0005-project-as-plugin-collection.md). |
| Preview / `(unstable)` banners removed | **Verified** | `--sourcemap` help has no `(unstable)` note in either command. Both commands print the shared workspace version. [ADR-0020](0020-release-distribution.md) replaced the rule that `--version` and the README label the install a preview. |
| Prebuilt-binaries decision | **Closed by [ADR-0020](0020-release-distribution.md) D6** (signed 2026-12-14) | Prebuilt archives for six targets ship with every release (see below). |
| Crates.io packaging & local `cargo install` smoke checks | **Verified in CI, repeat on the tagged commit** | The `package` job in `.github/workflows/ci.yml` packages all five crates and installs `weaft` and `weaft-lint` from the packaged sources on every pull request. |
| Release-gate audit | **Passed for 0.1.0, pending for 0.2.0** | The audit passed on `f515f1f` (see Shipment Verification). `0.1.0` never reached crates.io, so ADR-0020 requires the evidence again for the exact `v0.2.0-rc.1` commit. |
| Host parity checks (ADR-0014 / ADR-0015) | **Codex verified; Claude live turns pending** | Codex `0.173.0` live-verified (`WLX005` promoted to `Severity::Error` / `Basis::Hard`). Claude `2.1.345` offline `system:init` and `plugin validate --strict` verified; authenticated live parent→`Task` turns remain pending manual check (see [ADR-0014](0014-weaft-lint-capability-codex-shadowing-sourcemap-rules.md) and [ADR-0015](0015-claude-readonly-background-lint-suppression-codex-symlinks.md)). |
| Explicit publish approval | **Pending** | `human_signoff: PENDING — explicit drmozg publish approval required before cargo publish`. |

### Prebuilt-Binaries Decision

This amendment first proposed to defer prebuilt binaries until CI existed and to ship `0.1.0`
as source. That was never signed. [ADR-0020](0020-release-distribution.md) decided the question
on 2026-12-14: the first registry release is `v0.2.0-rc.1`, with prebuilt archives, npm and PyPI
packages and all five crates.

### Shipment Verification (2026-12-13)

The release audit passed on `f515f1f002fd2d563433352816ebb0fc7a53402f`. The CLI help,
README, and quickstart reflect the v1 contract. All 702 workspace tests, Clippy,
formatting, and rustdoc passed. [PR #19](https://github.com/DoctorMozg/weaft/pull/19)

`cargo package -p weaft-hosts -p weaft-lint` built and verified both `0.1.0` archives.
The locked install from the workspace and an offline install from the extracted
archives both reported `weaft-lint 0.1.0` and passed an empty scan with `--allow-empty`.
The archive install used the extracted `weaft-hosts 0.1.0` crate as a local override.

Authenticated Claude Code parity checks, human sign-off on the amendments, and
explicit crates.io publish approval remain pending.

---

## Corrections (2026-12-24)

<!-- mz-gov:agdr-correction start -->
agdr_id: agdr-2026_12_24_adr0011_corrections
timestamp: 2026-12-24
agent: claude-code
model: claude-opus-5-6
trigger: user-prompt (drmozg asked for the outdated text to be corrected)
<!-- mz-gov:agdr-correction end -->

These notes point to later records. They change no decision, and the signed text above is
unchanged. Where the two disagree, the later record applies.

| Text above | What applies now |
| --- | --- |
| Decision 14: `weaft-hosts` and `weaft-lint` have their own versions | All five crates share the workspace version ([ADR-0020](0020-release-distribution.md) D3). |
| Decisions 14 and 15: AGPL-3.0-only, the commercial option, the CLA, and holding outside pull requests | Everything is MIT and the CLA is gone ([ADR-0037](0037-mit-license.md)). |
| Decision 15: the install is labelled a preview until the first crates.io release | No preview label. The README lists a registry only once weaft holds the name there (ADR-0020 D6). |
| Decision 15: weaft-core is not published | All five crates are published, under the same gate (ADR-0020 D4 and D6). |
| Decision 15: rule-ID scheme and config file name are open | `WL` IDs and `weaft-lint.toml` ([ADR-0016](0016-lint-rule-ids-and-config-name.md)). |
| Consequences: the two lint surfaces stay separate | `weaft lint` also runs `weaft-lint`'s rules on the compiled output ([ADR-0018](0018-embedded-weaft-lint-and-extended-rules.md)). |
| Consequences: per-crate changelog sections because the crates version on their own | The changelog keeps sections per component, under one version. |
| Consequences: RFD-0002, RFD-0004 and RFD-0005 may change `weaft-hosts` | RFD-0005 is settled by [ADR-0012](0012-plugin-collections.md). RFD-0004 is settled by [ADR-0047](0047-reference-companion-files.md) and adds no capability field. RFD-0002 shipped option B without touching `weaft-hosts`; its closing note is unsigned. |

Later records also extend this one: ADR-0014 (Decisions 2, 3, 9, 11, 12 and 15),
[ADR-0015](0015-claude-readonly-background-lint-suppression-codex-symlinks.md) (Codex chain
sizes) and ADR-0016 (Decisions 7, 11 and 12, and what the linter may read).
