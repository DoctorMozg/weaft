# Rendered host variants

## Status

Accepted. Extends ADR-0024.

## Context

Mozg uses predefined operations for portable behavior. Some source templates still switch vendors to select whole workflows, such as Codex's worktree controller and Claude Code's peer-session controller. On the merged port, the audit found 98 Codex, 143 Claude Code and 152 Antigravity comparisons in Jinja tags. Copies of shared templates count separately.

ADR-0024 currently selects siblings only for raw files. Rendered Markdown files, including include-only families, cannot use it. Adding another template switch would spread the same selection logic across the project.

## Decision

Continue to use the existing `##<host-id>` filename grammar. Extend selection to directory-skill Markdown companions, rendered Markdown in plugin `shared/` and `references/`, opt-in plugin README templates, and templates under the project `fragments/` directory. Keep the existing raw-only variant behavior for scripts and other raw files. Shared-resource roots keep their current rules in this change.

- `phases/run##codex.md` is the Codex sibling of `phases/run.md`. `README.md##codex.j2` is the Codex sibling of `README.md.j2` and emits as `README.md`. A marked README template is an explicit opt-in to rendering. The unmarked `README.md.j2` is its fallback. A raw `README.md` and any rendered README family conflict, in line with today's single-source rule.
- The compiler selects the exact target's authored sibling, then the unmarked fallback when there is no sibling. Only the selected source is rendered. A selected companion's false `when:` omits the result. A missing sibling and fallback gives the existing standalone missing-variant diagnostic, or ordinary template-not-found behavior for a template lookup. A render error never selects another sibling.
- Use one logical name in template references. Host selection applies to `include`, `import`, `from` and `extends` in the normal owned render context. A literal source spelling containing `##`, or a symlink to a marker-bearing file, may not directly select another host's template. Resolve variant families inside the existing source roots and containment checks. Use the same host selector for registered project fragments and the template loader. A project fragment family claims its logical name even if the current host has no matching member or fallback. In that case lookup misses without consulting a local file of the same name. Ordinary project fragments retain their precedence over local templates. Marker-bearing filenames under `fragments/` are now reserved for this grammar. Duplicate host claims, invalid host markers and reserved skill entry points remain WLP019 errors.
- For directory-skill companions, static include-only classification follows the whole rendered family. This supersedes the ADR-0024 WLP019 include-family error for rendered families only. Plugin-root `shared/` and `references/` targets remain separately shippable under ADR-0025 determination 10. A selected template with a `when:` header keeps the existing guard for reached normal includes. Existing normal `import`, `from` and `extends` header behavior stays the same. Raw variant families remain unavailable to the template loader.
- Use logical names in project-level `template_imports` too. Check each candidate in the statically known fragment closure for containment, allowed naming and the existing declared-import header rules. Detect cycles using a single host’s selections at a time. A dependency with no authored family is invalid. A family with no active member follows the usual render-time missing-template rule. Validate the selected module’s exports on each active render. A dynamically reached name follows the same checked host selector and include rules, with the existing distinction between static and runtime checks. Direct marker references remain invalid.
- A skill's canonical `SKILL.md` retains its identity, frontmatter, and host permissions. Use a logical body include if the workflow body needs variants. Keep alternate spellings of the skill entry point invalid. Variant names never enter the emitted layout, hook configuration, or role identity.
- Apply selection consistently to build, preview, lint, tokens and host ZIPs. Static dependency scanning follows logical names and visits each valid rendered sibling for transitive include-only discovery. Lint accounts for parameter references in all eligible siblings, including include-only ones. Diagnostics and standalone companion sourcemaps point at the selected authored file, while emitted claims use the logical path. A skill with an included body keeps its canonical `SKILL.md` as its sourcemap source. Source bundles retain all authored family members and their existing modes.
- In Mozg, use existing ops for portable choices first. Move genuine workflow differences into variants, keeping shared instructions in one place and T3 behavior controlled by the existing parameter. Remove Codex identity predicates that have an equivalent portable operation or selected source. Audit Claude Code and Antigravity the same way and document any remaining host checks with the reason they are needed.

## Consequences

Authors can keep Codex and Claude controllers separate without copying common phases or adding public host-selector flags. Plain files still build the same way. Older weaft builds cannot compile projects that adopt rendered variants, so merge and pin the compiler before migrating Mozg. Restore the prior ordinary sources before rolling back to an older compiler.

Public Antigravity admission and managed permissions remain gated. Do not broaden any staged route. If a variant migration changes a pinned private source, compare the complete staged package bytes and modes with the approved baseline before updating its source pin. Keep the runtime, permission and output checks.

## Confirmation

1. Test rendered sibling precedence, inactive variant text, default and absent fallback, selected `when:` omission, README collision and skill entry-point rejection. Check skill include-only output and plugin-root include shipping, logical include and project import selection, selected header rejection, an inactive project family shadowing a local name, direct marked paths, out-of-root and cross-host alias rejection, selected-source diagnostics, and source bundle retention. Give sibling bodies different sentinel text and verify the wrong sentinel cannot pass the comparison. Check that a real same-host cycle fails while a cycle reachable only by mixing hosts does not. Exercise a dynamic include inside an exported helper, and distinguish reached ordinary includes, ordinary imports and manifest-import header rules.
2. Check corresponding build, preview, lint, tokens, and host ZIP outputs. Existing raw variants, guards, and unvaried template behavior must pass their current tests.
3. Build the baseline and candidate into fresh separate roots for every Mozg target (Claude Code, Codex and Antigravity) with T3 off and on. Compare paths, content bytes and modes. Verify the four private workspace/back-translator variants and handoff bundle separately. A different authored sourcemap path is expected when a selected variant replaces its old source. No package contents may change.
4. Run the same source inventory script before and after and record the host check counts. List the remaining intentional host checks and why a portable op or variant would change their behavior.

## Provenance

Proposed by Codex (`gpt-6.2-sol`) on 2026-12-23. Triggered by the repository governance policy for the approved SGO-199 subtask. Human sign-off: drmozg, 2026-12-23 (approved SGO-199 rendered host variants ADR and implementation).
