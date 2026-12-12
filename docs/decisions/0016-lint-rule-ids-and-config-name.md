---
status: "accepted"
date: 2026-12-11
deciders: drmozg
consulted: governance critic panel (AI)
informed: weaft contributors
---

# Rule-ID scheme for weaft and weaft-lint, and the weaft-lint config file name

<!-- mz-gov:agdr start -->
agdr_id: agdr-2026_12_11_govern_lint_rule_ids
timestamp: 2026-12-11T03:33:21Z
agent: gov-artifact-writer
model: claude-opus-5-5
trigger: user-prompt
status: accepted
human_signoff: drmozg@2026-12-11T04:42:02Z
<!-- mz-gov:agdr end -->

## Context and Problem Statement

ADR-0011 left two names open "to be fixed before first release" by a follow-up ADR:
the rule-ID scheme (Decision 7, example `WL0001` plus a kebab-case alias) and the config
file name (Decision 11, example `weaft-lint.toml`). Decision 15 makes both part of the
frozen contract at the first crates.io release, and makes rule IDs permanent: never
reused, and a retired ID stays accepted as a no-op with a deprecation warning.

weaft's own source-side lint already prints codes, as open `&'static str` constants in each
pass with no central list: `weaft::lint::*` (14 live codes, e.g.
`crates/weaft-core/src/lint/required.rs:15`, including the unreleased
`weaft::lint::tools_not_enforced` at `lint/tools.rs:10`), `weaft::budget::hard_bytes`
(`crates/weaft-cli/src/commands/build.rs:294`) and `weaft::emit::dropped` (`build.rs:202`),
which is the same drop condition as `weaft::lint::dropped` under a second code. ADR-0015 §4
names those rules by bare snake_case name in a `lint:` block of `weaft.yaml`; that block is
not implemented yet (`ProjectInfo` in `crates/weaft-core/src/ir.rs:50` has no `lint`
field). ADR-0013 plans eight `weaft::plugin::*` findings.

Which ID shape should rules carry, across both tools, so that IDs stay stable forever, a
whole family can be turned on or off at once, and the codes look like linters people already
use? And what is the weaft-lint config file called?

## Decision Drivers

- **Stable forever** (user priority). An ID is a permanent contract (ADR-0011 D15): renaming
  or rewording a rule must not change its ID, and retired IDs must stay accepted.
- **Group toggling** (user priority). A config line should switch a whole family (all budget
  rules, all capability rules) without listing each rule.
- **Familiar to users** (user priority). Look like Ruff, markdownlint, ShellCheck,
  skilllint and agnix: letters plus fixed-width digits.
- **No clash** with agnix (`AGM`, `AS`, `CC-*`, `CDX`, `CUR`, `GM`, `KR-*`, `MCP`, `OC-*`,
  `PE`, `REF`, `VER`, `WS`, `XML`, `XP` and more, 787 rules at v0.65.1), skilllint (`SK`,
  `FM`, `AS`, `PA`), skillc (`SKL`), ailint (`AIL`), and look-alikes pylint `W0611` and
  Ruff/pycodestyle `W291` (research.md, agent-config namespaces).
- **One scheme for both tools** (user decision). weaft's findings move to the same scheme;
  miette hard errors that stop a build keep their `weaft::*` codes.
- **One source of truth**, without `weaft-lint` depending on `weaft-core` (ADR-0011).
- Readable config was not chosen as a priority; names stay for output and docs.

## Considered Options

- **A. Namespaced category prefix plus number**: `WL` + one category letter + three digits
  (`WLB001`, `WLC003`), selection by category. Variant A-m, mnemonic multi-letter
  categories (`WLBUD001`), is weighed under A.
- **A′. A plus kebab names accepted in config**: `WLB004` or `codex-chain-size`.
- **B. Flat number plus kebab alias**: `WL0001` with `codex-chain-size` accepted in config
  (ADR-0011's example).
- **B-g. Flat number plus registry groups**: `WL0001`, no per-rule alias; named groups
  (`budget`, `capability`) defined in the registry and selectable in config, a rule may sit
  in several (markdownlint tags, agnix category booleans).
- **C. Kebab names only**: `codex-chain-size`, ESLint/skillsaw style.
- **D. Host-scoped codes**: `WL-CC-001`, `WL-CUR-002`, agnix's layout under a `WL` namespace.
- **E. Bare category prefixes**: `BUD001`, `SCH001`, no tool namespace.
- **F. Status quo, extended path codes**: weaft keeps `weaft::lint::token_budget` and
  friends, weaft-lint adds `weaft_lint::budget::codex_chain`, selection by path prefix
  (Clippy's `clippy::` paths).

Config file name: `weaft-lint.toml`, `.weaft-lint.toml`, or both accepted (see 7).

### Option comparison

| Option | Stable forever | Group toggling | Familiar | No clash | Migration of weaft codes |
|---|---|---|---|---|---|
| A | yes (number) | yes (category prefix) | Ruff, markdownlint, skilllint shape | `WL` unused | full |
| A′ | number yes; each name a second frozen key | yes | as A, plus markdownlint aliases | as A | full |
| B | yes | no | markdownlint, pylint | as A | full |
| B-g | yes | yes (registry groups) | markdownlint tags, agnix booleans | as A | full |
| C | no, the name is the ID | no | ESLint, skillsaw | names can collide | full |
| D | yes | by host only | agnix | `WL` unused | full, and source rules have no host |
| E | yes | yes | Ruff shape | weak: agnix owns many 3-letter prefixes | full |
| F | no, the leaf is a name | yes (path prefix) | Clippy | `weaft::` unique | none for weaft |

## Decision Outcome

Chosen option: **A**. Four options meet all three user priorities: A, A′, B-g and, minus
the namespace, E. A and B-g tie on the comparison table, and both freeze a vocabulary (A its
nine category letters and each rule's category, B-g its group names). The tie-breakers are
that A shows the family in the code itself (in output, in grep, in a CI log) and that it is
the shape the user chose; B-g's advantage, regrouping without changing an ID and
multi-group membership, matters less with nine coarse categories. Cross-cutting groups
(e.g. all Codex rules) are not part of this decision and can be added later as an extra
selector without changing any ID. A beats A′ because every accepted name becomes a second
permanent contract per rule under D15, for a readability gain the user did not rank. A beats
E on the `WL` namespace. F avoids migrating weaft's codes but fails "stable forever":
rewording a rule renames its code. Leaving the scheme open is not an option: ADR-0011 D15
requires it before release.

Accepting this ADR commits the shape, the categories, the selector grammar and the file
name; no revisit is planned before the gate, which is for fixing individual assignments.
D15's publish approval makes them contractually irreversible.

Smaller choices: no hyphen (`WLB001`, not `WL-B001`), as in Ruff, skilllint, skillc and
ailint, so an ID is one TOML key token; `WL` over `WFT` or `WEA` because it is shorter and,
like `WFT`/`WEA`, unused; one shared prefix with an `owner` column rather than one prefix per
tool, so both configs share one grammar and one selector covers a family in either tool;
digit-block categories (ShellCheck's `SC2xxx`) rejected as not mnemonic. Of the tools the
user named as familiar, Ruff and agnix use coded IDs; Clippy and ESLint key on names, which
A keeps only for display. A cap that kept brand-new rules at `warn` under category selectors
(iteration 2 of this draft) was rejected: ADR-0011 D15 already lets a new default warning
fail `--strict`, and a user who sets `WLB = "error"` asked for the whole family.

### 1. ID shape

- An ID is `WL`, one uppercase category letter, and exactly three digits: `WLB001`. The
  width is fixed for every category, so a full ID is never a prefix of another ID, and
  `WL`, `WLB` and `WLB001` are the only selector levels (no digit prefixes such as `WLB0`).
- Numbers within a category are allocated in order from `001`, never reused, and carry no
  meaning; gaps from retired rules stay. Each category has 999 IDs for its lifetime. A
  family that would overflow gets a second category letter by ADR, documented beside the
  first; widening digits is ruled out because it breaks the prefix rule above. After an
  overflow the old category selector covers only part of the family, so the ADR that adds
  the letter names both selectors in the rules reference and the changelog.
- Every rule also has a unique kebab-case **name** (`codex-chain-size`). The name is
  printed and documented, and may be reworded in a release; the ID may not. Config accepts
  IDs and category selectors only. In JSON v1 `name` is display-only; consumers key on `rule`.
- Severity, `basis` (ADR-0011 D8) and host are fields of a finding, not part of the ID.
  Host-wide toggling is already done by `hosts` selection (ADR-0011 D5).

### 2. Categories

| Prefix | Category | Covers |
|---|---|---|
| `WLB` | Budget | token budgets, hard byte caps, the Codex chain size |
| `WLC` | Capability | drops, field represented/partly/unknown, host-ignored or rejected keys, ask-user support |
| `WLS` | Schema | one file's frontmatter and layout: required fields, names, YAML parse, host config files |
| `WLX` | Conflict | two files or artifacts colliding or shadowing: duplicates, same-name subagents, instruction shadowing, Codex chain candidates |
| `WLT` | Template | weaft templates and parameters (weaft only) |
| `WLF` | Config | the linters' own config: `lint:` block, `weaft-lint.toml`, target ids |
| `WLP` | Plugin | ADR-0013 plugin packages (weaft only) |
| `WLA` | Agent Skills | the `portable` profile (ADR-0011 D5, weaft-lint only) |
| `WLM` | Prompt | prompt files matched by no discovery entry (ADR-0011 D4, weaft-lint only) |

Adding a category is an ADR; adding a rule to a category is not. Nine of 26 letters are
used. Categories group by concern; `WLA` and `WLM` are scope categories for weaft-lint's
`portable` profile and unmatched prompt files. A rule that fits both a concern and a scope
category goes in the scope category, so `WLS = "off"` does not cover portable schema
checks, and the rules reference says so.

### 3. One registry, typed handles, disjoint ownership

- One table, `crates/weaft-hosts/src/rules.rs`, holds a `Rule` row per ID: `code`, `name`,
  `category`, `owner` (`weaft` or `weaft-lint`), `status` (`live`, `retired`, or
  `redirect` to another ID of the same owner), `configurable`, and `escalates` (whether
  that tool's `--strict` raises the rule's warning to an error). `--strict` keeps its
  existing meaning per tool, and the column records it:
  - weaft raises only an over-budget token count and `duplicate_skill`
    (`lint/budget.rs:93`, `lint/layout.rs:39`), so `escalates` is `true` for `WLB001` and
    `WLX002` and `false` for every other weaft row, including `WLB002`, `WLS003` and
    `WLC003` (ADR-0014 §1). weaft's per-pass `if strict` branches read the column instead of
    hard-coding it;
  - weaft-lint's `--strict` fails on any warning (ADR-0011 D12), so `escalates` is `true` for
    every weaft-lint row except the config notice `WLF003`.

  A test runs weaft's lint fixtures with and without `--strict` and checks each emitted
  rule's severity against its `escalates` value. It lives in `weaft-hosts` so that `weaft-lint` does not depend on
  `weaft-core`, as a separate table rather than a `HostCapabilities` field so templates
  never see it (ADR-0011 Consequences). A dedicated `weaft-rules` crate was rejected as a
  third published crate for one table.
- **Typed handles.** `Diagnostic` (`crates/weaft-core/src/diag.rs:143`) replaces `code:
  &'static str` with `rule: &'static Rule`, and weaft-lint's finding type does the same; the
  constructors at `diag.rs:153` and `:163` take a rule. This holds only with three
  properties, which are part of the decision:
  - `Rule` has private fields and is `#[non_exhaustive]`, so no crate outside
    `weaft-hosts` can build one, and `Diagnostic`'s `rule` field is private with an
    accessor, so a finding is only built through the checked constructors;
  - one declarative macro in `weaft-hosts` generates both the `static` rule items and the
    table, so every rule is in the table;
  - each tool's finding constructor checks that the rule's `owner` is that tool and its
    status is `live` (a `debug_assert!`), and a corpus test runs each tool's lint tests
    and CLI tests (the quickstart and inline projects; there is no separate fixture
    directory) and asserts the same for each emitted rule. Per-owner handle types generated
    by the same macro would make ownership a compile error; they were left out for one
    handle type across both tools, accepting that a wrong-owner rule on an untested path
    is caught only in debug builds and tests.

  String codes generated from the registry and checked only by the corpus test were
  rejected: a typo on a path no fixture reaches would still compile.

  Rules compare by `code`. Every emitter takes its rule from the registry: the pass files,
  `crates/weaft-cli/src/commands/build.rs:202` and `:294`, and the CLI's render
  deduplication in `commands/lint.rs:46` and `:74`, which compares rules, not strings. About
  20 unit-test comparisons across `required.rs`, `targets.rs`, `budget.rs`, `layout.rs` and
  `ask_user.rs` move from strings to rule handles; they fail to compile rather than break
  silently. The retired-code test in `lint/targets.rs:23-31` becomes a registry test that no
  live row carries those names.
