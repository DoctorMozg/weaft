---
status: accepted
date: 2026-12-14
deciders: drmozg
consulted: pipeline-advisor (record relationship, D15 handling); critic panel and codex/gpt-6.2-sol (iteration 1)
informed: weaft users installing from registries
---

# Release distribution: prebuilt binaries, npm, PyPI, crates.io and one workspace version

<!-- mz-gov:agdr start -->
agdr_id: agdr-2026_12_14_govern_release_distribution
timestamp: 2026-12-13T20:18:06Z
agent: gov-artifact-writer
model: claude-opus-5-5
trigger: user-prompt
status: accepted
human_signoff: drmozg@2026-12-14T01:14:12+04:00
<!-- mz-gov:agdr end -->

## Context and Problem Statement

weaft ships only as source: `cargo install --path` or `--git --rev`. Users without a Rust
toolchain, including most CI that would run `weaft lint`, cannot install it. ADR-0011 D15 makes
"a decision on prebuilt binaries" a condition of the first crates.io release and recorded it as
deferred "to post-CI" (`0011:539, 545-551`). CI workflows now exist in the working tree but have
not yet run on GitHub. No weaft name has been published anywhere. On 2026-12-13T20:44Z, PyPI
`weaft`, npm `@doctormozg/weaft` and unscoped `weaft` all returned 404, as did all five crates on
crates.io. The `doctormozg` npm org exists and already holds `@doctormozg/orno`. The workspace
builds two executables, `weaft` and `weaft-lint`, from five crates whose versions diverge:
`weaft-cli`, `weaft-core` and `weaft-targets` at 0.1.0, and `weaft-hosts` and `weaft-lint` at
0.2.0 under ADR-0011 D14 and ADR-0018:124.

How should weaft reach users, under which names and versions, and with what trust model, given
that the first publication of a registry name or version cannot be taken back?

## Decision Drivers

Weighted by the decider in this order (brief, 2026-12-14):

1. **Irreversibility.** Registry names and published versions are permanent. npm and crates.io
   cannot replace a version, and PyPI never reuses a filename. Choose what is safe to keep forever.
2. **Supply-chain safety.** No long-lived publish tokens, checksummed artifacts, pinned actions,
   and a human gate before anything goes public.
3. **Low release burden.** One tag, one version, one workflow, and few manual steps per release.

**The decider's goal, not a weight.** The request that started this work (2026-12-13) asked
for releases on npm and PyPI and for every platform. The scope answer that day added crates.io,
`install.sh` and the Action. So "users without Rust can install both commands" is a threshold
the decider set, not something the drivers derive. D15 would also accept "not now". Where the
decider's channel choices go against driver 1, this record says so (D4).

## Considered Options

The decision has six parts. The decider chose D1–D3 on 2026-12-13. D4–D6 were weighed in this
revision.

**D0. Whether to ship prebuilt binaries now**
- A. Ship them (D1–D6 below).
- B. Status quo: source only, `cargo install --git --rev`. D15's item stays "not now".

**D1. npm naming**
- A. Scoped: `@doctormozg/weaft` launcher plus `@doctormozg/weaft-<os>-<cpu>`, orno's scheme.
- B. Unscoped: `weaft` plus `weaft-<os>-<cpu>`.
- C. Hybrid, esbuild-style: an unscoped `weaft` launcher plus scoped platform packages.

**D2. Package contents**
- A. Both executables in one archive and in one npm or PyPI package.
- B. `weaft` only; `weaft-lint` stays `cargo install`.
- C. Separate archives and packages per executable, each with its own version.

**D3. Versioning**
- A. One workspace version for all five crates (0.2.0) and one `vX.Y.Z` tag.
- B. The tag follows `weaft-cli`; `weaft-hosts` and `weaft-lint` keep their own versions.
- C. Two tag streams (`weaft-v*`, `weaft-lint-v*`), each with its own release.

**D4. Channels, crates and targets**
- A. Everything at once: GitHub Release archives, `install.sh`, the Action, npm, PyPI and all five
  crates, for six targets.
- B. Reversible first: GitHub Release archives, `install.sh` and the Action now; registries in a
  later release.
