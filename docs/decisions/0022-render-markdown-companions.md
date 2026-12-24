---
status: "accepted"
date: 2026-12-14
deciders: drmozg
consulted: gov-program critic panel
informed: weaft maintainers
---

# Companion rendering: every `.md` skill companion renders, other companions copy raw

<!-- mz-gov:agdr start -->
agdr_id: agdr-0022
timestamp: 2026-12-14T07:06:22Z
agent: gov-artifact-writer
model: gpt-6.2-sol
trigger: user-prompt
status: accepted
human_signoff: drmozg@2026-12-14T11:01:39Z
<!-- mz-gov:agdr end -->

## Context and Problem Statement

[ADR-0021](0021-skill-companion-package-files.md) makes every file under `skills/<name>/` of a directory skill ship as a child file of its skill, except targets of a literal `{% include %}` found by a static scan of the skill's source. It leaves open whether a companion's bytes are rendered through the template environment or copied raw. It requires only that a raw companion reaches the output byte-exact.

The Mozg pipelines port has 179 skill companions. All 179 are `.md`, and all 179 start with `{%- import "fragments/h.j2" as h -%}`. 107 use `{{ h.* }}` host lookups, 44 branch on `params.t3`, and 2 read `host.*` directly (counted in `/home/drmozg/Work/Petproj/mozg-pipelines-weaft/plugins/*/skills/*/`, this run). No port `SKILL.md` includes them; agents read them at run time by path (research: research.md, "Code: G3 Skill companion files and plugin-level folders" (a)). GAPS.md says they "are templates too (host and T3 conditionals), so they need the same rendering as `SKILL.md`" (GAPS.md l.48, G26). The old Python renderer ran its per-host string transforms over every text-suffixed file it copied (`render_common.py::copy_source_file`, `TEXT_SUFFIXES`) and copied the rest byte-for-byte (research: research.md, "Code: G3" (b)).

Which companion files run through the template environment, and which are copied raw?

## Decision Drivers

- **Parity** (brief priority 1): installed companions must carry per-host, per-parameter content, as the old renderer's output did. Shipping `{%- import "fragments/h.j2" as h -%}` to an agent is wrong output.
- **Matrix as data** (brief priority 2, ADR-0002): host differences inside companions come from `{{ host.* }}` and `params`, not from post-emit patching.
- **Loud failure over silent wrong output**: strict rendering (`UndefinedBehavior::Strict`, ADR-0007 §5) makes a template mistake a build error. A rule that can silently ship unrendered template source works against honest diagnostics.
- **One render contract per file kind**: `SKILL.md`, agents, instructions, commands and included phase files already render without a suffix. A `.md` companion should follow the same rule, so moving a file between "included" and "read at runtime" does not change whether it is a template.
- **Bash safety**: Jinja's `{#` comment opener collides with bash `${#arr[@]}` (G25). Script rendering must not become the default (research: research/R2-file-templating-prior-art.md, "Key Findings 7").
- **Determinism**: byte-identical output across runs and platforms (`crates/weaft-cli/tests/determinism.rs`).
- **No new dependency**: minijinja 2.20.0 is built without `custom_syntax`. Per-file delimiters would need that feature and its `aho-corasick` dependency, which needs approval (research: research/R2-file-templating-prior-art.md, "Executive Summary", "Key Findings 7").

## Considered Options

- **(a) Render every `.md` companion** through the same template environment as `SKILL.md`; copy every other companion raw.
- **(b) Render only companions that opt in by suffix** (`x.md.j2`, emitted as `x.md`); copy the rest raw.
- **(c) Render nothing** (what [ADR-0021](0021-skill-companion-package-files.md) alone would ship); every companion is a raw file.
- **(d) Render every `.md` companion, with a per-file raw opt-out** (cookiecutter's `_copy_without_render`, chezmoi's `.literal`): (a) plus a marker that ships one `.md` file verbatim.

