---
status: accepted
date: 2026-12-21
deciders: drmozg
---

# Share package resources and lint the selected environment

<!-- mz-gov:agdr start -->
agdr_id: agdr-0044
timestamp: 2026-12-21T16:57:49+04:00
agent: gov-artifact-writer
model: claude-opus-5-5
trigger: automation
status: accepted
human_signoff: drmozg@2026-12-21T14:05:09Z
<!-- mz-gov:agdr end -->

## Context and Problem Statement

The Mozg port keeps nine copies of a 17-file `shared/` directory. Its copy script distributes the base plugin's files, and its build script compiles the default and T3 environments. Build and preview accept `--param t3=true`. Lint uses defaults and rejects the flag. Two shared Markdown files use the consuming plugin's name and dispatch routes, and two publish only in the T3 environment.

The milestone needs one source for those files and a consistent way to select an environment for compilation and lint.

## Decision Drivers

- Preserve shipped paths, rendered behavior, raw bytes and executable permissions.
- Keep package recipients explicit and report conflicts with both source paths.
- Exercise both T3 settings through the same parameter interface.
- Preserve output and diagnostics for projects without the new declaration.
- Keep portable helpers and host capability checks authoritative. Keep T3 policy in project templates.

## Considered Options

For shared files, compare a root declaration with explicit recipients, a central catalog or source path referenced by each plugin, and the current vendor-copy step. For environments, compare one invocation per parameter selection with named environments or automatic lint across parameter combinations.

## Decision Outcome

Use a root resource declaration with explicit recipients and extend `lint` with the existing repeatable `--param KEY=VALUE` option. The current port's duplicate files all use the package's `shared/` directory. A comparison of equal relative paths and bytes under `scripts/` and `references/` found no additional groups.

```yaml
# weaft.yaml, collection manifest
shared_resources:
  - from: resources/common
    plugins: [mz-base, mz-creative, mz-gov]
```

### Source and placement

Each entry names one project-relative source directory and a non-empty list of exact plugin names. A project can declare several directories for different recipient sets. Visible source contents retain their relative paths under each recipient's `shared/`. An empty `shared_resources` list has the same effect as omission. A non-empty list in a flat project is a load error. Keep `plugin.yaml` and the template `project` view unchanged.

Validate every declaration before filtering. Reject unknown entry keys, unknown or repeated recipients in an entry, and missing or empty visible source trees. Require `from` to identify a strict project descendant without absolute, empty, dot, traversal or hidden path components. Reject links along the source path and within its tree, non-regular members and repeated or overlapping source roots. Reject a source root equal to, inside or enclosing `plugins_dir`, `fragments/`, `skills/`, `agents/`, `instructions/`, `commands/`, `hooks/`, `assets/` or the root manifest. Combine recipients into one entry when they use the same directory. Each physical source file has one package-relative logical path for source-bundle mode selection.

Resolve variants and conditions using each selected recipient's effective host set and parameters, including WLP020 fallback checks. Check eligible local and shared files on hosts that ship package files. Report exact, case-folded and ancestor conflicts with both project-relative source paths and the consumer. Mutually exclusive files can reuse a path because only active outputs claim it. Shared files follow ADR-0025's package admission rule and require an eligible anchor.

For a recipient excluded by `--plugin`, retain all host-selected paths as conservative reservations against other recipients. Skip rendering and condition evaluation for that recipient. Its new shared-file reservations do not conflict with its own reservation-only claims, including case-folded and ancestor pairs. Apply this rule to both the collision gate and ZIP inventory validation. Preserve existing checks between plugin-local claims. Selecting the recipient or running without a filter checks its active files normally in that environment.

Report malformed shared variant names once at the project-relative source path, including in source-bundle validation and irrespective of `--plugin` selection. Keep filtering for local files unchanged. On targets that skip package files, WLP022 lists local names as before and shared files by project-relative source path, with the recipient named. These files produce no output claim. Antigravity package enablement belongs to SGO-177.

### Render and publication

