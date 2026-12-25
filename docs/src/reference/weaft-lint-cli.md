# weaft-lint command line

Reference for the standalone `weaft-lint` binary, which checks host-native agent files already on disk and the output of `weaft build`. It needs no `weaft.yaml`.

```bash
weaft-lint                                       # scan the repository
weaft-lint --strict --format github              # CI
weaft-lint --emitted claude-code dist/claude-code
```

To lint a weaft source project instead, use [`weaft lint`](./cli.md#weaft-lint). Rule IDs link to the [rule reference](../lint-rules.md). Configuration for `weaft lint` is in [Lint configuration](../lint-config.md).

## Synopsis

```text
weaft-lint [OPTIONS] [PATHS]...
```

| Option | Default | Meaning |
| --- | --- | --- |
| `[PATHS]...` | the whole scan root | Files or directories to check. Relative paths resolve from the working directory. Cannot be combined with `--emitted`. |
| `--emitted <HOST> <DIR>` | off | Check a `weaft build` output directory using `<HOST>`'s emit layout. `<HOST>` is one of the seven host IDs. |
| `--sourcemap <FILE>` | none | Attribute findings to authored sources with a `weaft build --sourcemap` sidecar. Requires `--emitted`. |
| `--root <DIR>` | nearest Git root | Scan root, and the place `weaft-lint.toml` is read from. |
| `--profile <ID>` | none | Enable `portable` or `authoring`. Repeatable. Adds to profiles from the config file. |
| `--allow-empty` | off | Exit `0` when no files are found. |
| `--strict` | off | Raise applicable warnings to errors. |
| `--format <FORMAT>` | `text` | `text`, `json` or `github`. |
| `-h`, `--help`, `-V`, `--version` | | Help and version. |

## What it scans

The scan root is `--root`, otherwise the nearest directory at or above the working directory that holds `.git`, otherwise the working directory. With no paths, the linter walks the root and checks files at known host layouts. It skips `.git`, `node_modules`, `target`, `vendor`, `.venv` and `dist`.

| Path | Kind reported |
| --- | --- |
| `.claude/skills/*/SKILL.md` | `claude-skill` |
| `.claude/agents/**/*.md` | `claude-subagent` |
| `.claude/commands/**/*.md`, `.claude/rules/**/*.md` | `claude-command`, `claude-rule` |
| `CLAUDE.md`, `CLAUDE.local.md`, `.claude/CLAUDE.md` | `claude-memory` |
| `.claude/settings.json` | `host-settings` |
| `AGENTS.md`, `AGENTS.override.md` | `agents-md`, `agents-override` |
| `.cursor/rules/**/*.mdc`, `.cursor/agents/*.md` | `cursor-rule`, `cursor-agent` |
| `.opencode/skills/*/SKILL.md`, `.opencode/agent/*.md` | `opencode-skill`, `opencode-agent` |
| `.agents/skills/*/SKILL.md` | `agent-skill` |
| `.agents/rules/*.md`, `.agents/agents/*.md`, `GEMINI.md` | `antigravity-rule`, `antigravity-agent`, `antigravity-memory` |
| `.pi/skills/*/**/SKILL.md`, `.pi/agents/**/*.md` | `pi-skill`, `pi-agent` |
| `.cursor/hooks.json`, `.codex/hooks.json` | `hook-config` |
| `.claude-plugin/plugin.json` and the Cursor, Codex and Antigravity equivalents, plus marketplace files | `plugin-manifest`, `marketplace-manifest` |

Other Markdown, such as `README.md`, is ignored. Pass a Markdown file explicitly to check it as a `prompt`. Directories you pass are walked for the layouts above, so a directory holding only ordinary Markdown finds no files.

Hosts are inferred from the files found. Set `hosts` in `weaft-lint.toml` to override that. A host's rules run only when the host is selected.

## Configuration file

`weaft-lint.toml` at the scan root sets rule levels, path excludes and profiles. A file named `.weaft-lint.toml` is ignored and produces a [WLF003](../rules/wlf003.md) notice.

```toml
version = 1
profiles = ["portable"]
exclude = [".cursor"]

[rules]
WLS008 = "off"
WLS004 = "warn"
```

Top-level keys: `version` (must be `1`), `hosts`, `profiles`, `exclude` (root-relative prefixes), `[rules]` (a rule ID, a category such as `WLS`, or `WL`, set to `off`, `warn` or `error`), `[ignore]` (path prefix to rule list) and `[codex]` (`project_doc_max_bytes`, `project_doc_fallback_filenames`). Unknown keys and invalid values exit `2`. With `--emitted`, `exclude` and `[ignore]` prefixes are relative to the emitted directory. Selector semantics match [Lint configuration](../lint-config.md#rule-selectors).

## Profiles

Profiles add checks beyond the defaults. `portable` checks skills against the Agent Skills specification (`WLA` rules). `authoring` adds authoring guidelines (`WLG` rules). An unknown profile ID exits `2`.

```text
$ weaft-lint --profile portable .claude/skills
error[WLA001 portable-unknown-key]: Unsupported portable frontmatter key `model`.
  --> .claude/skills/review/SKILL.md:4
  help: Remove this key before uploading to claude.ai or the Skills API.
warning[WLS008 invalid-enum-value]: Unrecognized Claude Code alias in `model`: "claude-sonnet-4-5"
  --> .claude/skills/review/SKILL.md:4
  help: Recommendation. Verify the model alias, full model ID, or deployment name for your provider. Source: https://code.claude.com/docs/en/model-config (checked 2026-12-12).
1 error, 1 warning in 1 file
```

## Output formats

All formats write to stdout. Fatal errors (exit `2`) write to stderr, except in `json`, which writes an error object to stdout. Findings are sorted by path, line, column and rule code.

### text

```text
$ weaft-lint
error[WLS004 yaml-parse]: Invalid YAML frontmatter: did not find expected ',' or ']' at line 4 column 1, while parsing a flow sequence at line 3 column 14
  --> .claude/agents/checker.md:4:1
  help: Hard requirement. Fix the YAML frontmatter. Claude Code skips this subagent.
warning[WLS008 invalid-enum-value]: Unrecognized Claude Code alias in `model`: "claude-sonnet-4-5"
  --> .claude/skills/review/SKILL.md:4
  help: Recommendation. Verify the model alias, full model ID, or deployment name for your provider. Source: https://code.claude.com/docs/en/model-config (checked 2026-12-12).
warning[WLC008 key-ignored-by-host]: `cursor` ignores `description` when `alwaysApply: true`
  --> .cursor/rules/style.mdc:2
  help: Recommendation. Remove the unused key or change when the rule applies. Source: https://docs.grok.com/build/agents-window/rules#rule-anatomy (checked 2026-12-10).
1 error, 2 warnings in 4 files
```

A problem that several hosts share prints and counts once. A clean run prints `N files checked, no issues`. Inputs the linter cannot check print as `skipped ".mcp.json": JSON configuration lint is unsupported` after the report.

### json

One line, version 1. Optional fields (`line`, `column`, `help`, `host`, `sources`) are omitted when empty. A problem that several hosts share is listed once per host. Shown here for the same scan, wrapped for reading.

```json
{"version":1,
 "findings":[{"rule":"WLS008","name":"invalid-enum-value","severity":"warning",
   "path":".claude/skills/review/SKILL.md","line":4,
   "message":"Unrecognized Claude Code alias in `model`: \"claude-sonnet-4-5\"",
   "help":"Recommendation. ...","host":"claude-code"}, ...],
 "files_checked":[{"path":".claude/agents/checker.md","kind":"claude-subagent"}, ...],
 "skipped":[],
 "summary":{"errors":1,"warnings":2}}
```

Emitted scans with `--sourcemap` add `sources` to findings and `sourcemap` plus `sourcemap_stale` to `summary`. A fatal error prints `{"version":1,"error":{"message":"..."}}` and exits `2`.

### github

GitHub Actions annotations first, then the text report, so the log stays readable if GitHub caps annotations. Text that could be read as a workflow command is neutralized.

```text
$ weaft-lint --format github
::error file=.claude/agents/checker.md,line=4,col=1,title=WLS004 yaml-parse::Invalid YAML frontmatter: did not find expected ',' or ']' at line 4 column 1, while parsing a flow sequence at line 3 column 14
::warning file=.claude/skills/review/SKILL.md,line=4,title=WLS008 invalid-enum-value::Unrecognized Claude Code alias in `model`: "claude-sonnet-4-5"
::warning file=.cursor/rules/style.mdc,line=2,title=WLC008 key-ignored-by-host::`cursor` ignores `description` when `alwaysApply: true`
error[WLS004 yaml-parse]: ...
...
1 error, 2 warnings in 4 files
```

## Exit codes

| Code | Meaning |
| --- | --- |
| `0` | No error findings. Warnings alone exit `0`. |
| `1` | At least one error finding, after `--strict` and the config levels apply. |
| `2` | The run is invalid: unknown profile or host, bad config, unreadable input, argument errors, or an empty scan without `--allow-empty`. |

```text
$ weaft-lint        # in a repository with no host files
weaft-lint: no files found under <root> (use --allow-empty to allow an empty scan)
$ echo $?
2
```

## `--strict`

`--strict` raises a warning to an error only when its rule has `Escalates` set in the [rule table](../lint-rules.md). Rule levels from `weaft-lint.toml` apply after it, so `WLS008 = "warn"` keeps that rule at a warning. `WLF003` config notices never escalate.

```text
$ weaft-lint --strict .claude/skills .cursor
error[WLS008 invalid-enum-value]: Unrecognized Claude Code alias in `model`: "claude-sonnet-4-5"
  --> .claude/skills/review/SKILL.md:4
  help: Recommendation. ...
error[WLC008 key-ignored-by-host]: `cursor` ignores `description` when `alwaysApply: true`
  --> .cursor/rules/style.mdc:2
  help: Recommendation. ...
2 errors, 0 warnings in 2 files
$ echo $?
1
```

## Checking build output

`--emitted <HOST> <DIR>` reads `<DIR>` with the layout `weaft build` uses for `<HOST>`. The installed layout does not apply. Finding paths are relative to `<DIR>`. The configuration still comes from the repository you run in.

```bash
weaft build --sourcemap --manifest-path examples/quickstart --out dist
weaft-lint --emitted claude-code dist/claude-code
```

### Attributing findings to sources

Pass the sidecar `weaft build --sourcemap` wrote to `<out>/.weaft/<host>.sourcemap.json`. A finding in a file whose bytes match the map lists the authored files that produced it, with paths relative to the weaft project root.

```text
$ weaft-lint --emitted claude-code dist/claude-code --sourcemap dist/.weaft/claude-code.sourcemap.json
warning[WLS008 invalid-enum-value]: Unrecognized Claude Code alias in `model`: "claude-sonnet-4-5"
  --> skills/safe-deleter/SKILL.md:7 from skills/safe-deleter.md (relative to the weaft project root)
  help: Recommendation. ...
```

In `json`, `summary.sourcemap` is `none` (no `--sourcemap`), `used`, `unreadable` or `unsupported` (a version the linter does not read). `summary.sourcemap_stale` counts emitted files whose bytes differ from the map. Those files get no attribution. The sidecar status never changes the exit code.

```text
"summary":{"errors":0,"warnings":3,"sourcemap":"used","sourcemap_stale":1}
```

## CI example

Build with a source map, then lint the output. Both steps fail the job on an error.

```yaml
name: agent-config
on: [pull_request]
jobs:
  lint:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/checkout@v4
      - name: Install weaft and weaft-lint
        run: |
          cargo install --git https://github.com/DoctorMozg/weaft --rev <sha> weaft-cli
          cargo install --git https://github.com/DoctorMozg/weaft --rev <sha> weaft-lint
      - name: Compile
        run: weaft build --sourcemap --out dist
      - name: Lint compiled output
        run: |
          weaft-lint --strict --format github \
            --emitted claude-code dist/claude-code \
            --sourcemap dist/.weaft/claude-code.sourcemap.json
      - name: Lint installed files
        run: weaft-lint --strict --format github --allow-empty
```

Replace `<sha>` with the commit you want, or install prebuilt binaries from a release with `DoctorMozg/weaft@v0` or `install.sh`.
