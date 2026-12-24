---
status: accepted
date: 2026-12-21
deciders: drmozg
---

# Declare template helpers once per project

<!-- mz-gov:agdr start -->
agdr_id: agdr-0043
timestamp: 2026-12-21T04:00:35Z
agent: gov-artifact-writer
model: claude-sonnet-5-5
trigger: automation
status: accepted
human_signoff: drmozg@2026-12-21T05:59:37Z
<!-- mz-gov:agdr end -->

Amended by [ADR-0046](0046-import-free-operations.md): operations work as bare calls without a `template_imports` entry, `ask` and `dispatch` are available in every rendered body, and a bare operation call also turns on WLT007.

## Context and Problem Statement

Mozg authors want to write `{{ approve_plan() }}` without repeating imports or T3 checks. ADR-0038 requires explicit imports for portable operations.

## Decision Drivers

Keep bare calls concise, expose only selected names and preserve existing projects’ output.

## Considered Options

Use project-wide named imports, a namespace, whole-fragment includes or per-file imports.

## Decision Outcome

Extend ADR-0038 with an optional declaration in the root `weaft.yaml`. All plugins inherit it.

```yaml
template_imports:
  - from: weaft/ops.j2
    names: [delegate, plugin_root]
  - from: fragments/approvals.j2
    names: [approve_plan]
```

A project wrapper can import the original under an alias and select T3 behavior per ADR-0042. No new CLI flag. Explicit imports in the template take precedence.

Apply defaults once to skills, agents, instructions, skill companions and rendered plugin Markdown, including README templates. Nested templates follow normal scope. Leave raw files, frontmatter, conditions and dropped commands unchanged.

Evaluate each module independently in the current render context before binding any defaults. Preserve Rust capability checks. Reject malformed entries, duplicates, cycles, private names starting with an underscore, context names and compiler globals. Reserve `ask` and `dispatch` for their existing implicit or explicit imports.

Allow only documented public operations and regular files under the project’s `fragments/` directory. Reject traversal, symlinks, guarded files and raw variants in both flat projects and collections. Require each selected helper to be callable and exported by its own module in every active render, even when unused.

### Consequences

The manifest owns the defaults. Keep them out of the template’s `project` view. Adding a public `ProjectInfo` field breaks Rust struct literals. Document that migration in the next pre-1.0 minor release. After stabilization, breaking changes to names or binding rules require a major release and migration guide.

Pin a supporting compiler. Older versions may silently ignore the field. To roll back, restore explicit imports, check shared fragments and conditional branches, remove the field and rebuild every host and profile.

### Confirmation

Compare build, preview, lint and tokens against equivalent explicit imports. Test every entry point for bare calls, unchanged diagnostic locations and byte-identical legacy output. Cover collisions, missing exports, caller blocks, path boundaries and host-dependent wrappers.

Scan declared fragments and their dependencies for parameter use (WLT002) and include-only companions (WLT004/005). Preserve runtime WLT006 warnings. Direct manifest imports from `weaft/ops.j2` activate WLT007 across inheriting plugins. Wrapper-only declarations retain existing lint scope. WLC006/007 still inspect direct question usage. Update the operations and rule documentation.

## Pros and Cons of the Options

- Named imports support bare calls but move dependency discovery to the manifest and require export validation.
- A namespace separates names but requires qualified calls.
- Whole-fragment includes are concise but expose internal aliases.
- Per-file imports keep dependencies visible but repeat them across workflows.

## More Information

[ADR-0038](0038-portable-operations.md) · [ADR-0042](0042-mozg-hook-runtime.md) · [SGO-175](https://linear.app/sgonai/issue/SGO-175)

## Provenance / Links

- Base commit at sign-off was `28dbb1e` on `SGO-175-template-operations`.
- No PR was open when the decision was recorded.
- Recorded 2026-12-21T06:00:27Z.
- Human sign-off by drmozg@2026-12-21T05:59:37Z.
