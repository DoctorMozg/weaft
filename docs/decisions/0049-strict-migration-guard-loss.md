---
status: accepted
date: 2026-12-26
deciders: drmozg
---

# Warn about guard loss and let authors require strict migration

<!-- mz-gov:agdr start -->
agdr_id: agdr-guard-loss
timestamp: 2026-12-26T12:58:46Z
agent: gov-artifact-writer
model: claude-sonnet-5-6
trigger: automation
status: accepted
human_signoff: drmozg@2026-12-26T14:13:08Z
<!-- mz-gov:agdr end -->

## Context and Problem Statement

Weaft 0.2.0 emits some skills and agents without their authored activation or tool guards. One manual-only skill became standing AGENTS.md prose, and Cursor omitted a Claude agent's exact tool allowlist. A baseline Mozg build emitted 115 Codex role prompts from sources with tool lists. Universal rejection would change the outcome of that build.

## Decision Drivers

- Preserve guards supported by the target's emitted kind and distribution scope.
- Make a loss visible in normal output and enforceable in migration checks.
- Keep established builds usable while authors review affected artifacts.

## Considered Options

- Reject guard loss by default. Require authors to supply an equivalent or exclude affected artifacts and their callers.
- Warn by default and add strict migration. Keep the current build outcome and let a migration job require guard preservation.
- Use a lint-only release gate. Even with full projection coverage, lint configuration cannot stop an ordinary build or ZIP publication, and its allowances can silence findings.
- Add a per-artifact loss acknowledgement. Authors can document specific exceptions, at the cost of durable syntax and ongoing review of widened permissions.

## Decision Outcome

Report each new guard loss as `WLC019 guard-not-enforced`. Ordinary builds, ZIP builds and previews warn. The opt-in `--strict-migration` flag makes WLC019 an error on those commands and on lint. A strict migration error exits nonzero, withholds the affected target on build and preview, and leaves unaffected targets on their usual path. Lint checks its usual target set, including implicit targets when the manifest omits them. Preview and ZIP each check the requested target. This choice preserves existing build outcomes and lets a release job require guard preservation. Existing hard errors and Antigravity's ceiling stay in effect. Lint's existing `--strict` does not escalate WLC019.

### What the check covers

Check skills and agents whose content would appear under the selected parameters, including merged AGENTS.md contributors and reached Codex role copies. Full drops and unrelated filtered artifacts produce no new guard-loss finding. Run the check for each parameter configuration that will be published.

| Source kind | Guard fields | Restrictive values |
| --- | --- | --- |
| Skill | `disable-model-invocation` / `disable_model_invocation`, `user-invocable` / `user_invocable` | Boolean `true` for the first field and `false` for the second |
| Skill | `disallowed-tools` / `disallowed_tools`, `paths`, scoped `hooks` | An authored nonempty denial, path selection or hook map |
| Skill | `context` and its `agent` selector | `context: fork`, including the explicit agent selector if supplied |
| Subagent | `tools`, `disallowedTools` / `disallowed_tools`, `readonly` | An authored tools allowlist including `[]`, a nonempty denylist, or `readonly: true` |
| Subagent | Scoped `hooks`, `permissionMode` / `permission_mode` | An authored nonempty hook map, `plan` mode or `dontAsk` mode |

Absent and inactive fields carry no guard. A recognized guard field with an invalid type or unsupported value reports a migration finding, including a quoted activation Boolean or a misspelled permission mode. Accept documented Claude string and list forms for tool names and paths at the portable position, with existing validation for target overrides. Existing hard validation stays in effect. Grant-only fields such as skill `allowed-tools` and subagent `mcpServers`, and valid permission modes other than `plan` and `dontAsk`, are outside this rule. Unrecognized keys keep their existing diagnostics. Passing strict checks the listed fields only.

For each guard, read the valid effective override on hosts that admit it, then the portable field. Compare aliases by logical guard within each authored block. Active conditional overrides keep ADR-0031 precedence over direct overrides. Identical aliases in the same block count once. Disagreeing aliases in the same block and simultaneous conditional writers of the same guard report an invalid value. Preserve existing override spelling rules for emission. An unsupported spelling cannot cancel a guard the host reads or supply an equivalent. For the two activation flags, if the portable field is absent, active Claude override intent also applies to other selected projections, even when other host blocks exist. That includes a restrictive native spelling weaft does not yet read or an invalid recognized activation value. When malformed selection leaves a restrictive or invalid activation value potentially in effect, report the identifiable field. A branch with a selector known to be false carries no guard for that run. An explicit portable value takes precedence over the fallback. Other host-scoped guards apply only to their host.