- **Rule specs.** weaft-lint's ADR-0011 D7 specs (basis, source, `checked_on`, examples)
  refer to their registry row by code and do not repeat ID or name. ADR-0011 D8's
  severity test runs in weaft-lint over those specs, where `basis` lives; the registry has
  no `basis` column. The generated rules reference lists weaft-owned rows too.
- **Ownership.** Each ID belongs to exactly one tool, and `owner` is frozen with the ID. A
  check that exists in both tools (budget, ask-user in a subagent, skill layout) gets one ID
  per tool, and each rule's docs name the other's ID. The two implementations read
  different inputs and can drift; separate IDs keep one tool's severity or retirement from
  changing the other's contract. One shared ID per cross-tool check was rejected for that
  reason. Moving a check to the other tool retires the old ID and allocates a new one.
- **Tests.** Every ID matches the shape; codes and names are unique; no `redirect` source
  equals a live ID and no source appears twice (Ruff's `overshadowing_redirects` and
  `unique_redirects`); a redirect stays within one owner, its target is `live`, and no
  redirect targets another redirect. The
  selector resolver lives in `weaft-hosts`, generic over `&[Rule]`, and its own tests build a
  fixture table with `retired` and `redirect` rows through the same macro, since the real
  table has none at launch. Both tools call that resolver, so config resolution is one
  implementation.
