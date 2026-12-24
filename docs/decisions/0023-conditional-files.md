---
status: "accepted"
date: 2026-12-14
deciders: drmozg
consulted: gov-program critic panel
informed: weaft maintainers
---

# Conditional files: an explicit `when:` decides presence, and empty renders still ship but draw a warning

<!-- mz-gov:agdr start -->
agdr_id: agdr-0023
timestamp: 2026-12-14T07:20:15Z
agent: gov-artifact-writer
model: gpt-6.2-sol
trigger: user-prompt
status: accepted
human_signoff: drmozg@2026-12-14T11:01:39Z
<!-- mz-gov:agdr end -->

Amended by [ADR-0041](0041-conditional-artifacts.md), which extends `when` to whole Markdown artifacts and hook documents.

## Context and Problem Statement

[ADR-0021](0021-skill-companion-package-files.md) ships every non-included file under `skills/<name>/` as a child file of its skill. [ADR-0025](0025-plugin-level-files.md) ships plugin-root `scripts/`, `shared/`, `references/`, `README.md` and the icon. [ADR-0022](0022-render-markdown-companions.md) renders skill companions ending in `.md`. [ADR-0025](0025-plugin-level-files.md) renders plugin-level Markdown in `shared/` and `references/` and copies the other recognized files as raw bytes. [ADR-0025](0025-plugin-level-files.md) determination 8 hands per-host absence to this ADR, and [ADR-0022](0022-render-markdown-companions.md) determination 3 leaves open whether a companion may carry a `when:` in frontmatter. Today no mechanism exists: whether a file is present is decided by the walker alone (research: research.md, "Code: G10 Conditional files" (a)).

The port needs one. 19 files are wrapped whole in `{% if params.t3 %}…{% endif %}` after their `fragments/h.j2` import: `shared/host-t3.md` and `shared/render-summary.md` in each of 9 plugins, plus mz-orchestrate's `skills/orchestrate/phases/providers.md` (heuristic grep over `/home/drmozg/Work/Petproj/mozg-pipelines-weaft/plugins/`, this run). 18 of the 19 are plugin-level files, so the mechanism has to cover [ADR-0025](0025-plugin-level-files.md)'s files as well as [ADR-0021](0021-skill-companion-package-files.md)'s companions. When `t3=false`, these files render to nothing but would still be emitted (GAPS.md G10). The three file names are mentioned 178 times in 121 files under `plugins/` (grep, this run). Sampled references in `SKILL.md` already sit inside `{% if params.t3 %}` (for example `mz-orchestrate/skills/orchestrate/SKILL.md` l.138-140), but nothing checks every one. The old renderer shipped these files unconditionally. Its tree has them as plain prose with no T3 switch (`claude-mozg-pipelines/plugins/mz-base/shared/host-t3.md`, this run). So the port's `t3=true` build is the parity case, and the default build is a new configuration.

How does an author make a file present for some hosts or parameter values and absent for others (C42)? weaft compiles every host in one run, so a file can be present for one host and absent for another in the same build. The prior art has no precedent for recording that per host (research: research/R2-file-templating-prior-art.md, "Risks and Uncertainties").

## Decision Drivers

- **Honest diagnostics** (acceptance criterion): weaft never drops a file silently. When a file is absent for a host, the reason is in the source or a diagnostic names the file and the host. The per-host record exists only with `--sourcemap` or `weaft preview`; a plain `weaft build` leaves no trace, so "in the source" is the load-bearing half.
- **Determinism** (acceptance criterion): the shipped file set is a pure function of source, host and parameters (`crates/weaft-cli/tests/determinism.rs`).
- **Parity** (priority 1): the port’s `t3=true` build ships the host-eligible subset of the 19 source files with the old renderer’s content.
- **No T3 files in the default build** (a port requirement, not parity): GAPS.md G10 asks for a way to skip these files, and the port README calls `dist/default` the no-T3 build. The old renderer had no such configuration, so this driver is weighed against the do-nothing options below rather than assumed.
- **Matrix as data** (priority 2, ADR-0002): neutral for presence itself, which is an author decision and touches no capability cell. It decides the host-id check below: the registry is the source of valid ids.
- **Intentional empty files** (C43): an author who ships an empty file on purpose gets it.
- **Loud failure over silent wrong output**, within what strict rendering can do. ADR-0007 §5 supplies MiniJinja Strict evaluation. A Strict evaluation error or a final value other than a Boolean fails the build. Conditions can still yield Booleans after consuming undefined values or skipping an operand.
- **Single render stage** (G30): anything that evaluates templates runs in `render`.
- **No new dependency**: minijinja 2.20.0 stays on its current features.

## Considered Options

- **(0) Build no mechanism**, in two forms:
  - **(0-empty)** keep the `{% if params.t3 %}` wrappers. Every host-eligible file from the set ships empty in the default build.
  - **(0-raw)** remove the wrappers. Every host-eligible file from the set ships with its text in both variants, as in the old tree.
- **(a) Explicit `when:` expression** over `host` and `params`, either
  - **(a-fm)** in a frontmatter block at the top of the file, or
  - **(a-side)** in a sidecar manifest: a `files:` map in `plugin.yaml` or `weaft.yaml`, keyed by path.
