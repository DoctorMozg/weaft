# weaft examples

| Example | What it shows |
| --- | --- |
| [Quickstart](quickstart/weaft.yaml) | Compile one skill and subagent for several hosts and compare the results. |
| [Support toolkit](support-toolkit/weaft.yaml) | Author all nine artifact kinds, build for all seven targets, and trace a lint finding back to source. |
| [Plugin collection](plugin-collection/weaft.yaml) | Build two plugins, inspect host-specific manifests and indexes, and select a single plugin. |
| [Installed config](installed-config/weaft-lint.toml) | Lint host-native files with discovery, a portable profile, and per-path rules. |
| [Portable operations](portable-operations/README.md) | Build with questions, delegation, and tool names adapted for each host. |
| [Claude import](claude-import/README.md) | Import a local Claude plugin and repair a README link to its relocated skill. |
| [ZIP runtime](zip-runtime/README.md) | Load a host archive or compile a source archive in a Rust app. |

## Run the examples

From the repository root, build both binaries and put them on your `PATH`.

```bash
cargo build --locked -p weaft-cli -p weaft-lint
export PATH="$PWD/target/debug:$PATH"
work=$(mktemp -d)
```

Run [verify.py](verify.py) with Python 3.10 or later to check the expected files, diagnostics,
and exit codes in a temporary directory. It takes the paths to both binaries.

```bash
python3 examples/verify.py target/debug/weaft target/debug/weaft-lint
```

The verifier also generates a few failing inputs in its temporary directory. It checks a bad
parameter value, a soft skill token budget (`WLB001`), a hard merged instruction byte cap
(`WLB003`), a cross-plugin name collision (`WLP002`), and an empty linter scan.
Check the build exit code before using its output. A build with `WLB003` can write files
and still exit 1.

## Scaffold and compile

```bash
weaft init starter --path "$work"
weaft init minimal --path "$work" --minimal --target codex --target agents-md
weaft build --manifest-path "$work/minimal/weaft.yaml" --out "$work/minimal-dist"
weaft build --manifest-path examples/quickstart --out "$work/quickstart"
diff "$work/quickstart/claude-code/skills/safe-deleter/SKILL.md" \
     "$work/quickstart/cursor/rules/safe-deleter.mdc"
```

`diff` exits 1 because both the frontmatter and permission instructions differ.

## Build the support toolkit

```bash
weaft targets
weaft build --manifest-path examples/support-toolkit --out "$work/toolkit" --sourcemap
weaft preview --manifest-path examples/support-toolkit --target codex \
  --param queue=incident --param include_followup=false --param max_checks=2
weaft tokens --manifest-path examples/support-toolkit --target claude-code --param max_checks=2
weaft lint --manifest-path examples/support-toolkit --strict
```

Open [the directory skill](support-toolkit/skills/triage-ticket/SKILL.md) to see all three
parameter types, a relative phase include, a shared fragment, and the `ask()` macro. The
preview switches to the incident queue, sets the initial checks to two, and skips the follow-up
step. Its host branches change the question guidance, asset reference, and subagent mention.

| Source | What to look for |
| --- | --- |
| [Instructions](support-toolkit/instructions/overview.md) and [kind override](support-toolkit/commands/handoff.md) | Both merge into Claude Code's `CLAUDE.md` and the Codex and generic `AGENTS.md` files. Antigravity writes each one as a rule under `.agents/rules/`. |
| [Directory skill](support-toolkit/skills/triage-ticket/SKILL.md) | Claude Code emits `skills/triage-ticket/SKILL.md` with `allowed-tools`. Cursor emits `rules/triage-ticket.mdc` with `globs` and `alwaysApply`. Codex and Antigravity emit `.agents/skills/triage-ticket/SKILL.md`. Pi emits `.pi/skills/triage-ticket/SKILL.md`. OpenCode emits `.opencode/skills/triage-ticket/SKILL.md`. The generic target includes the skill body in `AGENTS.md`. |
| [Flat skill](support-toolkit/skills/write-handoff.md) | Targets only Claude Code and Codex, and shares the directory skill's footer fragment. |
| [Subagent](support-toolkit/agents/ticket-reviewer.md) | Claude Code emits `tools` and `disallowedTools`, Cursor keeps `readonly`, OpenCode emits `mode: subagent`, and Codex puts the rendered prompt into `developer_instructions` in TOML. It skips Antigravity, which rejects restricted tools, so the Antigravity skill drops its mention of the reviewer. |
| [Project assets](support-toolkit/assets/triage-rubric.txt) | The build copies the rubric alongside each emitted skill for asset-capable hosts: Claude Code, Codex, Antigravity and Pi. |
| [MCP and settings](support-toolkit/weaft.yaml) | Claude Code puts both MCP servers in `.mcp.json` and settings in `.claude/settings.json`. The MCP entries are configuration examples. The build does not start servers. |
| [Command](support-toolkit/commands/triage-status.md) | Claude Code emits `commands/triage-status.md`. Other targets report `WLC001`. |
| [Hook](support-toolkit/hooks/hooks.json), plugin identity, and ignore list | Every project-scope target reports `WLC001` for these kinds. Hooks ship only in [plugin packages](../docs/src/plugin-packages.md). |