| Criterion | (a) every `.md` | (b) opt-in `.md.j2` | (c) nothing | (d) (a) + raw opt-out |
| --- | --- | --- | --- | --- |
| Port parity without source changes | yes | no: 179 renames (one-time, scriptable) | no: ships Jinja source | yes |
| Same render rule as included files | yes | no: a raw `x.md` renders when included | no | yes, unless opted out |
| Failure mode of an authoring slip | mostly loud: undefined names and unclosed `{#` fail; defined names such as `{{ host.id }}` and closed `{# … #}` pairs render silently | silent (forgotten `.j2` ships raw Jinja) | silent | as (a), plus a wrongly placed marker ships raw Jinja |
| Per-file escape for literal Jinja in prose | wrap the file in `{% raw %}…{% endraw %}`, or escape spans | yes, leave off `.j2` | n/a | yes, the marker |
| Matches prior art | copier "empty suffix" mode limited to Markdown | chezmoi `.tmpl`, copier `.jinja`, yadm `##template` | ruler, rulesync | cookiecutter, chezmoi escape hatches |
| New naming or config rules | none | suffix strip, sibling clash | none | a marker (name or config key) |
| Bash `{#` clash | none (`.md` only) | none | none | none |

## Decision Outcome

Chosen option: **(a) render every `.md` companion, copy every other companion raw.**

(a) is the only option that meets parity with the port as authored. It also keeps one render rule for every prose `.md` weaft reads: `SKILL.md`, agents, instructions and commands already render without a suffix, and so does a companion that `SKILL.md` includes. Under (b), the same `phases/x.md` would render when [ADR-0021](0021-skill-companion-package-files.md) inlines it and ship as raw template source when D1 emits it, depending on host and parameters. (b) also turns its most likely mistake, a forgotten `.j2`, into silently wrong output. (a)'s most likely mistake, literal template syntax in prose, fails the build when it names something undefined or leaves a `{#` unclosed; it renders silently when it names a defined variable such as `{{ host.id }}` or forms a closed `{# … #}` pair, the same class every weaft-rendered `.md` already has. (b)'s real advantage, a per-file way out for prose that documents template syntax, already exists under (a): wrapping a file in `{% raw %}…{% endraw %}` ships it verbatim. The port escapes four literal `{#` spans with `{{ "{#" }}` in `mz-research-pipe/skills/translate/references/placeholder-patterns.md`. (d) adds a marker for the same need; prior art says no mature tool renders everything without an escape hatch, but under (a) `{% raw %}` is that hatch, and a marker would be a second source rule with no port user. (d) stays open as a later, additive change. (c) ships `{%- import ... -%}` lines and unresolved `{{ h.* }}` calls to agents, so parity rules it out (C41).

The mainstream opt-in pattern (research: research/R2-file-templating-prior-art.md, "Trend Analysis") mostly guards against non-prose files and binaries. (a) gets that protection by limiting rendering to `.md` and leaving every other file raw, so scripts never meet the `{#` clash by default.

### Determinations

