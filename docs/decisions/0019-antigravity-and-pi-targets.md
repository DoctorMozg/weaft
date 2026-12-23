---
status: accepted
date: 2026-12-13
deciders: drmozg
---

# Compile Antigravity and Pi customizations

<!-- mz-gov:agdr start -->
agdr_id: agdr-2026_12_13_govern_host_targets
timestamp: 2026-12-13T12:20:31Z
agent: Codex
model: gpt-6.2-sol
trigger: user-prompt
status: accepted
human_signoff: drmozg@2026-12-13T15:34:58Z
<!-- mz-gov:agdr end -->

## Context

Antigravity is registered but emits nothing. Pi is absent from the registry. The two hosts need real output for skills and supported judges in artivideo's preplan. Its current judge transport requires Bash. The readonly variant described here requires a revised tool path or the single-agent workflow. Pi's optional extension, Antigravity's rule scopes, and restrictions on judge tools affect whether the emitted files are usable. The accepted host ZIP decision defines the boundary for runtime installation. Arti consumes the compiler's finished output.

## Options

| Decision | Considered alternatives | Proposal |
| --- | --- | --- |
| Keep the current host set | Preserves current implicit-all builds and their output. Users continue manual installation and skill reconciliation. | Extend the host matrix and make the two new output contracts explicit. |
| Antigravity instructions | A merged root `GEMINI.md` or `AGENTS.md` retains authored section order and root-relative includes within one file budget. Both root names have documented remote discovery. Modular rules keep source files independently addressable and need a valid trigger. Outputting both would duplicate context. | Emit one `.agents/rules/{name}.md` per instruction with `trigger: always_on`. Recognize `GEMINI.md` in native lint. |
| Pi subagents | Use an independent target ID for the extension, always emit agent files, infer extension state from global settings, use a typed compile option available to every command, or opt in from the manifest on the existing Pi target. A typed option gives an installer direct variant selection at the cost of command and library plumbing. | One Pi target with a versioned manifest opt-in. The same source can be rebuilt without remembering command switches. An installer can choose an authored manifest variant when staging a deployment. Core Pi emits skills. Pi instruction files are outside this decision. |
| Arti compatibility | Always install links, skip every skill from an inherited directory, or compare the actual host winner and the compiled bundle. | Skip only a proven equivalent winner. Install a variant only at a documented destination where it will take effect. When that cannot be established, leave the working install in place and report the unresolved artifact. |

## Compiler contract

**Antigravity.** Emit portable `.agents/skills/{name}/SKILL.md` plus planned assets, modular always-on rules, and `.agents/agents/{name}.md` with `subagent: true` and `mainAgent: false`. Set `invoke_subagent` as the dispatch primitive. Avoid agent-identifying `name` frontmatter in rule files. The official runtime documents a 24,000-byte per-rule cap after includes and a separate aggregate token budget. Accept a rule through 24,000 emitted bytes and report the hard-byte failure at 24,001. Modular rules resolve includes relative to the emitted rules directory and do not promise cross-file order or remote discovery. Source instructions for this target must be independently readable with paths for the emitted location. Host-expanded includes and aggregate behavior remain runtime considerations. Native discovery recognizes both modular rules and `GEMINI.md` without double-counting an emitted rule. Stay with always-on canonical instruction semantics. Antigravity plugin manifests stay deferred. Promote other artifact cells only when separately verified and requested.

**Pi.** Emit `.pi/skills/{name}/SKILL.md` and assets. Project `targets.pi.subagents: pi-subagents-0.90.0` asserts the installed unscoped `nicobailon/pi-subagents` contract. Omission selects base Pi. Invalid values fail with a manifest diagnostic. The selected capability view controls placement, template support, lint and token output together with the same target ID and `dist/pi` root. Enabled builds emit `.pi/agents/{name}.md` and use `subagent({ agent, task })` when the extension exposes it, including lazy activation where applicable. Templates use the existing host support predicate for a single-agent path when the whole Pi subagent capability is off. This predicate describes the kind. The rendered Arti workflow also chooses the single-agent `arti judge-packet` path when the active session cannot use dispatch after any applicable activation, or the intended judge cannot be verified. `weaft targets` lists base registry views and documents the Pi opt-in. `tokens` uses the selected view and reports body counts. The Antigravity rule cap is enforced on the framed bytes. Compiler inputs come from the source and explicit options. Emitted lint recognizes both Pi layouts from the output alone. Native lint retains the existing primary reader for shared paths, with explicit host selection when needed. Initially enable only project layouts. Collection-scope cells follow the established drop rules and emit no host marketplace packages.

