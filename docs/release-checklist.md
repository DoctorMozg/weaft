# Release checklist

Run before tagging a weaft release. CI (`.github/workflows/ci.yml`) covers formatting, lint,
docs, MSRV, tests on Linux, macOS and Windows, crate packaging with an install of both commands
from the packaged crates, and the npm and PyPI packaging scripts. The host installs below
are manual qualification gates. Record the date, exact weaft commit, source revision, host
version, platform, profile and install route. Keep scratch compiler results and live installed
observations as separate evidence. An unchecked gate remains pending.

## Release authorization and chronology

Before any tag, compare the exact candidate commit with the GitHub releases and tags
(including prereleases) and published versions on crates.io, npm and PyPI. Inspect the
prior public revisions, release notes and artifacts to determine whether any earlier
public version shipped package scope and which shapes it shipped. Record the sources
and conclusion. Local tags and a compiler feature present in source alone cannot establish
public shipment.

Apply [ADR-0013 §12](decisions/0013-plugin-packages.md) if an earlier public
package-shipping release makes the candidate a post-release shape change. Identify each
affected host and kind, add the changed package-format release and migration notes, and ship
the `WLP008` host/kind notice for one release. When package scope first ships with the shape
in question, the initial shape needs no one-release notice. Include clean output, plugin
version bumps or reinstalls, and the owner recovery procedure in the migration notes.
Call out newly required manifest fields and any resulting build failures.

Use the applicable workspace minor version for changes to public Rust inputs and include
downstream migration notes for the final signatures. The
[port migration guide](src/port-migration.md) lists the affected surfaces. Reconcile
package-writer inputs against the integrated D8 candidate before preparing release notes.
Keep the MIT license and prior changelog entries. Version and lockfile updates, the
package-format notice, dated changelog with PR links, workflow dispatch and all tags belong
to the separately authorized release process after chronology and exact-candidate review.

### First distribution approval

[ADR-0020 determination 6](decisions/0020-release-distribution.md) closes the prebuilt-binary
item only. Before first publication or bootstrap on any channel, verify or obtain closure
under the owning record for the remaining ADR-0011 D15 items. RFD-0004 is settled by
[ADR-0047](decisions/0047-reference-companion-files.md). Still open on 2026-12-24:

- Sign-off on RFD-0002's closing note.
- Sign-off on both ADR-0013 amendments. The first one waives four live checks: Cursor import and
  validation, Claude install from a pushed repository, Claude MCP startup, and Codex remote git
  install and upgrade.
- Sign-off on the Codex parity amendment in ADR-0014 and the host parity amendment in ADR-0015.
- Claude authenticated live turns (ADR-0015).
- The packaged-crate install smoke for both executables, on the tagged commit.
- Sign-off on the ADR-0011 D15 amendment, last, because it depends on the items above.

Apply ADR-0018's first-shipment conditions.
The rule IDs, selectors and compiler schema freeze when either command first ships. The
compiler `dependencies` field separately needs both ADR-0013 amendments signed and
its live Claude dependency install fixtures. Record the exact tagged commit's evidence and
explicit decider approval in ADR-0020's provenance before bootstrap or publication. The
first prerelease carries these same gates.

The ADR-0047 host trial for `read_companion` passed on Claude Code, Codex and Antigravity on
2026-12-24. Host versions and results are in the ADR's Confirmation section.

### First package-shipping tag

Before the first package tag, check D1 companion inventory, D2 Markdown rendering and D3
file conditions together on the exact candidate. D1/D2 land together on `master` and D2/D3
co-land as signed. Require D4 raw host-variant support and D5 package-root placement.
Run the port verification at the exact tagged commit with its pinned source in fresh
default and T3 roots. Compare both against the pinned legacy renderer and source, recording
intentional differences. Review example and port skill inventories for formerly inert files
that must stay private. Verify exact-commit directory/ZIP parity, extraction modes and direct
helper execution separately from the installed checks below. Run the source ZIP through
the paired compiler. [ADR-0021 Confirmation](decisions/0021-skill-companion-package-files.md),
[ADR-0023](decisions/0023-conditional-files.md),
[ADR-0024](decisions/0024-per-host-script-variants.md)