1. **Which companions render** (C39). A companion renders when its file name ends in `.md`, compared case-sensitively, the same test `parse.rs::markdown_paths` uses (`extension() == Some("md")`). Every other companion, binaries and non-Markdown text included, is copied raw and byte-exact as [ADR-0021](0021-skill-companion-package-files.md) determination 3 requires. This ADR gives no special meaning to a `.j2` suffix: `x.md.j2` and `x.sh.j2` are raw files under this rule. Whether another file class gets a rendering or per-host mechanism is for [ADR-0024](0024-per-host-script-variants.md) (script variants) and [ADR-0023](0023-conditional-files.md) (conditional files).
2. **Render environment.** A rendered companion is rendered only for hosts where it ships ([ADR-0021](0021-skill-companion-package-files.md) determination 5): a host that drops or inlines its skill, or cannot carry companions, does not render it, so a companion cannot fail a build that would not ship it. It is rendered on each such host and parameter set with the same environment and context as its skill's `SKILL.md`: loader root = the skill directory (ADR-0007 §2, §3), the pre-registered `fragments/` table (ADR-0007 §4), `UndefinedBehavior::Strict` (ADR-0007 §5), the `ask` auto-import, and the context variables `skill`, `project`, `host` (the `HostView` scoped to the Skill cell), `params` and, in a plugin unit, `plugin` (`crates/weaft-core/src/compile.rs`, `render_skill`). Each companion is its own template. It does not see variables `SKILL.md` sets with `{% set %}`. The promise is the same compiler-provided context, not identical bytes to an included form: [ADR-0021](0021-skill-companion-package-files.md) never emits a literal include target, so a companion is either inlined or emitted, never both.
3. **The whole file is the template.** A companion is not an artifact (ADR-0007 §1 as amended by [ADR-0021](0021-skill-companion-package-files.md)). Before [ADR-0023](0023-conditional-files.md)’s amendment the whole file would be the template. In the combined release D3 owns the leading header split for renderable candidates and the supported `when:` key.
4. **Includes from companions.** A rendered companion may `{% include %}` other files under the skill directory and `fragments/`, with the same containment checks as `SKILL.md`. [ADR-0021](0021-skill-companion-package-files.md) determination 2 computes the not-emitted set by a static scan of `SKILL.md` and its `.md` companions, transitively, before any render. Includes made by a rendered companion therefore count, and the shipped set needs no fixed-point pass over renders.
5. **Errors.** A render error in a companion fails the build. `WeftError::Render` gains the host id, and its label names host, skill and the companion's skill-relative path (for example `codex: translate/references/placeholder-patterns.md`). As for `SKILL.md` today, a multi-host build stops at the first render error, and hosts already written stay on disk. A rendered companion that is not valid UTF-8 is a read error naming the file. Raw companions are never decoded.
6. **Output bytes.** The file name and relative path are unchanged. The rendered string is the child spec's content. It follows the same trailing-newline rule as `SKILL.md` (M1), and the merge stage treats it as text, like `SKILL.md`. Raw companions keep [ADR-0021](0021-skill-companion-package-files.md)'s byte-exact rule.
7. **Literal template syntax in prose.** An author writes `{% raw %}…{% endraw %}` or an expression such as `{{ "{#" }}`. In minijinja 2.20.0, an unclosed `{#` is a syntax error ("unexpected end of comment", `src/compiler/lexer.rs`), so a stray `{#id}` heading attribute fails loudly. A closed `{# … #}` pair is swallowed silently, as in every Jinja file weaft already renders. A stray `{#` followed anywhere later in the file by `#}` silently drops the text between them. This ADR adds no per-file opt-out; option (d) can be added later as long as its marker is a config entry or a name no file uses today.
8. **Single render stage.** Companion rendering happens in the `render` stage, so templates still run only there (ADR-0001, G30). `compile.rs` gains a companion render entry point beside `render`. Its caller is `commands/pipeline.rs` (build, preview, lint through `compile_target`); [ADR-0021](0021-skill-companion-package-files.md) gives companions no token check, so `commands/tokens.rs` and `lint/budget.rs` are unchanged.
9. **Determinism.** Companions are rendered in [ADR-0021](0021-skill-companion-package-files.md)'s sorted walk order (M7). Each render gets a fresh environment, like `render_skill`, so output does not depend on render order.
10. **Lint evidence.** Embedded lint in `weaft lint` (`crates/weaft-cli/src/commands/lint_embedded.rs`) reads companion text for WLG005 only from `virtual_assets` (`crates/weaft-lint/src/rules/extended_content.rs`, `companion_markdown`), which today holds raw asset source read from disk. Rendered companions enter that evidence with their rendered, per-host text and their own source path ([ADR-0021](0021-skill-companion-package-files.md) determination 9), never their raw Jinja source, so `weaft lint` and `weaft-lint --emitted` see the same bytes. WLG005 results may then differ by host and parameters, because line counts and references are taken after rendering.
11. **Unused parameters.** `lint/unused.rs` adds `.md` companion sources to its haystack, so a parameter used only inside companions is not reported as unused.

### Amendments to existing records

- **ADR-0007 §8: extended**, on top of [ADR-0021](0021-skill-companion-package-files.md)'s amendment. D1 replaces "inert unless `{% include %}`d" with "emitted unless included". This ADR adds that an emitted `.md` companion renders in its skill's environment, and every other emitted companion is copied raw.
- **ADR-0007 §2-§5: extended in scope.** The per-skill loader root, the `fragments/` table and strict rendering now also apply to rendered companions. No determination is reversed.
- **ADR-0007 §14: unchanged** for `SKILL.md`. Companions never reach a backend ([ADR-0021](0021-skill-companion-package-files.md) determination 3).

### Consequences