The manifest's `lint` block sets levels by category and rule ID, and allows `WLC004` for the
ticket reviewer. The separate `WLC019` warning still reports that Claude Code's
read-only mapping permits Bash. The source lint reports field and question-tool
differences on other targets as well. To treat guard loss as an error, run:

```bash
weaft lint --manifest-path examples/support-toolkit --strict-migration
```

This fixture exits 1 with a `WLC019` error. Token counts are approximate. See
[lint configuration](../docs/src/lint-config.md) and
the [rule reference](../docs/src/lint-rules.md) for the available controls and diagnostic IDs.

## Package the plugin collection

```bash
weaft build --manifest-path examples/plugin-collection --out "$work/collection"
weaft build --manifest-path examples/plugin-collection --target claude-code \
  --plugin greeter --out "$work/greeter"
weaft preview --manifest-path examples/plugin-collection --plugin greeter --param tone=formal
weaft tokens --manifest-path examples/plugin-collection --target claude-code --plugin greeter
weaft lint --manifest-path examples/plugin-collection --plugin greeter
```

Compare the full Claude Code build with the filtered one. The full build has a marketplace and
two package manifests. The filtered build omits the marketplace and keeps both plugins'
contributions to the shared `CLAUDE.md`, including the reviewer kit's review rules.

The [greeter](plugin-collection/plugins/greeter/plugin.yaml) inherits the project's MCP server
and uses `plugin.name` in its skill template. The
[reviewer kit](plugin-collection/plugins/reviewer-kit/plugin.yaml) clears inherited MCP servers
and adds its own `strictness` parameter. Cursor writes `.cursor-plugin` manifests and Codex
writes skill packages alongside project-level instructions and subagents. Generic AGENTS.md
output merges instructions and skill bodies into one fenced document.

When `weaft targets` shows `inline` for OpenCode plugin skills and agents, inspect
`opencode/plugins/greeter/index.ts` and `opencode/plugins/reviewer-kit/index.ts` in the full
build. The generated modules register namespaced skills and agents. `WLP014` explains why the
inline greeter has no copied asset.
See [plugin packages](../docs/src/plugin-packages.md) for layout details.

## Import a Claude plugin

```bash
weaft import-claude examples/claude-import --target codex --rewrite-readme-links \
  --out "$work/review-source" > "$work/migration.json"
weaft build --manifest-path "$work/review-source" --out "$work/review-dist"
```

The source plugin selects `guides/review/SKILL.md`. Both generated packages
contain `skills/review/SKILL.md`, and their README links point to that path.
Open `migration.json` to see the relocation and the rewritten destination.
Omit `--rewrite-readme-links` to keep the original README bytes.

## Lint files already installed for a host

```bash
weaft-lint --root examples/installed-config
weaft-lint --root examples/installed-config --profile portable --format json
weaft-lint --root examples/installed-config --profile portable --strict --format github
weaft-lint --root examples/installed-config --profile portable --strict \
  examples/installed-config/.agents/skills/review
weaft-lint --root examples/installed-config --strict examples/installed-config/prompts/review.md
```

The first scan succeeds, and the next reports `WLA001` for the Claude skill's `argument-hint`
and `WLA004` for its name and directory mismatch. Strict mode promotes `WLA004` to an error
and emits both findings as GitHub annotations. Scanning the portable skill alone succeeds.
Pointing the last command at a standalone prompt that deliberately has invalid YAML reports
`WLM001`. Relative positional paths resolve from your working directory.

The fixture's `weaft-lint.toml` selects hosts, excludes `vendor/`, suppresses `WLC008` for one
agent, and sets a Codex instruction chain budget with `TEAM.md` as a fallback. To see the effect
of the agent override, copy the fixture to a temporary directory and remove its `[ignore]`
entry. Scoped suppressions and rule levels apply to `weaft-lint` scans.

## Trace a finding in generated output

Use the support toolkit build from earlier. Lower the linter's Codex instruction budget in a
temporary config to trigger `WLB004` on its merged `AGENTS.md`.

```bash
mkdir "$work/emitted-lint"
cat > "$work/emitted-lint/weaft-lint.toml" <<'EOF'
version = 1

[codex]
project_doc_max_bytes = 32
EOF
weaft-lint --root "$work/emitted-lint" --emitted codex "$work/toolkit/codex" \
  --sourcemap "$work/toolkit/.weaft/codex.sourcemap.json" --format json
```

The command exits 1 and lists `commands/handoff.md` and `instructions/overview.md` in the
finding's `sources`, in the order they appear in the merged file. Append a line to the temporary
`AGENTS.md` and rerun the scan. The finding still appears, its `sources` disappear, and the
summary's `sourcemap_stale` count becomes 1.