Render shared Markdown once for each active consumer and target, with that consumer's `plugin`, resolved `params`, host and role inventory. Keep existing plugin Markdown imports and verified operation checks. Resolve local includes within the declared shared source root. Skip hidden files and directories during discovery and exclude them from shipping and local template lookup. Validate links and non-regular members throughout the source tree, including hidden entries and anything beneath a hidden directory. Visible files are eligible to ship under ADR-0025 even if another file includes them. Place compile-only partials in project `fragments/`, which retains its existing lookup alongside built-in templates.

Use the same local and shared inventory for directory output, package archives, preview, token accounting, lint and source-bundle validation and mode handling. Retain physical source paths in sourcemaps and diagnostics. Render and emitted-lint diagnostics identify the recipient and host. Include the recipient in diagnostic deduplication so failures from two consumers of one file both appear.

Select raw versus rendered content by the existing ADR-0025 rules. Keep raw bytes intact. Derive modes from the installed logical path as today, with `0755` for `.sh` files and paths with a `scripts` component, and `0644` for other files. Use that logical path for source-bundle modes. Count shared Markdown toward parameter usage and Codex role publication and accounting wherever the corresponding local Markdown counts.

### Environment selection and portability

```sh
weaft build --param t3=true
weaft preview --target codex --param t3=true
weaft lint --param t3=true
```

Reuse the build and preview `KEY=VALUE` parser and coercion semantics. A malformed assignment exits 1 with the existing CLI error. Undeclared keys are accepted as strings, as in build. A value that cannot be coerced remains unresolved, reports WLT001 and exits non-zero. Keep core lint, raw authored lint and independent selection diagnostics, using valid parameter values for selection. Resolve lint parameters per selected unit and skip rendering and emitted lint for a unit with an unresolved parameter. An invalid project-level override affects every unit that inherits it. An invalid plugin-local value affects only the units that declare it, and other plugins still render and report emitted findings. Excluded plugins' local parameter types remain uncoerced.

Use the selected values for conditions, overrides, duplicate and placement checks, budgets, emitted lint, role accounting and other parameter-dependent paths. Raw authored lint retains its source-only rules. Omitting overrides preserves default behavior. Each invocation covers one environment, and the release matrix runs both `t3=false` and `t3=true` explicitly. Untested combinations remain outside that run. Existing lint profiles and model profiles retain their roles.

Preserve WLT007's opt-in and verified-equivalence rules, including its exclusion of model leaves guarded by parameters. Document its coverage. Record the reference-file switch and runtime root variables as migration boundaries where a verified replacement has yet to be demonstrated.

### Consequences

- One source owns the shared content. Per-consumer rendering preserves each package's behavior and source provenance.
- Recipient lists live in the collection manifest. A maintainer changes that list when a plugin adopts the resource.
- An unfiltered release run checks each recipient's active local and shared files together. A filtered run checks that recipient's active files when it is selected.
- Older compilers ignore the unknown root key and can succeed with missing files. Pin a supporting compiler in CI and the weaft Action no later than the change that adds the declaration and removes local copies. Pair source bundles with the supporting runtime compiler per ADR-0017. Check expected shipped paths for each recipient, target and environment before publication. Lint with `--param` rejects the option on older compilers.
- To roll back, restore each local directory with its files and modes, restore equivalent include resolution, remove the declaration and rebuild both environments. Compare the installed payload and ZIP modes with the last shared-source build before switching compiler and source bundle together.
- The root declaration is a stable manifest commitment once shipped. The CLI addition keeps the default invocation. Preserve the signatures of existing public lint entry points and expose override support additively. Document new public Rust fields and error variants, including struct literals and exhaustive matches, and use a pre-1.0 minor release for breaking Rust changes per ADR-0020.
- SGO-176 supplies the compiler contract and parity fixtures. SGO-179 owns migration of the Mozg repositories and retirement of their copy step.

### Confirmation

