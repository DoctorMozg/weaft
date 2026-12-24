---
status: "accepted"
date: 2026-12-14
deciders: drmozg
consulted: gov-program critic panel
informed: weaft maintainers
---

# Package file tree for skill companions

<!-- mz-gov:agdr start -->
agdr_id: agdr-0021
timestamp: 2026-12-14T06:51:18Z
agent: gov-artifact-writer
model: gpt-6.2-sol
trigger: user-prompt
status: accepted
human_signoff: drmozg@2026-12-14T11:01:39Z
<!-- mz-gov:agdr end -->

## Context and Problem Statement

weaft emits one file per artifact. For a directory skill that file is `SKILL.md`; every other file under `skills/<name>/` is "not registered as a skill artifact" and "inert unless `{% include %}`d" (ADR-0007 §1, §8, `../decisions/0007-skill-directory-layout.md`). Only `assets/` reaches the package, copied raw into every skill directory outside the emit stage (ADR-0013 §4, `../decisions/0013-plugin-packages.md`; research: research.md, "Code: Cross-cutting architecture"). The Mozg pipelines port has 118 `phases/` files, 39 `references/` files and about 20 other companion files under its skills. Its `SKILL.md` files point agents at them by path (`read <SKILL_DIR>/phases/authoring.md`) and contain no `{% include "phases/…" %}`. Today none of those files ships, so the parity baseline, the old renderer's installed output, is not met (research: research.md, "Code: G3 Skill companion files and plugin-level folders" (a), (b)).

The question has three parts. Which files under `skills/<name>/` ship? How do they pass through the pipeline (ADR-0001: parse → resolve → render → map → serialize → emit → merge)? What file-copy contract, meaning budgets, sourcemap, ZIP inventory, collision gate, lint evidence and file mode bits, do they carry?

This decision ships companion files; it does not decide their content. 121 of the port's roughly 176 companions contain Jinja (for example `plugins/mz-base/skills/construct-skill/phases/authoring.md` starts with `{%- import "fragments/h.j2" as h -%}`). Shipped raw, they would reach agents as literal Jinja while the build succeeds. Rendering is [ADR-0022](0022-render-markdown-companions.md)'s decision, and parity needs both. D1 and D2 land as one squashed commit, so no commit on `master` emits companions without rendering them, and the release checklist (`docs/release-checklist.md`) gains a blocking item for every tag, `-rc` included: the port build check (Confirmation) runs on the exact release commit and shows rendered companions.

## Decision Drivers

- **Parity** (brief priority 1): a package carries every companion the old renderer shipped, with the content the old renderer produced. `render_common.py::copy_source_tree` copied the whole skill tree and kept script modes (research: research.md, "Code: G3" (b)).
- **Matrix as data** (brief priority 2, ADR-0002): destinations derive from the skill cell's layout, never from a hardcoded path.
- **Determinism**: byte-identical output across runs and platforms (`crates/weaft-cli/tests/determinism.rs`). ADR-0017 requires fixed ZIP attributes and identical archives on Linux and Windows. A file set that does not depend on render output is easier to keep deterministic and lets the collision gate know it without rendering.
- **Honest diagnostics**: a companion a host cannot carry produces a named warning, never a silent drop. Two outputs that target one path are reported, never overwritten silently.
- **One output channel**: every shipped file passes through budgets, the sourcemap, ZIP inventory, the collision gate and lint evidence. A copy outside `emit` repeats the cell-less `path_meta` fallback `(None, "")` that RFD-0004 flags (research: research.md, "Code: Cross-cutting architecture").
- **Include semantics kept**: ADR-0007 §8 says included content is inlined into `SKILL.md` and counted in its budget. A file used only as include content should not also ship as a standalone file, because under [ADR-0022](0022-render-markdown-companions.md) it would then be rendered alone, where variables its parent sets are undefined and strict rendering fails the build.
- **Runnable scripts**: Claude Code and Codex run shell-form hook commands through a shell. A script invoked by bare path needs the Unix execute bit, and weaft-lint's WLH002 flags a direct hook script without it (research: research/R6-exec-bits.md, "Key Findings 1a", "2a", "5").

## Considered Options

Inclusion and pipeline route:

