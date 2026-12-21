# 0042. Run Mozg command hooks across three hosts

<!-- mz-gov:agdr start -->
agdr_id: agdr-0042
timestamp: 2026-12-20T23:50:39Z
agent: gov-artifact-writer
model: gpt-6.3-astra
trigger: automation
status: accepted
human_signoff: drmozg@2026-12-20T23:59:59Z
<!-- mz-gov:agdr end -->

## Status
Accepted for SGO-171.

## Context
Eleven registrations use nine scripts. Native routes alone leave some scripts without the inputs they need. Duplicating each script per host would spread protocol conversions across plugins. A single Codex patch can touch several files. Antigravity model calls can outnumber user prompts.

## Decision
Keep Claude native. For explicitly selected Codex and Antigravity commands, package one shared Python 3 adapter per plugin using only the standard library. Run a declared plugin script directly. Pass data over stdin and set only verified Claude equivalents for plugin root, project root and session ID. Translate context, failures and timeouts within the host’s limits.

Follow ADR-0038 for file edits. Call the normalizer once per distinct successful Markdown destination. Never infer answers from prompts or session end from Stop. Reject unsupported routes unless the author explicitly drops them with a diagnostic. Test agy 1.6.0 as a candidate under ADR-0026. Keep packaging gated until live evidence and separate sign-off.

Keep T3 in project templates. Allow README.md.j2 to render to README.md, reject both files together and keep plain README.md literal.

## Consequences
Adapted packages require Python 3. The budget worker already uses it. Verify all 11 registrations across six builds, reporting unsupported cases separately. To roll back, disable routes and restore previous packages. Recover prior file edits separately from backups.

## Provenance / Links

- [SGO-171](https://linear.app/sgonai/issue/SGO-171) on `SGO-171-hook-runtime`
- Base at sign-off [10ee06a](https://github.com/DoctorMozg/weaft/commit/10ee06a0598eb6b810f7b996e6f89790fc203edc)
- No open PR at record time
- Recorded 2026-12-21T00:01:05Z
- Signed by drmozg@2026-12-20T23:59:59Z
