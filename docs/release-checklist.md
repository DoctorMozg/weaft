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
   - **opencode** (only once its cells are on): both fixture plugins load from
     `.opencode/plugins/`, skills and subagents are listed as `<p>/<name>`.
3. The end-to-end demo diffs in `CLAUDE.md` still show meaningful per-host differences.
