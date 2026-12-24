---
status: "accepted"
date: 2026-12-14
deciders: drmozg
consulted: gov-program critic panel
informed: weaft maintainers
---

# Per-host script variants: `##host` override files, no script templating

<!-- mz-gov:agdr start -->
agdr_id: agdr-0024
timestamp: 2026-12-14T06:01:38Z
agent: gov-artifact-writer
model: gpt-6.2-sol
trigger: user-prompt
status: accepted
human_signoff: drmozg@2026-12-14T11:01:39Z
<!-- mz-gov:agdr end -->

## Context and Problem Statement

[ADR-0021](0021-skill-companion-package-files.md) ships every non-included file under `skills/<name>/` as a child file of its skill. [ADR-0025](0025-plugin-level-files.md) ships the plugin-root folders `scripts/`, `shared/` and `references/` to the package root. [ADR-0022](0022-render-markdown-companions.md) renders every `.md` file among them and copies every other file raw and byte-exact. That leaves no way for a raw file, a shell script in particular, to differ by host. D2 hands that question to this ADR: "Whether another file class gets a rendering or per-host mechanism is for [ADR-0024](0024-per-host-script-variants.md)."

The parity baseline needs that. The old Python renderers changed hook scripts per host in two ways (research: research.md, "Code: G4 Per-host script variants" (b)):

- **Whole-file replacement.** `mz-memory/scripts/journal-capture.sh` is swapped for an embedded string on Codex (`_CODEX_USER_PROMPT_JOURNAL`, `rendering.py`) and on Antigravity (`_ANTIGRAVITY_PRE_INVOCATION_JOURNAL`, `antigravity_rendering.py`).
- **Required-pattern patching.** On Antigravity, `_adapt_script` patches eight scripts through `_replace_required`, which fails the build when a pattern is missing: `memory-inject.sh`, `memory-prompt-inject.sh`, `memory-capture.sh`, `vault-context.sh`, `frontmatter-normalize.sh`, `handoff-session.sh`, `handoff-facts.sh` and `lib/handoff.sh` (the last by plain `replace`). On Codex, `handoff-facts.sh`, `lib/handoff.sh` and `frontmatter-normalize.sh` are patched by plain `str.replace` (read in `claude-mozg-pipelines/src/mozg_pipelines/`, this run).