- **Read boundary.** This amends ADR-0011's Read-side data paragraph: weaft-lint may also
  read the rules table, re-exported through its `hosts` module, so the one-importer test
  stands.
- **Sequencing.** `weaft-hosts` does not exist yet; the weaft-side migration lands with or
  after ADR-0011's extraction.

### 4. Selection, new rules, retirement and redirects

- A selector is `WL` (all), a category (`WLB`) or an ID, matched case-sensitively in
  uppercase. A key of any other form (`wlb`, `WLB01`, `WL-B001`) that is not a weaft legacy
  alias is an unknown rule, handled per tool as below. The most specific selector wins,
  regardless of order (Ruff); a per-path ignore or `allow` entry wins over a level, as
  ADR-0011 D11 and ADR-0015 §4 already say. After redirects and aliases are resolved, two
  entries for the same rule in the same map (an ID and its redirect source or alias) are a
  config error.
- A category or `WL` selector applies only to rules that are `live`, owned by the tool
  reading the config, and configurable. It never changes a non-configurable rule and never
  revives a retired one (Ruff pulls deprecated rules only by exact code). A category or `WL`
  selector that matches no such rule for the reading tool (`WLT` in `weaft-lint.toml`, or
  `WLX` in `weaft.yaml`, whose rules are all non-configurable) is a no-op with a config
  notice naming the reason.