- Good, because the port's 179 companions ship with host and T3 content resolved per build, with no source change.
- Good, because a `.md` file means the same thing everywhere weaft reads it: a template rendered under strict rules, whether it is `SKILL.md`, an included phase file or an emitted companion.
- Good, because authoring slips fail the build and name the file. No forgotten suffix can ship raw template source.
- Good, because scripts and other non-Markdown files are never rendered by default, so G25's bash clash does not arise here.
- Bad, because prose that documents Jinja, Handlebars or GitHub Actions `${{ }}` needs `{% raw %}` blocks, around the whole file or each span.
- Bad, because prose that names a defined variable, such as `{{ host.id }}`, renders silently instead of failing.
- Bad, because existing projects whose companion `.md` files contain literal `{{`, `{%` or `{#` start failing strict rendering on upgrade. The release notes say so; no example in this repo is affected.
- Bad, because `.md` files under `assets/` are still copied raw, at paths beside rendered companions, so `.md` does not mean "template" inside `assets/`. That is ADR-0013 §4's raw asset contract, unchanged here.
- Bad, because a closed `{# … #}` pair in prose silently disappears from the output.
- Bad, because non-Markdown text companions (`.yaml`, `.json`, `.py`) cannot carry host or parameter content under this ADR. The port has none under `skills/` today. Any such need goes through [ADR-0023](0023-conditional-files.md) or [ADR-0024](0024-per-host-script-variants.md).
- Bad, because this is cheap to loosen and expensive to tighten. Adding an opt-out later changes no output. Moving to opt-in `.md.j2` or to raw copying would make authors rename files and undo `{% raw %}` and `{{ "{#" }}` escapes, which would then ship as literal text. weaft 0.1.0 shipped in May 2026 and companion rendering is new in the next release, so the lock-in starts there; reversing the default needs a superseding ADR, a breaking minor release and a migration note. It commits weaft beyond the agent-config compilers surveyed: ruler and rulesync copy companions unchanged (research: research/R2-file-templating-prior-art.md, "Key Findings 6").
- Bad, because companions with an upper-case `.MD`, `.markdown` or `.mdx` suffix ship raw. The port has none.

### Confirmation

Gathered by research (no build run): all 179 port companions are `.md` and contain Jinja, and one escapes `{#` with `{{ "{#" }}` (grep, this run). minijinja 2.20.0 reports an unclosed comment as a syntax error (`lexer.rs` "unexpected end of comment"). `custom_syntax` is not enabled (`Cargo.toml`). The skill render environment and context are as described in `compile.rs::render_skill` / `environment`.

Checks for implementation, through normal entry points:

- `weaft build` on the port (`tools/build.sh`, default and `--param t3=true`): for each host and parameter set, the companion inventory and each rendered companion's content match the old renderer's installed tree, with intentional differences listed; file presence for empty renders is [ADR-0023](0023-conditional-files.md)'s check. No emitted companion contains `{%`, `{{` or `fragments/h.j2` except where the source writes them as escaped literals. T3-only content, such as mz-orchestrate's `phases/providers.md`, appears only in the `t3=true` build, with the empty-render case handled by [ADR-0023](0023-conditional-files.md). Codex and claude-code copies of the same companion differ where `h.*` lookups differ.
- `weaft build --manifest-path examples/support-toolkit`: `triage-ticket` output is byte-identical to before (its only companion is included, so nothing new is rendered or emitted). This is the neighboring-behavior check.
- Fixture skill with `references/a.md` using `{{ host.id }}` and `{{ params.x }}`, `data/b.yaml` containing `{{ host.id }}`, and `scripts/c.sh` containing `${#arr[@]}`: `a.md` renders per host, while `b.yaml` and `c.sh` are byte-identical to source on every host.
- Error cases on the same fixture: a `.md` companion with an undefined `{{ nope }}` fails `weaft build` with an error naming `<skill>/references/<file>.md` and the host. One with an unclosed `{#id}` fails with a syntax error naming the file.
- Exact output: a fixture companion with `{% raw %}{{ x }}{% endraw %}`, a `{{ "{#" }}` escape and a closed `{# note #}` renders to `{{ x }}`, `{#` and nothing respectively.
- Lint parity: a fixture companion with a phase over WLG005's length limit produces the same WLG005 check in `weaft lint` and `weaft-lint --emitted`. Embedded lint points at the authored companion. Standalone lint on the tree without a sidecar points at the emitted companion.
- `crates/weaft-cli/tests/determinism.rs`: the [ADR-0021](0021-skill-companion-package-files.md) companion fixture includes one rendered and one raw companion and keeps two-build identity and no absolute paths.
- `compile_tests.rs` snapshots, `package_tests.rs` `install_fixture_dist_golden`, `registry_consistency.rs` and the `plugin_scope.rs` cell tests: unchanged unless a fixture gains companions (no matrix change).

## Pros and Cons of the Options