- C. As A, but crates.io gets only `weaft-hosts` and `weaft-lint` (ADR-0011's set), and
  `weaft-cli` is not on crates.io.
- D. As A, but four targets (orno's set, no macOS x64 or Windows arm64).

**D4b. Release tooling**
- A. A hand-written workflow, npm packer and wheel builder, adapted from orno.
- B. Generated: `dist` for archives and installers, `maturin` (`bindings = "bin"`) for wheels,
  `cargo-binstall` metadata for Rust users.

**D5. Publish gate**
- A. Repository variables only (per registry, default off).
- B. Protected GitHub environments with required reviewers, plus the variables as a kill switch.

**D6. Relation to ADR-0011 D15**
- A. Close only the prebuilt-binaries item; every other D15 item stays a precondition of publish
  approval.
- B. Treat this ADR as satisfying D15 as a whole.
- C. Keep D15's preview-label rule, or supersede it.

## Decision Outcome

Chosen: **D0-A, D1-A, D2-A, D3-A, D4-A, D4b-A, D5-B, D6-A with D15's preview label
superseded.** D1–D3 publish the fewest names that must be kept forever, every artifact is
checked against one version, and nothing becomes public until a human approves a run that was
already smoke-tested.

**D0 — Ship.** The status quo is the best option on all three drivers, because it publishes
nothing and has no release to run. The decider rejected it: the request was to ship.

**D1 — Scoped npm names.** `@doctormozg/weaft` plus six
`@doctormozg/weaft-{linux,darwin,win32}-{x64,arm64}` platform packages. All three options publish
seven packages. What differs is the claim. A takes one namespace. B takes seven first-come names.
C takes one first-come name, and it is the shortest and most squattable one. The scope matches
orno, so both projects share one npm org and one publishing setup. That org is a shared trust
domain: membership, 2FA and token policy cover both projects, and a compromise reaches both.
Users bind to `@doctormozg/...` in their configs, and the decider accepts the personal scope as
permanent. Moving to another scope later means deprecating these names and republishing under
new ones. Unscoped `weaft` is left unclaimed. PyPI has no scopes, so the name there is `weaft`.
crates.io uses the existing crate names.

**D2 — Both executables in one package.** Every archive and npm platform package holds `weaft`
and `weaft-lint` at its root. Every platform wheel holds them under `weaft/_bin`. D15 needs a prebuilt `weaft-lint` for its standalone
audience, so B fails the threshold. A is the smallest option that meets it. ADR-0018 embeds
`weaft-lint` in `weaft` and pins their versions to each other (`0018:50`). C would publish twice
the names for a pair that cannot drift. The pairing guarantee covers archives, npm platform
packages and platform wheels. It does not cover the `py3-none-any` fallback wheel, which runs
whatever `weaft` and `weaft-lint` it finds on `PATH`, looks each one up separately, and does not
check their versions. The fallback was kept over two alternatives:
- No fallback: pip would fail on unsupported platforms with "no matching distribution", which
  names no remedy.
- An sdist: it would need cargo at install time.

The fallback instead prints the cargo command.

**D3 — One workspace version.** All five crates take `version.workspace = true`. One `vX.Y.Z` tag
versions the archives, the npm packages, the wheels and the crates.
- All four internal crates in `[workspace.dependencies]` are pinned exactly (`=X.Y.Z`), and so is
  `weaft-hosts` in `crates/weaft-lint/Cargo.toml`. With exact pins, a published crate never
  resolves a sibling from a later patch release.
- cargo rejects a path dependency whose version fails the requirement. This was run on
  2026-12-14: with `weaft-hosts` at 0.3.0 and a `^0.2.0` pin, cargo refused with "failed to
  select a version". `docs/release-checklist.md` lists every bump site.
- This amends the first sentence of ADR-0011 D14 ("`weaft-hosts` and `weaft-lint` have their own
  versions, not `version.workspace`"). The licence and CLA text in D14 stands.
- ADR-0018:124's order stays: hosts first, then lint with an exact hosts pin. Its
  separate-authorization rule also stays. Only "the targeted 0.2.0 registry release follows the
  audited 0.1.0" is amended. 0.1.0 was never published, so the first release is the 0.2.0 line,
  starting with `v0.2.0-rc.1`.
- D15's SemVer lines (`0011:336-337, 354-355`) stand as written. Under one version, a minor bump
  also follows API breaks in core or targets. The "two minor releases" deprecation window for
  `weaft-lint` CLI changes counts releases, not months, so it can be shorter in calendar time.
  The decider accepts that.
- release-plz and cargo-release were considered for B and C. They would automate independent
  bumps, but each artifact would still carry two versions to check against.

**D4 — Everything at once, six targets.**
- **Channels:**
  - GitHub Release archives named `weaft-<tag>-<target>.tar.gz` (`.zip` on Windows), each with a
    `weaft-<tag>-<target>.sha256` sidecar. `release.yml` renames the sidecar to `<archive>.sha256`
    for `python/package_wheel.py`.
  - `install.sh` and the composite Action `DoctorMozg/weaft`.
  - npm, PyPI `weaft`, and crates.io with all five crates.
- **Targets:** `x86_64` and `aarch64` for each of `unknown-linux-musl`, `apple-darwin` and
  `pc-windows-msvc`. macOS builds set `MACOSX_DEPLOYMENT_TARGET=11.0`, an explicit floor. The
  wheel packer reads `LC_BUILD_VERSION`, which the linker writes only for targets from 10.14 up,
  and rustc's x86_64 default is 10.12. Release builds use `--locked`.
- **Wheels:** the Linux builds are static musl, so each ships under both a `manylinux_2_17` and a
  `musllinux_1_2` tag. That makes 8 platform wheels plus the fallback, 9 in all.

**D4-A overrides driver 1, and is recorded as such.** Against the ranked drivers, B and C both
beat A on irreversibility, which ranks first. B meets the threshold through the archives,
`install.sh` and the Action. A wins only on release burden. The decider chose A anyway, for
reach: npm, PyPI and `cargo install` users are who the request named. The override is bounded. Each registry has its own required reviewer and variable from the
first tag (D5), so the decider can approve the release and hold any registry. On the first
release, npm and crates.io have one more hold point: skipping their hand bootstrap leaves the
name unclaimed. Holding crates.io also holds npm and PyPI, which wait for it.
- **B (reversible first)** would give up the registries the request named, and it needs a second
  release ceremony later (driver 3).
- **C (two crates)** was rejected for reach, and choosing A reverses ADR-0011:338 ("weaft-core is
  not published"). `cargo install weaft-cli` is the Rust install, and it is the fallback every
  npm and PyPI message names. It needs `weaft-core` and `weaft-targets` on crates.io, because a
  crates.io crate cannot depend on path or git crates. C would leave Rust users on `--git`. The
  cost of A is three more permanent names and a public Rust API for core and targets, with no
  stability promise beyond SemVer 0.x. Merging the three crates into `weaft-cli` before the first
  publish would save two names, but it would undo the workspace's crate boundaries (ADR-0001)
  only to save names. The exit for an unwanted crate is to `cargo yank` every version and add a
  README note. The name stays taken.
- **D (four targets)** would save two runners. But macOS x64 is still sold and still in CI images.
  Windows arm64 needs no native build: it is cross-compiled (weaft has no C dependencies) and
  smoke-tested on `windows-11-arm`. The decider chose six targets on 2026-12-13.

**D4b — Hand-written tooling.**
- `dist`'s npm installer downloads the archive at install time instead of shipping platform
  packages. That breaks `--ignore-scripts` and offline installs, and puts a GitHub fetch inside
  every `npm install`. `dist` also has no PyPI output.
- `maturin` covers only PyPI, and it rebuilds per target instead of wrapping the verified
  archives.
- orno's workflow already runs this pattern in production. Adapting it costs less than adopting
  two generators and accepting their models. The cost is about 900 lines of workflow and packer
  code that this project maintains.
- `cargo-binstall` metadata is cheap to add later. It is deferred because the threshold does not
  need it.
- The `dist` and `maturin` facts were not re-verified against their 2026-12 releases.

**D5 — Protected environments, with the variables as a kill switch.**
- **Tag push.** Every archive is built into a **draft** release, and the same bytes are passed
  to the packaging jobs as workflow artifacts, so no job reads the draft. All seven npm tarballs
  and all nine wheels are packed from them and smoke-tested:
  - the npm launcher is installed alone, with all six platform tarballs offered, and must pick
    its own platform package;
  - every wheel runs both commands, plus `weaft init` and `weaft build`;
  - the musl wheels also run on Alpine.

  Nothing is public yet.
- **Approval.** `publish-release` runs in the `release` environment, which needs a required
  reviewer. This approval exposes the release, `install.sh` and the Action, and it starts every
  automated registry job.
  - `install.sh` ships as a release asset. The README installs it from
    `releases/latest/download/install.sh`, so a push to `master` never reaches curl users.
  - Approval un-drafts the release and runs `verify-install`: `install.sh` and the
    version-pinned Action, on Linux, macOS and Windows, and asserts each installed version. A
    stable release becomes `releases/latest` at approval, before `verify-install` runs, but only
    if it is the newest published stable release. Each approval points `latest` at the newest
    published stable release, so approvals that land out of order still converge. An older
    release approved late never takes `latest`. So `install.sh` and `@v0`
    without `version` get it at once; holding `v0` back protects only the Action's code.
  - On stable tags, `v0` moves only after `verify-install` passes, and never to a release older
    than the newest published stable one. `verify-major-tag` then calls `DoctorMozg/weaft@v0` without
    `version`, the form the README shows.
  - The registry jobs start once `verify-install` passes. One failed platform stops every
    automated registry job for that tag. On rc.1, crates.io and npm were already bootstrapped
    by hand, so a failure stops only PyPI and the OIDC check. PyPI's name then stays unclaimed
    until the next rc. A flaky job can be re-run on the same tag. A real defect needs a new tag,
    because the release is immutable.
  - The one-time bootstrap below publishes before approval. D6 gates it instead.
- **Registry jobs.** Each job runs in its own environment (`npm`, `pypi`, `crates-io`) with its
  own required reviewer. Each also needs its repository variable (`NPM_PUBLISH_ENABLED`,
  `PYPI_PUBLISH_ENABLED`, `CRATES_PUBLISH_ENABLED`), which is unset by default. The variable stays
  as a kill switch: a channel can be stopped without editing the workflow.
- **Order.** crates.io publishes first. The npm and PyPI jobs require it to have succeeded,
  because both packages name `cargo install` as their fallback. So unsetting
  `CRATES_PUBLISH_ENABLED` also holds npm and PyPI. The hints carry no `--version`, so the copies
  inside rc packages fail while only an rc exists, because cargo skips prereleases. This is
  accepted for the rc window.
- **PyPI recovery.** A recovery run is dispatched on the tag ref, so the tag-limited `pypi`
  environment accepts it. It repeats `verify-install` against the published release. It
  publishes only if `CRATES_PUBLISH_ENABLED` is set and `weaft-cli` is already on crates.io, so
  the crates.io kill switch holds recovery too. Finishing a partial upload needs the
  repacked wheels to match PyPI's bytes. That holds while Python, `build` and hatchling stay
  pinned.
- **Re-runs** skip versions a registry already holds: npm and PyPI only if the bytes are
  identical (integrity and sha256), crates.io by version alone.
- **Prerequisite.** As of 2026-12-14 the repository had no environments, and immutable releases
  were off. `environment:` without a protection rule gates nothing, because GitHub creates the
  environment unprotected. The four environments with reviewers and `v*` tag rules, plus immutable
  releases, must be configured and checked before the first tag. `docs/release-checklist.md`
  gives the commands.
- **Pinning.** Every action in `release.yml` is pinned to a commit SHA, with the tag in a comment.
  The one exception is deliberate: `verify-major-tag` calls `DoctorMozg/weaft@v0` to test the
  floating form users call.

Option A was rejected because a variable, once set, publishes every later tag with no human step.

Build-provenance attestations for the archives are deferred. The `.sha256` sidecars come from the
same release as the archives, so they detect corruption only. Attestations would also catch a
forged release. They are the first follow-up if the archives gain users who verify them.

**Bootstrap exception.** It contradicts "no stored tokens", so it is named here. npm and crates.io
allow trusted publishing only on a package that already exists. The first version of each npm
package and each crate is therefore published by hand with a short-lived token, while
`publish-release` waits for approval:
0. **D6 first.** Record the D6 evidence for the exact tagged commit in `## Provenance / Links`,
   along with the decider's approval. No hand publish runs before that.
1. **crates.io:** from a `git worktree` at the tag (never from `master`), with
   `cargo publish --locked`, in dependency order.
2. **npm:** from that run's `npm-tarballs` artifact, with `--tag next` for a prerelease.
3. Configure the trusted publishers, revoke the token, and set the variables.
4. Approve `publish-release`. The registry jobs skip the versions published by hand.
5. Tag `v0.2.0-rc.2`. That run proves the OIDC uploads the bootstrap run skipped, before
   `v0.2.0`.

The artifact and the waiting approval both expire; the approval lasts 30 days. A bootstrap that
takes longer pushes a new tag. PyPI uses a pending publisher, which does not reserve the name.
The claim that crates.io needs an existing crate comes from research and was not confirmed. If
crates.io accepts a trusted publisher for a new crate, the hand step is dropped for crates.io.

**First tag.** The first tag is **`v0.2.0-rc.1`**. It is not a rehearsal: its names, versions and
release are permanent, and every gate in D6 applies to it. Being an rc changes only three
things:
- it stays out of `releases/latest`;
- it leaves `v0` alone;
- it publishes under npm's `next` tag.

`Cargo.toml` and every bump site carry `0.2.0-rc.1`. During the rc, `cargo install weaft-cli`
needs `--version 0.2.0-rc.1`, because cargo skips prereleases by default. `0.2.0` follows once
the rc's installs are confirmed.

**Action pinning.**
- `@v0` follows the latest release.
- `@vX.Y.Z` installs that release.
- A commit SHA or a branch names no release, so the Action refuses it unless `version: vX.Y.Z` is
  also given.

Only the `version` input or a `vX.Y.Z` ref pins the binary. The Action's own code always comes
from the caller's `uses:` ref.

**Same-tag recovery.** `upload-assets` uploads with `--clobber`, so it is never re-run after
approval. With immutable releases on (a prerequisite above), a published release keeps its
assets and its tag for good. A broken release gets a new tag.

**D6 — Close only the prebuilt-binaries item (A).** B would sign off D15 items that their own
records still hold open. The first release is `v0.2.0-rc.1`. Its `publish-release` approval and
its bootstrap publishes are the first shipment under ADR-0018:122-124. They may proceed only when
both of these hold:
- **(a)** Every D15 item this ADR does not close is verified or closed by its own record. That
  includes:
  - RFD-0002 sign-off (RFD-0004 was settled by [ADR-0047](0047-reference-companion-files.md) on 2026-12-24);
  - Claude authenticated live turns;
  - the D15 amendment's human sign-off (`0011:522`);
  - the `cargo install` smoke from packaged crates (CI's `package` job now installs both commands
    from the packaged 0.2.0 crates);
  - ADR-0018's first-shipment conditions (`0018:120-126`). Rule IDs, selectors and the compiler
    schema freeze when either command first ships. The compiler `dependencies` field ships only
    after the ADR-0013 collection amendment (`0013:698`) is signed and its live install fixtures
    pass.
- **(b)** The decider gives explicit approval.

D15 covered only `weaft-hosts` and `weaft-lint`. This ADR extends the same gate to `weaft-core`,
`weaft-targets` and `weaft-cli`.

D15's rule that `--version` and the README label install a preview until the first crates.io
release (`0011:322-325`) is superseded. Implementing it would add a version-string variant that
every smoke test special-cases, and it would label as preview packages that can never be
relabelled. Instead, `--version` stays `<name> <version>`. The README lists a registry's install line
only after that registry holds the name, which means after the rc's bootstrap or first publish.
Advertising an unclaimed name invites a squatter, and a PyPI pending publisher does not reserve
the name. The `install.sh` and Action lines land with the release commit.

### Reversibility, per part

- **One-way:**
  - D1 (the names) and D2 (the package shape under those names);
  - crates.io in D4 (three new crate names and their versions);
  - every published `name@version` and every wheel filename.
- **One-way once published:** each GitHub Release, its tag and its assets (immutable releases).
- **One-way at first shipment:** lint rule IDs, selectors and the compiler schema (ADR-0018:122).
- **Stable contracts (de facto public):**
  - the archive name, the sidecar name and binaries at the archive root;
  - `WEAFT_VERSION`, `WEAFT_INSTALL_DIR` and `WEAFT_SKIP_SHA256`;
  - `v0` and the Action's inputs.

  Changing any of these needs `install.sh` to keep resolving older tags.
- **Two-way:**
  - D3 (independent versions can resume with a new ADR);
  - D4b (the tooling);
  - D5 (variables, environments, OIDC settings);
  - the target list (adding one is free; removing one strands its users);
  - `v0` (re-pointable).

**Withdrawing a bad release.**
1. Make the last good stable release the latest (`gh release edit <tag> --latest`). This moves
   `install.sh` and `@v0` without `version` back, because both install `releases/latest`. The
   iteration-2 cross-family review reported that GitHub documents the latest and prerelease
   flags as still changeable on an immutable release. This was not re-verified.
2. Re-point `v0` to the last good tag. This changes only the Action's code.
3. `cargo yank` each crate, yank the PyPI release (PEP 592), and `npm deprecate` the seven
   packages. npm unpublish is limited. A partial PyPI upload whose wheels cannot be repacked to
   the same bytes stays incomplete; yank it and tag again.
4. Ship a patch release.

A version can be yanked or deprecated and superseded, but never replaced.

### Consequences

- Good, because users and CI without Rust can install both commands with npm, pip/pipx/uv, a
  curl script or one Action step. All six platform archives are built. Every wheel runs on its own
  platform, and `install.sh` and the Action run on three platforms.
- Good, because one version and one tag make every artifact checkable against `Cargo.toml`. The
  tag check, `package_wheel.py`, the npm manifest check and every `--version` smoke test compare
  against it.
- Good, because no publish token is stored after bootstrap, and nothing becomes public until a
  reviewer approves a run whose packages were already smoke-tested.
- Bad, because a release publishes 7 npm packages, 9 wheels and 5 crates whose names and versions
  can never be replaced.
- Bad, because the six-target list lives in about ten places:
  - `release.yml`: two matrices, the `jq` check, the npm smoke list and the publish loop;
  - `ci.yml`'s `jq` check;
  - `package-binaries.mjs`, `launch.js`, `package_wheel.py` and `install.sh`. A test ties
  the wheel count to `package_wheel.py`'s tables. No abstraction is added until a seventh target
  exists.
- Bad, because every release bumps the version in all of these places. CI and cargo catch drift
  between them, but not a forgotten bump.
  - the workspace version;
  - the four exact pins in `[workspace.dependencies]`;
  - the `weaft-hosts` pin in `crates/weaft-lint/Cargo.toml`;
  - the `npm/weaft/package.json` version and its six optional dependencies;
  - the changelog.
- Bad, because a one-version policy bumps unchanged crates, so a crate's version no longer
  signals whether it changed.
- Bad, because the `install.sh` checksums come from the same release as the archives. They detect
  corruption, not a compromised release, and `WEAFT_SKIP_SHA256=1` disables even that.
- Bad, because the README's `install.sh` and Action lines reach `master` with the release
  commit, before approval, and fail until approval. During the rc, every README line needs the
  rc version:
  - `releases/latest` still points at the assetless `v0.1.0` release;
  - `v0` does not exist yet;
  - npm publishes the rc only under `next`;
  - pip and cargo skip prereleases.

  These windows are accepted. Registry lines wait until the name is held.
- Neutral, because only the linux-x64 npm platform package runs before publishing. The other five
  contain the same bytes the PyPI matrix runs on each platform.

### Confirmation

- **CI (`ci.yml`):**
  - `cargo package --workspace --locked`, then `cargo install` of both commands from the packaged
    crates (siblings patched to the packaged sources), asserting each `--version`;
  - the npm version and optional-dependency check against the workspace version;
  - the wheel-count test;
  - tests on Linux, macOS and Windows.
- **`release.yml` before approval:**
  - the tag must match the workspace version. A stable tag must also have a dated changelog
    heading;
  - the npm launcher, installed alone, resolves its platform package;
  - every wheel, and the musllinux wheels on Alpine, run both commands plus `init` and `build`.
- **`release.yml` after approval:**
  - `verify-install` runs `install.sh` and the version-pinned Action against the published tag on
    Linux, macOS and Windows;
  - on stable tags, `verify-major-tag` runs `@v0` without `version`.
- **Provenance links:** the D6 (a) items are recorded closed, with links, in this ADR's
  `## Provenance / Links` before the first hand publish and before `v0.2.0-rc.1` is approved. That run and the `v0.2.0` run are
  linked there too.

## Pros and Cons of the Options

Tags: [I] irreversibility, [S] supply-chain safety, [B] release burden, [T] threshold.

### D0
- **B, status quo:** Good [I][S][B]: nothing is published and there is nothing to run. Bad [T]:
  no install without Rust.

### D1
- **A, scoped:** Good [I]: one namespace claim. Good [B]: the org setup is shared with orno.
  - Bad: the `npx` name is longer.
  - Bad: users are tied to a personal scope.
  - Bad [S]: the org is shared with orno.
- **B, unscoped:** Good: `npx weaft`. Bad [I]: seven first-come names to claim and keep.
- **C, hybrid:** Good: a short launcher name.
  - Bad [I]: the launcher takes the most squattable name.
  - Bad: two naming schemes.

### D2
- **A, both:** Good [I][B]: one name per channel, and the pair cannot mismatch. Bad: lint-only
  users download both binaries.
- **B, weaft only:** Good [I]. Bad [T]: standalone `weaft-lint` users still need Rust.
- **C, separate:** Good: lint-only users download one binary. Bad [I][B]: twice the names, for
  two binaries pinned to each other.

### D3
- **A, one version:** Good [B]: one value to check. Bad: bumps unchanged crates, and amends D14.
- **B, tag follows cli:** Good: D14 stands. Bad [B]: two `--version` strings in one archive.
- **C, two streams:** Bad [B]: two workflows for binaries shipped in one archive.

### D4
- **A, all at once:** Good [T][B]. Bad [I]: the largest permanent surface, held back by D5's gate.
- **B, reversible first:** Good [I]: the most reversible option.
  - Bad (reach, the decider's override): registry users are left out.
  - Bad [B]: a second release ceremony.
- **C, two crates:** Good [I]. Bad (reach): no `cargo install weaft-cli`.
- **D, four targets:** Good [B]. Bad [T]: no macOS x64 or Windows arm64.

### D4b
- **A, hand-written:** Good [S]: platform packages, no fetch at install time. Good [B]: matches
  orno. Bad [B]: about 900 lines to maintain.
- **B, generated:** Good [B]: less code.
  - Bad [S]: npm fetches the binary at install time.
  - Bad: `dist` has no PyPI output.
- **Mixed (`dist` for archives and `install.sh`, hand-written npm and PyPI):** the cons above do
  not apply to it. It was not taken because the archive job is the smallest part of the workflow,
  and moving it would mean one more tool to pin.

### D6
- **A, close one item:** Good [I]: no open D15 item is signed off by this record. Bad [B]: the
  first release waits on records outside this one.
- **B, satisfy D15 whole:** Good [B]: ships sooner. Bad [I]: signs off RFDs and live checks that
  their own records hold open.
- **C1, keep the preview label:** Good: honest about a preview. Bad [B]: a second
  `--version` form in every smoke test, and the "preview" label stays on packages that can never
  be relabelled.
- **C2, supersede it (chosen):** Good [B]: one `--version` form. Bad: preview status is said only
  in the README and the checklist.

### D5
- **A, variables only:** Good [B]. Bad [S]: once a variable is set, every tag publishes without a
  human.
- **B, environments:** Good [S]: a human approves every release. Bad [B]: one approval per release.

## More Information

- **Amends ADR-0011** ([0011](0011-standalone-weaft-lint-cli.md)):
  - D14: the versioning sentence only.
  - D15:
    - closes the prebuilt-binaries item;
    - supersedes the preview-label rule;
    - extends the gate to core, targets and cli;
    - reverses `0011:338`.
  - Add "Amended by ADR-0020" to its Status section.
- **Amends ADR-0018** ([0018](0018-embedded-weaft-lint-and-extended-rules.md)):
  - line 124, "follows the audited 0.1.0" only (see also 0018:130);
  - add "Amended by ADR-0020" to its status.
- **Follow-ups:**
  - Records that assume separate versions: ADR-0011:375 and the per-crate `CHANGELOG.md` sections.
  - Records that still say "ships as source": ADR-0011's D15 status rows (`0011:539-540, 547`)
    and ADR-0013:344.
  - Clocks that start at the first crates.io release:
    - `clippy.toml:5-7` (`avoid-breaking-exported-api = false`);
    - the agnix comparison revisit date (`docs/src/lint-agnix-comparison.md:91-92`).
  - The README still shows the `cargo install --git --rev` form.
  - Not yet adopted: `cargo-binstall` metadata and build-provenance attestations.
  - Not decided here: holding unscoped `weaft` on npm with a placeholder package.
- **Implementation** (uncommitted at drafting time):
  - `.github/workflows/{ci,release}.yml`, `npm/`, `python/`, `install.sh`, `action.yml`,
    `README.md` (registry lines held as D6 says);
  - `docs/release-checklist.md`, which covers the approval sequence, bootstrap from the tag
    worktree, environment protection, immutable releases and withdrawal.
- **Unverified premises:**
  - `install.sh` runs under Git Bash on `windows-2022`. The rc run's `verify-install` tests this.
  - `github.action_ref` holds the caller's ref. `action.yml` passes it in through `env`, because
    the runner does not set `GITHUB_ACTION_REF` for composite script steps. Every call without
    `version` depends on it: `@v0` and also `@vX.Y.Z`. Only `verify-major-tag` tests it, and only
    on the first stable tag, because an rc never moves `v0` and `uses:` cannot take an
    expression.
  - The Action's argument parsing avoids two things that break on Bash 3.2, the shell macOS
    runners ship: `mapfile` (Bash 4 only) and empty-array expansion under `set -u`. It also
    accepts only one JSON array of strings with no NUL in them. It was run locally under Bash 5
    with empty, JSON and plain-string arguments. The macOS leg of `verify-install` covers only
    the JSON branch on Bash 3.2.
  - npm trusted publishing may require a first OIDC publish soon after the publisher is
    configured. The bootstrap configures it immediately before approving the rc.1 run, and
    rc.2 follows. Check npm's current rule when configuring it.

## Provenance / Links

- D6 (a) evidence for `v0.2.0-rc.1` at `eb654585969defa42ea3a53296d9aa295ab370fe` (2026-12-24):
  - RFD-0002's closing note, the ADR-0013 (with its four waivers), ADR-0014 and ADR-0015
    amendments, and the ADR-0011 D15 amendment are signed.
  - Claude authenticated live turns passed (ADR-0015 amendment, section 3). They ran on `26b0894`;
    only docs changed after it.
  - `cargo install` smoke from the packaged crates and all other CI jobs passed on this commit:
    [CI run](https://github.com/DoctorMozg/weaft/actions/runs/51502248098).
  - Live `dependencies` installs passed on `26b0894` (ADR-0018).
  - On this commit, on Linux: the ZIP matrix and `examples/verify.py` passed. Local-path package
    installs passed on Claude Code 2.1.352 and Codex 0.179.0, including a version bump. The
    example plugin's MCP server connected in Claude Code, which ADR-0013 had waived.
  - Accepted as open for the rc, to close before `v0.2.0`: the manual ZIP checks on Windows, the
    comparison of the ported plugins with their old renderer, and acceptance of the Claude icon path
    by Anthropic's directory.
- D6 (b) approval to publish `v0.2.0-rc.1`: drmozg@2026-12-24T04:38:17Z.
- Release runs:
  - [`v0.2.0-rc.1`](https://github.com/DoctorMozg/weaft/actions/runs/51504495045) published the
    GitHub release, then failed `verify-install` on Windows, because `install.sh` needed `unzip`
    ([PR #66](https://github.com/DoctorMozg/weaft/pull/66) fixes it). crates.io and npm hold rc.1
    from the hand publish.
  - [`v0.2.0-rc.2`](https://github.com/DoctorMozg/weaft/actions/runs/51560263183) at `658e63b`
    published the GitHub prerelease, passed `verify-install` on Linux, macOS and Windows, and
    published all five crates on crates.io, all seven npm packages (`next`) and all nine wheels on
    PyPI via OIDC with no stored tokens.
  - `v0.2.0`: pending tag on the release PR merge commit.
- Post-refactoring evidence for `v0.2.0` (2026-12-25, base `2505254`,
  [CI run](https://github.com/DoctorMozg/weaft/actions/runs/51810420908)):
  - All 2,032 workspace tests, formatting, Clippy, rustdoc, MSRV 1.85, `typos`, `cargo deny`,
    `test_adapter.py`, `examples/verify.py`, `examples/zip-runtime`, npm and Python tests,
    packaged-crate `cargo install` smoke, and the Linux ZIP matrix passed.
  - Isolated local-path package installs passed on Claude Code 2.1.352 and Codex 0.179.0
    (including a version bump on Codex) using the `0.2.0` candidate build.
  - Decider approval to ship `v0.2.0` with the three open items (manual Windows ZIP checks,
    old-renderer parity comparison for the ported Mozg plugins, and Anthropic directory acceptance
    of the Claude icon path) deferred past `v0.2.0`: drmozg@2026-12-25T19:41:04Z.
- **Commit**: 912f0bf (base at sign-off; implementation uncommitted in the working tree)
- **Branch**: master
- **PR**: none open at record time
- **Decision recorded**: 2026-12-14T01:14:12+04:00
- **Human sign-off**: drmozg@2026-12-14T01:14:12+04:00