**Target selection.** Omitted and empty `targets.supported` continue to select all hosts, now including live Antigravity and Pi. This adds outputs, diagnostics and token totals and can fail rendering or budget checks on old source. A direct build may already have written another host before that failure. To build only for the previous emitting hosts, pin `claude-code`, `cursor`, `agents-md`, `opencode`, and `codex` and use a fresh output tree. This constrains implicit selection. Explicit `--target` retains its existing behavior. A default preview uses the first selected target. Reproducing earlier Drop diagnostics requires the previous compiler. The `init` default target list stays unchanged.

**Tool restrictions.** Map proven read-only tools explicitly. Emit closed allowlists and disable ambient extension or MCP paths where a restriction requires it. Reject restrictions that cannot be represented without giving the runtime more tools. Never omit a restricted allowlist as fallback. For Pi 0.90.0, emit parser-tested comma scalars and parser-tested quoted empty `extensions` and `subagentOnlyExtensions` for restricted agents. For Antigravity, use pinned tool names and explicit inheritance settings. Inspect the raw authored field when distinguishing omitted and explicitly empty tools. The host-wide tools flag promises a usable native allowlist, and the readonly flag describes a dedicated native readonly field rather than enforcement by tool selection. Keep `agent.tools` as the authored canonical list. Update the stock init template and subagent documentation to describe allowed operations on the new targets. Existing sources that print `agent.tools` as callable host tool names must use host-specific names or describe allowed operations before targeting Antigravity or Pi. Verify rendered prose and the emitted allowlist together. An incompatible readonly-plus-shell request fails the target build with a named diagnostic. Arti publishes only a successful staged target and does not publish a companion skill that may dispatch an unavailable judge. A skill-only configuration must disable that dispatch path. Validate native enforcement before making the restricted variant available for deployment.

## Installation contract

Use post-merge output bytes and copied assets. Use the paired compiler CLI and source ZIP staging workflow in ADR 0017. That packaging boundary supersedes the older proposal to link compiler crates directly into Arti. The installer evaluates effective Antigravity manifest entries and Pi skill sources, including include/exclude and scope rules. Skip a skill link only if the host's effective candidate is the same compiled bundle. Leave host-specific subagent installation independent, and require success of any Claude install on which a skip depends. If an effective candidate differs and the proposed destination will not win, report a collision and refuse the affected artifact. An unreadable or unmodeled discovery path has unknown eligibility. Do not claim an inherited skip or successful deployment under that uncertainty, preserve the prior working install, and report the missing evidence. An excluded provider is ineligible, so a documented native winner may be installed.

Resolve the entire install transaction by normalized final destination, including overlap between Codex and Antigravity under `.agents/skills/`. Equivalent full bundles can share ownership. Different bundles need distinct, verified effective destinations. Refuse the affected deployment before mutation when both hosts require one path. Retiring or rolling back one host must preserve files still needed by another.

Before publication, verify resolved judge identities and restrictions in a private projection of the intended final runtime profile. Include Antigravity's repo-personal precedence and Pi's per-name overrides, child-only defaults, and host-required extensions. An expected filename alone cannot establish that the runtime invokes the intended restricted judge. Select the single-agent path when verification fails, or refuse deployment of the dispatch workflow when fallback cannot be verified. Existing Pi extension discovery can read Antigravity agents under `.agents/`. For every restricted Antigravity agent that a configured Pi extension can discover in the workspace, require an eligible, verified Pi winner in `.pi/agents/` or an effective exclusion or separate scope. If neither is proven, leave the previous working installation in place and refuse the affected workspace deployment. Cover disabled, filtered, untrusted and absent counterpart cases based on the actual enabled runtime and discovery scope. The installer is currently specified in artivideo's preplan. Skill deduplication does not deduplicate instruction files. Antigravity can cumulatively load equivalent modular rules and an existing root `AGENTS.md`.

## Reversibility and confirmation

The host output paths and Pi opt-in become compatibility commitments when shipped. Keep the old Antigravity ID, append Pi, and keep both out of init defaults. A runtime extension remains user-selected.

A base-only build guarantees zero newly emitted Pi agents in a fresh output tree. Reusing a directory can retain earlier files even when the new sourcemap omits them. Arti only deploys a fresh successful staged output as defined in ADR 0017. Compare against recorded prior ownership and retire obsolete unchanged managed files, including a previously enabled Pi agent or a previous Antigravity rule. Leave user-owned and user-modified files intact. Resolve inheritance and foreign-agent precedence after those planned changes. Publication and rollback must preserve safe discovery at every visible step. Establish the verified Pi winner or isolation before making a foreign Antigravity agent discoverable. Retire or isolate the foreign definition before removing the Pi winner. Use an isolated activation boundary or decline publication if live discovery could observe an unsafe intermediate state. Apply the same rule during failure recovery.