Preserve the listed Claude fields where documented. Claude plugin agents ignore scoped agent hooks and permission mode. Project-agent permission modes also depend on the parent session, so a passing check establishes that the compiler kept a documented control in the right scope. In a Claude agent with an explicit allowlist and memory, WLC019 reports documented tools the host adds outside the list unless the effective denylist removes them. For Claude readonly, combine authored and derived denials and evaluate the surviving tools, including documented memory additions. WLC019 reports a partial mapping when surviving tools can write or remain unknown. Keep WLC004's advisory contract. An empty tool list expresses a restriction and requires host and scope evidence to count as enforced. Keep the existing rejection of empty Claude target overrides. Cursor `readonly` cannot stand in for an exact tool allowlist. Merged prose and a Codex role prompt alone supply no enforcement. New Codex activation mappings require verification of the installed package contract.

Report the artifact, target, field and reason. Ordinary lint configures WLC019 under ADR-0015 §4. Build and preview always show the new warnings. The opt-in migration error is independent of lint severity and allowances. Retain applicable WLC003 findings and existing WLC004 advisories. Their allowances apply only to their own rule. WLC005 stops reporting the newly recognized source fields as unknown. Projects that want to fail on guard loss can add a WLC019 lint gate or use strict migration. Category-wide WLC levels also apply in ordinary lint.

Authors can select a verified representation or exclude the artifact using existing target and condition controls. Review prose references to excluded skills. When a workflow still dispatches an excluded role, it must change its caller or dispatch condition under ADR-0033. The current Mozg Codex target is expected to fail the optional strict check and still build in ordinary mode.

### Consequences

- Ordinary builds can still publish content with fewer restrictions. Authors will see the loss in build output and can opt into enforcement for a port or release. Claude builds will start emitting guards that were previously ignored. Review the changed Claude output when upgrading. A strict run cannot protect a host from a tool or hook limit authored solely for another host.
- The check covers this run's output plan. Previous host files, source maps, and archives may survive either a withheld build or a successful exclusion. Qualify a release in a fresh destination and publish only after a successful command.
- The flag, rule ID, recognized guard positions, exit status and withholding behavior become compatibility contracts when released. Coverage changes belong in release notes. Retiring the flag or its withholding behavior requires a breaking release and migration guidance. ADR-0020 covers rule identifiers and bad releases. A prior installed package must be replaced by its owner.
- The warning-only default remains in force until a later decision changes it. This release adds no source-level permission waiver.

### Confirmation

Cover the guard table, invalid types and values, alias conflicts, portable and conditional activation precedence, and Claude memory with and without a denial for added tools. Cover an emitted Codex role with no dispatch caller and a dependency-only role that ships only when reached. Verify warning-only builds, strict withholding, strict lint independent of configuration, existing `lint --strict` and WLC003 behavior, WLC005 reclassification, and exclusions including a caller that still dispatches the role. Test reused and fresh output destinations. The ordinary Mozg build should exit 0, with unchanged Codex output and Claude changes limited to newly preserved guards. Confirm scope against host documentation and emitted files. Installed runtime enforcement is a separate check.

## Pros and Cons of the Options

### Default rejection

It protects consumers without a flag. It also makes current builds fail or requires authors to remove affected projections and repair the callers before upgrading.

### Warning with an opt-in check

It preserves the default build outcome and gives release jobs an enforcement switch. Users can miss warnings, and permissive output remains publishable outside strict mode.

### Current lint configuration

It needs no new CLI flag and can persist severity in a project. It does not cover all output paths or prevent build publication, and allowances can silence configured findings.

### Per-artifact acknowledgement

It records specific exceptions. Like the warning-only default, it permits lossy output. It also adds schema and maintenance cost for exceptions.

## More Information

- [SGO-251](https://linear.app/sgonai/issue/SGO-251)
- [Claude skill frontmatter](https://code.claude.com/docs/en/skills#frontmatter-reference)
- [Claude subagent fields and scope](https://code.claude.com/docs/en/sub-agents)
- [Claude subagent memory](https://code.claude.com/docs/en/sub-agents#enable-persistent-memory)
- This decision extends ADR-0015 §4 and amends ADR-0032 D6 for the listed Claude guard fields and positions. ADR-0032's exclusions for plugin-agent fields, ADR-0031 and ADR-0033's selection rules, and ADR-0029's separate contract still apply.

## Provenance / Links

- **Branch**: SGO-251-preserve-activation-and-tool-guards
- **Status**: Implemented.
- **Decision recorded**: 2026-12-26T14:13:08Z
- **Human sign-off**: drmozg@2026-12-26T14:13:08Z