- **I0. Ship nothing** (status quo): companions stay inert.
- **I1. Every non-`SKILL.md` file as a child spec** inheriting the parent cell.
- **I2. Every file as a child spec, except files the render actually loaded**, recorded by the per-render template loader for that host and parameter set.
- **I3. Only declared files, or every file outside `phases/`**.
- **I4. Copy outside `emit`, like `copy_assets`**.
- **I5. Every file as a child spec, except targets of a literal `{% include "…" %}`** found by a static scan of the skill's source before rendering.
- **I6. Every file as a child spec, except files marked include-only by a naming convention** (a `_` prefix or a `partials/` directory).
- **I7. Every file as a child spec, except paths matched by an explicit `ship_exclude:` list**.

File mode bits:

- **M-a. Preserve the source mode.**
- **M-b. Set the mode by a path rule**: 0755 for files under a `scripts/` directory or named `*.sh`, 0644 for everything else.
- **M-c. Ignore modes**: every file is 0644, as today.
- **M-d. Shebang rule**: 0755 for files whose first bytes are `#!`, 0644 otherwise.
- **M-e. Declared executables**: a source list names the executable files.

## Decision Outcome

Chosen options: **I5** (child specs, excluding literal include targets found by a static scan) and **M-b** (mode set by path rule).

**I5** ships the port's runtime-read companions (parity), keeps include-only files out of the package (include semantics), and computes the shipped set from source alone, so it does not depend on render output, host or parameters (determinism) and the collision gate knows it for every unit, rendered or not. It distinguishes `{% include %}` from `{% import %}`, `{% from %}` and `{% extends %}`, which only a tag-level scan can do.