Retain the previous deployment generation, including exact managed bytes, link targets, ownership, and selected compiler, ZIP, host options, and effective inputs. Restoring a generation uses the retained bytes and links even if live parameters have changed, after checking that the current runtime profile still supports its restrictions. Failed publication must preserve or restore the previous usable generation.

1. Verify native and emitted fixtures, registry order, init defaults and both omitted and empty target selection. Check deterministic fresh outputs and source maps. Exercise enabled → base → rollback against the same installer-owned destination, including a user-managed file and a discoverable legacy agent. Test Codex and Antigravity shared destinations in both install orders, with equal and different bundles and rollback while the other host retains ownership. Change a live parameter before rollback and verify exact prior bytes, links, and ownership. Inject a publication failure between agent changes and verify no intermediate state exposes the foreign judge. Preserve asset bytes in each scope.
2. Verify Antigravity 1.5.30 workspace discovery and launch a scratch child with `invoke_subagent` in the selected profile. Inspect its resolved definition, callable tools, command policy, and inherited MCP/customization state before evaluating a harmless read. Check that only approved tools and documented messaging are present and that the standard agent scaffold does not advertise unavailable tool names. Exercise omitted and empty restrictions, conflicting authored tools, and the 24,000/24,001-byte rule boundary.
3. Verify Pi 1.7.0 with unscoped pi-subagents 0.90.0 in a trusted scratch profile. Check both views, effective callable tools including runtime-added ones, extension and MCP channels, and launch/profile overrides. Seed a child-only default, a per-name override, and a required extension. Exercise the active-session fallback with an enabled build and dispatch unavailable. Confirm the selected filename and a harmless read. Verify an invalid restriction fails its target and cannot publish the paired dispatch skill. If workspace-agent enforcement is unavailable or unverified on either pinned profile, withhold the restricted variant. A build without restricted agents can retain confirmed skill and instruction output when its templates select a verified single-agent path.
4. Verify arti dry-run outcomes and reasons for equivalent, differing, excluded and unknown winners. Exercise version- or scope-specific destination choice, aliases, a failed Claude prerequisite, distinct subagents, and a repo-personal agent shadowing the intended judge. The installer test waits for that entry point.

## Related records

Extends ADR 0003's capability registry and RFD 0001's deferred Antigravity mapping. Consumes the runtime host tree contract in ADR 0017. Uses the emitted discovery safeguards from the extended lint ADR.

Sources: [Antigravity discovery](https://antigravity.google/docs/customization-discovery/), [Antigravity rules](https://antigravity.google/docs/rules/), [Antigravity custom agents](https://antigravity.google/docs/subagents/), [Pi skills](https://github.com/earendil-works/pi/blob/main/packages/coding-agent/docs/skills.md), [pi-subagents v0.90.0](https://github.com/nicobailon/pi-subagents/tree/v0.90.0).

## Amendment: Antigravity and Pi are listed explicitly (2026-12-23)

<!-- mz-gov:agdr-amendment start -->
agdr_id: agdr-adr-0019-amendment-2026-12-23
timestamp: 2026-12-23T19:42:03Z
agent: Claude Code
model: claude-opus-5-6
trigger: user-prompt
status: accepted
human_signoff: drmozg@2026-12-23
<!-- mz-gov:agdr-amendment end -->

This replaces the rule in **Target selection** that an omitted or empty `targets.supported` selects
all hosts. It now selects `claude-code`, `cursor`, `agents-md`, `opencode` and `codex`. Antigravity and
Pi build only when the project lists them, or when `--target` names them. Confirmation 1 checks both
forms against the five-host set.

**Why.** Under the original rule, a v0.1.0 project without a list failed to build after an upgrade if it
had a subagent with `tools` or `readonly`, because Antigravity rejects those restrictions with `WLC018`.
The quickstart example without its list showed this. Upgrading should not break a build for a host the
project never asked for.

**Options.**

| Option | Result |
| --- | --- |
| Keep selecting every host | No code change. Existing projects fail until they add a list. |
| Select every host and turn the implicit `WLC018` into a warning | Builds pass, but an unasked-for host is silently incomplete. |
| Leave Antigravity and Pi out of the implicit set (chosen) | Existing projects keep building. Projects that want the two hosts add them to the list. |

**Consequences.** Each host declares whether it is implicit in `HostCapabilities::implicit_target`, so a
new host has to make the choice. A plugin or artifact cannot add Antigravity or Pi on its own: its list
only narrows the project's hosts. `targets.pi` options without `pi` in the project list have no effect
unless the build passes `--target pi`. Adding a host to the implicit set later is a breaking change.
