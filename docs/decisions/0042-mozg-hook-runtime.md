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

## Installed hook observations on agy 1.6.1

The [SGO-177](https://linear.app/sgonai/issue/SGO-177/enable-and-validate-antigravity-plugin-packages) replay used the Antigravity translator and the shipped adapter at compiler base `a513c76`. It installed replay-only hook packages for `mz-base`, `mz-handoff`, `mz-knowledge` and `mz-memory` from Mozg port revision `bc4813d`. The packages contained the translated hook files and byte-identical port scripts with minimal fixture manifests. Strict validation, native installation and removal passed in a disposable Linux x86-64 profile. The normal package translator continued to reject all six unapproved registrations.

| Case | Installed behavior |
| --- | --- |
| New conversation | The four SessionStart scripts ran once each. Budget, handoff, vault and memory context reached the agent. |
| Resume | Resuming the same conversation left the startup-handler count at one. |
| `/compact` | The command completed in the original conversation and emitted no SessionStart event. |
| `/clear` | The next turn used a new conversation. The native SessionStart payload had the same fields as ordinary startup and no source discriminator. The adapter passed `startup` to the scripts. |
| Markdown write and edit | The real normalizer ran once per successful tool call and updated the note. The plain-text control stayed untouched. An unsuccessful edit delivered a native error and ran no adapter handler. |
| Handler failure | For SessionStart and PostToolUse, nonzero output was ignored. The turn and a later handler continued. The existing edit remained in place. |
| Timeout | The adapter killed its timed-out child before the one-second-later host deadline. In an inverted-deadline control the host dropped the result, but the child finished. The host deadline alone provides no child-termination guarantee in this runtime. |

The source's `startup|clear|compact` matcher still has unrepresented behavior. The handoff script uses `clear` for previous-terminal recovery and `compact` to mark a pending handoff. The adapter reports ordinary startup after `/clear` and sees no SessionStart event from `/compact`. Both automatic lifecycle routes remain gated. Package release still requires the exact installed-port qualification and sign-off in [ADR-0026](0026-antigravity-plugin-packages.md). Restricted agents remain subject to [ADR-0029](0029-antigravity-readonly-restrictions.md).

## Explicit handoff on agy 1.6.1

The [merged Mozg handoff change](https://github.com/DoctorMozg/mozg-pipelines-weaft/pull/2) saves a verified checkpoint before the user runs `/clear` or `/compact`. The installed `/mz-handoff:handoff` skill takes the exact worktree-relative path on resume.

The skill-only v0.93.0 package passed in separate disposable Linux x86-64 profiles with interaction-data sharing off. Both `t3=false` and `t3=true` passed the native terminal checks. `/compact` kept the conversation ID and the checkpoint bytes. `/clear` opened a new conversation. Explicit resume recovered the expected next step from each saved path and claimed only the named checkpoint. Each fixture uninstalled cleanly. The automatic reminder still requires a verified compaction signal.

## Hook replay after managed rollout preflight

On `agy` 1.6.1, all six registrations from [Mozg port `ae25332`](https://github.com/DoctorMozg/mozg-pipelines-weaft/commit/ae25332747e3e050d72c7af88b88a05df5282d55) passed in disposable replay packages through native install and the pinned v0.93.0 Python owner. The managed run passed the rollout preflight first. The installed commands, adapter and script bytes and modes matched the replay inventory. The fixtures carried no agents.

Each of the four startup handlers ran once and delivered its context. A second turn in the same conversation ran none of them. The Markdown write and edit each ran the normalizer once, retained the requested file changes, and added missing frontmatter with a notice. The plain-text write stayed intact and ran no normalizer. All four fixtures were removed through the owner that installed them. Explicitly dropped handlers recorded no invocations.

The two T3 modes use the same hook inputs. Neither full-port build emitted a package. The six hook qualification gates and all restricted-agent gates still applied. This replay verifies startup and successful Markdown file operations. Automatic clear and compact handling stays gated pending distinct lifecycle signals.

## Six-hook publication approval

`drmozg` approved publication of the six qualified behaviors on 2026-12-21. This approval covers `mz-base`, `mz-handoff`, `mz-knowledge`, and `mz-memory` on ordinary startup, plus `mz-knowledge` after a successful Markdown write or edit. It applies to Antigravity CLI 1.6.1 on Linux x86-64, the verified native and managed install routes, and unchanged inputs in either T3 mode.

The [approval fingerprint record](https://github.com/DoctorMozg/weaft/blob/master/crates/weaft-cli/src/commands/antigravity-hook-approval.json) binds the receiving events, source declarations, emitted replay commands, adapter, and installed scripts and modes. The replay bundle digest hashes one UTF-8 line per file, sorted by its package-relative path, in the form `<octal mode> <lowercase SHA-256> <path>\n`. This inventory includes the generated `hooks.json` and every file under `scripts/`, including the adapter. The minimal test manifest is outside the hook fingerprint.

The native adapter emits `startup` as the effective source on this runtime. The approval grants no separate `/clear`, `/compact`, or Stop behavior. Restricted roles remain fail-closed under [ADR-0029](0029-antigravity-readonly-restrictions.md). This approval satisfies the hook sign-off for the listed behaviors. Antigravity package activation and promotion of a complete default and T3 release remain subject to [ADR-0026](0026-antigravity-plugin-packages.md) and [ADR-0028](0028-hook-routes-and-release-publication.md). A replay fixture does not qualify as a release candidate.

`weaft package-antigravity-hooks` stages exactly the four approved hook-only packages. It checks the source declarations, generated hook file, adapter, selected scripts, and their output modes before writing the set to a fresh directory. The packages use the existing plugin names and are for clean isolated profiles under the pinned install routes. The ordinary collection build and release controls still apply separately.

On 2026-12-22, `drmozg` approved the combined handoff skill and six-hook bundle for clean native profiles and the tested managed hook-only baseline on Antigravity CLI 1.6.1. Codex (`gpt-6.2-sol`) proposed this scope in response to the remaining rollout work. `weaft package-antigravity-handoff` builds both T3 variants, checks the approved 72-file inventory including modes, and stages their identical payload. The Python owner recovered the exact hook-only generation after an interrupted replacement in both T3 cases. The installed bundle also passed live startup and Markdown checks through that owner. The approval excludes existing full Mozg profiles and the automatic clear and compact hooks.

## Consequences
Adapted packages require Python 3. The budget worker already uses it. Verify all 11 registrations across six builds, reporting unsupported cases separately. To roll back, disable routes and restore previous packages. Recover prior file edits separately from backups.

## Provenance / Links

- [SGO-171](https://linear.app/sgonai/issue/SGO-171) on `SGO-171-hook-runtime`
- Base at sign-off [10ee06a](https://github.com/DoctorMozg/weaft/commit/10ee06a0598eb6b810f7b996e6f89790fc203edc)
- No open PR at record time
- Recorded 2026-12-21T00:01:05Z
- Signed by drmozg@2026-12-20T23:59:59Z
