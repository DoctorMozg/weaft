---
status: accepted
date: 2026-12-15
deciders: drmozg
---

# License the whole project under MIT

<!-- mz-gov:agdr start -->
agdr_id: agdr-0037
timestamp: 2026-12-14T21:02:59Z
agent: claude-code
model: claude-sonnet-5-5
trigger: user-prompt
status: accepted
human_signoff: drmozg@2026-12-14T22:41:48Z
<!-- mz-gov:agdr end -->

## Status

Accepted. Amends [ADR-0011](0011-standalone-weaft-lint-cli.md).

## Context and Problem Statement

[ADR-0011](0011-standalone-weaft-lint-cli.md) Decision 14 put `weaft-hosts` and `weaft-lint`
under AGPL-3.0-only with a commercial option, like the rest of weaft. It accepted that AGPL
weakens adoption against MIT and Apache competitors. The decider has since moved the project to
MIT ([#26](https://github.com/DoctorMozg/weaft/pull/26)). This record replaces the license part
of Decision 14.

## Decision Drivers

- Adoption. AGPL holds weaft back against comparable MIT and Apache tools.

## Considered Options

- **A. Keep AGPL-3.0-only with the commercial option.** One model for code and paid licenses,
  at the cost of adoption.
- **B. Permissive for `weaft-hosts` and `weaft-lint` only.** Helps the two embeddable crates and
  leaves two license models in one workspace.
- **C. MIT for the whole repository.** One permissive license, and no paid license to sell.

## Decision Outcome

Chosen: **C**. It is the only option that removes the AGPL barrier for every part of weaft,
including the CLI that users install.

- Every crate and package in the repository is MIT.
- The commercial license option and the CLA are dropped.
- The rule in Decision 14 that held outside pull requests to `weaft-hosts` and `weaft-lint`
  until a wider contributor grant existed no longer applies.
- The rest of Decision 14, on crate versions, is not changed by this record.

### Reversibility

One-way for anything already published: a version released under MIT stays MIT.

### Consequences

- Good: companies with an AGPL ban can use and embed weaft.
- Bad: anyone may embed the host registry and rules in a closed product and share nothing back.
- Bad: there is no commercial license to sell.
- The `v0.1.0` GitHub release and every commit before #26 stay available under AGPL-3.0-only.