- **New rules.** ADR-0011 D15 is unchanged: a new rule defaults to `warn` for at least one
  release and is listed in the changelog because it can fail `--strict`. A user's
  category selector at `error` (`WLB = "error"`) applies to new rules in that category too;
  that is what the user asked for, and the changelog names the new IDs.
- An ID owned by the other tool is treated as unknown by the reading tool, and the message
  names its owner.
- A retired ID stays accepted as a no-op with a deprecation warning, permanently (ADR-0011
  D15). A rule whose meaning moves to another category gets a new ID; the old one becomes a
  permanent `redirect` that applies to the new ID and warns (Clippy's `RENAMED` table, which
  has no expiry; Ruff's redirects expire, which D15 rules out). When a rule moves again, every
  earlier redirect to it is retargeted to the newest ID, so there are no chains. When a
  rule retires, its redirect sources become `retired` with it. Every ID ever printed is
  therefore always one of `live`, `redirect` to a live ID, or `retired`, and stays accepted
  by its owning tool; for weaft-owned IDs that holds from the first weaft release that
  prints them, which goes beyond 0.x freedom on purpose. A category move changes what
  category selectors cover: for a weaft-lint-owned ID after the gate it is a breaking change
  under D15 (changelog and the two-minor deprecation window); for a weaft-owned ID it is a
  0.x changelog entry plus the permanent redirect.
- **Config notices** are their own rules, non-configurable, fixed at `warn`, untouched by
  selectors, and `escalates: false`, so `--strict` never turns them into a failure:
  - `WLF004` in weaft: deprecated aliases, retired IDs, redirects, unknown rules and
    unknown artifacts (ADR-0015 §4's warnings), no-op selectors;
  - `WLF003` in weaft-lint: retired IDs, redirects, no-op selectors, the unread dotfile.
    An unknown ID there is not a notice: it exits 2 (ADR-0011 D12). Exempting `WLF003` from
    `--strict` amends D12's rule that `--strict` fails on any warning.
- **Legacy names, weaft only.** As the user chose, the `weaft.yaml` `lint:` block accepts the
  bare snake_case names of ADR-0015 §4 (`field_partly_represented`) as aliases of their new
  IDs, each with a `WLF004` deprecation notice naming the ID, until weaft 1.0 (1.0 is
  weaft's one planned break, and the block has no users before the first release that reads
  it, so a permanent alias table would carry names nobody wrote).
  `token_budget` expands to both `WLB001` and `WLB002`, so `token_budget: off` and an
  `allow` entry keep covering both budget bands; an entry for either ID in the same map as
  `token_budget` is a config error, like any alias tie. The full `weaft::lint::*` strings
  are not accepted: ADR-0015 never used them in config. `tools_not_enforced` gets no alias,
  as ADR-0015 says, and neither do the v1 codes `asset_unsupported_by_target` and
  `subagent_unsupported_by_target`, which weaft 0.1.0 printed (`CHANGELOG.md:18`) and
  `lint/targets.rs:23-31` already retired; the changelog maps them to `WLC001`. Aliases are not part of weaft-lint's config or its freeze. The changelog lists the
  old-to-new map for anyone grepping output.
- Per tool, unknown IDs keep their existing treatment: weaft warns (ADR-0015 §4); weaft-lint
  exits 2 (ADR-0011 D12).
- `allow` by artifact needs the structured artifact kind and name on findings that ADR-0015
  §4 requires; category selectors in `allow` use the same resolution.

### 5. Initial assignments

Existing and ADR-planned findings get these IDs; weaft-lint's per-kind schema, portable and
prompt rules are numbered when implemented. `NC` = not configurable (ADR-0015 §4).

| ID | Name | Owner | Replaces |
|---|---|---|---|
| `WLB001` | `token-budget` | weaft | `weaft::lint::token_budget` (over budget) |
| `WLB002` | `token-budget-near` | weaft | `weaft::lint::token_budget` (approaching, `lint/budget.rs:104`) |
| `WLB003` | `hard-bytes` (NC) | weaft | `weaft::budget::hard_bytes` |
| `WLB004` | `codex-chain-size` | weaft-lint | ADR-0011 D9 |
| `WLB005` | `host-token-budget` | weaft-lint | ADR-0011 D7 budget rules |
| `WLC001` | `dropped` | weaft | `weaft::lint::dropped`, `weaft::emit::dropped` |
| `WLC002` | `empty-intersection` | weaft | `weaft::lint::empty_intersection` |
| `WLC003` | `field-not-represented` | weaft | `weaft::lint::tools_not_enforced` (`lint/tools.rs:10`), ADR-0014 §1 |
| `WLC004` | `field-partly-represented` | weaft | ADR-0015 §2 |
| `WLC005` | `field-unknown` | weaft | ADR-0014 §1 |
| `WLC006` | `ask-user-unsupported` | weaft | `weaft::lint::ask_user_unsupported` |
| `WLC007` | `ask-user-in-subagent` | weaft | `weaft::lint::ask_user_in_subagent` |
| `WLC008` | `key-ignored-by-host` | weaft-lint | ADR-0014 §1 read-side table |
| `WLC009` | `key-rejected-by-host` | weaft-lint | ADR-0014 §1 read-side table |
| `WLS001` | `required-field` (NC) | weaft | `weaft::lint::required` |
| `WLS002` | `invalid-name` (NC) | weaft | `weaft::lint::invalid_name` |
| `WLS003` | `missing-skill-md` (NC) | weaft | `weaft::lint::missing_skill_md` |
| `WLS004` | `yaml-parse` | weaft-lint | ADR-0011 D8 |
| `WLS005` | `codex-config-invalid` | weaft-lint | ADR-0014 §2 |
| `WLX001` | `duplicate-name` (NC) | weaft | `weaft::lint::duplicate_name` |
| `WLX002` | `duplicate-skill` (NC) | weaft | `weaft::lint::duplicate_skill` |
| `WLX003` | `same-name-subagent` | weaft-lint | ADR-0014 §3 |
| `WLX004` | `instruction-shadowed` | weaft-lint | ADR-0014 §3 |
| `WLX005` | `codex-doc-unreadable` | weaft-lint | ADR-0015 §5 |
| `WLT001` | `render` (NC) | weaft | `weaft::lint::render` |
| `WLT002` | `unused-parameter` | weaft | `weaft::lint::unused_parameter` |
| `WLF001` | `lint-config` (NC) | weaft | ADR-0015 §4 `weaft::lint::config` (config errors) |
| `WLF002` | `invalid-target-id` (NC) | weaft | `weaft::lint::invalid_target_id` |
| `WLF003` | `config-notice` (NC) | weaft-lint | config notices in `weaft-lint.toml` |
| `WLF004` | `lint-config-notice` (NC) | weaft | ADR-0015 §4's unknown/deprecated warnings |
| `WLP001` | `outside-package` | weaft | `weaft::plugin::outside_package` |
| `WLP002` | `clash` (NC) | weaft | `weaft::plugin::clash` |
| `WLP003` | `bare-reference` | weaft | `weaft::plugin::bare_reference` |
| `WLP004` | `opencode-pending` | weaft | `weaft::plugin::opencode_pending` |
| `WLP005` | `manifest-field` (NC) | weaft | `weaft::plugin::manifest_field` |
| `WLP006` | `manifest-value` (NC) | weaft | `weaft::plugin::manifest_value` |
| `WLP007` | `marketplace` (NC) | weaft | `weaft::plugin::marketplace` |
| `WLP008` | `shape-changed` | weaft | `weaft::plugin::shape_changed` |

`weaft::compile::render` (a hard error) and `WLT001` stay distinct, as today. The four `NC`
plugin rows are ADR-0013's write-blocking errors, and a registry test asserts each of them
is in `WLP` and non-configurable, so moving one cannot silently drop it from the gate;
ADR-0013's write gate and plugin
diagnostic filter, which key on the `weaft::plugin::` prefix, select category `WLP`
instead (errors only, for the gate). The filter excludes `WLP004`, because ADR-0013 has
`lint/targets.rs` report plugin-scope drops once.

### 6. Output

- Text: `warning[WLC003 field-not-represented]: <message>`. `report()` in
  `crates/weaft-cli/src/commands/mod.rs:35-54` takes the name from the rule handle, so
  `build`, `lint` and `preview` stderr all change; weaft-lint prints the same form.
- weaft-lint JSON v1 (ADR-0011 D12): `rule` holds the ID and `name` the display name; the
  frozen consumer fixture marks `name` display-only.
- GitHub annotations carry the ID in the title.

### 7. Config file

- weaft-lint reads `weaft-lint.toml` at the root (ADR-0011 D1, D11). No other name is
  read. A `.weaft-lint.toml` at the root with no `weaft-lint.toml` gives one `WLF003`
  notice naming the file it did not read. Accepting that name later stays possible but would
  need a precedence rule and would ship as a warning first under D15.
- `weaft-lint.toml` was chosen (user decision) because it sits visibly next to `weaft.yaml`
  and matches the binary name, accepting a break from the dotfile habit of every surveyed
  tool (`.agnix.toml`, `.skilllint.json`, `.skillsaw.yaml`, `.ctxlintrc`).
  `.weaft-lint.toml` would follow that habit but hides the file. Accepting both would
  freeze two names and a precedence rule at the gate; adding a second name later stays
  possible, removing one would not.
- Shape (keys from ADR-0011 D11, selectors from 4):

  ```toml
  version = 1
  hosts = ["claude-code", "cursor"]

  [rules]
  WLB = "error"
  WLC008 = "off"

  [ignore]
  "legacy/" = ["WLS", "WLX003"]
  ```

- The `weaft.yaml` `lint:` block takes the same selectors in place of ADR-0015's names:
  `rules: {WLC004: off}`, `allow: {WLC003: [subagent:code-reviewer]}`.

### Consequences

- Good, because one ID shape covers both tools, and `WLB = "off"` switches a family in
  either config.
- Good, because IDs survive rule renames, and a pass cannot emit an unregistered code.
- Good, because `WL` plus a category letter collides with no surveyed linter, and three
  letters keep clear of pylint's and pycodestyle's single `W`.
- Bad, because category letters are arbitrary to a newcomer (`WLX` for conflicts, `WLM` for
  prompts). A-m's mnemonic `WLBUD001` was rejected for length; a fixed three-letter form
  avoids selector ambiguity (which variable-length categories would cause, as Ruff's `C`
  and `T` show) but its abbreviations would still be arbitrary for families such as
  conflicts and prompts. The rules reference and the printed name carry the meaning.
- Bad, because config can't use readable names; output prints the name next to every ID.
- Bad, because prefix selection is new among agent-config linters (agnix and skilllint use
  exact IDs or category booleans); familiarity rests on Ruff, not on this niche.
- Bad, because the user-visible weaft codes change: `cli_tests.rs:271, :325, :346, :458,
  :682` and the unit tests at `lint/layout.rs:202, :234, :256, :280`, `lint/mod.rs:124`,
  `lint/tools.rs:99` and `lint/budget.rs:138` are re-pinned; `assets/gifs/src/weaft-lint.html:44`
  and `assets/gifs/src/weaft-subagent.html:56` are edited and re-rendered (CLAUDE.md: GIF text
  is real CLI output); `assets/gifs/src/weaft-strict.html:34` shows a hard error and stays.
  Scripts that grep stderr for old codes break; the changelog lists the map.
- Bad, because a merged `dropped` means `weaft build` prints `WLC001`, which its own config
  can't silence; that is today's behavior under a new code (ADR-0015 §4). ADR-0013's fold of
  plugin diagnostics into `weaft lint` selects category `WLP` without `WLP004`, so neither
  `WLC001` nor `WLP004` is reported twice (`cli_tests.rs:325` counts `WLC001`).
- Bad, because weaft-owned rows live in the published `weaft-hosts`, which weaft-lint pins
  with `=`: after the gate, adding or retiring a weaft rule means a `weaft-hosts` release,
  and an older weaft-lint reports a newer weaft ID as plain unknown, without naming its
  owner. Adding a column to the table is a 0.x minor `weaft-hosts` release plus a
  weaft-lint release (fields are private, so no outside code breaks).
- Neutral: an in-flight plugin-packages worktree (`.claude/worktrees/plugin-packages/`) uses
  string codes in 11 files; whichever lands second migrates to rule handles.
- Neutral: old rule names in `docs/decisions/0007-skill-directory-layout.md` and
  `0012-plugin-collections.md` stay as historical references. `docs/rfcs/0002-generalized-ask-gates.md`
  is still in discussion: it is updated to cite `WLC006`/`WLC007`, and any rule it adds gets
  its ID from the registry; `docs/weaft-system-report.html` is updated with the other docs ADR-0011 lists.
- **Freeze scope.** At ADR-0011's release gate the ID shape, the categories, the selector
  grammar, `weaft-lint.toml` and every weaft-lint-owned ID freeze (D15). weaft-owned IDs
  follow weaft's 0.x rules until weaft 1.0, with one addition: an ID a weaft release has
  printed is never reused. That ratchet, and IDs persisted in users' `lint:` blocks, start
  with the first weaft release that prints `WL` IDs; accepting this ADR is the sign-off for
  them.
  The `WLP` IDs are reserved, not frozen, until ADR-0013 ships them.
- Amends ADR-0011 Decisions 7 (the placeholder), 11 (file name and selector grammar), 12
  (JSON `rule`/`name`; config notices never escalated by `--strict`), 15 (this settles the
  rule-ID scheme and config name) and the Read-side data paragraph (rules table); ADR-0014
  §1–3 (codes named there); ADR-0015 §2, §4 and its Confirmation (IDs replace names, names
  kept as weaft-only aliases until 1.0, the registry's `configurable` column replaces the
  const in `lint/`, `hard_bytes` inside the scheme and still not configurable, config
  notices fixed at `warn`); ADR-0013 (plugin findings get `WLP` IDs; its write gate and
  filter select category `WLP`).
- Door class: two-way until either of two independent triggers. The first weaft release
  that prints `WL` IDs makes those weaft IDs one-way (never reused, still accepted, and
  persisted in users' `lint:` blocks once that block ships); accepting this ADR is the
  sign-off for that step, so the decider signs a weaft-side commitment here. ADR-0011's
  release gate makes the shape, categories, selector grammar, `weaft-lint.toml` and
  weaft-lint-owned IDs one-way, signed by D15's separate publish approval, whether or not
  weaft has shipped `WL` IDs by then.

### Confirmation

With the weaft migration:

- Registry and resolver tests from 3 pass, including the fixture-table tests with `retired`
  and `redirect` rows, and the corpus test that every emitted rule is owned by the emitting
  tool and `live`.
- A doc test in a crate downstream of `weaft-hosts` that builds a `Rule` literal does not
  compile.
- `weaft lint` on the quickstart prints `WLC003 field-not-represented` for the cursor `tools`
  finding (`examples/quickstart/agents/code-reviewer.md:4`), and no `weaft::lint::` string
  appears in stderr; a skill with a budget on one host and a broken template prints exactly
  one `WLT001` (the dedup branch at `commands/lint.rs:74`).
- `weaft lint` on a fixture with an over-budget skill, a skill in the 80–100% band and a
  duplicate skill gives `WLB001` and `WLX002` as errors under `--strict` and every other
  finding unchanged, matching `escalates`.

With ADR-0015 §4's `lint:` block:

- `rules: {WLC003: off}` silences the quickstart finding; `rules: {tools_not_enforced: off}`
  gives a `WLF004` unknown notice; `rules: {WLB003: off}` is a `WLF001` error;
  `rules: {WLX: off}` leaves `WLX001` and `WLX002` unchanged with one `WLF004` notice;
  `rules: {WLC003: warn, field_not_represented: off}` is a `WLF001` error;
  `rules: {token_budget: off}` silences both budget bands, and adding `WLB002: warn` to it
  is a `WLF001` error; `weaft lint --strict` with only a `WLF004` notice exits 0.

Before ADR-0011's gate, with weaft-lint:

- The full registry is reviewed for category fit; its weaft-lint-owned rows and the shape,
  categories and grammar are committed as D15's compatibility baseline, and weaft-owned rows
  stay under the weaft rules in Freeze scope.
- `weaft-lint.toml` with `WLB = "off"` and `WLB004 = "error"` reports the Codex chain as an
  error and no other budget finding.
- `WLC001` (a weaft ID) in `weaft-lint.toml` exits 2 naming its owner; the resolver tests
  show a retired ID gives a `WLF003` notice; a CLI test with `WLT` (allocated, no
  weaft-lint rules) under `--strict` exits 0 with one `WLF003` notice, and `WL = "off"` does
  not hide it; an unallocated category such as `WLZ` is an unknown rule and exits 2.
- A root with only `.weaft-lint.toml` gives one `WLF003` notice and runs with defaults.
- The GIFs show the new codes and match real output.

## Pros and Cons of the Options

### A. Namespaced category prefix plus number

- Good, because a category selector toggles a family, as Ruff and ShellCheck ranges do.
- Good, because the numeric part survives renames; names can change freely.
- Good, because letters plus fixed-width digits matches Ruff, markdownlint, skilllint and
  pylint.
- Bad, because a rule picks one category for life; a move needs a redirect and changes what
  category selectors cover.
- Bad, because single letters are arbitrary and cap the scheme at 26 categories.
- Bad, because prefix selection is new in the agent-config niche.
- Variant A-m (`WLBUD001`): mnemonic and, with fixed three-letter categories, unambiguous,
  but two characters longer, and three-letter abbreviations stay arbitrary for some
  families.

### A′. A plus kebab names accepted in config

- Good, because config reads without lookup (markdownlint, ailint).
- Bad, because each accepted name becomes a permanent D15 contract, so rewording a rule
  needs a name redirect forever, doubling what freezes.
- Neutral: a code and a name for one rule in the same map is a config error, as for
  redirects in A.

### B. Flat number plus kebab alias

- Good, because the number never encodes a category, so nothing ever has to move.
- Good, because names in config read well.
- Bad, because there is no group toggling from the ID; groups would need a separate tag
  system (markdownlint tags, agnix category booleans).
- Bad, because a name accepted in config doubles what D15 freezes, as in A′.

### B-g. Flat number plus registry groups

- Good, because a rule can sit in several groups (`budget` and `codex`), and regrouping
  never changes an ID.
- Good, because the shape matches markdownlint tags and agnix's category booleans, the
  niche's habit.
- Bad, because the code does not show its family in output, grep or CI logs.
- Bad, because group names become a second frozen vocabulary under D15.
- Bad, because it is not the shape the user chose (category prefix plus number).

### C. Kebab names only

- Good, because config reads without lookup.
- Bad, because the name is the ID, so rewording a rule breaks configs or needs an alias
  forever.
- Bad, because there is no group toggling without a separate group system.

### D. Host-scoped codes

- Good, because agnix users know the layout, and host is visible in the code.
- Bad, because a rule that applies to several hosts (YAML parse, Codex and opencode both
  reading `AGENTS.md`) needs one code per host or a fake "cross" host.
- Bad, because host toggling already exists through `hosts`; the code would duplicate it.
- Bad, because weaft's source-side findings (template, plugin, config) have no host.

### E. Bare category prefixes

- Good, because codes are shorter (`BUD001`) and mnemonic.
- Good, because a category prefix toggles a family, as in A.
- Bad, because unnamespaced letter prefixes are where collisions happen: agnix already holds
  three-letter prefixes (`AGM`, `CDX`, `CUR`, `REF`, `VER`, `XML`) and grows fast.
- Bad, because a user running agnix and weaft-lint together can't tell whose code is whose.

### F. Status quo, extended path codes

- Good, because weaft's existing codes, tests and GIFs need no migration.
- Good, because path-prefix selection (`weaft::budget`) toggles a family, and Clippy users
  know the shape.
- Bad, because the leaf is a rule name, so rewording a rule renames its code; "stable
  forever" then needs a permanent alias table for every rename.
- Bad, because codes are long in config and output, and the niche's tools use letters plus
  digits.

## More Information

- Depends on: [ADR-0011](0011-standalone-weaft-lint-cli.md), [ADR-0014](0014-weaft-lint-capability-codex-shadowing-sourcemap-rules.md), [ADR-0015](0015-claude-readonly-background-lint-suppression-codex-symlinks.md), [ADR-0013](0013-plugin-packages.md).
- Prior art: Ruff selectors and `rule_redirects.rs` (docs.astral.sh/ruff/linter, settings);
  Clippy `deprecated_lints.rs` and lint groups; markdownlint codes, aliases and tags; agnix
  rules reference v0.65.1 and `.agnix.toml`; skilllint 1.23.8 on PyPI.
- Assumptions: the collision check is web search on 2026-12-11 and absence of results is weak
  evidence; skilllint's catalogue is enumerable only at runtime. A later clash is handled by
  docs, not by renaming, once frozen.
- Assumption: the scheme is pre-release, so weaft's codes may change now with a changelog
  entry (weaft 0.x; weaft-lint unreleased).

## Provenance / Links

- **Commit**: 735f614
- **Branch**: claude/weaft-v0-1-spec-pKbqm
- **PR**: none open at record time
- **Decision recorded**: 2026-12-11T04:42:53Z
- **Human sign-off**: drmozg@2026-12-11T04:42:02Z
