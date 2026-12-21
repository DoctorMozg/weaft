# 0041. Gate artifacts with a source-level condition

<!-- mz-gov:agdr start -->
agdr_id: agdr-0041
timestamp: 2026-12-20T17:09:32Z
agent: Codex
model: gpt-6.3-astra
trigger: user-prompt
status: accepted
human_signoff: drmozg@2026-12-20
<!-- mz-gov:agdr end -->

## Status

Accepted. drmozg approved the SGO-95 plan and confirmed that the hook condition belongs at the top of the source JSON and is stripped from emitted output.

## Context

[ADR-0023](0023-conditional-files.md) lets authors omit individual rendered files with `when`. A unit still needs a way to omit a whole artifact, including its companion files or package contribution. An empty Markdown render leaves the artifact selected and can still affect placement, merging, or package admission.

## Decision

Accept a top-level `when` expression in the YAML frontmatter of skills, subagents, instructions, and commands. Extend [ADR-0027](0027-structured-hooks.md) with an optional top-level JSON string `"when"` in `hooks/hooks.json` that gates the whole hook document. Both forms are compiler metadata and are stripped from host output.

After checking supported targets, evaluate the condition with the existing strict Boolean evaluator and the host-wide `host` and typed `params` context. An absent condition or a true result continues through normal selection and placement. Evaluation errors and non-Boolean results are errors. A false result excludes the artifact before body rendering, companion and asset handling, placement warnings, collision checks, merging, package admission, dependency lookup, and emitted source-map entries. Independent source validation and diagnostics still apply.

Build, preview, lint, and tokens use the same inclusion rule. A parameter referenced only in `when` counts as used. Existing output cleanup and nested `targets.<host>.when` retain their semantics.

## Consequences

Conditions can govern a complete directory skill, a merged instruction section, or a hook-backed package contribution with one expression. The condition stays with the source it controls and needs no manifest path keys. Eligible alternatives can supply the same role or output when another artifact is excluded.