D5 icon qualification blocks the first package tag. Verify the emitted Claude manifest's
`icon` resolves to the source bytes, run `claude plugin validate --strict` on 2.1.281 or
later, and obtain acceptance of the path by Anthropic's directory. If either validation
rejects the signed `.claude-plugin/icon.<ext>` placement, follow the fallback in
[ADR-0025 determination 4](decisions/0025-plugin-level-files.md) and requalify the exact
candidate. Use an independent mode-preserving extractor for the ZIP checks. Record emitted file counts and check the directory's 512-file and 5 MiB per-file
review limits. Verify Codex omits the icon and pointer. For isolated Antigravity evidence,
verify the `logo` pointer resolves to byte-identical `assets/logo.<ext>`, square dimensions
and the required minimum size, then qualify with strict validation on the pinned CLI.
An iconless local validation does not qualify Marketplace publication.

### Pinned source comparisons

Follow ADR-0025 Confirmation using the clean legacy baseline identified in ADR-0024
(upstream v0.84.0 at `8f47844e8a2a459ddc1941a0ab7610e1bb2d9d8a`). Confirm the port
import uses that revision. For each applicable host compare substantive T3 output for:

- `mz-gov/shared/approval-gate.md`
- `mz-base/shared/host-t3.md`
- `mz-dev-git/references/branch_review_report.md`
- `mz-dev-git/references/branch_review_wave_b.md`

Keep independently reviewed expectations and list approved wording and workflow differences
by path. For the default configuration, compare surviving approval-gate and reference text
against those expectations with the intended T3-only sections removed. Require physical
omission of declared T3-only files in fresh default output as an assertion in the deferred
port source migration. An empty file, missing passage or wrong host command fails parity.
Installed byte equality is checked separately.

## Cutting a release

Every crate, the npm launcher and the Python wheels share one version, `[workspace.package]
version` in `Cargo.toml`.

1. Bump `version` in `Cargo.toml`, plus `version` and all six `optionalDependencies` in
   `npm/weaft/package.json`, and the exact `=X.Y.Z` pins on the four internal crates in
   `[workspace.dependencies]` and on `weaft-hosts` in `crates/weaft-lint/Cargo.toml`. Exact pins
   keep a published crate from resolving a sibling of a later patch release. CI fails when npm and Cargo disagree, and
   cargo refuses to resolve a stale pin. Run `cargo check` to refresh `Cargo.lock`.
2. Rename `## [Unreleased]` in `CHANGELOG.md` to `## [X.Y.Z] - YYYY-MM-DD`. Use one
   line per change with a PR link and a task link when one exists. The release workflow
   refuses a stable tag without that heading. For v0.2.0, also remove the "Not available yet"
   note from the README's install section and update its status line.
3. Merge to `master` with CI green, then push the tag: `git tag vX.Y.Z && git push origin vX.Y.Z`.
   A `-suffix` tag (for example `v0.3.0-rc.1`) is a prerelease. It skips the changelog check,
   publishes to npm under `next`, stays out of `releases/latest`, and leaves the `v0` major tag
   alone. A prerelease tag needs the same version in `Cargo.toml` (`0.3.0-rc.1`) and at every
   bump site above. The first public run of a new channel set uses an `-rc.1` tag. That run is
   still a first release: its names, versions and release are permanent. Every gate below
   applies to it in full. During an rc, `cargo install weaft-cli` needs `--version X.Y.Z-rc.N`,
   because cargo skips prereleases by default.