The Antigravity patches are more than an output rename. They swap Claude's `hookSpecificOutput.additionalContext` envelope for `injectSteps` (C58), which Antigravity requires because it does not read Claude's envelope (research: research.md, "Api: Antigravity" Key Findings 2). They also change how input is read: `HOOK_CWD` from `.cwd // .workspacePaths[0]`, the `invocationNum == 0` gate for `PreInvocation`, `.lastUserInput`, and `.toolCall.args.Path`. Successful hook commands are required to exit zero and write a JSON object. The pinned renderer adapts successful response branches, but the no-vault `vault-context.sh` and ineligible-path `frontmatter-normalize.sh` branches exit zero with empty stdout. For those successful no-op branches, emit `{}` in the Antigravity variants. SessionStart has optional `injectSteps`, and PostToolUse specifies `{}` to preserve the tool result. Existing failures keep their error behavior. Record the two changes as protocol corrections in the parity inventory. ([Build plugins](https://antigravity.google/docs/build-plugins/), [Hooks](https://antigravity.google/docs/hooks/))

On top of these per-script changes, both renderers ran a blanket token swap over every text file they copied, scripts included (`_COMMON_CODEX_TRANSFORMS`, `_COMMON_ANTIGRAVITY_TRANSFORMS`): `${CLAUDE_PLUGIN_ROOT}` → `${PLUGIN_ROOT}`, `CLAUDE.md` → `AGENTS.md` and others. The Antigravity table also rewrote `.claude/agent-memory` → `.mz/agent-memory` (`antigravity_rendering.py:40`). In the port, 18 non-Markdown files under plugin `scripts/` hold such tokens (grep, this run):

- 16 hold `${CLAUDE_PLUGIN_ROOT}`: `mz-handoff/scripts/{handoff-facts,handoff-session,handoff-stop}.sh` and `lib/handoff.sh`; `mz-knowledge/scripts/frontmatter-normalize.sh`; and in `mz-memory/scripts/`, `journal-capture.sh`, `lessons-curate.sh`, `lessons-promote.sh`, `memory-capture.sh`, `memory-compress.sh`, `memory-inject.sh`, `memory-note.sh`, `memory-prompt-inject.sh` and `lib/{common,curator,lessons}.sh`.
- `CLAUDE.md` appears in `mz-gov/scripts/gov-history.py:70`, `mz-workspace/scripts/workspace_inventory.py:294` and a comment in `mz-memory/scripts/lib/curator.sh:117`.
- `.claude/agent-memory` appears once, in `mz-memory/scripts/memory-capture.sh:19`. On Antigravity the old renderer moved it to `.mz/agent-memory`, which changes where the script writes.
- `AskUserQuestion` appears in `journal-capture.sh` (replaced whole on Codex and Antigravity) and in a comment in `lib/common.sh:208`.

The old renderer rewrote hook commands too: on Antigravity the leading `${CLAUDE_PLUGIN_ROOT}/` became `./` (`antigravity_rendering.py:131`, `:698`), and every patched Antigravity script added `export PLUGIN_ROOT="${PLUGIN_ROOT:-$(pwd)}"`. `handoff-stop.sh` (the `Stop` hook) was not patched beyond the token swap, so on Antigravity it read `${PLUGIN_ROOT}` with nothing in the script setting it.

How does one source ship a script whose content differs per host, including Antigravity's `injectSteps` output, how should variant files be named, and how does an unvaried script find its plugin root once the token swap is gone?

## Decision Drivers

- **Parity** (brief priority 1): installed hook scripts on Codex and Antigravity behave like the old renderers' output. That means 4 per-host scripts on Codex and 9 on Antigravity, across mz-memory, mz-knowledge and mz-handoff.
- **Matrix and data first** (brief priority 2, ADR-0002 `../decisions/0002-field-mapping-escape-hatch-tiers.md`): host differences are data the compiler selects, not string surgery in code. A post-emit hook is the last tier and needs proof that data cannot express the change.
- **Bash safety**: Jinja's `{#` opens a comment, so `${#arr[@]}` breaks under strict rendering (G25, C33). 7 of the 9 scripts that need Antigravity changes contain `{#`, `{{` or `{%` (grep, this run). minijinja 2.20.0 can change delimiters only with the non-default `custom_syntax` feature, which pulls in `aho-corasick` and needs dependency approval (research: research/R2-file-templating-prior-art.md, "Key Findings 7").
- **Stable destination names**: hook commands name script paths (`"${CLAUDE_PLUGIN_ROOT}"/scripts/journal-capture.sh` in `mz-memory/hooks/hooks.json`). A per-host script must land at the same path, so [ADR-0027](0027-structured-hooks.md)'s hook cells need no per-script knowledge.
- **Determinism and one output channel**: variants flow through [ADR-0021](0021-skill-companion-package-files.md)'s child specs and [ADR-0025](0025-plugin-level-files.md)'s package-level files, so they inherit sorted walks (M7), the path-rule mode (D1 determination 7), the sourcemap, ZIP inventory and the collision gate.
- **Honest diagnostics**: a naming mistake must not silently ship the wrong bytes.
- **No silent re-meaning of existing names**: the naming rule is one-way once shipped (G32), so it should not change what names authors already use, and adding a host to the registry later should not either.

## Considered Options

Two choices are made here: the mechanism ((a) to (f)), then, for (a), the naming scheme, which is the one-way part.

### Mechanism

- **(a) Per-host override files.** `x.sh` is the default. A host-marked sibling replaces it on that host and ships under the name `x.sh`.
- **(b) Opt-in template rendering for raw files.** `x.sh.j2` renders through the template environment with `host` and `params` and ships as `x.sh`.
- **(c) Both (a) and (b).**
- **(d) Post-emit patching.** Per-host find/replace rules with a required-match guard, either in compiler code (the old `_replace_required`) or as data in `plugin.yaml`. Rejected in the proposal (C91).
- **(e) No compiler mechanism.** Every script adapts at run time: it detects the host and emits the matching shape, in the style of a runtime normalizer such as polyhook (research: research/R3-hook-translation-prior-art.md, "Key Findings 7"). Variant (e2) has weaft supply the host marker: the hook command prefix that [ADR-0027](0027-structured-hooks.md) already rewrites carries `WEAFT_HOST=<id>` (or a mode argument), and one script per hook holds every host's branch.
- **(f) Status quo: the port keeps a Python post-patch step** after `weaft build`, applying the old `_adapt_script` chain to weaft's output.

| Criterion | (a) override files | (b) `.sh.j2` | (c) both | (d) post-emit patch | (e) runtime-adaptive | (f) port-side patch |
| --- | --- | --- | --- | --- | --- | --- |
| Port parity (13 per-host scripts) | yes, 13 variant files | yes, after escaping 7 scripts | yes | yes, matches old renderer | only if host detection is reliable `<unconfirmed>` | yes, it is the old code |
| Bash `{#` clash | none (raw) | yes: `{% raw %}` or new dependency | for the `.j2` half | none | none | none |
| Destination name unchanged | yes | yes (suffix strip) | yes | yes | yes | yes |
| ADR-0002 placement | source data selected by host id | render stage, no matrix change | both | post-emit tier, the last resort | outside compiler | outside compiler |
| Duplication / drift | whole-file copies with port CI coverage | one source | per file | patterns drift loudly (guard) | one source | patterns drift loudly (guard) |
| One output channel (sourcemap, ZIP inventory, gate, mode) | yes, through D1/D5 entries | yes | yes | yes | yes | no: patched bytes bypass all four |
| Failure mode of a slip | wrong variant name: build error (see naming) | forgotten `{% raw %}` → strict error or swallowed text | both | pattern miss → build error | wrong shape at run time, fails open | pattern miss → port build error |

(e2) is the strongest form of (e): the marker gap that sinks plain (e) is closed by weaft. It still loses. A skill-invoked script gets no hook command and so no marker. Every script would carry every host's branch, so one wrong marker or an unverified shell form in Antigravity's `command` string (no source says Antigravity runs the string through a shell) fails open at run time, not at build time. And it ties each script's behavior to D6's per-host command cells, which D6 deliberately keeps ignorant of scripts (determination 9 there). It also leaves the Antigravity `injectSteps` and input-field differences inside one file per script, where a variant file keeps each host's script readable on its own.

(f) is the do-nothing option. It keeps the old renderer alive, and its output skips the sourcemap, the ZIP inventory, the collision gate and the mode rule that [ADR-0021](0021-skill-companion-package-files.md) and [ADR-0025](0025-plugin-level-files.md) give every other shipped file. That fails the "determinism and one output channel" driver and the parity-first program goal of producing the parity packages from the same compiler.

### Naming scheme for (a)

The naming rule is a one-way source contract (G32), so it is scored on its own.

- **(a1) Dot segment.** `x.codex.sh`: a host id as the dot-separated segment before the final extension.
- **(a2) `##` separator.** `x##codex.sh`: `##` plus a host id, placed before the final extension. This is yadm's alternate separator (`file##os.Linux`, `##default`; research: research/R2-file-templating-prior-art.md, "Key Findings 5"), placed before the extension so editors, shebang tooling and extension-based rules still see `.sh`.
- **(a3) Overlay directories.** `hosts/codex/scripts/x.sh` mirrors the source path under a per-host directory, at the skill or plugin root.
- **(a4) Declared variants.** `plugin.yaml` (or the project manifest) maps a destination to per-host source files, for example `variants: {scripts/x.sh: {codex: scripts/x-codex.sh}}`.

| Criterion | (a1) dot segment | (a2) `##host` | (a3) overlay directories | (a4) declared in `plugin.yaml` |
| --- | --- | --- | --- | --- |
| Collision with ordinary names | yes: `data.codex.json`, `bin/tool.codex` (needs a one-dot rule), `scripts/codex.sh` (needs a carve-out), dotfiles named like host ids | none: `##` is in no existing name (find over the weft repo, the port's `plugins/`, `mozg-video-plugins`, `mozg-godot-plugins` and `mozg-ai-relay`, this run) | reserves a directory name per scope | none |
| Typo (`antigravty`) | not a host id, so an ordinary file ships to every host; a near-miss check could only warn | unknown id after `##` is a build error | unknown directory under `hosts/` can be an error | undeclared file ships as itself; a wrong path in the map is an error |
| Registry grows (new host id) | silently re-means names such as `foo.<newid>.json` in downstream sources | only turns a former error into a valid name | adds a directory name | none |
| One-way surface | host ids reserved as segments in every raw name | one marker, `##`, reserved in raw names | one directory name per scope | a new `plugin.yaml` key, and another one for project-scope companions (G32) |
| Authoring | variant sits next to its base | variant sits next to its base | variant is far from its base; edits touch two trees | map and files drift apart; the files still need a rule to stay out of the default walk |
| Unusual to read | no | somewhat (`#` is a glob character in an interactive zsh with `extended_glob`) | no | no |

(a4) does not remove the need for a naming rule. The variant files sit in the same folders as ordinary files and would ship under their own names, so something must keep them out of the default walk, whether a name or an exclude list. It also needs a declaration site for project-scope skills, which have no `plugin.yaml`.

## Decision Outcome

Chosen option: **(a) per-host override files**, named with **(a2) the `##host` marker**, and with byte-exact raw files. Scripts that differ only in `${CLAUDE_PLUGIN_ROOT}`-style tokens get no compiler mechanism. Each entry script finds and exports its own plugin root, and a script gets a variant only where its behavior differs.

(a) meets parity with opaque raw scripts, stable destination names and a single output channel. It requires neither a post-emit transformation tier nor a raw template contract. The per-host bytes are ordinary source files that the compiler picks by host id. That is the data-first end of ADR-0002's ordering, and it uses the host id set the matrix already holds. (b) would put Jinja over the exact scripts that need variants, and 7 of those 9 contain Jinja-significant sequences, so it fails the bash-safety driver unless every one is wrapped in `{% raw %}` or the `custom_syntax` dependency is approved. (c) adds (b)'s surface and its naming rules (suffix stripping, `x.sh` beside `x.sh.j2`) for a need no current source has. It can still be added later. (d) is the post-emit tier, and data, in the form of per-host files, already covers the need, so ADR-0002's justification gate rejects it (C91). Its one real strength, a loud failure when the base script drifts, comes at the cost of patch strings that encode the base's exact bytes. (e) and (e2) need little from weaft, but they cannot reach parity without the run-time risks above, and Antigravity's input fields (`invocationNum`, `workspacePaths`, `toolCall.args`) and always-JSON stdout rule differ from Claude's at every hook. (f) leaves the old renderer running outside the output channel.

**Naming.** (a2) wins on the merits that matter for a one-way rule. The dot segment (a1) reserves every host id in every raw file name, so `data.codex.json` changes meaning, a `bin/tool.codex` extension needs a special case, `scripts/codex.sh` (the port's `mz-orchestrate/scripts/codex.sh`) needs a carve-out, a typo ships silently, and every future host id re-means somebody's file. (a2) has none of those: the marker is unambiguous, so a typo is an error, and a new host id never changes an existing name. It also drops the two warnings (a1) needed for `.md` files and near-misses. It uses yadm's separator; the one departure is that the marker goes before the extension. (a3) and (a4) were rejected above: (a3) puts a variant far from its base, and (a4) adds a one-way key and still needs a naming or exclude rule. The price of (a2) is that `##` looks odd and needs quoting in an interactive zsh with `extended_glob`. That cost is paid by authors and hits no installed file, because the destination name carries no marker.

**Drift.** Whole-file copies can diverge when their base changes. The port maintainer owns a recurring CI check against a reviewed inventory of required `(plugin, host, destination)` overrides. Seed it from the 4 Codex and 9 Antigravity cases in the pinned baseline and keep it as the keys of the existing hunk allowlist. For each key, require the variant source and compare it with its base outside the approved hunks. The check fails on an unlisted difference. A fixture changes shared behavior in the base alone and proves CI fails, then applies that edit to the variant and proves it passes. Deleting an expected variant while leaving its base intact also fails the check and names the missing override. Changes to the expected inventory and its allowed hunks go through the same review. Factoring short host-specific libraries reduces the allowlist. The old-renderer comparison is a separate migration check. Weaft adds no generic drift rule.

C59 follows: Antigravity's `injectSteps` output is a script-variant concern, not a hook-cell rewrite. [ADR-0027](0027-structured-hooks.md)'s hook cells shape `hooks.json`: events, matchers, handler fields and the command path. Nothing in a cell can change what a script prints. Getting there from a cell would need a weaft-generated wrapper that translates stdout, which is new executable content that weaft writes itself (ADR-0013 §12, `../decisions/0013-plugin-packages.md`; G33). A stdout-only wrapper would still miss the input-side changes listed in Context.

### Determinations

1. **Variant name** (C44). In a raw file's own name (not its directory), the first `##` starts a variant marker. The host id immediately follows it. For an emitted name with an extension, put the marker immediately before the final extension (`x.tar##codex.gz` → `x.tar.gz`). For an extensionless emitted name, put it at the end (`tool##codex` → `tool`). After removing the marker, recover the canonical source name from the destination and host id. A different spelling, such as `x##codex.tar.gz`, is an error. It must be a host id from the registry: `claude-code`, `cursor`, `agents-md`, `opencode`, `codex`, `antigravity` or `pi` (`crates/weaft-hosts/src/capability.rs`, `by_id`/`all`). Removing `##<id>` gives the file's **destination name**: `scripts/x##codex.sh` → `scripts/x.sh`, `scripts/lib/handoff##antigravity.sh` → `scripts/lib/handoff.sh`, `bin/tool##codex` → `bin/tool`. Names without `##` are ordinary files, whatever their dots say: `scripts/codex.sh`, `data.codex.json` and `bin/tool.codex` ship unchanged on every host. The reserved set is the registry's, read as data with no new matrix field. Adding a host never changes an existing name, because a file with `##<newid>` was a build error before the host existed (determination 4).
2. **Selection.** For each host and destination, use its variant if present, otherwise the plain source if present. A variant with no plain sibling is host-only. Emit one warning per variant family and supported host when selection leaves the destination absent, naming the path and host. This makes missing fallbacks visible even where host hook lint cannot validate commands. WLX006 can check eligible Markdown references under its existing contract. WLH002 currently runs for Claude Code and Cursor only. For Codex and Antigravity, verify the installed package’s hook destinations and invoke the registered hooks in the port check below. Authors must gate references to host-only scripts with the D2 host context or [ADR-0027](0027-structured-hooks.md)’s host-specific hook declarations. Validate every in-scope source name before host selection can discard it. Run destination-claim checks on the host's complete inventory as described below.
3. **Where variants apply.** Classify the file using its stripped destination name before selection. The marker applies to raw files in the classes [ADR-0021](0021-skill-companion-package-files.md) and [ADR-0025](0025-plugin-level-files.md) ship: skill companions that are not `.md`, and files under the plugin-level `scripts/`, `shared/` and `references/`. Dot-files and dot-directories are skipped before any marker is read ([ADR-0021](0021-skill-companion-package-files.md) determination 6). It does not apply to:
   - A stripped `.md` destination is a build error in any variant-enabled location. In renderable paths, including `phases/x##codex.md`, name the file and suggest using `{{ host.id }}` in its body. This keeps include and emitted bytes in agreement under [ADR-0022](0022-render-markdown-companions.md). In a raw path such as `scripts/x##codex.md`, name the rejected file without suggesting template syntax.
   - `SKILL.md`, artifact files in kind folders, `plugin.yaml`, `hooks/hooks.json` ([ADR-0027](0027-structured-hooks.md)), `README.md` (`.md`) and the plugin icon ([ADR-0025](0025-plugin-level-files.md) determination 1 keeps its fixed `icon.<ext>` rule). A `##` in these names is left alone.
   - Root `assets/` copies (ADR-0017). They keep their current rule, and a selected variant that lands on an asset's destination is a collision (determination 5).
4. **Malformed names are errors.** One new error rule names the plugin or skill and the file, and covers: a host id that is not in the registry, listing the registry ids (the typo case: `x##antigravty.sh`); an empty host id (`x##.sh`); an empty stem (`##codex.sh`); a second `##` in the name (`x##codex##pi.sh`); a `##` in a directory name (`tools##codex/run.sh`); a noncanonical marker position, duplicate claims for the same host and destination, and a stripped `.md` destination (including raw `scripts/x##codex.md`) or nested `SKILL.md` destination (determination 3 and [ADR-0021](0021-skill-companion-package-files.md) determination 1). If D1’s static scan marks a source as include-only, a variant family may not claim its logical path or include a member used as a literal target. Fail with both paths and ask the author to use a separate include path. Ordinary unvaried include targets follow D1. Source-local grammar, reserved-name and include-family checks cover the selected plugin set, across all authored host suffixes in that set. Unfiltered commands apply them to every plugin. With `--plugin`, build, preview and lint do not report source-local errors from excluded plugins. In the full destination collision inventory, keep excluded units' valid, attributable destination claims; a malformed name from an excluded unit has no variant claim. Preserve ordinary entries and the existing full-inventory checks for genuine collisions, including collisions with a selected valid variant. Each host checks its own destinations. The selector returns a typed error carrying the source path and reason, which the CLI reports with the dedicated WL rule, plugin and host (determination 8). There is no near-miss heuristic on ordinary names: `##` is the only marker, so a mistake in it is already an error, and a mistake outside it is an ordinary file name. Any later diagnostic about file names is a warning only.
5. **Contracts inherited from siblings.** These are reused from [ADR-0021](0021-skill-companion-package-files.md), not re-derived. Variants reach the compiler as the same CLI-side byte entries, with the destination path as the entry path and the variant's source path beside it.
   - **Bytes.** Raw and byte-exact ([ADR-0021](0021-skill-companion-package-files.md) determination 3, [ADR-0022](0022-render-markdown-companions.md) determination 1): no UTF-8 conversion, no merge-stage CRLF normalization, so a binary variant or a CRLF variant passes through unchanged. No variant is rendered.
   - **Mode.** [ADR-0021](0021-skill-companion-package-files.md) determination 7, computed on the **destination** path: `scripts/x##antigravity.sh` ships as `scripts/x.sh` at 0755. Base and variant always get the same mode, in directory builds and in ZIPs.
   - **Collisions in every scope.** [ADR-0021](0021-skill-companion-package-files.md) determination 8 runs on destination paths before any file is written. A selected variant that lands on another companion, an asset or a compiled file is a build error naming both sources, and the host writes nothing. This covers the flat build, where the collision gate does not run (`finish_target` calls `gate::check` only `if out.is_collection`, `crates/weaft-cli/src/commands/pipeline.rs:385`), and the legacy asset copy can no longer overwrite a selected variant.
   - **Stale output.** [ADR-0021](0021-skill-companion-package-files.md) determination 11: `build` does not delete files it did not write. A variant that is removed, renamed, or restricted to another host leaves the earlier file in a reused `--out`, while the new sourcemap omits it. File-presence guarantees hold for a fresh output directory, and `build` output is not a source of truth for what a host ships.
   - **Lint evidence.** [ADR-0021](0021-skill-companion-package-files.md) determination 9: embedded lint runs per host (`hosts: BTreeSet::from([host])`, `crates/weaft-lint/src/embedded.rs:55-68`) and reads `virtual_assets`. The evidence for a host is built from that host's selected entries under their destination names, so no host sees another host's variants and no per-host name appears twice. Evidence built from the pre-selection inventory is a defect.
   - **Package accounting.** The selected inventory after [ADR-0023](0023-conditional-files.md) supplies output paths and ZIP members. [ADR-0025](0025-plugin-level-files.md) determination 7 still requires an artifact before generating a package, manifest or marketplace entry.
   - **Sourcemap** ([ADR-0021](0021-skill-companion-package-files.md) determination 10): the entry for a destination names the variant's source path, so a reader can tell which file shipped on which host.
   - Sorted walk order and no absolute paths (M7). Selection is a pure function of the sorted path list and the host id, so output stays byte-identical (`crates/weaft-cli/tests/determinism.rs`).
   - Where a host cannot carry the file class at all, the existing warnings apply: [ADR-0021](0021-skill-companion-package-files.md) determination 5 for companions, and [ADR-0025](0025-plugin-level-files.md) determination 5 for plugin-level files. A variant does not add a second warning.
6. **Token-only differences get no compiler mechanism, and each port entry script that needs the plugin root locates it.** weaft does not rewrite `${CLAUDE_PLUGIN_ROOT}`, `CLAUDE.md` or any other token inside raw files. That is consistent with D2's raw-copy rule, with minor decision M2 (no pre-render substitution layer), and with rejecting (d). Dropping the swap strands scripts on Antigravity unless the port changes, so this ADR also fixes how the root is found.
   - **What each host provides.** Codex sets `CLAUDE_PLUGIN_ROOT` and `CLAUDE_PLUGIN_DATA` for plugin hooks "for compatibility with existing plugin hooks", next to `PLUGIN_ROOT` (research: research/R3-hook-translation-prior-art.md, "Key Findings 5"; research.md, "Api: Codex" 4). Antigravity runs hook commands with cwd at the plugin root, and [ADR-0027](0027-structured-hooks.md) rewrites the command prefix to `./` (research: research.md, "Api: Antigravity" Key Findings 2). Whether Antigravity exports `PLUGIN_ROOT` to hook processes is `<unconfirmed: research.md "Api: Antigravity" 1>`; the docs say so only for MCP. Skill-invoked scripts get no plugin-root variable on any host through the Bash tool (research: research.md, "Api: Claude Code" 4.2).
   - **The rule (port source change).** Each entry script that reads the plugin root or starts another script that needs it opens with a self-locating form and exports both names:
     ```bash
     PLUGIN_ROOT=$(CDPATH= cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd)
     export PLUGIN_ROOT CLAUDE_PLUGIN_ROOT="$PLUGIN_ROOT"
     ```
     The `/..` is correct because every entry script sits directly in `scripts/`. Files under `scripts/lib/` are sourced, never started, so they take the root from their caller and carry no snippet. The `export` makes the root reach children: `memory-capture.sh` starts `memory-compress.sh` and `lessons-curate.sh` with `nohup` and output to `/dev/null` (`memory-capture.sh:122`, `:127`), and a child that failed to find its root would fail without a trace. The Antigravity memory-capture variant also exports `CLAUDE_PROJECT_DIR` from the validated workspace path it derives from the hook payload, so these children write under the same project via `lib/common.sh`.
   - **Port impact, by script.** Gets the snippet (not self-locating today): `mz-handoff/scripts/handoff-session.sh`, `handoff-stop.sh`; `mz-knowledge/scripts/frontmatter-normalize.sh`; `mz-memory/scripts/journal-capture.sh`, `lessons-curate.sh`, `memory-capture.sh`, `memory-compress.sh`, `memory-inject.sh`, `memory-prompt-inject.sh`. Already self-locating but not exporting, so they gain `export` (their children, if any, need it): `handoff-facts.sh`, `lessons-promote.sh`, `memory-note.sh`. Take the root from the caller: `mz-handoff/scripts/lib/handoff.sh` and `mz-memory/scripts/lib/{common,curator,lessons}.sh`. `vault-context.sh` and the Python scripts read no root token. With the snippet in the base file, variants no longer carry their own root export: the old patches' `export PLUGIN_ROOT="${PLUGIN_ROOT:-$(pwd)}"` lines go away, and a variant differs from its base only in input and output handling.
   - **Why this and not the alternatives.** (1) *Weaft sets the root in the hook command* (`CLAUDE_PLUGIN_ROOT=$PWD ./scripts/x.sh`): it assumes Antigravity runs the command through a shell, which is unverified, does nothing for skill-invoked scripts, and writes more executable text than D6's prefix rewrite does. (2) *A variant for each stranded script and library*: three more whole-file copies for the entry scripts and three more for the libraries, all differing in one line, which is the drift cost above for no behavior change. (3) *Restore the token swap*: rejected above. The self-locating form needs no host contract, works unchanged on Claude Code, Codex and Antigravity and for skill-invoked runs, and keeps weaft out of script contents, which is the matrix-as-data priority.
   - **`handoff-stop.sh` on Antigravity.** The old renderer dropped mz-handoff’s `Stop` handler on Antigravity (GAPS.md G1). Parity requires that handler to be absent while [ADR-0027](0027-structured-hooks.md) and [ADR-0026](0026-antigravity-plugin-packages.md) preserve that disposition. If those decisions enable the handler, its script must pass the event-specific Antigravity response and side-effect checks before registration.
   - **`.claude/agent-memory`.** `memory-capture##antigravity.sh` carries the old path change, `AGENT_MEMORY_DIR="${PROJECT_DIR}/.mz/agent-memory"` (base line 19). It is behavior, not a token, so it lives in the variant and is not normalized in the parity check.
   - **`CLAUDE.md` in scripts.** The blanket swap was harmful there. It rewrote `"CLAUDE.md"` in `gov-history.py`'s marker set into a second `"AGENTS.md"`, and `workspace_inventory.py`'s `claude_path = workspace_file(root, Path("CLAUDE.md"))` into a second read of `AGENTS.md`. Both scripts already handle both names, so shipping them unchanged keeps installed behavior correct. Parity targets installed behavior, not the old bytes (C94's reasoning).
   - Where a script's behavior really differs by host, the author writes a variant (determination 1). Small host-specific libraries (`scripts/lib/emit##antigravity.sh`) keep variants short. That is an authoring pattern, not a rule.
7. **Interaction with conditional files ([ADR-0023](0023-conditional-files.md)).** Variant selection runs first and gives at most one source per destination per host. Whatever presence mechanism [ADR-0023](0023-conditional-files.md) chooses then applies to the selected file as it would to any other file. Variants are keyed on host only. Presence that depends on `params` (for example `t3`), or on a host-and-param combination, is [ADR-0023](0023-conditional-files.md)'s mechanism. A raw file whose **content** differs by param has no mechanism under this ADR. No old-renderer script adaptation was param-dependent (`_adapt_script` branches on host and path only). If [ADR-0023](0023-conditional-files.md) includes drop-on-empty-render, it never sees raw variants, because they are not rendered.
8. **Diagnostics.** Register the malformed-name error and missing-fallback warning in `crates/weaft-hosts/src/rules.rs`, assign their WL IDs at implementation and regenerate `RULES_REFERENCE`. Wire typed variant and destination failures through the CLI callers of `compile_target` and `compile_zip_target`. Directory build collects the failure for the affected host before writing its tree or sidecar. It still publishes later clean hosts and returns failure overall. A source-local error in a selected unit found for every eligible host can fail every such host. A distinct destination collision can fail just one host. ZIP build leaves the failing target's archive alone, and preview prints the error before any body. This covers both flat and collection scope. `lint.rs::dry_run` reports the typed error independently of the WLT001 deduplication state and continues across targets. Publish the missing-fallback warning in ordinary target diagnostics. Existing collision and downstream lint rules retain their scopes.

### Consequences

- Good, because the port's 13 per-host hook scripts become plain source files: `journal-capture##codex.sh`, `journal-capture##antigravity.sh`, `handoff##codex.sh`, `memory-inject##antigravity.sh` and so on. Installed Codex and Antigravity packages carry the old renderers' behavior with no patch code in weaft.
- Good, because no bash file is ever rendered, so G25's `{#` clash cannot occur and no dependency feature is added.
- Good, because destination names are fixed. [ADR-0027](0027-structured-hooks.md)'s hook cells rewrite only the command prefix (for example `./` on Antigravity) and need no per-script table.
- Good, because the sourcemap shows which source shipped on which host. The old patch chain was visible only in Python code.
- Good, because the marker is unambiguous: a typo is a build error, no ordinary file name changes meaning, and adding a host to the registry changes no existing name.
- Good, because every entry script finds its own root, so scripts no longer depend on a host variable, and the same file runs on Claude Code, Codex and Antigravity and from a skill.
- Bad, because a variant is a whole-file copy. A fix to `memory-inject.sh` must be repeated in `memory-inject##antigravity.sh`, and the recurring port CI check fails if the base and variant differ outside an approved host-specific hunk.
- Bad, because `##` becomes a reserved marker in raw file names under skill directories and plugin-level folders. A file whose name already contains `##` would change meaning or fail. The check over the weft repo, the port's `plugins/`, `mozg-video-plugins`, `mozg-godot-plugins` and `mozg-ai-relay` found none (find, this run, excluding `.git`, `target`, `node_modules` and `.mz/worktrees`); other users' sources are not checked. The filename surface is one-way once shipped. The release note shows how to find and rename existing literal `##` entries in the covered classes.
- Bad, because the port must change before its Antigravity build works: nine entry scripts gain the self-locating snippet, three already-self-locating scripts gain `export`, and the 13 variant files are added. Without the snippet the stranded scripts fail to find their libraries on Antigravity.
- Bad, because raw files cannot vary by param in content (determination 7). A later need for that would reopen (b).
- Bad, because `##` needs quoting in an interactive zsh with `extended_glob`, and it is an unfamiliar convention outside yadm users.
- Neutral, because a source whose raw file names contain no `##` produces identical output, including names such as `scripts/codex.sh` and `data.codex.json`. A name with `##` in the covered classes is now either a variant or a build error, never a silent change.

### Affected code and tests

- `weaft-core`: a pure selection function, `(sorted relative paths, host id, registry host ids) → [(destination, source)] or a name error`, called from [ADR-0021](0021-skill-companion-package-files.md)'s companion walk and [ADR-0025](0025-plugin-level-files.md)'s plugin-file walk. The diagnostic goes in `lint/` with a rule entry in `crates/weaft-hosts/src/rules.rs`, and `RULES_REFERENCE` is regenerated.
- `crates/weaft-cli/src/commands/{pipeline,build,package}.rs`: the destination path feeds the CLI-side byte entries of [ADR-0021](0021-skill-companion-package-files.md) determination 3, the collision check of determination 8 (in every scope, including the flat path of `finish_target`), ZIP members and the mode rule. The sourcemap records the source path.
- `crates/weaft-cli/src/commands/lint_embedded.rs` (asset evidence built from `compiled.assets`, `executable: None`, ~l.92-103) and `crates/weaft-lint/src/embedded.rs:68` (`virtual_assets: Some(input.assets)`): the evidence per host holds the selected entries under destination names, with the mode from [ADR-0021](0021-skill-companion-package-files.md) determination 9.
- `crates/weaft-lint/src/discovery.rs`: unchanged. Standalone lint sees only emitted destination names.
- Authoring docs and release notes describe the reserved `##` marker, the canonical position and the migration for any existing names. The port maintainer owns the CI drift check and preserves the variant and root changes when rerunning `tools/port.py`. A forced import replaces the scripts directory, so the migration check must cover a fresh import followed by those edits.
- Pinning tests: `registry_consistency.rs` and the `plugin_scope.rs` cell tests are unaffected (no matrix change). `compile_tests.rs` snapshots and `package_tests.rs` `install_fixture_dist_golden` are unchanged unless a fixture gains variants. `crates/weaft-cli/tests/determinism.rs` gains a variant fixture (see Confirmation).

### Reversibility

- **The naming rule is one-way once a release ships packages or project-scope companions.** Authors will name files `x##codex.sh` and rely on the replacement. Changing the marker later would silently ship the old file under its own name or break builds. After the first such release, any change goes through a superseding ADR and ADR-0013 §12's shape-change process. Adding a host id needs no notice, since a file using it was an error before. Removing or renaming a host id, or extending marker support to another source class, requires the corresponding §12 migration for affected sources.
- **Selection code and determination 6 are two-way while unreleased.** The selection function is compiler implementation. The root rule is a port source convention, and a later compiler token rewrite would be a §12 shape change after release.
- **Release posture.** Plugin packages have not shipped in a release (the 0.1.0 changelog has none; packaging is in `[Unreleased]`), and ADR-0020 makes the 0.2.0 line the first registry release. The plan is to ship both packages and project-scope companions with D1 in the 0.2.0 line. Add the D4 fixtures and release-note entry to the first tag checklist for these features, before treating the source convention as stable. D4 depends on [ADR-0021](0021-skill-companion-package-files.md), [ADR-0022](0022-render-markdown-companions.md) and [ADR-0025](0025-plugin-level-files.md) and lands in the same release, before the first tag that ships packages, so ADR-0013 §12's notice does not apply. Rollback before that tag is reverting the change. For first shipment, rollback uses the pinned old renderer and matching source. When a prior capable weaft release exists, use it with matching source, rebuild into clean output, then bump the plugin version and reinstall per ADR-0013 §12. Source bundles retain the authored names; check the extracted bundle with its paired runtime compiler per ADR-0017. If a release ships packages before D4 lands, D4 becomes a §12 shape change and ships with its notice.
- **The new rule ID becomes public** once released, as any WL rule does.

### Amendments to existing records

- **ADR-0007 §8 (`../decisions/0007-skill-directory-layout.md`): extended**, on top of [ADR-0021](0021-skill-companion-package-files.md) and [ADR-0022](0022-render-markdown-companions.md). A raw companion whose name carries a `##<host>` marker ships only on that host, under the stripped name, and replaces a plain sibling there. No determination of ADR-0007 is reversed.
- ADR-0002 is **not** amended. This ADR applies its tier order: per-host files are source data, so no `FieldTransformSet` or `post_emit` hook is added.

### Confirmation

Gathered by research and code reading (no build run): the old renderers' per-host script handling (`rendering.py` `_adapt_script`, `_adapt_handoff_facts`, `_adapt_frontmatter_hook`; `antigravity_rendering.py` `_adapt_script`, `_replace_required` and its callers, the transform table at `:37-45` and the command prefix rewrite at `:131`, `:698`). The port's script inventory, Jinja-significant sequences, token occurrences and root-reading scripts (grep over `mozg-pipelines-weaft/plugins/*/scripts` and the three `hooks.json` files). Codex's `CLAUDE_PLUGIN_ROOT` compatibility (research: research/R3-hook-translation-prior-art.md, "Key Findings 5"). Antigravity's `injectSteps` and stdout contract (research: research.md, "Api: Antigravity" 2), The pinned adapter matches the Claude envelope as input and replaces it with `injectSteps` in the adapted cases (`antigravity_rendering.py:806–809, 850–852, 888–890, 939–940`). Its PostToolUse adaptation emits `{}` (`904–910`). The confirmation still captures executed output and effects per event. The flat-build gate (`pipeline.rs:385`) and the per-host embedded lint context (`embedded.rs:55-68`).

Checks for implementation, through normal entry points:

- Fixture plugin with `scripts/a.sh`, `scripts/a##codex.sh`, `scripts/only##antigravity.sh`, `scripts/b.sh` containing `${#arr[@]}`, `scripts/codex.sh`, `scripts/data.codex.json`, `scripts/bin/tool.codex`, `scripts/crlf##codex.sh` with CRLF line endings, and a skill with companions `tools/c##codex.py` and `tools/d##codex.png` (non-UTF-8 bytes). `weaft build`:
  - claude-code has `scripts/a.sh` equal to `a.sh`, no `only.sh`, and no `tools/c.py`.
  - codex has `scripts/a.sh` equal to `a##codex.sh`, `tools/c.py` equal to `c##codex.py`, `tools/d.png` and `scripts/crlf.sh` byte-identical to their sources (CRLF kept).
  - antigravity (with [ADR-0026](0026-antigravity-plugin-packages.md)) has `scripts/a.sh` equal to `a.sh` and `scripts/only.sh`.
  - `b.sh`, `scripts/codex.sh`, `scripts/data.codex.json` and `scripts/bin/tool.codex` are byte-identical to source, under their own names, on every host.
  - On Unix, `stat` shows 0755 on every `scripts/*`, and the ZIP external attributes (read with an independent ZIP reader) match.
  - The sourcemap entry for codex `scripts/a.sh` names `scripts/a##codex.sh`.
- Error cases, each its own build, each naming the file: `scripts/x##antigravty.sh` (unknown host id, listing the registry ids), `scripts/x##codex##pi.sh`, `scripts/##codex.sh`, `scripts/x##.sh`, `tools##codex/run.sh`, and `references/r##codex.md` (a `.md` marker, pointing at `{{ host.id }}`).
- Name and include fixtures: reject alternate spellings for the same destination, a stripped `SKILL.md` or Markdown destination, and an include-only path mixed with a raw variant family. Check that an ordinary include still renders.
- Diagnostic fixtures: one lint run shows both a budgeted artifact WLT001 and a separate typed variant WL error with its host and path. A single-target Codex build rejects a malformed Antigravity spelling in a selected unit before selection. Place the same name only in an excluded plugin: unfiltered build, preview and lint report it; filtered commands succeed on the selected plugin where no collision exists. In a distinct filtered fixture a valid selected variant collides with an attributable excluded entry in the full destination inventory and fails. Pre-existing output, sidecar and ZIP stay untouched on the failing host in flat and collection scope, and preview prints no target body.
- Collision and scope: a variant whose stripped destination equals a root asset's destination fails in a project-scope (flat) build and in a collection, for directory and ZIP output, and the failing host's pre-existing output and sidecar are byte-identical after the failed build. In a multi-host collection, make the first host fail on a host-specific destination collision and verify the later clean host publishes its package, index if supported and requested sidecar. The command exits with failure overall.
- Stale output: build with `scripts/only##codex.sh`, delete it, rebuild into the same `--out`: the old file remains and the sidecar omits it, as [ADR-0021](0021-skill-companion-package-files.md) determination 11 states; a build into a fresh directory has neither.
- Dangling references: a `.md` that links `scripts/only.sh` (variant-only for codex) raises WLX006 in `weaft lint` for the other hosts and is clean when host-gated by `{{ host.id }}`. A hook command naming it gets the WLH002 missing-script finding on Claude Code and Cursor where the fixture can carry the relevant command and output. Assert the missing-fallback compiler warning on compiled hosts that can carry the class. On Codex and Antigravity assert that each declared hook resolves to an executable in the installed package, and that the missing-path fixture fails that verification.
- Package presence: assert that a support-only plugin with a host-marked file gets no manifest, index entry or ZIP member for the plugin on either matching or nonmatching hosts. Verify the counterpart with a surviving artifact.
- Embedded lint: for the codex host, evidence holds `scripts/a.sh` with the content of `a##codex.sh` and the planned mode, and no entry named `a##codex.sh`.
- `crates/weaft-cli/tests/determinism.rs`: the fixture above, with two-build byte identity, sourcemap identity and no absolute paths.
- Port migration: generate the old Claude Code, Codex and Antigravity package baselines from the clean upstream v0.84.0 checkout at `8f47844e8a2a459ddc1941a0ab7610e1bb2d9d8a`, the port’s declared version. Verify before comparing that the import uses the same revision. Build new packages into fresh directories with `tools/build.sh`. A file-and-line allowlist covers adding or updating the documented root setup, removing the old Antigravity fallback export, exporting the workspace for memory children, root variable spelling, the `CLAUDE.md`/ `AGENTS.md` corrections in determination 6 and the named `AskUserQuestion` comment. Keep all other differences visible. In particular the Antigravity memory path must match the baseline.
- Installed-package check: first assert the expected event, matcher and command registrations with intentional moves and drops recorded. A missing-registration fixture must fail. Exercise each expected Codex and Antigravity hook with an event-specific fixture, compare expected stdout fields and effects with the pinned baseline, and list any protocol correction separately. Verify both injected content and its target event, normalized fields, and capture output under the fixture workspace. Run no-vault SessionStart for `vault-context` and an ineligible-path PostToolUse for `frontmatter-normalize` through otherwise matching registered commands. Capture the pinned scripts' empty stdout. Require the candidate commands to exit zero and produce exactly one JSON object equal to `{}`, with no injected context or tool-result change and no workspace writes. Compare successful positive responses and effects separately from these two protocol corrections. Assert that Antigravity drops mz-handoff’s `Stop` handler while that disposition holds. Invoke `handoff-facts.sh` through the installed path with both plugin-root aliases unset. Exercise Claude Code entry scripts that gained root initialization with the same behavioral checks.
- Host checks, still to run: an Antigravity CLI session with the mz-memory package shows `injectSteps` content from `memory-inject.sh` at `SessionStart`, and `agy plugin validate --strict` passes. A Codex hook that uses `"${CLAUDE_PLUGIN_ROOT}"` in an unvaried script runs. Whether Antigravity exports `PLUGIN_ROOT` to hooks is `<unconfirmed: research.md "Api: Antigravity" 1>`; with determination 6, nothing depends on it.
- Neighboring behavior: `weaft build --manifest-path examples/plugin-collection` and `examples/support-toolkit` are byte-identical to before, since neither has a `##` name.

## Pros and Cons of the Options

### (a) Per-host override files (chosen)

- Good, because variants are raw, so bash never meets Jinja (G25).
- Good, because per-host content is source data picked by host id, the first tier of ADR-0002's ordering.
- Good, because destination names stay fixed for hook commands and skill references.
- Good, because it has direct prior art in yadm alternates and copier's sibling override (research: research/R2-file-templating-prior-art.md, "Key Findings 2", "Key Findings 5").
- Good, because with the `##` marker no ordinary name changes meaning and a typo is a build error.
- Bad, because whole-file copies drift silently from their base.
- Bad, because it reserves the `##` marker in raw names, a one-way source-naming rule.
- Bad, because it varies by host only, not by param.

### (b) Opt-in `.j2` rendering for raw files

- Good, because one source holds every host's content, so there is no drift.
- Good, because it can vary by param as well as host.
- Good, because the opt-in suffix is the mainstream pattern in file generators (chezmoi `.tmpl`, copier `.jinja`) (research: research/R2-file-templating-prior-art.md, "Trend Analysis").
- Bad, because 7 of the 9 scripts that need Antigravity changes contain `{#`, `{{` or `{%`. Each needs `{% raw %}` regions around everything except the host branches, or the `custom_syntax` feature, which is a new dependency.
- Bad, because a missed escape either fails the strict build or silently swallows text between `{#` and a later `#}`.
- Bad, because it adds suffix-strip rules and a `x.sh` beside `x.sh.j2` rule, and gives `.j2` a meaning for raw files that D2 deliberately did not give it.

### (c) Both

- Good, because authors pick per file: whole-file variants for bash, templating for small text deltas.
- Bad, because it carries every naming rule of (a) and (b), plus their interaction (`x##codex.sh.j2`?).
- Bad, because no current source needs the `.j2` half. Under (a) a raw `x.sh.j2` ships as itself, so adding (b) later changes output only for files that already end in `.j2`.

### (d) Post-emit patching (rejected)

- Good, because it matches the old renderer exactly, and a required-match guard fails loudly when the base drifts.
- Bad, because it is ADR-0002's last tier, and per-host files already express the change as data (C91).
- Bad, because patch strings encode the base's exact bytes: a whitespace edit breaks the build, and multi-line patches are hard to review.
- Bad, because as data it needs a new `plugin.yaml` key, which is one-way (G32). As code it puts port-specific script knowledge into weaft.

### (e) No compiler mechanism, runtime-adaptive scripts

- Good, because weaft needs no change and the source stays one file per script.
- Good, because it is the right answer for token-only differences, through Codex's compatibility variables and self-locating roots (determination 6).
- Bad, because it cannot reach parity alone. Antigravity's input fields and always-JSON stdout differ at every hook, and no documented environment marker identifies the host.
- Bad, because a wrong guess fails open on both Codex and Antigravity (research: research.md, "Api: Codex" 4, "Api: Antigravity" 2). Mistakes are silent at run time instead of visible at build time.
- Bad, as (e2) with a `WEAFT_HOST` marker in the hook command: skill-invoked scripts get no marker, every script carries every host's branch, and the marker relies on an unverified shell form in Antigravity's `command` string.

### (f) Port-side Python post-patch (rejected)

- Good, because nothing changes in weaft.
- Good, because it retains the upstream source shape and allows the existing patch guards to catch drift.
- Bad, because patched bytes bypass the sourcemap, ZIP inventory, collision gate and mode rule.

### Naming schemes for (a)

- (a1) dot segment: Good, because it is the most familiar shape and sits next to its base. Bad, because it reserves host ids in every raw name, needs a one-dot rule and a dotfile rule, ships typos silently, and re-means names whenever a host is added.
- (a2) `##host` (chosen): Good, because it is unambiguous, typos are errors, and adding a host changes no existing name. Bad, because it is unusual and needs quoting in an interactive zsh with `extended_glob`.
- (a3) overlay directories: Good, because no file name is reserved. Bad, because a variant is far from its base and a directory name is reserved per scope.
- (a4) declared in `plugin.yaml`: Good, because nothing is reserved in file names. Bad, because it adds a one-way key, needs a second site for project-scope companions, and still needs a rule to keep variant files out of the default walk.

## More Information

- Claims backed: C44 (the per-host script-variant choice), C45 (G25 argues against `.j2` as the only route for bash), C59 (`injectSteps` output is a script-variant concern, not a hook-cell rewrite), C91 (post-emit string-replace patching rejected while per-host files suffice).
- Siblings not decided here: conditional presence ([ADR-0023](0023-conditional-files.md)), hook cells and command-path rewrite ([ADR-0027](0027-structured-hooks.md)), per-package event moves that drive the Codex `journal-capture` replacement ([ADR-0028](0028-hook-routes-and-release-publication.md)), and the Antigravity package that makes Antigravity variants ship at all ([ADR-0026](0026-antigravity-plugin-packages.md)).
- RFD-0004 (`../rfcs/0004-conditional-phase-file-inclusion.md`) is settled by [ADR-0047](0047-reference-companion-files.md). This ADR does not touch `{% include %}`.

## Links

- Part of: [Design 0001](../design/0001-mozg-pipelines-port-support.md)
- Depends on: [ADR-0021](0021-skill-companion-package-files.md)
- Depends on: [ADR-0022](0022-render-markdown-companions.md)
- Depends on: [ADR-0025](0025-plugin-level-files.md)
- Amends: ADR-0007 §8 (`../decisions/0007-skill-directory-layout.md`): extends the companion contract with host-named raw variants
