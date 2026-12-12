# Release checklist

Run before tagging a weaft release. The repo has no CI, so these steps are the only release
check. Record the date, the weaft commit and each host version in the release notes.

## Every release

1. `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings` and `cargo test` pass
   (default features).
2. The same `cargo clippy` and `cargo test` pass with
   `--features weaft-cli/unstable-plugin-packages`.
3. `cargo install --path crates/weaft-cli` with default features, then build
   `examples/plugin-collection` (whose `weaft.yaml` sets `plugins_dir:`); it must fail with a
   parse error (`weaft::plugin::unavailable`, [ADR-0013](decisions/0013-plugin-packages.md) item
   13).
4. The end-to-end demo diffs in `CLAUDE.md` still show meaningful per-host differences.

## After the plugin-package gate lifts

Replace step 3 with the end-to-end installs from ADR-0013's Confirmation, using the
install fixture (`examples/plugin-collection`), one pushed repository per `dist/<host>/`:

- **Claude:** `claude plugin validate` passes on each package and on `dist/claude-code`;
  after `claude plugin marketplace add` and installing both plugins, every skill and agent
  is listed under its `<plugin>:` prefix, and the greeter's `fs` MCP server
  (`npx -y @modelcontextprotocol/server-filesystem .`) shows as connected in the session's MCP
  server list, with the command recorded.
- **Codex:** after `codex plugin marketplace add` and installing both plugins, every
  fixture skill is listed. For a repository install and a local-path install, rebuild with
  a bumped `version` and a changed skill body, update, and check the new body loads. Confirm
  whether marketplace entries need fields beyond `name`/`source`/`description`/`version` (for
  example `policy` or `category`) and record the answer by ADR-0013 amendment.
- **Cursor:** after a team-marketplace import of the `dist/cursor` repository, every
  fixture rule and agent appears.
- **opencode** (only once its cells are on): both fixture plugins load from
  `.opencode/plugins/`, skills and subagents are listed as `<p>/<name>`.
- **Flat `plugin` template variable:** ADR-0012 item 8's flat `plugin` template variable (deferred
  from the initial implementation because it changes the flat template context) must be decided by
  an ADR-0013 amendment through `/govern` before the gate lifts.