1. Freeze physical-copy fixture output from the pre-change compiler. Rebuild the physical-copy fixture with the new compiler and compare payloads. Compare the shared-source build against that baseline on Claude Code and Codex in both environments. Check package file lists, payload bytes, ZIP members and modes. Check sourcemaps separately for the intended shared source path. Include consumer-specific dispatch, a guarded file, an executable script, a variant-only file, a recipient narrowed to one host and a plugin that receives no shared files.
2. Run build, preview and lint for both environments. Check an active T3-only bad reference, a parameter-selected override and a conditional duplicate. Exercise malformed, undeclared and ill-typed overrides with their exit statuses. For an ill-typed project-level `t3`, verify WLT001, independent core and raw authored findings, and that affected units skip rendering and emitted lint. The guarded file produces no active output claim and adds no cascading parameter error. For an ill-typed plugin-local parameter, verify that another plugin still reports an emitted finding. Filter out the affected plugin and verify that lint does not coerce its local parameter. Show that diagnostics from two consumers of one source survive deduplication. Test WLT002 for a parameter referenced only in shared Markdown and verify Codex role publication and tokens for an eligible hook-anchored consumer. Round-trip a source bundle and compare payloads and modes.
3. Check flat manifests, unknown recipients, reserved and overlapping source roots, links, malformed shared variants and exact, case-folded and ancestor conflicts. Name both sources in output conflicts. In both environments, build, build with `--zip`, preview and lint with `--plugin q` when excluded plugin `p` has local and shared claims with opposite `when:` guards. Cover exact, case-folded and ancestor pairs and compare `q`'s output with its portion of the unfiltered run. With both claims active, filtering to `q` succeeds and selecting `p` or building unfiltered reports the collision. An invalid condition and a template error in separate shared-file cases fail when `p` is selected and leave the filtered run for `q` successful. Preserve cross-recipient collision checks. Verify that hidden files are omitted and unreachable by local includes, a hidden-only tree is rejected, and a hidden link or a non-regular member beneath a hidden directory is rejected. Exercise WLP022 on Cursor or OpenCode and verify package admission still requires an eligible anchor.
4. Compare legacy examples and the physical-copy fixture with the pre-change compiler, including default lint and directory and ZIP output where supported. Repeat clean builds for determinism and run the workspace gates. Freeze the expected recipient paths for the SGO-179 migration check from the pre-change physical-copy build. Show that this check catches files the pre-change compiler omits when it reads the shared-source manifest.

## Pros and Cons of the Options

- A root recipient list keeps source and recipients visible in one place and leaves plugin manifests unchanged. Package ownership spans the root manifest and the plugin directory, and older compilers ignore an unknown root key.
- A central catalog with references keeps each plugin's opt-in locally visible and older compilers reject the unknown plugin field. It adds a second manifest surface and requires edits in every consumer.
- A plugin-local path reference avoids a central catalog and requires a closed-schema amendment and an edit in every consumer. Ownership of the same directory spans those manifests.
- Physical copies work with today's compiler and make each package self-contained on disk. They duplicate 136 files across recipients and require a copy step before compilation. Markdown include stubs would keep one stub per copy and still require distribution of raw scripts.
- Explicit parameter runs reuse the existing interface and fit the two observed configurations. CI lists both runs. Named environments compose larger parameter sets conveniently and would add schema and precedence rules for one Boolean setting today. Automatic expansion would change ordinary lint output and grows with the number of parameter combinations.
- Fixed `shared/` placement covers the observed copies and keeps the existing directory and mode rules. A future optional destination can preserve this default if another placement has a demonstrated use.
- Static rejection of every overlapping path would block mutually exclusive files. Evaluating excluded recipients would require their parameters and templates to work even when a different plugin is selected.

## More Information

- Extends [ADR-0025](0025-plugin-level-files.md) and uses [ADR-0043](0043-project-template-imports.md). See [ADR-0017](0017-host-and-source-zip-bundles.md) for source-bundle pairing and [ADR-0020](0020-release-distribution.md) for release compatibility.
- [SGO-176](https://linear.app/sgonai/issue/SGO-176/share-package-resources-and-lint-every-build-profile)

## Provenance / Links

- **Base commit** `b994525`
- **Branch** `SGO-176-shared-resources-and-profiles`
- **Decision recorded** 2026-12-21T14:08:47Z
- **Human sign-off** drmozg@2026-12-21T14:05:09Z
