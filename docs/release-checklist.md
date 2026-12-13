# Release checklist

Run before tagging a weaft release. The repo has no CI, so these steps are the only release
check. Record the date, the weaft commit and each host version in the release notes.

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
