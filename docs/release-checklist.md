# Release checklist

Run before tagging a weaft release. CI (`.github/workflows/ci.yml`) covers formatting, lint,
docs, MSRV, tests on Linux, macOS and Windows, crate packaging with an install of both commands
from the packaged crates, and the npm and PyPI packaging scripts. The host installs below are still manual. Record the date, the weaft commit and each
host version in the release notes.

## Cutting a release

Every crate, the npm launcher and the Python wheels share one version, `[workspace.package]
version` in `Cargo.toml`.

1. Bump `version` in `Cargo.toml`, plus `version` and all six `optionalDependencies` in
   `npm/weaft/package.json`, and the exact `=X.Y.Z` pins on the four internal crates in
   `[workspace.dependencies]` and on `weaft-hosts` in `crates/weaft-lint/Cargo.toml`. Exact pins
   keep a published crate from resolving a sibling of a later patch release. CI fails when npm and Cargo disagree, and
   cargo refuses to resolve a stale pin. Run `cargo check` to refresh `Cargo.lock`.
2. Rename `## [Unreleased]` in `CHANGELOG.md` to `## [X.Y.Z] - YYYY-MM-DD`. The release workflow
   refuses a stable tag without that heading.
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

None of this was configured as of 2026-12-14. Check it before the first tag:
`gh api repos/DoctorMozg/weaft/environments` must list all four with a reviewer, and
`gh api repos/DoctorMozg/weaft/immutable-releases` must report `enabled: true`.

- Environments `release`, `npm`, `pypi` and `crates-io` each have a required reviewer, and
  deployments limited to tags `v*`. Without a protection rule an environment gates nothing.
- Turn on immutable releases, so a published release's assets cannot change.

### One-time registry bootstrap

Before the first tag, check the names are still free: `weaft` on PyPI, `@doctormozg/weaft*` on
npm (the scope is the `doctormozg` org shared with orno) and the five crates on crates.io.

- **PyPI** supports pending publishers: add one for project `weaft`, repository
  `DoctorMozg/weaft`, workflow `release.yml`, environment `pypi`, before the first release.
  A pending publisher does not reserve the name.
- **npm** and **crates.io** allow trusted publishing only on a package that already exists, so
  their first version is published by hand with a short-lived token, while `publish-release` is
  still waiting for approval:
  0. Record the D6 evidence for the exact tagged commit in ADR-0020's `## Provenance / Links`,
     with the decider's approval. Nothing below runs before that.
  1. crates.io, from the tag and not from `master`:
     `git worktree add ../weaft-release vX.Y.Z`, then in it
     `cargo publish --locked -p <crate>` in the order in the table.
  2. npm: download the run's `npm-tarballs` artifact and `npm publish <tgz> --access public`,
     platform packages first, launcher last, adding `--tag next` for a prerelease. The artifact and the approval both expire (artifacts
     after the retention period, a waiting deployment after 30 days), so bootstrap within that
     window or push a new tag.
  3. Configure the trusted publisher (workflow `release.yml`, the environment above) on each
     package, revoke the token, set the three variables to `true`, then approve
     `publish-release`. The registry jobs skip the versions already published by hand.
  4. Tag `-rc.2` to prove the OIDC uploads that the bootstrap run skipped, before the stable tag.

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
   - **Codex:** `.agents/plugins/marketplace.json` requires no extra `policy` or `category`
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