- I0 fails parity.
- I1 meets parity and is simplest, but it ships every include-only file standalone. The risk below is prospective: neither the port nor the examples has an include-only file that reads parent variables today. Under [ADR-0022](0022-render-markdown-companions.md) that file is rendered alone; a file that reads a variable its parent `SKILL.md` sets fails strict rendering, and one that uses `| default(…)` silently ships different text. support-toolkit's `phases/intake.md` would ship in every build.
- I2 matches the actual loads, but the loader cannot tell `include` from `import`, so a runtime-read file imported only for a macro would vanish. Its file set varies with host and parameters, `compile::render` must return the loaded set (a public-API change), and the gate must approximate the set for units the plugin filter does not render.
- I3 fails parity in its `phases/` form, because the port's 118 phase files sit under `phases/` and are read at runtime. Its declaration form adds a source key that must name about 200 files in the port.
- I4 escapes budgets, the sourcemap, lint evidence and the gate, which contradicts the one-output-channel driver.
- I6 is deterministic and simple, but it renames ADR-0007's documented `phases/` include pattern (the support-toolkit example). Like I5's rule, it is one-way once released.
- **I7, default shipping with an explicit exclude list** (`ship_exclude:` globs), weighed below, gives the port the same inventory as I5 and needs no second reader of Jinja syntax. It also lets an existing project keep a file inert that ADR-0007 promised would be. Its costs: include-only files ship by default (with I1's standalone-render failure) until an author lists them, and the list is a new source key, one-way once released. I5 was chosen because it keeps include semantics without author action; I7's protection for files authors relied on keeping inert is the main thing I5 gives up, and it can be added later as an additive key if a project needs it.

**M-b** is deterministic across platforms and produces runnable scripts for every script the port invokes directly (all sit under `scripts/` or end in `.sh`; research: research/R6-exec-bits.md, "Implications for D1 options"). M-a varies with the build OS and `core.fileMode=false` checkouts. M-c ships directly invoked scripts that fail with `Permission denied` on Claude Code and Codex, and that fail weaft's own WLH002. M-d needs no path convention and survives `core.autocrlf` (line-ending conversion keeps a leading `#!`), but the mode then follows render output and needs content sniffing, and it diverges from Antigravity's `scripts/` convention. M-e adds a source key for a need M-b already covers. A rule that also marks files a hook command references would cover extensionless scripts, but it makes D1's mode depend on [ADR-0027](0027-structured-hooks.md)'s hook parse; a sibling may add it later.

### Reversibility

- **The emit fan-out is two-way.** It is compiler implementation; no source key is added, and the public `EmittedSpec` type and `weaft-targets` backends are unchanged (determination 3).
- **The inclusion rule is one-way once a release ships packages.** Authors will rely on every non-included file under `skills/<name>/` shipping and on agents reading it by path. Narrowing the rule later would remove files from rebuilt packages with no build error. Widening is not free either: it publishes files authors kept inert, can render include-only files alone, and can add path collisions. After the first package release, any change to the rule, in either direction, goes through a superseding ADR and the ADR-0013 §12 shape-change process.
- **The mode rule is safest to grow.** Removing a 0755 path breaks hooks that invoke it; adding one changes package contents and, after the first package release, also follows ADR-0013 §12.
- **Release posture.** Plugin packages have not shipped in a release yet: the 0.1.0 changelog has none, and packaging is in `[Unreleased]`. ADR-0020 makes the 0.2.0 line the first registry release. D1 is planned to land before any tag that ships packages, so ADR-0013 §12's notice does not apply to it; the release checklist item above blocks a tag that would ship packages without D1 and D2 once both are merged. If a release ships packages before D1 lands, D1 itself becomes a §12 shape change and ships with its notice. Before the first inventory freeze, the existing example skills and the port are reviewed for files that should not ship. Rollback before that release is reverting the change. After it, rollback is ADR-0013 §12's: pin the previous weaft release and rebuild.
- **Files ADR-0007 called inert now ship.** ADR-0007 §1 told authors other files in a skill directory were inert. Any such file in an existing project starts shipping. The release notes say so, and the walk skips dot-files and dot-directories (determination 6) so `.DS_Store` and editor state do not leak. There is no per-file exclusion beyond that; a file that must not ship moves out of the skill directory or into `fragments/`.

### Determinations

1. **What a companion is.** A skill companion is any file under `skills/<name>/` of a directory skill, other than `SKILL.md`, at any depth, except dot-files and files under dot-directories. It ships under the host's skill directory with its relative path kept. That directory is the parent of the path the skill cell's `layout.path_template` produces, the same directory `skill_asset_dir` (`crates/weaft-cli/src/commands/pipeline.rs`) computes for assets today. Flat skills (`skills/<name>.md`) have no companions.
2. **Include-only files are not emitted.** Before rendering, a static scan reads the template bodies of the skill’s `SKILL.md` and every companion that [ADR-0022](0022-render-markdown-companions.md) renders. Use [ADR-0023](0023-conditional-files.md)’s header split for standalone entries so a quoted tag inside a reserved `when:` header is outside the template scan. Scan bodies even if their condition later evaluates false. Collect the string-literal argument of every `{% include … %}` tag, with or without whitespace control (`{%-`, `-%}`), following edges transitively: it reads every template reached through `include`, `import`, `from` and `extends` (fragments included, since an imported fragment macro can itself include a skill-local file), but only `include` targets are withheld. Tags inside `{# … #}` comments and `{% raw %}` blocks are ignored. Names resolve by the renderer's rules, not a separate normalization: from the skill directory whichever file holds the tag; a name that the `fragments/` table registers is a fragment, not a companion; an unregistered `fragments/…` name falls back to the skill loader, as `compile.rs` does, and then counts as a companion target; a name with a `.`-prefixed segment (`./phases/x.md`) is a render error under `safe_join`, so the scan records it as unresolvable. A companion in the resolved set is inlined where it is included, as ADR-0007 §8 already specifies, and is not emitted. `{% import %}`, `{% from %}` and `{% extends %}` targets are not excluded: those files ship. An include whose argument is not a string literal cannot be resolved by the scan; the files it might name ship, and a warning names the skill and the tag. The set is a function of source only, the same on every host and parameter set, so an include under a host or parameter condition withholds its target on every host and parameter set. If the skill also refers to that file by path at run time, it is neither inlined nor shipped in builds where the condition is false; a warning names the skill and the file whenever a literal include target sits only inside a conditional block. Because the set is source-only, a unit the `--plugin` filter excludes still supplies a conservative candidate inventory to the gate's `unrendered` set. The static include exclusion is exact. [ADR-0024](0024-per-host-script-variants.md) narrows candidates to valid variants of the current host, and [ADR-0023](0023-conditional-files.md) removes false file conditions in rendered units.
3. **The emit stage fans out.** A skill emits its `SKILL.md` spec plus one child file entry per shipped companion (C37). Each child inherits the parent's resolved cell: placement, plugin, budget and host id. Child paths are computed in core from the cell layout, not by backends. Backends do not frame companions, so no frontmatter is added. Companion paths join the plugin's `package_paths`, so a package holding companions is not counted as empty. Whether a companion's bytes are rendered or copied raw is [ADR-0022](0022-render-markdown-companions.md)'s decision. A raw companion reaches the output byte-exact. Companions never pass through `Target::emit_artifact` or `post_emit`, so they are carried as a new CLI-side byte entry (`TaggedSpec` wraps the text `EmittedSpec`, so it cannot hold them), with their bytes, mode, cell budget, host id and own source path. The entries join the host's file inventory after `post_emit` and before the collision check, merge and package generation. `EmittedSpec` stays text, so `weaft-targets` (the default `emit_artifact` and the agents-md framing) is unchanged. The merge stage's `\r\n` normalization skips raw companion entries, and the two `String::from_utf8(…).expect(…)` sites (`pipeline.rs`, `package.rs`) never see them, so a binary companion cannot panic the build. `compile::render` keeps its signature.
4. **Budgets.** Companions count toward the parent skill's cell (C98). Each child spec carries the parent cell's budget and host id into `merge_and_check`, so it never takes the `(None, "")` fallback, and any `Bytes`+`Hard` budget on the cell applies to each companion file. No skill cell has a hard byte budget today, so this is the path for a future one. The soft token budget stays as ADR-0007 §8 defines it: `SKILL.md` plus included content, the content loaded when the skill is invoked. Companions are read on demand (research: research.md, "Api: Claude Code 4.1") and get no soft-token check of their own. The Codex 32 KiB `AGENTS.md` cap is unaffected, because companions add bytes under skill directories and never to `AGENTS.md` (C99, given).
5. **Where companions cannot go.** Companions ship only where the skill cell writes a standalone file into a per-skill directory and the host-wide `supports_assets` flag is true. Today that is claude-code, codex, antigravity and pi in project scope, and claude-code and codex in plugin scope. This is the same gate `plan_skill_assets` uses (`commands/pipeline.rs`, ADR-0013 §4). Antigravity plugin scope follows [ADR-0026](0026-antigravity-plugin-packages.md). Where the parent skill survives but the host cannot carry companions (cursor's flat `rules/{name}.mdc`, opencode, Inline placement), one warning per skill and host names the skill, the host and the number of companions skipped. It is a new WL rule, `companion-skipped`, registered in `crates/weaft-hosts/src/rules.rs` with its ID assigned at implementation, following the existing `inline_assets` pattern; the generated rule reference is regenerated. When the parent skill is dropped, its existing drop warning covers its companions.
6. **Walk rules.** The companion walk sorts by relative path, uses forward-slash keys and introduces no absolute path (M7). It skips names starting with `.`, and a symlink whose canonical target has a `.`-prefixed component is skipped too, so a visible link cannot publish a hidden file. It dereferences symlinks that resolve inside the plugin (or project) root and writes regular files, matching the old renderer's dereferencing copy (research: research.md, "Code: G3" (b)). A Codex cache install skips symlinks, so emitting a link would lose the file there (research: research/R6-exec-bits.md, "Key Findings 2b"). A symlink that resolves outside the root is a build error, the same containment posture `compile.rs` applies to `fragments/`. Source ZIPs (ADR-0017) keep rejecting links; a source-bundle producer supplies a materialized tree, and an accepted in-root link yields the same companion path and bytes after that staging.
7. **File mode contract** (C96). Every file in a host package or host ZIP gets a mode set by rule, never read from the source:
   - The mode is computed once, when the spec is created, from the file's path relative to its class root: the skill directory for companions and assets, the package root for plugin-level files ([ADR-0025](0025-plugin-level-files.md)). 0755 if that relative path has a `scripts` component or ends in `.sh`; 0644 otherwise. The mode travels on the spec, so the directory writer and the ZIP writer apply the same value; neither re-derives it from the output path. A skill named `scripts` therefore does not make its `references/a.md` executable.
   - On Unix, `write_file` (`crates/weaft-cli/src/commands/mod.rs`) sets the mode explicitly after every write, including an overwrite, so a file in `--out` no longer keeps its old mode.
   - The ZIP writer (`crates/weaft-cli/src/commands/archive.rs`) sets `unix_permissions(0o100755)` or `0o100644` from the spec's mode, so ZIPs stay byte-identical on Linux and Windows (research: research/R6-exec-bits.md, "Key Findings 4c", "6").
   - On Windows, directory builds cannot express the bit (no POSIX mode). That is accepted, since Windows hook shells cannot run a bare `.sh` anyway (research: research/R6-exec-bits.md, "Key Findings 6").
   - Source ZIPs (ADR-0017) apply the same rule to their members, from the path relative to the skill or package root.
   - The sourcemap sidecar and `weaft init` scaffold files are not package content; they stay at the default mode.

   The rule is one compiler constant, not a per-host matrix field, because no host needs a different mode. It matches Antigravity's documented `scripts/` 0755 bundle convention (research: research/R6-exec-bits.md, "Key Findings 3a"). Sibling decisions that ship plugin-level folders ([ADR-0025](0025-plugin-level-files.md)), script variants ([ADR-0024](0024-per-host-script-variants.md)) and hook files ([ADR-0027](0027-structured-hooks.md)) reuse this contract. A sibling may add paths it proves are directly invoked; this ADR adds none.
8. **Collisions in every scope.** Today the collision gate runs only for plugin collections (`pipeline.rs`), and `build` withholds output only for collections, so in a project-scope build a skill's `references/a.md` and a root `assets/references/a.md` would target the same path and the asset copy would win. The companion path check runs in every scope before any file is written: a companion that collides with another companion, an asset or a compiled file is a build error naming both sources, and the colliding host writes nothing, so its existing output and sidecar stay untouched, for directory and ZIP output alike. Other hosts proceed and the exit code is 1, matching ADR-0013's per-host publication boundary. ADR-0017's flat asset-over-asset overwrite rule is unchanged; only collisions involving a companion are rejected.
9. **Lint evidence.** Embedded weaft-lint (`crates/weaft-cli/src/commands/lint_embedded.rs`) sees compiled specs as files, but its hook-script lookup, WLH002 and the WLG005 phase checks read only `virtual_assets`, which today come from asset copies with the executable flag hardcoded to `None`. Companions therefore also enter `virtual_assets`, with the executable flag taken from the entry's mode, and keep their own source path beside that evidence, so `surviving_files` does not drop their attribution and an embedded finding points at the authored companion. Without this, a hook calling a companion script reports a false missing script and WLH002 never runs in `weaft lint`. Embedded lint runs in `weaft lint`, not in `weaft build`.
10. **Sourcemap and preview.** Each companion gets its own sourcemap entry, `kind: "companion"` with `artifact` set to the parent skill, naming its own source path and the FNV-1a hash of its emitted bytes, so a finding on a companion points at that companion, not at `SKILL.md`. The sourcemap format stays version 1; the new `kind` value is additive. `preview` prints text companions and shows a binary companion as one line with its path and byte count.
11. **Stale output.** Like assets today, `build` writes into `--out` and does not delete files it did not write in this run (ADR-0013 §12 already tells authors to delete stale `dist/` output). The file-presence guarantees in this ADR hold for a fresh output directory.

### Amendments to existing records

- **ADR-0007 §1 and §8: amended (supersedes one determination).** "Files deeper than `SKILL.md` … are not registered as skill artifacts" stands: companions are still not artifacts, and they have no frontmatter, resolve or map stage. "They are inert unless `{% include %}`d" is superseded. A companion that is not the target of a literal include is now emitted as a child file of its skill. A literal include target is still inlined and counted in the budget, and is not emitted. §2's `compile::render` signature stands. §14 (backends receive a flat string) stands for the `SKILL.md` body.
- **ADR-0013 §4: extended.** Skill directories in packages now carry companions beside `SKILL.md` and assets, through the same scope-resolved directory. Asset behavior is unchanged except for the explicit mode (determination 7) and the collision check in every scope (determination 8).
- **ADR-0017 "ZIP and extraction rules": extended.** "Fix … attributes" now means attributes are a fixed function of the member's relative path, rather than one constant for every file.

### Consequences

- Good, because the port's phase, reference and rule files reach installed packages on claude-code and codex with their relative paths kept, so `<SKILL_DIR>/phases/x.md` references resolve once [ADR-0022](0022-render-markdown-companions.md) renders them.
- Good, because the shipped set is a function of source alone: the same on every host and parameter set, known to the gate without rendering, and independent of `compile::render`.
- Good, because `EmittedSpec` and every `weaft-targets` backend stay unchanged.
- Good, because include-only files ship once, inlined, and ADR-0007 §8 budget accounting is unchanged.
- Good, because every companion is visible to the sourcemap, ZIP inventory validation (Windows reserved names, case-fold collisions), the collision gate in every scope, embedded lint and hard-byte budgets.
- Good, because shipped scripts are runnable and pass WLH002 in both embedded and standalone lint, and directory output modes no longer depend on what `--out` held before.
- Bad, because the static scan is a second reader of include syntax beside minijinja. It must track minijinja's tag syntax, and a non-literal include leaves its possible targets shipping, with a warning.
- Bad, because an author cannot both inline a file and ship it as a runtime-readable copy. The workaround is to keep the shared text in `fragments/`, include it from `SKILL.md`, and keep a separate runtime file.
- Bad, because an include under a host or parameter condition withholds its target everywhere, including builds where the include does not run; a warning flags it.
- Bad, because files ADR-0007 called inert now ship, and the only exclusion is the dot-file rule; I7's explicit exclude list, which would protect them, is deferred.
- Bad, because the CLI pipeline gains a second entry route for byte files after `post_emit`, and merge, package, preview and the gate must handle it.
- Bad, because under the `authoring` lint profile WLG005 now checks companion phases and references in `weaft lint` on existing projects, which can add warnings.
- Bad, because user docs that describe skill directories as `SKILL.md` plus assets must be updated: `docs/src/introduction.md`, `docs/src/capability-matrix.md`, `docs/src/plugin-packages.md`.
- Bad, because pi discovers `SKILL.md` files recursively, so a companion named `SKILL.md` deeper in a skill directory would register as a second skill there; the walk rejects a nested `SKILL.md` with a build error.
- Bad, because `preview` grows by every companion (about 177 files per host for the port).
- Bad, because raw companions are copied byte-exact. A checkout with `core.autocrlf` produces different bytes, as assets do today. Cross-platform identity for raw files depends on the source checkout.

### Confirmation

Gathered by research (no build run): current emit is 1:1 (`crates/weaft-core/src/pipeline/emit.rs`). `write_file` uses `std::fs::write`. The ZIP writer hardcodes `0o100644` (`archive.rs` file entries). WLH002 warns on a missing execute bit (`crates/weaft-lint/src/rules/extended_hooks.rs`). The collision gate runs only for collections (`crates/weaft-cli/src/commands/pipeline.rs`). Embedded lint's `virtual_assets` come from asset copies with `executable: None` (`lint_embedded.rs`). The port has no skill-local `{% include %}`. The only companion in `examples/` is `examples/support-toolkit/skills/triage-ticket/phases/intake.md`, which is a literal include target.

Checks for implementation, through normal entry points:

- `weaft build` on the port (`tools/build.sh`, default and `--param t3=true`), with [ADR-0022](0022-render-markdown-companions.md) in place: for each skill, the companion inventory and each companion's content match the old renderer's installed tree for claude-code and codex, with intentional differences listed. Cursor and opencode builds emit one `companion-skipped` warning per skill and host.
- `weaft build --manifest-path examples/support-toolkit`: `triage-ticket` output is byte-identical to before. `phases/intake.md` is a literal include target, so it is inlined and not emitted.
- Success fixture: a skill with `scripts/run.sh`, `references/a.md`, a file only `{% import %}`ed and also read at runtime, a file included only inside `{% if host.id == "codex" %}`, a dot-file, and an in-root symlink. The imported file ships. The conditionally included file is absent on every host. The dot-file is absent. The symlink target ships as a regular file. On Unix, `stat` shows 0755 on `scripts/run.sh` and 0644 on `references/a.md`, including after a pre-seeded `--out` file chmodded 0755. A second skill named `scripts` with `references/a.md` gets 0644.
- Rejection fixtures, each its own build: a symlink escaping the root fails; a nested `SKILL.md` fails; a companion and a root asset at the same path fail in project scope and in a collection, for directory and ZIP output, and a pre-existing `--out` tree is byte-identical after the failed build.
- Bytes: a non-UTF-8 companion (a PNG) passes through build, ZIP, preview and the sourcemap byte-exact and without a panic.
- Multi-host: a build whose second host collides leaves that host's previous output and sidecar untouched while the first host writes.
- Scan fixtures: an imported fragment macro that includes a skill-local file withholds that file; an in-root symlink to a hidden file is skipped; a literal include inside `{# … #}` or `{% raw %}` does not withhold its target; an include only under `{% if params.t3 %}` withholds its target on both parameter values and raises the conditional-include warning; an unregistered `fragments/x.md` include withholds the skill-local `fragments/x.md`; a transitive include through a non-`.md` template withholds its target. A literal include in a template reached by `extends` withholds the include target while the extended template remains eligible to ship. Apparent include syntax inside a quoted `when:` value creates no edge.
- Release: the D1 and D2 changes are one commit on `master`, and the release checklist item runs the port build on the tagged commit. The compiler’s first registry tag still requires the separate ADR-0020 determination 6 gates, including RFD-0002 and RFD-0004 disposition and the relevant collection amendment sign-off and live `dependencies` evidence. Those gates remain pending here. D7’s qualified release generation is a separate port publication check.
- Lint: the fixture gets its hook config from emitted Claude `settings.hooks` (the settings singleton), calling the companion's skill-relative path from the project root directly. Both `weaft lint` (embedded) and `weaft-lint --emitted` on the written tree resolve the script and raise no WLH002. A negative control places the script outside `scripts/` without `.sh`, so the planned mode is 0644, and raises WLH002 in both, reported at the hook configuration with the companion as a related location.
- ZIP on the same fixture, read with an independent ZIP reader: external attributes are `0o100755` for the script and `0o100644` otherwise; the archive is byte-identical on Linux and Windows (ADR-0017 release checklist); follow ADR-0017’s extract-then-install path with the documented mode-preserving `unzip` command on supported Unix. Confirm mode restoration and run one extracted package helper by bare path before the separate installed-cache hook check.
- `crates/weaft-cli/tests/determinism.rs` gains a companion fixture: two-build identity, no absolute paths, sourcemap identity, and on Unix, mode identity.
- `package_tests.rs` `install_fixture_dist_golden` and `compile_tests.rs` snapshots: unchanged unless a fixture gains companions. Any change is reviewed. `registry_consistency.rs` and the `plugin_scope.rs` cell tests are unaffected (no cell changes).
- Host check: install the built claude-code plugin and run a hook that invokes `"${CLAUDE_PLUGIN_ROOT}"/scripts/x.sh` by bare path, from the installed cache copy, not a local-marketplace in-place load. Verify that it runs. For Codex, source uses `fs::copy` and supports the expectation that the installed cache keeps 0755. Verify the pinned cache and its mode separately from ZIP extraction. Claude Code `archive` or `--plugin-dir .zip` extraction and Antigravity local installs are unconfirmed (R6).

## Pros and Cons of the Options

### I0. Ship nothing

- Good, because it needs no change.
- Bad, because it fails parity: the port's runtime-read companions never reach a package.

### I1. Every non-`SKILL.md` file as a child spec

- Good, because it is the simplest rule and meets parity: the port includes nothing, so everything ships.
- Good, because the file set does not depend on render output.
- Bad, because an include-only file ships standalone. Under [ADR-0022](0022-render-markdown-companions.md) it is rendered alone, where parent-set variables are undefined: strict rendering fails the build, or `| default(…)` ships different text.
- Bad, because the support-toolkit example would gain `phases/intake.md` in every build.

### I2. Child specs, except files the render loaded

- Good, because it matches what each render actually inlined.
- Bad, because the loader sees file loads, not tags: a file loaded by `{% import %}` for a macro and also read at runtime would vanish.
- Bad, because `compile::render` must return the loaded set, a public-API change to `weaft-core`.
- Bad, because the shipped set varies per host and parameter set, and the gate must approximate it for units the plugin filter does not render.

### I3. Declared files only, or exclude `phases/`

- Good, because the author controls exactly what ships.
- Bad, because excluding `phases/` breaks parity: the port's 118 phase files are read at runtime, not included.
- Bad, because a declaration list is a new source key. New source keys are one-way (G32), and the list must name about 200 files in the port.

### I4. Copy outside `emit`, like `copy_assets`

- Good, because it reuses existing code with no pipeline change.
- Bad, because the files escape budgets, the sourcemap, lint evidence and the collision gate, the same cell-less hole RFD-0004 describes.
- Bad, because it cannot interact with rendering, so [ADR-0022](0022-render-markdown-companions.md), [ADR-0023](0023-conditional-files.md) and [ADR-0024](0024-per-host-script-variants.md) would have nothing to build on.

### I5. Child specs, except literal include targets (chosen)

- Good, because the set is a function of source alone and the same on every host and parameter set.
- Good, because a tag-level scan tells `include` from `import`, `from` and `extends`.
- Good, because `compile::render` keeps its signature.
- Bad, because the scan duplicates part of minijinja's tag syntax, and non-literal includes are unresolvable.
- Bad, because a host-conditional include withholds its target on every host.

### I7. Default shipping with an explicit exclude list

- Good, because the port gets I5's inventory with no scan, and an existing project can keep files inert that ADR-0007 promised would be.
- Bad, because include-only files ship by default and fail standalone rendering until an author lists them.
- Bad, because the list is a new source key, one-way once released.

### I6. Naming convention for include-only files

- Good, because it is deterministic and needs no scan.
- Bad, because it is a new source naming rule, hard to undo, and it renames ADR-0007's documented `phases/` include pattern.

### M-a. Preserve the source mode

- Good, because it matches the old renderer and the hosts' own install paths (git, `fs::copy`, tar) (research: research/R6-exec-bits.md, "Key Findings 1c", "2b", "2d").
- Bad, because it is non-deterministic: Windows and `core.fileMode=false` checkouts lose the bit, and reading it into ZIP attributes breaks Linux/Windows identity (research: research/R6-exec-bits.md, "Key Findings 6").

### M-b. Mode by path rule (chosen)

- Good, because it is deterministic on every platform and byte-identical in ZIP form.
- Good, because it matches Antigravity's documented `scripts/` 0755 convention and satisfies WLH002.
- Bad, because a directly invoked script outside `scripts/` and without `.sh` (for example an extensionless `bin/tool`) gets 0644 unless a sibling decision adds it, and a data file placed under `scripts/` becomes 0755.
- Bad, because Windows directory builds still carry no execute bit.

### M-c. Ignore modes

- Good, because it needs no change and is trivially deterministic.
- Bad, because directly invoked hook scripts fail on Claude Code and Codex installs, and weaft's own `--emitted` lint (WLH002) flags its output (research: research/R6-exec-bits.md, "Implications for D1 options").

### M-d. Shebang rule

- Good, because it covers extensionless scripts anywhere without a path convention.
- Bad, because the mode depends on content bytes, which differ between rendered and raw companions and between `core.autocrlf` checkouts, and it diverges from Antigravity's `scripts/` convention.

### M-e. Declared executables

- Good, because the author states exactly which files are executable.
- Bad, because it adds a source key (one-way) for a need M-b already meets for every directly invoked port script.

## More Information

- RFD-0004 (`../rfcs/0004-conditional-phase-file-inclusion.md`) is settled by [ADR-0047](0047-reference-companion-files.md). `{% include %}` keeps inlining, so determination 2 stands.
- Amended by [ADR-0047](0047-reference-companion-files.md): WLC015 no longer counts companions that `read_companion` copied into the skill.
- Claims backed: C7 (emit-stage and package-writer consequence), C34, C37, C38, C96, C98.

## Links

- Part of: [Design 0001](../design/0001-mozg-pipelines-port-support.md)
- Ships with: [ADR-0022](0022-render-markdown-companions.md) (companion content)
- Amends: ADR-0007 §1 and §8 (`../decisions/0007-skill-directory-layout.md`): supersedes "inert unless included" for files that are not literal include targets
- Amends: ADR-0013 §4 (`../decisions/0013-plugin-packages.md`): extends package skill directories with companions and the collision check to every scope
- Amends: ADR-0017 "ZIP and extraction rules" (`../decisions/0017-host-and-source-zip-bundles.md`): extends fixed attributes to a path-derived mode