### (a) Render every `.md` companion, copy others raw (chosen)

- Good, because the port builds as authored: every companion already imports `fragments/h.j2` and uses `.md`.
- Good, because the rule matches how weaft treats every other prose `.md`, and an included file and an emitted file render the same.
- Good, because mistakes are loud under strict rendering.
- Good, because it needs no new naming rules: no suffix strip, no rule for `x.md` beside `x.md.j2`.
- Neutral, because it is copier's "render everything" mode limited to Markdown. The research finds Markdown has little `{#` clash in practice (research: research/R2-file-templating-prior-art.md, "Trend Analysis").
- Bad, because there is no per-file escape. Literal template syntax needs `{% raw %}`.
- Bad, because a closed `{# … #}` in prose is silently dropped.
- Bad, because it covers only `.md`. Rendering every text suffix, as the old renderer's string transforms did, would reach bash and hit G25, so that is left to [ADR-0024](0024-per-host-script-variants.md).

### (b) Opt-in suffix `x.md.j2`

- Good, because it is the dominant pattern in file generators (chezmoi `.tmpl`, copier `.jinja`, yadm `##template`) (research: research/R2-file-templating-prior-art.md, "Key Findings 1", "2", "5").
- Good, because an unsuffixed `.md` is copied verbatim, which is safe for prose that documents template syntax.
- Good, because the same suffix could extend to non-Markdown files, a route [ADR-0024](0024-per-host-script-variants.md) weighs for scripts.
- Bad, because the port must rename 179 files and keep their `SKILL.md` path references pointing at the stripped names.
- Bad, because a forgotten `.j2` ships raw `{{ h.ask }}` text to agents without any error. Catching it would need a new lint rule.
- Bad, because an unsuffixed `phases/x.md` renders when [ADR-0021](0021-skill-companion-package-files.md) inlines it and ships raw when D1 emits it, so one file has two meanings across hosts and parameters.
- Bad, because it needs new rules: suffix stripping, and what to do when `x.md` and `x.md.j2` both exist (copier lets the suffixed file win) (research: research/R2-file-templating-prior-art.md, "Key Findings 2").
- Bad, because `.j2` already appears on files weaft renders whatever their name (`fragments/footer.md.j2` in `examples/quickstart`, `fragments/h.j2` in the port). Giving the suffix meaning only for companions would add a second convention.

### (c) Render nothing

- Good, because it is the simplest rule and matches ruler and rulesync (research: research/R2-file-templating-prior-art.md, "Key Findings 6").
- Good, because raw bytes are trivially deterministic and never hit a template error.
- Bad, because every port companion would ship `{%- import "fragments/h.j2" as h -%}` and unresolved `{{ h.* }}` calls, which breaks parity (C41, G26).
- Bad, because host differences inside companions would need post-emit patching, the lowest ADR-0002 tier and the `_replace_required` pattern the program rejects for scripts.

## More Information

- Claims backed: C39 (the companion-rendering choice), C41 (parity rules out (c)).
- RFD-0004 (`../rfcs/0004-conditional-phase-file-inclusion.md`) is settled by [ADR-0047](0047-reference-companion-files.md). This ADR does not change how `{% include %}` behaves.
- Amended by [ADR-0047](0047-reference-companion-files.md): `read_companion` can render a companion on a host where it doesn't ship, and WLT002 counts parameters in a skill's companions as used when the skill calls it.
- Siblings not decided here: conditional presence and empty renders ([ADR-0023](0023-conditional-files.md)), per-host script variants and any `.j2` rendering for non-Markdown files ([ADR-0024](0024-per-host-script-variants.md)).

## Links

- Part of: [Design 0001](../design/0001-mozg-pipelines-port-support.md)
- Depends on: [ADR-0021](0021-skill-companion-package-files.md)
- Ships with: [ADR-0023](0023-conditional-files.md) (empty T3-only companions must not ship in the default build)
- Extended by: [ADR-0025](0025-plugin-level-files.md) for renderable plugin-root locations, with scripts and the plugin README kept raw.
- Amends: ADR-0007 §8 (`../decisions/0007-skill-directory-layout.md`): extends D1's amendment, so emitted `.md` companions render in the skill's environment and other companions copy raw
- Amends: ADR-0007 §2-§5 (`../decisions/0007-skill-directory-layout.md`): extends the loader root, `fragments/` table and strict rendering to rendered companions