4. Add a registry's line to the README's install block only after that registry holds the
   name (after the rc's bootstrap or first publish). An advertised but unclaimed name invites a
   squatter. The lines, in this order above the `curl` line:

   ```bash
   npm install -g @doctormozg/weaft        # or: npx @doctormozg/weaft build
   pipx install weaft                      # or: pip install weaft / uv tool install weaft
   cargo install weaft-cli weaft-lint      # builds from crates.io (MSRV 1.85)
   ```

`.github/workflows/release.yml` then builds `weaft-vX.Y.Z-<target>.tar.gz` (`.zip` on Windows),
holding both `weaft` and `weaft-lint`, plus a `.sha256` sidecar for six targets:
`x86_64`/`aarch64-unknown-linux-musl`, `x86_64`/`aarch64-apple-darwin` and
`x86_64`/`aarch64-pc-windows-msvc`, into a **draft** release, and hands the same archives to the
packaging jobs as workflow artifacts. It packs the seven npm tarballs and nine wheels and
smoke-tests them: the npm launcher installed alone must pick its platform package, and every
wheel runs both commands, `init` and `build` (the musl wheels on Alpine too). Nothing is public
yet.

`publish-release` then waits in the `release` environment for a required reviewer. Approve it
only when the run is green and the release's open items are closed. Approval un-drafts the
release (a stable one becomes `releases/latest` at once, for `install.sh` and `@v0` users, unless
a newer stable release is already published) and
runs `verify-install` (`install.sh` and the Action on Linux, macOS and Windows). Only after
`verify-install` passes does `v0` move (stable tags, never backwards) and do the registry jobs
start. Each registry job runs only when its repository variable is `true`, and its environment
asks for its own reviewer. crates.io publishes first, because the npm launcher and the fallback
wheel tell users to `cargo install`. npm and PyPI wait for it. The fallback hints carry no
`--version`, so during an rc they fail: cargo skips prereleases.

| Registry | Variable | Environment | Packages |
| --- | --- | --- | --- |
| npm | `NPM_PUBLISH_ENABLED` | `npm` | `@doctormozg/weaft`, `@doctormozg/weaft-{linux,darwin,win32}-{x64,arm64}` |
| PyPI | `PYPI_PUBLISH_ENABLED` | `pypi` | `weaft` (8 platform wheels and a `py3-none-any` fallback) |
| crates.io | `CRATES_PUBLISH_ENABLED` | `crates-io` | `weaft-hosts`, `weaft-lint`, `weaft-core`, `weaft-targets`, `weaft-cli` |

The variables stay as a kill switch: unset one to stop a channel without editing the workflow.
After the one-time bootstrap below, every publish uses trusted publishing (OIDC) and no stored
token. Re-running a failed publish job skips what the registry already holds with identical
bytes. Unsetting `CRATES_PUBLISH_ENABLED` also holds npm and PyPI, which publish only after
crates.io. After approval, use "Re-run failed jobs", never "Re-run all jobs". Never re-run `upload-assets` after approval: its `--clobber` upload would swap public
archives under packages that already shipped. If PyPI publishing fails after approval, dispatch the
workflow on the tag: `gh workflow run release.yml --ref vX.Y.Z`. It repacks the wheels from the
published release, repeats `verify-install`, and publishes only if `CRATES_PUBLISH_ENABLED` is
set and `weaft-cli` is already on crates.io.

Withdrawing a bad release: re-point `v0` to the last good tag (`git tag -f v0 <tag> && git push -f
origin v0`), `cargo yank` each crate, yank the PyPI release, `npm deprecate` the seven npm
packages, make the last good stable release the latest (`gh release edit <tag> --latest`, which
immutable releases allow), then ship a patch release. An immutable release keeps its assets and
tag.

### One-time repository setup

All of this was in place on 2026-12-24. Check it again before the first tag:
`gh api repos/DoctorMozg/weaft/environments` must list all four with a reviewer, and
`gh api repos/DoctorMozg/weaft/immutable-releases` must report `enabled: true`.

- Environments `release`, `npm`, `pypi` and `crates-io` each have a required reviewer, and
  deployments limited to tags `v*`. Without a protection rule an environment gates nothing.
- Turn on immutable releases, so a published release's assets cannot change.

### One-time registry bootstrap

These are the steps for `v0.2.0-rc.1`, the first public version. The registry rules were checked
on 2026-12-24. Check them again if the release is later, because they change often.

npm and crates.io accept a trusted publisher only for a package that already exists, so its first
version is published by hand. PyPI accepts one in advance.

**Before the tag**

1. Close every item in [First distribution approval](#first-distribution-approval).
2. Check that the names are still free: `weaft` on PyPI, `@doctormozg/weaft` and its six platform
   packages on npm, and the five crates on crates.io. All were free on 2026-12-24.
3. Check the accounts. crates.io needs a verified email. PyPI needs a verified email and 2FA. npm
   needs 2FA and membership of the `doctormozg` org, which is shared with orno.
4. Add a pending publisher on PyPI, under Publishing in the account sidebar: project `weaft`,
   owner `DoctorMozg`, repository `weaft`, workflow `release.yml`, environment `pypi`. It doesn't
   reserve the name, and PyPI deletes it after 30 days without a release.

**Tag and wait**

5. Tag the merged commit: `git tag v0.2.0-rc.1 && git push origin v0.2.0-rc.1`. The workflow
   builds everything and stops at `publish-release`. The GitHub release is still a draft.
6. Record the D6 evidence for that commit in ADR-0020's `## Provenance / Links`, with the
   decider's approval. Nothing below runs before that.

**crates.io, by hand**

7. Create an API token with the scopes `publish-new` and `publish-update`, limited to `weaft-*`,
   with the shortest expiry offered. Run `cargo login`.
8. Publish from the tag, not from `master`. The order matters:

   ```bash
   git worktree add ../weaft-release v0.2.0-rc.1 && cd ../weaft-release
   for crate in weaft-hosts weaft-lint weaft-core weaft-targets weaft-cli; do
     cargo publish --locked -p "$crate" || break
   done
   ```

   A new account may publish five new crates at once, then one every ten minutes. After a
   failure, continue with the crate that failed. Published versions can't be replaced.
9. On each crate's settings page, add a GitHub trusted publisher: owner `DoctorMozg`, repository
   `weaft`, workflow `release.yml`, environment `crates-io`. The release job logs in through it
   even when it has nothing left to publish.
10. Run `cargo logout` and revoke the token.

**npm, by hand**

11. Run `npm login`. A login session with 2FA is enough, so no access token is needed.
12. Publish the tarballs the workflow built, with the launcher last:

    ```bash
    mkdir ../weaft-npm && cd ../weaft-npm
    gh run download <run-id> --repo DoctorMozg/weaft --name npm-tarballs
    v=0.2.0-rc.1
    for s in -linux-x64 -linux-arm64 -darwin-x64 -darwin-arm64 -win32-x64 -win32-arm64 ''; do
      npm publish "./doctormozg-weaft$s-$v.tgz" --access public --tag next --ignore-scripts || break
    done
    npm dist-tag ls @doctormozg/weaft
    ```

    The last command shows whether npm also set `latest`. If it did, a plain `npm install` gets
    the release candidate until `0.2.0` ships.

    Don't add npm's trusted publishers yet. npm removes one that hasn't published anything within
    48 hours, and this run has nothing left for it to publish. ADR-0020 planned to add them here
    but left the timing to npm's current rule.

**Approve**

13. Set `CRATES_PUBLISH_ENABLED`, `NPM_PUBLISH_ENABLED` and `PYPI_PUBLISH_ENABLED` to `true` with
    `gh variable set <name> --body true`.
14. Approve `publish-release`, then the `crates-io`, `npm` and `pypi` environments. The crates.io
    and npm jobs find the versions published by hand and skip them. PyPI gets its first upload.
    Finish within 14 days of that upload, because PyPI then stops accepting files for the
    release. The approval itself expires after 30 days.
15. Add the registry lines to the README's install block (step 4 of
    [Cutting a release](#cutting-a-release)).

**Prove the automatic uploads with rc.2**

16. Bump every version to `0.2.0-rc.2` and merge.
17. Just before pushing the tag, add npm's trusted publishers. This needs npm 11.15 or later:

    ```bash
    for s in -linux-x64 -linux-arm64 -darwin-x64 -darwin-arm64 -win32-x64 -win32-arm64 ''; do
      npm trust github "@doctormozg/weaft$s" --repo DoctorMozg/weaft --file release.yml \
        --env npm --allow-publish --yes
      sleep 2
    done
    ```

18. Tag `v0.2.0-rc.2` and approve it within 48 hours. All three registries must publish it
    without a token. Only then tag `v0.2.0`.

## Every release

1. `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings` and `cargo test` pass.
2. End-to-end plugin-package installs from [ADR-0013](decisions/0013-plugin-packages.md)'s
   Confirmation, using the install fixture (`examples/plugin-collection`), one pushed repository
   per `dist/<host>/` (or a local clone of it where the host CLI takes only a path):
   - **Claude:** `claude plugin validate` passes on each package and on `dist/claude-code`;
     after `claude plugin marketplace add` and installing both plugins, every skill and agent
     is listed under its `<plugin>:` prefix, and the greeter's `fs` MCP server
     (`npx -y @modelcontextprotocol/server-filesystem .`) is registered as `plugin:greeter:fs`
     (and shows as connected in an interactive trusted session, with the command recorded).
     Note: `claude 2.1.345` was verified by local-path install only; the pushed-repository
     marketplace install from ADR-0013's signed Confirmation remains required unless a human
     explicitly approves a waiver.
   - **Codex (install floor 0.173.0):** Verify the Legacy `.codex-plugin/plugin.json`
     has no `$schema`, with no root `plugin.json` entry in the clean stage.
     `.agents/plugins/marketplace.json` requires no extra `policy` or `category`
     fields (confirmed on `codex 0.173.0`; defaults to `installPolicy: "AVAILABLE"`,
     `authPolicy: "ON_INSTALL"`). After `codex plugin marketplace add` and installing both
     plugins, every fixture skill is listed under `<plugin>:<skill>` (`$<plugin>:<skill>`).
     For a repository install and a local-path install, rebuild with a bumped `version` and a
     changed skill body, update, and check the new body loads.
   - **Cursor (manual):** requires a signed-in Cursor team plan (no local `cursor` CLI). After
     a team-marketplace import of the `dist/cursor` repository, every fixture rule and agent
     appears.
   - **opencode:** both fixture plugins load from `.opencode/plugins/`, skills and subagents are
     listed as `<p>/<name>`.
3. The end-to-end demo diffs in `CLAUDE.md` still show meaningful per-host differences.

## Installed-tree hold for every package claim

For every claimed host, version and install route, install the tested candidate in the
pinned clean or isolated profile appropriate to that route. Identify the active installed
root. Under [ADR-0025 determination 12 and Confirmation](decisions/0025-plugin-level-files.md),
compare representative installed `shared/` and `references/` bytes against the exact
candidate. Check executable modes and invoke representative helpers directly by installed
path in both `scripts/` and `shared/`. Resolve the installed manifest's icon or logo
pointer inside the installed root and compare the pointer and file bytes where claimed.
Use fixtures that exercise every claimed member class. For hosts with intentionally
unsupported classes, confirm the documented absence and keep the claim scoped accordingly.

A missing path, byte drift or lost executable mode blocks the host/route package claim,
independently of scratch build, ZIP extraction, hook route qualification and body-parity
checks. On Claude, exercise the installed cache using a hook that calls its script directly
via `${CLAUDE_PLUGIN_ROOT}`. On Codex, verify the actual pinned cache and mode after the
supported install. Record body reference resolution separately.

### Hooks, roles and active install owner

- For each claimed hook route, confirm installed origin, ordinary trust, expected event,
  matcher, command and declaration position. Run event-specific input, response, failure
  and workspace-effect probes. Bind evidence to the exact packaged command, script and
  invoked helper bytes, receiving event, runtime and installed origin. Requalify if any
  input changes. Keep unresolved routes held and account for deliberate drops. Codex
  manual installs and trust review are required for hook claims. The Codex public directory
  does not accept hook-bearing packages.
  [ADR-0027](decisions/0027-structured-hooks.md), [ADR-0028](decisions/0028-hook-routes-and-release-publication.md)
- For Codex, the install floor covers Legacy manifest loading. Require C78 separately on
  each claimed pinned version, schema, authenticated surface and worker route. In a
  beneficiary-only marketplace install, exercise branch review, PR review, the batched
  scanner, direct and T3 finish workers, and the folded design-question flow. Verify
  installed prompts and file reads, independent freshness, exposed tools, depth, capacity
  and requested versus effective pins. Verify complete BLOCKED report transport and
  coverage/retry behavior. Absent coverage or a required unavailable route holds cutover.
  Stay on the prior verified generation until installed dispatch and restoration pass.
  [ADR-0033 Confirmation](decisions/0033-codex-subagent-packaging.md)
- Record the existing owner and retain the verified prior bundle and matching source and
  compiler (or renderer). For Codex with legacy bridge registrations use a clean native
  profile, retaining the original profile for fallback. Rehearse reinstall or version bump
  through the verified owner. Check active origin, expected package paths, execution and
  trust. Confirm old role TOMLs, stale manifests, dependency side files and withdrawn hook
  registrations are absent as applicable. Include hookless, all-filtered and hooks-only
  cases. Preserve unrelated registrations and recover a previous generation through its
  owner after interruption. Withdrawing output requires withdrawing the installed
  registration too.

### Antigravity holds

Public package support stays disabled. The isolated D8 candidate is compiler evidence
only. Before package turn-on, require pinned `agy` 1.5.30 live strict validation,
local install and unrestricted packaged launch, manifest precedence, unknown-key and
missing-version probes, plus a signed amendment recording the verified runtime and outcomes. Qualify
every claimed route separately. Compare installed and built default/T3 candidates to
the pinned imported port baseline `4c2c86b27a7968af8ea7fef66eab043b53bd6fc9` and
D4 legacy baseline. Confirm exactly the 12 eligible packages for those revisions and
verify `mz-rules` and `mz-orchestrate` are absent in both variants. For an existing managed profile, resolve the pinned
Python owner's effective profile, check the exact manifest with both parsers, and audit
raw registration origins, including excluded `mz-rules` and `mz-orchestrate`. Require
zero affected raw registrations and hold unresolved ownership. Compare saved and active
tree path/byte/mode digests and registry identity. Rehearse same-owner restoration, including
after interrupted or partial replacement. For a clean native profile, retain the old profile
as fallback. [ADR-0026](decisions/0026-antigravity-plugin-packages.md)

Keep permission support held until ADR-0029's live workspace and installed-package probes
qualify each admitted restriction and origin, including primary and child launches where
applicable under ADR-0035. Keep structured questions held pending ADR-0036 M6's main-agent
answer delivery and separate child `ask_question` probe. Real-port activation also needs
qualified adjacent hooks, agent fields and dependency handling. Vendor Marketplace has
separate publisher and live acceptance gates.
[ADR-0029](decisions/0029-antigravity-readonly-restrictions.md),
[ADR-0035](decisions/0035-antigravity-main-agent.md),
[ADR-0036](decisions/0036-minor-port-decisions.md)

### Synchronized D7 port generation

Use the pinned release wrapper to stage default and T3 in fresh, separate roots and
record both outcomes, even when the first fails. Check the complete configured host,
package and index inventory and bind installed route evidence to both exact candidates.
Verify expected overrides and drops, including the explicit Antigravity handoff Stop
drop. Keep scoped Antigravity SessionStart and conditional writes held until an
explicit replacement or drop qualifies. A held host, missing drop or variant, or
mismatched evidence keeps the entire
previous pair and indexes active. Exercise the migrated legacy reader paths, interrupted
promotion and restoration of a complete generation. Only the release wrapper exposes the
new pair under one active generation. Filtered, one-variant and ZIP invocations use scratch
destinations. A D7 port generation carries no vendor Marketplace qualification.
[ADR-0028 Confirmation](decisions/0028-hook-routes-and-release-publication.md)

## Host ZIPs and source bundles

Run this matrix natively on Linux, Windows and every advertised runtime platform. Verify
with a seekable reader that uses the ZIP central directory. The archives contain Stored
entries and can use data descriptors. [ADR-0017](decisions/0017-host-and-source-zip-bundles.md)

1. Create a clean scratch directory and set `RUN` to its absolute path. From the repository
   root, build the paired executable and the file-mode runtime in separate target directories.
   Use the native shell equivalent of these commands and append `.exe` to executable names
   on Windows.

   ```sh
   cargo build --locked --release -p weaft-cli --target-dir "$RUN/compiler"
   cargo build --locked --release --manifest-path examples/zip-runtime/Cargo.toml \
     --target-dir "$RUN/runtime-file"
   git archive --format=zip --output "$RUN/fixtures.zip" HEAD \
     examples/quickstart examples/plugin-collection
   python -m zipfile -e "$RUN/fixtures.zip" "$RUN/fixtures"
   ```

2. Run every step below for each fixture, using `$RUN/compiler/release/weaft`. Record the commit used for
   `git archive` and use byte-identical fixture copies from that commit on every platform.

   | Fixture under `$RUN/fixtures/examples` | Parameter |
   | --- | --- |
   | `quickstart` | `reviewer_focus=security` |
   | `plugin-collection` | `tone=formal` |

3. Set `SOURCE`, `WEAFT` and `PARAM` for the fixture. Set `PAIR` to its own absolute scratch
   directory and create `PAIR/app` for runtime staging. Keep the curated source and the
   destination path's parent directories stable until packing finishes. Build the Claude Code
   directory and host ZIP with the same parameter, then pack the source ZIP. Use the matching
   compiler executable in file-mode source builds.

   ```sh
   "$WEAFT" build --manifest-path "$SOURCE" --target claude-code \
     --out "$PAIR/direct" --param "$PARAM"
   "$WEAFT" build --manifest-path "$SOURCE" --target claude-code --zip \
     --out "$PAIR" --param "$PARAM"
   "$WEAFT" bundle-source "$SOURCE" --out "$PAIR/source.zip"
   python -m zipfile -t "$PAIR/claude-code.zip"
   python -m zipfile -t "$PAIR/source.zip"

   RUNTIME="$RUN/runtime-file/release/weaft-zip-runtime"
   "$RUNTIME" host "$PAIR/claude-code.zip" "$PAIR/app"
   "$RUNTIME" source "$PAIR/source.zip" "$WEAFT" claude-code "$PAIR/app" --param "$PARAM"
   ```

   Save both returned paths. Compare the full tree and file bytes to `PAIR/direct/claude-code`,
   including hidden files and the collection's `.claude-plugin/marketplace.json`. Repeat both
   archive commands at separate destinations and compare SHA-256 hashes. Also compare the two
   archive hashes for each pair between Linux and Windows.

4. Copy the paired compiler executable to a file under `PAIR` for embedding. Export the
   absolute resource paths as `WEAFT_HOST_ZIP`, `WEAFT_SOURCE_ZIP` and `WEAFT_COMPILER`.
   Set `EMBEDDED_TARGET` to a distinct absolute target directory per pair.

   ```sh
   cargo build --locked --release --manifest-path examples/zip-runtime/Cargo.toml \
     --features embedded --target-dir "$EMBEDDED_TARGET"
   ```

   Remove the copied source project and all three embedded resource files. Run both modes
   and compare the returned trees to the saved file-mode and direct outputs.

   ```sh
   EMBEDDED="$EMBEDDED_TARGET/release/weaft-zip-runtime"
   "$EMBEDDED" embedded-host "$PAIR/app"
   "$EMBEDDED" embedded-source claude-code "$PAIR/app" --param "$PARAM"
   ```

5. Record elapsed time and output size for quickstart and the collection. Use the directory
   build as the compile baseline and record the host ZIP, source ZIP and runtime sizes.

6. On Windows, run the CLI and runtime ZIP tests on a case-insensitive volume. With a junction
   outside `SOURCE` that points to a source subdirectory, try writing the source ZIP below a
   missing directory under the junction. Confirm the command exits with status 1 and leaves the
   missing directory absent. Repeat through a local directory's Windows network share alias to
   verify that mixed drive and share paths are rejected. On Unix, repeat the containment check
   with a bind mount where available.
