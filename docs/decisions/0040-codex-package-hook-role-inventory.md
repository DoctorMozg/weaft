# 0040. Use hook outcomes for Codex package role counts

<!-- mz-gov:agdr start -->
agdr_id: agdr-0040
timestamp: 2026-12-18T22:22:32Z
agent: Codex
model: gpt-6.2-sol
trigger: user-prompt
status: accepted
human_signoff: drmozg@2026-12-18T22:49:16Z
<!-- mz-gov:agdr end -->

## Status

Accepted. This amends ADR-0027, determination 5.

## Context

ADR-0027 D5 says that `weaft tokens` ignores hook documents. ADR-0033 requires an eligible package before a Codex role can be emitted as a reference file. A translated hook can be the only non-role contribution that qualifies a package.

On the reviewed S5 revision, a valid hook-only package contributes a role row. A rejected translation or invalid invocation parameter can remove that row and leave `tokens` with no diagnostic and exit status 0. Keeping hooks entirely outside role inventory would avoid that diagnostic policy, but it would omit roles from valid hook-backed packages that can ship. The observed cases are recorded in SGO-93, review-0098 F5 and F6.

## Decision

The Codex collection reference-role inventory uses the existing package admission and hook translation outcomes for a selected, Codex-enabled package when any of these conditions holds:

1. The package declares an own role eligible for Codex reference-file placement.
2. A selected package render site has attempted to dispatch an eligible local dependency role. Reuse the actual lookup evidence, including attempts observed before a render later fails. A declared dependency by itself is insufficient here.
3. At host and placement selection, the hook is the package's only possible contribution that can establish package eligibility. The package also has both a selected renderable package-root Markdown input and at least one direct declared local dependency that can supply an eligible Codex reference role. Use this condition before parameter coercion or translation so a failed prerequisite cannot hide a root-only caller. Root Markdown does not establish eligibility by itself.

The third condition is conservative. With a potential hook-only package and an eligible direct dependency, plain root Markdown can surface a rejected prerequisite even if it would never dispatch. A package with a skill selected to contribute to the Codex package uses conditions 1 and 2. In that package, an unused dependency and plain Markdown site do not make a rejected hook reportable. A skill eligible only on another host does not disqualify condition 3. Lookup and final counting still follow actual reach under ADR-0033, including nested dependencies.

A surviving translated hook can qualify a package. An admitted empty translation or deliberate withdrawal provides no hook contribution and does not fail the query. The exception adds no non-failing hook diagnostics to `tokens`, including route notices for surviving translations. A failed translation in scope reports the publisher's hard `WLH006` findings once per finding with the host, package, authored hook file and JSON pointer where available. It withholds the affected package's role copies and exits 1, including for a package with a valid skill and an eligible own or reached role. The ordinary skill row can survive. An unrelated package's emitted role cannot turn a package's rejected hook into a reportable failure.

Parameter coercion precedes translation. When both counting paths encounter the same source-unit error, ordinary counting reports its existing diagnostic once per unit across the invocation, with its current format. When Codex inventory is the only path that encounters a parameter coercion failure in scope, it reports the existing code and payload once for the owning unit and identifies the affected Codex host. The affected role copies are omitted and the query exits 1. In both rejection cases, finalized independent copies still count once per authored role source.

Hooks produce zero token rows and are never executed by the inventory. The exception leaves project scope, other hosts, shared source validation, excluded-package selection and publication command behavior under their current contracts.

## Consequences

The revised behavior can change stderr and exit status for Codex collection queries whose role inventory previously disappeared silently. Hook withdrawal and route notices remain available through the existing publication commands. Reverting this policy and its eventual implementation restores the old CLI behavior without a data or package format migration.

Verify through the normal CLI entry point.

- A valid hook-only package with an own role, and one with root Markdown that reaches an eligible role in a direct declared dependency, each count the finalized role. A rejection in either case retains the applicable preview `WLH006` details, even with zero eligible role rows. Deliberate withdrawal and admitted empty output add no role by themselves, add no hook advisory, and exit 0 when there is no other error.
- A mixed skill and hook package with a rejected hook and an eligible own or reached role keeps its ordinary skill row, reports `WLH006`, withholds its role copies and exits 1. With only an unused eligible dependency and plain Markdown, the same hook is quiet in the token query. Add an independent package that emits a Codex role to each case and check that the first package’s result does not change.
- In a hook-only Alpha package, root Markdown conditionally dispatches to Beta based on a Boolean. The valid value counts Beta's role. An invalid value reports one `weaft::param::type_mismatch` with the existing payload, Alpha as the failing unit and Codex as the inventory host. Declare Codex first in Alpha’s supported host list and give Alpha an ordinary artifact eligible only on the second host. A Codex-only query still reports one attributed error. The two-host query reports one error in the existing ordinary format, with no additional inventory report. An applicable parameter coercion failure yields no hook translation finding for the unreached translation.
- In the hook-only Alpha case, replace the root caller with plain Markdown. Success counts no dependency role. Failure still reports the rejected prerequisite. Remove the eligible direct dependency or the root input and confirm ordinary token behavior. With otherwise clean inputs, verify an untranslatable hook adds no hook error or row when the package is Codex-disabled, excluded, flat project scope, or queried only on another host. Malformed source still fails project loading with its source attribution even when the package is excluded.
- Have another beneficiary finalize a copy of the same authored role. A package-local failure must leave exactly one role row from the surviving copy.


## Links

- Amends [ADR-0027, determination 5](0027-structured-hooks.md#determinations)
- [ADR-0033, determinations 1, 5 and 6](0033-codex-subagent-packaging.md#determinations)
- [ADR-0028, publication route notices](0028-hook-routes-and-release-publication.md#determinations)

## Provenance / Links

- Implementation pending.
- Decision recorded 2026-12-18T22:51:03Z.
- Human sign-off `drmozg@2026-12-18T22:49:16Z`.