- **(b) Drop empty renders**: any rendered file whose output is empty or whitespace-only is not emitted. Variant **(b')** drops only when the source had content and the output is empty, and records the omission in the source map without a warning.
- **(c) Both**: `when:` decides presence, and a warning flags a forgotten `when:` (non-empty source, empty render).
- **(d) Conditional file names**, as copier does: the file name holds the condition, for example `{% if params.t3 %}host-t3.md{% endif %}`, and a name that renders empty is skipped.

Also considered, not scored: a T3-only overlay plugin or unit that holds the 19 files (duplicates plugin structure and gives no general answer to C42), and an `omit_file()` global called from the body (the file set would be known only after rendering every body, like (b)).

| Criterion | (0-empty) | (0-raw) | (a) `when:` | (b) drop empty | (c) `when:` + warning | (d) file names |
| --- | --- | --- | --- | --- | --- | --- |
| Port edits | none | remove 19 wrappers | 19 files gain `when: params.t3` | none | as (a) | rename 19 files, update every include of them |
| Default build has no T3 files | no, empty files from the host-eligible set | no, T3 prose from the host-eligible set | yes | yes | yes | yes |
| Intentional empty file (C43) | ships | ships | ships | dropped; (b') ships it | ships, no warning for an empty source | ships |
| Undefined name in a condition (`params.t4`) | strict error | n/a | strict error | strict error, the body's `{% if %}` is strict too | strict error | strict error |
| Literal typo (`host.id == "claud-code"`) | n/a | n/a | silent for comparisons; validated by an evaluated `host_is()` call (det. 3) | silent | same as (a) | silent |
| Forgotten condition or accidental empty body | n/a | n/a | empty file ships silently | file dropped silently, or by (b') recorded | empty file ships, warning names file and host | empty file ships silently |
| Per-host record of absence | none | none | recorded in the source map when requested | inferred from output; a warning per file and host is needed, 38 in the default port build, 57 with Antigravity | as (a) | none by default |
| Raw files (scripts, binaries) | n/a | n/a | (a-fm): no; (a-side): yes | no | as (a) | yes |
| File set known without rendering a body | yes | yes | yes | no | yes | no, names render first |
| One-way surface added | none | none | key, fence, error, sidecar key, `host_is` | none, but a drop rule | (a) plus rule ID and config key | name syntax |
| Prior art | n/a | n/a | copier `_exclude`, chezmoi templated `.chezmoiignore` | chezmoi, among the surveyed tools, only with `empty_` and an ignore list | chezmoi's pairing, warning instead of dropping | copier, cookiecutter (names that render empty) |

## Decision Outcome

Chosen option: **(c), with the condition in frontmatter (a-fm)**. `when:` in a frontmatter block decides whether a rendered file is present. A file whose `when:` is true, or that has no `when:`, is always written, even if it renders empty. A warning flags a file whose source has content but whose render is whitespace-only.

The option comes in three decisions, each argued separately.

**A mechanism at all, over (0).** (0-raw) is the cheapest correct answer for parity: it is the old renderer's behavior, it meets the diagnostics, determinism and intentional-empty requirements, and it needs no new surface. (0-empty) also meets them but ships the host-eligible files empty. Both lose on one requirement only: no T3 files in the default build. That requirement is the port owner's (GAPS.md G10, the port README), [ADR-0025](0025-plugin-level-files.md) determination 8 hands the per-host absence question to this ADR, and C42 asks for the general case. If the human decides that unreferenced T3 prose in non-T3 installs is harmless, (0-raw) is a valid smaller decision and this ADR would shrink to nothing. That is the main thing to confirm at sign-off.

**`when:` over (b) and (d).** Every absence traces to a declared expression in the file's own source, and nothing is inferred from output. (b) needs no port edits, which is its one real advantage. But it infers intent from output. A condition bug or an empty fragment then removes a file on one host with no error. Staying honest forces either silence or a warning on every intended omission in every default build, which drowns real findings. (b') fixes C43 and the warning count by recording omissions, but it still cannot tell a deliberate omission from an accident, and it needs every body rendered before the file set is known. Both (d) and (a-side) cover raw files without reserving a fence in the content. It loses because the file name becomes a second place where templates run, the include targets that [ADR-0021](0021-skill-companion-package-files.md)'s static scan reads would stop matching the names on disk, and the file set would depend on rendering names. Both (d) and the later sidecar route are additive ways to make raw files conditional, when a real raw-file need appears.

**The empty-render warning over (a) alone.** (a) alone also meets both acceptance criteria. The warning is an extra, justified by one case: the port's own pre-migration state, where a forgotten `when:` ships eligible files empty with no diagnostic. It costs a rule ID and lint config key that are one-way at first shipment (ADR-0018), so it can be dropped at sign-off with no change to `when:`. The warning uses the source as its reference: a file whose source is itself empty or whitespace-only is never flagged, so C43 needs no marker.

**(a-fm) over (a-side).** Both are one-way once released: (a-fm) reserves a key in file headers and the leading `---` fence of rendered companions, and (a-side) adds keys to two manifests (flat projects have no `plugin.yaml`) and path keys that go stale on rename. (a-fm) wins because the condition sits where the port's condition already is, the top of the file, and needs no manifest change that would need ADR-0012 item 6 / ADR-0013 §11 sign-off (G32). Its cost is that raw files cannot carry a condition. The port has no raw file that needs one.

**Mistyped conditions.** Strict evaluation and the final Boolean check catch evaluation errors and missing values that reach the result. For host literals, the render environment gets one function, `host_is(id, ...)`. It returns whether the current host is one of the ids and fails the build, listing the known ids, when an argument is not a registered host id (`weaft_hosts::capability::by_id`). A new host is valid the moment it joins the registry, so the check is data, not a second list (ADR-0002). A lexical check for `host.id` literals in the new WL rule was rejected: it would have to parse expression text, and a second rule ID is a second one-way commitment. An "omitted on every host" warning was rejected because it recreates the noise rejected in (b). Document `host_is()` for host selection and declared Boolean parameters for file gates. There is no additional undefined-operand validation.

### Determinations

1. **Presence rule** (C42). For each host and parameter set, every file [ADR-0021](0021-skill-companion-package-files.md) or [ADR-0025](0025-plugin-level-files.md) would ship is decided in this order:
   1. Identified as a literal include target by [ADR-0021](0021-skill-companion-package-files.md) determination 2: source-only, as declared by the reference, independently of which bodies render.
   2. Has a `when:` that evaluates to `false`: **omitted**. It is not rendered and not emitted, and the omission is recorded (determination 6).
   3. Otherwise: emitted. An empty render never removes a file.
2. **Where `when:` lives.** Only files in the renderable classes may carry it. These are emitted `.md` skill companions under [ADR-0022](0022-render-markdown-companions.md) determination 1 and plugin-level `.md` files inside `shared/` and `references/` under [ADR-0025](0025-plugin-level-files.md) determination 10. Plugin-level `scripts/` and `README.md` remain raw.
   - A file has a frontmatter block when it opens with the same `---` fence `parse.rs::split_frontmatter` recognizes, BOM and CRLF included. A file that opens with `---` but has no closing fence has no block and renders as text. This `---`-fenced frontmatter must be a YAML mapping with `when` as its sole accepted key and a YAML string expression as the value when supplied. Any other key, or a block that does not parse, is a parse error naming the file and the key. The block is stripped before rendering, so output starts after the closing fence, as an artifact body does.
   - An empty block (`---\n---\n`) means no condition. It is also the escape for a file whose content must itself begin with a `---` block.
   - The value of `when:` must be a YAML string. A bare YAML boolean (`when: false`) is a parse error that says to write an expression, because a constant gives an author no reason to keep the file. An expression that starts with a quote or contains `: ` or ` #` must be quoted in YAML; `host.id != "codex"` and `params.t3` need no quoting.
   - This amends [ADR-0022](0022-render-markdown-companions.md) determination 3, which treated any leading YAML as ordinary text. Raw files, the icon and `assets/` carry no `when:`.
   - **Release posture.** Companion rendering is new in the release that ships [ADR-0022](0022-render-markdown-companions.md), so no existing project depends on a leading `---` in a companion, and no port or `examples/` companion starts with `---` today (checked this run). This amendment is safe only if it ships in the same release as [ADR-0022](0022-render-markdown-companions.md) or before. If [ADR-0022](0022-render-markdown-companions.md) ships alone, a companion that opens with `---` renders as text there, and this ADR would later turn it into a parse error or a conditional file: a breaking change that then needs a release note and a migration. An older compiler that lacks this ADR renders a `when:` block as visible text at the top of the file and omits nothing, so a project that uses `when:` should require a weaft version that has it.
3. **Expression semantics.**
   - `when:` is a string holding one minijinja expression. It is compiled with `Environment::compile_expression` on the render environment built by `compile.rs::environment`, so `UndefinedBehavior::Strict` applies (ADR-0007 §5). In MiniJinja 2.20.0, direct `params.missing_host` can evaluate to undefined, which the final Boolean check rejects. `host.id in [params.missing_host, "codex"]` consumes the undefined list member and returns false on Claude Code and true on Codex. Tests and filters such as `is defined` and `default` can consume undefined values, and short-circuited operands may never be evaluated. Accept a valid Boolean result under ordinary MiniJinja semantics.
   - **Context: `params` and `host` only.** `host` is the host-wide fields (the flattened part of `HostView` in `compile.rs`) with no `kind` and no `supports`, the same for every file class. `skill`, `project` and `plugin` are not exposed, and a `when:` cannot depend on the artifact. The port needs only `params.t3`; `host` is there for C42's per-host case. Adding a variable later is additive, and removing one is breaking, so the set starts small.
   - `host_is(id, ...)` is registered on the render environment, so it is also callable from bodies. It returns true if the host id is any argument, and fails the build for an id that is not registered, naming the id and listing the known ones.
   - The result must be a boolean. Any other value is an error naming the file, the host and the value type, and suggesting that a parameter used here be declared `type: bool` (an undeclared `--param` arrives as a string, `params.rs`). So `when: params.mode` cannot pass on truthiness.
   - **One evaluation function.** `compile.rs` gains one function, `eval_when`, the only place a `when:` is evaluated. The render stage of `compile_target` (`commands/pipeline.rs`) calls it before each candidate skill companion body at the [ADR-0022](0022-render-markdown-companions.md) entry point and before each candidate plugin-level Markdown body at the [ADR-0025](0025-plugin-level-files.md) entry point. Both use the containing unit’s resolved parameters and the current host. At the plugin-level entry point, resolve the unit’s parameters lazily when it is included, host placement for that file class is enabled, and it has a renderable candidate and a surviving package artifact ([ADR-0025](0025-plugin-level-files.md) determinations 7 and 10). A unit without a surviving artifact has no eligible plugin-level files, so it neither evaluates conditions nor produces omissions for those paths. For placement-disabled plugin-level files, D5’s advisory inventory reads the selected names without parsing or validating file headers or evaluating conditions. A normal template include still follows its loader’s rules. Evaluate each candidate once per host and parameter set. Both entry points are inside the render stage (G30). Nothing else evaluates a `when:`: the collision gate (`gate::check`, called from `finish_target` after compile) reads the omissions that `CompileOutput` carries.
   - When `when:` is false, the body is never rendered, so T3-only template code cannot raise errors on hosts or builds where the file is absent. The same holds for a syntax error in an omitted body: it surfaces only in a build where the file is present. The port CI runs `tools/build.sh` for both configurations and lints both emitted trees with `weaft-lint --emitted <host> <dir>`. Source `weaft lint` uses the manifest defaults. Acceptance fixtures use two manifest defaults when they need to exercise both conditions through source lint.
   - No dependency change: `compile_expression` and `Expression::eval` are in minijinja 2.20.0 without extra features (checked in the registry source this run).
4. **Empty renders ship** (C43). An emitted rendered file is written even when its output is zero bytes or whitespace-only. Raw files eligible for shipping, including zero-byte `__init__.py`, are copied byte-exact as [ADR-0021](0021-skill-companion-package-files.md) requires and are never inspected.
5. **Empty-render warning.**
   - **When it fires:** a rendered file's source, after any frontmatter block, contains non-whitespace, and its output is whitespace-only (`str::trim().is_empty()`). That covers a wrapped file that renders to `"\n"` once M1 keeps the trailing newline.
   - **What it reports:** one warning per file and host, naming the skill or plugin, the file's relative path and the host, and suggesting `when:`. A source that is itself empty or whitespace-only never warns.
   - **Rule and channel:** a new WL rule in the Template category, `WLT003` (`empty-render`; the next free number after `WLT002` in `crates/weaft-hosts/src/rules.rs`, numbers are never reused, ADR-0016), lint-config key `empty_render`. Not escalated by `--strict`, like WLT002. It is raised in `compile_target`, so `build`, `preview` and `weaft lint` all report it. Lint configuration is applied only in `weaft lint` (`commands/lint.rs`, `apply_config_rules`), so that is the only command where the rule can be turned off. `build` and `preview` always print it. `weaft lint` must retain compile-only condition and companion-body failures as WLT001 findings keyed by host and source path, even when core lint already produced an unrelated artifact WLT001. Deduplicate only exact repeats for these files. `weaft tokens` remains artifact-only and does not evaluate presence.
   - The ID and the config key freeze at first shipment (ADR-0018 door class); this ADR reserves them.
6. **Per-host record of omissions.** A `when:`-omitted file is an author decision declared in source. It is not a capability drop, so it draws no warning, the same posture as an artifact left out by `targets.supported` (`commands/pipeline.rs` skips it, and only WLC002 warns, when no host could ever compile it). The omission is still recorded per host, but only when asked for:
   - **Source map** (ADR-0014 §4), with `--sourcemap`: each host's sidecar gains an additive `omitted` array of `{"path", "source_path", "when"}`, sorted by `path`. It describes the current compile, not the installed tree. The production type `weaft_hosts::sourcemap::SourceMap` (`crates/weaft-hosts/src/sourcemap.rs`, built at `commands/build.rs:172`) gains `omitted: Vec<SourceMapOmitted>` with `#[serde(default, skip_serializing_if = "Vec::is_empty")]`, so sidecars of projects that use no `when:` stay byte-identical. Under ADR-0014 §4's additive-key rule the version stays 1. Older production readers ignore the additive key. The public Rust type changes separately: downstream struct literals add `omitted: Vec::new()` when no file is omitted, and exhaustive patterns add `omitted` or `..`. Ship this only on a workspace minor bump per the `weaft-hosts` stability policy and document the migration in the release notes. The planned 0.2 release qualifies if the change lands before it.
   - The frozen strict readers are updated in the same change: `SidecarV1` in `crates/weaft-hosts/tests/sourcemap_v1.rs` with its fixture `fixtures/sourcemap-v1.json`, and the `SourceMap` struct and example in `crates/weaft-cli/tests/sourcemap_tests.rs`. Both are `deny_unknown_fields`.
   - The sidecar is still written only when a host emitted at least one file (`build.rs:171`). A host whose files are all omitted gets no sidecar, and `weaft preview` is where its omissions show.
   - **`weaft preview`** prints `# === <path> (omitted: when <expr> is false) ===` with no body, in path order among the emitted files.
   - **`weaft build`** keeps its `built N file(s)` line unchanged.
7. **Gate, packages, budgets.** An omitted file is not a gate entry, not a member of `package_paths`, not a ZIP member, not budgeted and not in the source map's `files`. The unit-level inclusion check in `compile_target` gates both render entry points. An excluded `--plugin` unit stays in [ADR-0021](0021-skill-companion-package-files.md)’s unrendered collision inventory and does not resolve or evaluate parameters for its conditional files, including plugin-level files. Only included units narrow that inventory based on evaluated conditions.
8. **Included files carry no `when:`.** A reached include whose leading fenced YAML mapping declares `when` raises a render error naming the file and pointing to a caller-side `{% if %}`. Ordinary included text, including fences with other keys and fences that are prose, retains its existing bytes and normal template rendering. Included-only files with a leading YAML `when` key used as prose need migration; call this case out in the release notes. [ADR-0021](0021-skill-companion-package-files.md)’s static literal include scan still uses references from omitted bodies. In the skill-companion source set that D1 scans, a reachable literal edge makes its target source-only even on a host that omits the referring file. D5’s plugin-root candidates remain eligible when included. The declared source edge supplies the reason; only an evaluated false `when:` produces an omission entry. D1’s conditional-include warning applies to inline template guards under its existing rule.
9. **Out of scope.** Artifacts (`SKILL.md`, agents, instructions, commands, hooks) keep `targets.supported` for host gating and get no `when:`. Parameter-gating whole artifacts is not asked for. Raw-file conditions are not covered. Per-host script content is [ADR-0024](0024-per-host-script-variants.md)'s. Lazy inclusion is RFD-0004's and stays open.
10. **Determinism.** `when:` evaluation is pure in source, host and parameters. Files are evaluated in [ADR-0021](0021-skill-companion-package-files.md)'s sorted walk order (M7), and the `omitted` list is sorted by path.

### Amendments to existing records

- **ADR-0007 §5 and §8: extended.** Strict undefined also governs `when:` expressions. Building on the amendments of [ADR-0021](0021-skill-companion-package-files.md) and [ADR-0022](0022-render-markdown-companions.md), an emitted `.md` companion may open with a frontmatter block holding only `when:`. When that block evaluates false the file is omitted, and a reached include may not declare `when:` in its leading YAML mapping. No determination is reversed.
- **ADR-0014 §4 "Format": extended.** The sidecar gains the additive `omitted` key, version 1 kept, following that section's additive-key rule.

### Reversibility

One-way once released. After the first release, any change goes through a superseding ADR:

- **The `when:` key and the frontmatter convention.** Authors will put it in files, and a file's header is theirs. (a-side) would be equally one-way, through two manifests instead of file headers.
- **The reserved leading `---` fence in rendered companions**, and the empty-block escape. A fenced Markdown file that opens with `---` gets a different meaning from this release on.
- **Boolean-only results**, and **the context variable set** (`params`, `host`) and `host_is`. Variables can be added later; removing or narrowing one breaks conditions.
- **The included-file error.** Cheap to relax, expensive to tighten (determination 8).
- **Rule ID `WLT003` and lint-config key `empty_render`** (ADR-0016, ADR-0018): frozen at first shipment.
- **The sidecar `omitted` key and its fields**: additive going in, breaking going out.

Two-way: the order in which files are evaluated, the `weaft preview` header text, the plumbing in `CompileOutput`, `eval_when`'s placement, and the 19 port edits.

The commitment covers one key, one expression and a boolean result. A later drop-empty default would remove previously shipped files and is a breaking change. A superseding mechanism would keep `when:` accepted, with a deprecation warning for at least one minor release, and make raw files conditional through an additive route ((d) or a sidecar).

**Release posture.** D2 and D3 co-land in one PR. D5 can land afterward and must wire this same evaluation contract at its plugin-level entry point. The release checklist blocks the first release with companion rendering until the D3 fixtures pass, and the port migration additionally waits for D5 and its fixtures. [ADR-0021](0021-skill-companion-package-files.md) plans the same for its inventory rule. If D2 reaches users alone, adding `when:` later is a breaking change for any companion that begins with `---`.

### Consequences

- Good, because every absent file traces to an expression in its own source. The source map records each omission per host when `--sourcemap` is on. The file-set difference attributable to these declarations is the set of eligible paths for each host. Their contents also differ in every `{% if params.t3 %}` block and in the `SKILL.md` bodies that reference the T3 files.
- Good, because an evaluation error, a final undefined value or any other non-Boolean result fails the build with the file and host. A host id passed to `host_is()` that does not exist does the same.
- Good, because an intentionally empty file ships with no marker and no warning, and an accidentally empty one draws a warning.
- Good, because the file set of a compiled unit is known before body rendering, so the gate, `package_paths` and budgets see the exact set.
- Bad, because a misspelled host literal, skipped operand or undefined value consumed inside an expression can yield a Boolean without a diagnostic. The file is wrongly present or absent with no error, and a plain `weaft build` leaves no record. `host_is()` covers the first only where authors use it.
- Bad, because the port must edit 19 files: add `---\nwhen: params.t3\n---` above the `fragments/h.j2` import. Each may keep or drop its `{% if params.t3 %}` wrapper, and the output is the same either way. A forced re-import (`tools/port.py --force`) discards the edits, as it discards hand edits today; the empty-render warning is the backstop.
- Bad, because `when:` adds a frontmatter convention to files that otherwise have none. Prose whose content must begin with a `---` block needs a leading empty block.
- Bad, because raw files cannot be made conditional. A host-only script needs a later sidecar or file-name mechanism, or [ADR-0024](0024-per-host-script-variants.md)'s variants.
- Bad, because builds do not clean `--out`. A file omitted in a rebuild into an `--out` that already holds it from an earlier build stays on disk, still gets linted by `weaft-lint --emitted`, and appears in `omitted` but is absent from `files` in the new sidecar. This already happens with renamed artifacts. The port builds each configuration into its own directory. For this migration, run the pre-edit and post-edit builds through the same `tools/build.sh` workflow and publish from fresh output for each build. The port tool must replace or explicitly clean its generated output before reusing the default and T3 destinations. The compiler retains its existing non-cleaning behavior.
- Good, because WLT002 includes conditional source text. Extend [ADR-0022](0022-render-markdown-companions.md) determination 11’s source haystack to plugin-level Markdown rendered by D5 as well. Source lint checks only its declared defaults. The port builds both variants and lints both emitted trees, and source fixtures with different defaults cover render-only errors that emitted lint cannot see.
- Bad, because the empty-render warning cannot be turned off in `weaft build`, only in `weaft lint`. A file meant to render empty from non-empty source, for example a comment-only file, warns on every build.
- Neutral, because a `SKILL.md` reference to an omitted file is not caught by this ADR. The port guards those references with the same `{% if params.t3 %}`. The Confirmation step below catches unguarded ones in the default build. Whether embedded WLX006 (`broken-artifact-path`) also catches them on emitted output is `<unconfirmed: research.md Code G13>`.

### Confirmation

Gathered by research (no build run):

- The 19 whole-file T3 wrappers: grep, this run. Their 178 references in 121 files under `plugins/`: same grep.
- The old renderer shipped the T3 files unconditionally: the old tree, this run.
- No port or example companion starts with a leading `when:` mapping in the inspected sources. Other user sources need the legacy-include case described in determination 8.
- The frontmatter fence rules are those of `parse.rs::split_frontmatter` (l.529).
- The render environment is built in `compile.rs::environment` (l.243) with `UndefinedBehavior::Strict`, and `HostCapabilities` derives `Serialize` (`capability.rs`). `host_is` has no precedent in code and is new.
- minijinja 2.20.0 exposes `compile_expression` without extra features.
- `targets.supported` exclusion is silent (`commands/pipeline.rs`), and WLC002 covers only the never-compiled case (`lint/targets.rs`).
- ADR-0014 §4 allows additive source-map keys within version 1, and `weaft_hosts::sourcemap::SourceMap` has no `deny_unknown_fields`.
- Lint configuration is applied only in `commands/lint.rs` (`apply_config`, `apply_config_rules`).

Checks for implementation, through normal entry points:

- **Port, after the 19 edits:** `weaft build` via `tools/build.sh`. Run after the pre-edit default build in D7’s nonpublishing build path. Set `default_stage` and `t3_stage` to the corresponding candidate roots and assert physical absence after the fresh-output step.
  - For each host derive the expected subset of the 19 authored paths from the pinned source’s effective plugin and skill host eligibility and package-file placement. Use the same expected paths across the pre-edit default, post-edit default and T3 checks. The post-edit default stage contains none of those paths. The T3 stage contains each eligible path with content matching the old tree after host lookups. In particular, `mz-orchestrate`’s `phases/providers.md` is eligible only on Claude. Check Codex and, after [ADR-0026](0026-antigravity-plugin-packages.md), Antigravity for its absence in both variants and from omission records.
  - Search emitted host content with `grep -rn --exclude-dir=.weaft -e 'host-t3\.md' -e 'render-summary\.md' -e 'phases/providers\.md' "$default_stage"`. Expect zero matches (exit 1). A match in emitted host content is an unguarded reference.
  - With `--sourcemap`, the default build’s sidecars list the exact expected paths for each host under `omitted` with `"when": "params.t3"`, and the `t3` build's sidecars have no `omitted` key. Neither build raises the empty-render warning.
- **Port, before the edits:** the default build ships each host-eligible path empty and raises the empty-render warning once per eligible file and host. This is the forgotten-`when:` case.
- **C43 fixture:** a skill with `references/blank.md` (zero bytes), `references/ws.md` (`"\n"`) and `data/__init__.py` (zero bytes). All three ship on hosts that support companions with identical bytes and no diagnostic.
- **Error fixtures:**
  - `when: params.missing_host` fails `weaft build` on the final undefined value and names the file and host. In a separate fixture, quote the expression `host.id in [params.missing_host, "codex"]` as a YAML string. Confirm the file is omitted on Claude Code and emitted on Codex without a diagnostic, with the Claude omission shown by preview or the sidecar. Pin both cases when upgrading MiniJinja. An operand skipped by a false Boolean is a separate control.
  - `when: "'x'"` fails as non-boolean, and the message suggests `type: bool`.
  - `when: false` (a YAML boolean) fails as a parse error that asks for an expression.
  - A frontmatter block with a `name:` key fails as a parse error naming the key.
  - An included phase that declares `when:` fails naming the file. A legacy include with a leading ordinary YAML fence renders as before.
  - `when: host_is("codx")` fails naming `codx` and listing the known ids. `when: host.id == "codx"` builds and omits the file on every eligible host: the known-silent case, pinned so a change to it is deliberate.
- **Not rendered when omitted:** both a companion and a plugin-level `shared/phase.md` file with `when: params.flag` (false) whose body holds `{{ undefined_name }}`. The build succeeds with the file absent. With `flag=true` it fails strict rendering. A compiler that rendered and discarded would fail the first run.
- **Per-host fixture:** a companion and a plugin-level `references/host.md` with `when: host_is("claude-code")`. Each is present under `dist/claude-code`, absent under `dist/codex`, and listed in codex's `omitted` only. `weaft preview --target codex` shows the omitted header.
- **Last file of a plugin:** omit a skill’s only companion and verify the skill, manifest and marketplace entry survive while the ZIP lacks the companion. For a plugin-level positive control, keep a package artifact and set `when:` from a Boolean declared only in that plugin. With true, require the file and ZIP member. With false, require the file and member to be absent, verify the preview omission, and keep the manifest and marketplace entry in both cases. In a separate artifact-less unit, neither Boolean value can create a package per [ADR-0025](0025-plugin-level-files.md) determination 7. Assert no package files, manifest, index entry or members for that plugin in the host ZIP. An empty host archive may still exist.
- **Transitive include fixture:** an emitted companion that is omitted on Codex literally includes a second file. The second file is source-only on both hosts. On Claude the included text appears in the first file, and on Codex only the first file appears in `omitted`.
- **Filtered build:** `build` and `preview` with `--plugin` naming one plugin, where an excluded plugin’s plugin-level `shared/phase.md` has a `when:` over an undefined parameter. The build does not fail, and the excluded unit’s candidate is kept in the unrendered gate inventory. Add a unit case with an invalid override for a Boolean in the excluded plugin and a valid string for the selected unit to prove parameter coercion is lazy. Add a gate fixture with a conflicting entry for an excluded plugin-level destination, verifying the conflict when it is inventoried and its disappearance when the unit is included and its condition evaluates false.
- **Rebuild into the same `--out`:** build the `t3` configuration, then the default into the same directory. Pin that the omitted files remain on disk, are absent from the new sidecar’s `files` and present in `omitted`. Standalone emitted lint still discovers the stale file on disk.
- **Neighboring behavior:**
  - `weaft build --manifest-path examples/support-toolkit` and `examples/quickstart` are byte-identical to before, sidecars included.
  - `targets.supported` exclusion still raises no warning, and WLC002 is unchanged.
  - `weaft lint --manifest-path examples/quickstart` reports no new findings.
- **Lint diagnostics fixture:** one host has a budgeted artifact WLT001, and another hits a conditional file’s undefined expression. Source lint emits both, pinpointing the conditional file’s host and path. Repeat with a strict failure in a rendered companion body.
- **Tests:**
  - `crates/weaft-cli/tests/determinism.rs` gains a fixture with one `when:`-omitted and one `when:`-present companion: two-build identity, sidecar identity, sorted `omitted`.
  - The two strict v1 readers and the committed example sidecar gain `omitted` (det. 6).
  - `compile_tests.rs` snapshots, `package_tests.rs` `install_fixture_dist_golden`, `registry_consistency.rs` and the `plugin_scope.rs` cell tests stay unchanged (no matrix change).
- **Docs and registry:** `crates/weaft-hosts/src/rules.rs` (the `WLT003` row), the `empty_render` entry in `crates/weaft-core/src/lint/config.rs`, `docs/src/rules/wlt003.md`, `docs/src/lint-rules.md`, `docs/src/lint-config.md`, `docs/src/SUMMARY.md` and `CHANGELOG.md`, plus an authoring note for `when:`, `host_is()`, the empty block and the `omitted` key. `WEAFT_LINT_BLESS=1 cargo test -p weaft-lint rules_reference` regenerates the rule reference.

## Pros and Cons of the Options

### (0) Build no mechanism

- Good, because it adds no surface at all, and (0-raw) is the old renderer's behavior exactly.
- Good, because both forms meet determinism, honest diagnostics and C43.
- Bad, because the default build then ships host-eligible files that are empty (0-empty) or hold T3 prose that nothing references (0-raw), which misses the port's requirement of no T3 files in the default build.
- Bad, because it gives no answer to C42 for the next conditional file, and [ADR-0025](0025-plugin-level-files.md) determination 8 expects one.
- (0-empty) Bad, because the default build ships empty files and no diagnostic says why.
- (0-raw) Good, because the port needs 19 wrapper removals and nothing else.

### (a) Explicit `when:` only

- Good, because absence is declared and evaluated before rendering, with MiniJinja Strict evaluation and a Boolean result check.
- Good, because it matches the explicit-list prior art: copier's templated `_exclude` and chezmoi's templated `.chezmoiignore` (research: research/R2-file-templating-prior-art.md, "Key Findings 1", "Key Findings 2").
- Good, because empty files ship, as copier and cookiecutter write them (research: research/R2-file-templating-prior-art.md, "Key Findings 2", "Key Findings 3").
- Bad, because a forgotten `when:` ships an empty file with no diagnostic. That is exactly the port's state before migration.
- Bad, because the port must edit 19 files, and a literal typo in a condition is silent.
- (a-fm) Good, because the condition sits beside the content and no manifest key is added. Bad, because only rendered files can carry it, and it reserves the leading `---` fence of companions.
- (a-side) Good, because it covers raw files and keeps file bytes untouched. Bad, because it needs new keys in both `plugin.yaml` and `weaft.yaml` (one-way, as is (a-fm)'s fence), and because its path keys go stale on rename and need an unmatched-path error.

### (b) Drop empty renders

- Good, because the port builds as authored, with no edits.
- Good, because the existing `{% if %}` wrapper already serves as the condition, for host and parameter alike.
- Good, because (b') answers two earlier objections: dropping only when the source had content keeps C43 without a marker, and recording omissions in the source map needs no warning.
- Bad, because it infers intent from output. A bug that empties a body, such as an empty fragment, removes the file instead of failing, and can do so on one host only. Under (a) the same bug ships an empty file, and under (c) it ships one with a warning.
- Bad, because (b) without the record is silent, and with a warning on every intended omission it raises 38 in the port's default build, 57 with Antigravity.
- Bad, because whether whitespace-only counts as empty is itself a choice. chezmoi's docs say "empty" for files and "whitespace or empty string" for scripts (research: research/R2-file-templating-prior-art.md, "Key Findings 1", UNVERIFIED note). Under M1, a wrapped file renders to `"\n"`.
- Bad, because the file set is known only after rendering every body, so the gate cannot evaluate it for unrendered units.
- Bad, because raw files cannot be conditional either.

### (c) `when:` plus empty-render warning (chosen)

- Good, because it has (a)'s explicitness and strictness, and the warning catches (a)'s silent failure mode.
- Good, because the warning keys on non-empty source and empty output, so C43 needs no marker.
- Good, because it follows chezmoi's pairing of an explicit condition with attention to empty output, but warns instead of dropping, which suits weaft's one-run, all-hosts build.
- Bad, because of (a)'s costs: 19 port edits, and no raw-file conditions with (a-fm).
- Bad, because it adds a rule ID and lint config key (one-way at first shipment, ADR-0018) and a source-map key (additive going in, breaking going out).
- Neutral, because a file meant to render empty from non-empty source warns until the rule is turned off in `weaft lint` config.

### (d) Conditional file names

- Good, because it makes raw files conditional and reserves no fence in file content.
- Good, because the prior art is mature: copier skips a file whose name renders empty, and cookiecutter does the same (research: research/R2-file-templating-prior-art.md, "Key Findings 2", "Key Findings 3").
- Bad, because the file name becomes a second place where templates run, and the file set depends on rendering names before the walk.
- Bad, because [ADR-0021](0021-skill-companion-package-files.md)'s include scan reads literal include targets and would no longer match names on disk, and the gate's path keys would differ from the source names.
- Bad, because the 19 files get names that carry template syntax, and every tool that touches them (git, shell, editors) sees it.
- Bad, because a name that renders empty is skipped without a diagnostic, an absence implied by the declared source filename, with less visibility than the chosen preview and sidecar record.

## More Information

- Claims backed: C42 (the conditional-files choice). C43, the intentionally empty file, moves here from the ledger and is covered by determination 4 and the C43 fixture in Confirmation.
- RFD-0004 (`../rfcs/0004-conditional-phase-file-inclusion.md`) is settled by [ADR-0047](0047-reference-companion-files.md). This ADR does not change how `{% include %}` behaves, and it forbids `when:` on included files rather than giving includes a new meaning.
- The prior art compiles one target per run. weaft's per-host `omitted` record has no surveyed precedent (research: research/R2-file-templating-prior-art.md, "Risks and Uncertainties").

## Links

- Part of: [Design 0001](../design/0001-mozg-pipelines-port-support.md)
- Depends on: [ADR-0021](0021-skill-companion-package-files.md)
- Depends on: [ADR-0022](0022-render-markdown-companions.md)
- Port acceptance requires: [ADR-0025](0025-plugin-level-files.md) to wire the evaluator into plugin-level rendering.
- Amends: ADR-0007 §5 and §8 (`../decisions/0007-skill-directory-layout.md`): extends strict rendering to `when:` and lets emitted companions carry a `when:`-only frontmatter block
- Amends: ADR-0014 §4 (`../decisions/0014-weaft-lint-capability-codex-shadowing-sourcemap-rules.md`): extends the source-map format with an additive `omitted` key
