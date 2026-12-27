<!-- markdownlint-disable MD033 MD013 MD041 -->
<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="assets/hero/weaft-enamel.webp" />
    <img src="assets/hero/weaft-paper.webp" alt="weaft, by SGON.AI: one source, compiled for every coding agent" width="100%" />
  </picture>
</p>

# weaft

<p align="center"><em>Write an agent skill once. Compile it for every coding agent — adapted to what each one can actually do.</em></p>

<p align="center">
  <a href="https://github.com/DoctorMozg/weaft/releases"><img src="https://img.shields.io/github/v/release/DoctorMozg/weaft?sort=semver&amp;logo=github&amp;label=release&amp;style=flat" alt="GitHub release" /></a>
  <a href="Cargo.toml"><img src="https://img.shields.io/badge/Rust-1.85%2B-A44716?style=flat&amp;logo=rust" alt="Rust: 1.85+" /></a>
  <a href="docs/src/introduction.md"><img src="https://img.shields.io/badge/docs-mdBook-1D5EAA?style=flat" alt="docs: mdBook" /></a>
  <a href="docs/src/capability-matrix.md"><img src="https://img.shields.io/badge/targets-7-6445A3?style=flat" alt="targets: 7" /></a>
  <a href="#commands"><img src="https://img.shields.io/badge/Compile%20%2B%20lint-126B67?style=flat" alt="Compile + lint" /></a>
  <a href="#license"><img src="https://img.shields.io/badge/license-MIT-1D5EAA?style=flat" alt="License: MIT" /></a>
</p>

<p align="center"><img src="assets/gifs/weaft-build.gif" alt="weaft build compiles examples/quickstart once per host: claude-code gets SKILL.md, the subagent, CLAUDE.md, .mcp.json and settings.json; cursor gets .mdc rules and the subagent; agents-md gets one AGENTS.md. Kinds a host can't hold are skipped with a warning, 10 files for 3 targets" width="100%" /></p>
<!-- markdownlint-enable MD033 MD013 MD041 -->

You support more than one coding agent, so the same skill ends up living three times — a
Claude Code `SKILL.md`, a Cursor `.mdc` rule, an `AGENTS.md` block — and the copies drift
the moment you edit one. Worse, a hand-port is usually just a renamed file: it ignores that
Claude Code has subagents and a tool allowlist while Cursor gates permissions through its
own UI and runs agents read-only. **weaft** keeps **one** source project and compiles it per
host, branching on a capability matrix so every target gets output adapted to what it can
actually do — different instructions and different frontmatter, not a renamed file.

> **Status:** pre-1.0 (v0.3.0). Targets include `claude-code`, `cursor`, `agents-md`,
> `opencode`, `codex`, `antigravity`, and `pi`. Antigravity emits project rules,
> skills, and unrestricted subagents. Pi emits skills and supports subagents
> through an explicit manifest opt-in. Antigravity package support is pending
> pinned live qualification and sign-off.

## Why weaft

- **One source of truth.** Maintain a single project and recompile it for each host.
- **Capability-aware, not cosmetic.** Output branches on a host capability matrix exposed to
  your templates as `{{ host.* }}`. The same source yields *meaningfully different* output
  per target — different instructions and different frontmatter, not just a renamed file.
- **Fails loud, never silent.** Templates render in strict mode: an undefined `{{ host.* }}`
  is a hard error, so a capability typo breaks the build instead of quietly emitting nothing.
- **Skips what a host can't represent.** A subagent has no place in `AGENTS.md`, so weaft
  skips it *with a warning* rather than emitting something the host can't use.
- **Honest about limits.** Token budgets are weaft's own heuristics, not host-documented
  caps, and counts come from an approximate tokenizer — both say so out loud.
- **Lint before you ship.** `weaft lint` checks required fields, target validity, unused
  parameters, and token budgets; `--strict` turns budget overflow into a CI failure.
- **Check installed agent files.** The standalone `weaft-lint` binary checks host-native
  files such as Claude Code skills, Cursor rules, and `AGENTS.md`.

## Ship skills with an agent-driven application

An agent-driven app can ship the skills that define its workflows. For example, a support
app can bundle a `triage-ticket` skill that tells its agent what information to collect and
when to escalate a case.

Keep the skill sources and `weaft.yaml` in your app repo and compile them as part of your
release build. This command builds the Claude Code files from a weaft project in `agent-skills/`.

```bash
weaft build --manifest-path agent-skills --target claude-code
```

Bundle `dist/claude-code/skills/` with the app and install the skills where the host loads
them. This lets you release changes to the app and its agent's workflows together. If you
support multiple hosts, compile the same sources for each one.

For a ready-to-unpack host tree, add `--zip` to `weaft build`. This writes
`dist/claude-code.zip`, with all files relative to the host output root. If the app picks
the host or parameters at runtime, run `weaft bundle-source agent-skills --out dist/agent-skills.zip`
from a stable copy of your source tree. Ship the archive with the matching weaft executable
for each platform.

On Windows, use two local paths or paths on the same network share for `bundle-source`.

Both archives use Stored ZIP. Open them with a seekable ZIP reader that reads the central
directory, such as Python's `zipfile`. The standalone Rust example shows how to run both
workflows with files or bytes embedded in the app. [ZIP runtime example](examples/zip-runtime/README.md)

## The capability matrix

Every compile branches on this matrix. Each host's traits are exposed to your templates as
`{{ host.* }}`, so referencing a capability in a template — or adding one in `weaft-hosts` —
makes it available everywhere at once.

| Capability | `claude-code` | `cursor` | `agents-md` |
| --- | :---: | :---: | :---: |
| Subagents | ✅ via `Task` | ✅ via `Agent` | — |
| Bundled assets | ✅ | — | — |
| Subagent tool allowlist | ✅ | — *(read-only flag)* | — |
| Structured user questions | ✅ `AskUserQuestion` *(not in subagents)* | ✅ *non-blocking* | — |
| Token budget *(heuristic)* | `8000` | `6000` | — |

The table covers the three targets used in the examples below. Run `weaft targets`
for the full list. Because `agents-md` has no subagent concept, weaft skips subagents
for that target with a warning.

## Quickstart

### Install

Every release from v0.2.0 on ships both executables, `weaft` and `weaft-lint`, for Linux
(x64 and arm64, static musl), macOS 11 or later (x64 and arm64) and Windows (x64 and arm64):

```bash
npm install -g @doctormozg/weaft        # or: npx @doctormozg/weaft build
pipx install weaft                      # or: pip install weaft / uv tool install weaft
cargo install weaft-cli weaft-lint      # builds from crates.io (MSRV 1.85)
curl -fsSL https://github.com/DoctorMozg/weaft/releases/latest/download/install.sh | bash
```

`install.sh` verifies the archive's SHA-256 and installs into `~/.cargo/bin`. Set `WEAFT_VERSION=vX.Y.Z`
to pin a release and `WEAFT_INSTALL_DIR` to change the directory. Archives and checksums for manual
download are on the [releases page](https://github.com/DoctorMozg/weaft/releases).

In GitHub Actions, the bundled action installs weaft and runs one command:

```yaml
- uses: DoctorMozg/weaft@v0
  with:
    command: lint                         # any weaft subcommand; or set tool: weaft-lint
    args: '["--strict", "--manifest-path", "agents"]'
```

`@v0` follows the latest release. To pin one, use `@vX.Y.Z`, or a commit SHA together with
`version: vX.Y.Z`; the action refuses a SHA without `version`, since the SHA names no release.

### Build from source

Install `weaft` from the workspace (MSRV 1.85):

```bash
git clone https://github.com/DoctorMozg/weaft.git
cd weaft
cargo install --path crates/weaft-cli   # installs the `weaft` binary
weaft --help
```

Prefer not to install? `cargo build --release` leaves the binary at `target/release/weaft`.

Install the standalone `weaft-lint` binary from the workspace (`cargo install --path crates/weaft-lint`)
or from Git (replace `<sha>` with the commit SHA you want to install):

```bash
cargo install --git https://github.com/DoctorMozg/weaft --rev <sha> weaft-lint
```

The binary carries the same MIT license as weaft.

### Compile the bundled example

The repo ships a runnable demo at [`examples/quickstart`](examples/quickstart):

```bash
weaft build --manifest-path examples/quickstart    # → dist/<target>/...
```

Now watch the capability matrix do real work — the **same** skill source, compiled two ways:

```bash
diff dist/claude-code/skills/safe-deleter/SKILL.md \
     dist/cursor/rules/safe-deleter.mdc
```

The two files differ in their *instructions* and their *frontmatter*, not just the filename.

See the [complete example set](examples/README.md) for all targets and artifact kinds,
plugin packaging, lint workflows, and a runnable verification script.

### Start your own project

```bash
weaft init my-project     # scaffolds weaft.yaml + skills/ + agents/  (--minimal for the bare version)
weaft build --manifest-path my-project
```

## How a source project is shaped

```text
my-project/
├── weaft.yaml          # project info: name, version, targets.supported, parameters
├── skills/    *.md     # skills:    YAML frontmatter + Jinja2 body
├── agents/    *.md     # subagents: YAML frontmatter + Jinja2 body
├── fragments/ *.md.j2  # shared partials, pulled in with {% include %} / {% import %}
└── assets/             # optional; copied into Claude skill dirs (hosts that support it)
```

`weaft.yaml` declares the project name, version, the `targets.supported` list, and any
`parameters` your templates read (overridable at build time with `--param key=value`). Every
skill and subagent is a Markdown file: `---`-fenced YAML frontmatter on top, a
[MiniJinja](https://docs.rs/minijinja) body below. The body sees the whole capability matrix
as `{{ host.* }}`, so one body branches per target.

### Conditional artifacts

Put a top-level `when` in the YAML frontmatter of a skill, subagent, instruction, or command.

```yaml
when: 'params.enable_review and host.id == "claude-code"'
```

Here `enable_review` is a Boolean project parameter. For hooks, use a top-level JSON
string `"when"` in `hooks/hooks.json` to gate the whole document. weaft consumes
both forms before emitting host files.

For each supported target, weaft evaluates the expression using `host` and `params`.
The result must be a Boolean. Syntax errors, undefined values that cause evaluation
to fail, and non-Boolean results are errors. A false result omits the entire artifact,
including its companions, assets, and any contribution to a merged file or package.
Build, preview, tokens, and lint accept `--param enable_review=true`.
Each invocation checks one set of parameter values.
Use a fresh output directory when changing flags. A build leaves previously emitted files in place.

### Plugin READMEs and command hooks

Use `README.md.j2` at the plugin root to render `README.md` with `host` and
`params`. For example, wrap T3 instructions in `{% if params.t3 %}…{% endif %}`.
A plain `README.md` is copied verbatim. Supplying both files is an error.

To run a Claude command hook on Codex, opt in on the handler in `hooks/hooks.json`.

```json
{
  "hooks": {
    "SessionStart": [{
      "matcher": "startup|clear|compact",
      "hooks": [{
        "type": "command",
        "command": "\"${CLAUDE_PLUGIN_ROOT}\"/scripts/start.sh",
        "targets": {"codex": {"adapt": true}}
      }]
    }]
  }
}
```

Claude keeps the original command. Codex receives one `scripts/weaft-adapter.py`
per opted-in plugin. It requires Python 3.10+ and a directly executable shell
script under `scripts/`. The adapter supplies Claude-style JSON on stdin,
sets `CLAUDE_PLUGIN_ROOT`, `CLAUDE_PROJECT_DIR` and `CLAUDE_CODE_SESSION_ID`,
and returns `additionalContext`. Shell expressions and command arguments are rejected.

Codex 0.179.0 was tested with session startup, `UserPromptSubmit`, wildcard
`PostToolUse` and successful local `apply_patch` events. Adapted `Edit` and
`Write` handlers receive a file path once per distinct surviving Markdown
destination. This route does not reproduce general-purpose file tool inputs.
Use an explicit `{"drop": true}` route for unsupported events. For example,
a prompt cannot supply a completed answer. Antigravity adapters are available
for replay and workspace tests only pending package approval. On Antigravity,
`SessionStart` injects context through `injectSteps`. For Markdown writes and
edits, `PostToolUse` appends context to the current tool result using
`overwriteResult`. A silent handler leaves the result untouched.

## Same source, different output

This is weaft's whole reason to exist — each demo below is **one** source file, compiled into
genuinely different artifacts.

### Skill — `safe-deleter`

[`examples/quickstart/skills/safe-deleter.md`](examples/quickstart/skills/safe-deleter.md)
has one permission step that branches on the host's permission model:

```jinja
## Permission step
{% if host.permission_model == "explicit" -%}
{{ host.ask_user_syntax }} List exactly which files you will delete and wait for an explicit "yes".
{%- elif host.permission_model == "implicit" -%}
{{ host.ask_user_syntax }} The host's own approval UI will gate the deletion — surface the full file list so the user can approve.
{%- endif %}
```

Compiled for **Claude Code** (`dist/claude-code/skills/safe-deleter/SKILL.md`):

```markdown
## Permission step
Pause and ask the user explicitly in chat before proceeding. List exactly which files you will delete and wait for an explicit "yes".
```

Compiled for **Cursor** (`dist/cursor/rules/safe-deleter.mdc`):

```markdown
## Permission step
Output a clear question in the chat panel and wait for the user's reply. The host's own approval UI will gate the deletion — surface the full file list so the user can approve.
```

Same source, different *behavior* — and Claude Code gets `allowed-tools:` frontmatter while
Cursor gets `globs:` / `alwaysApply:`.

<!-- markdownlint-disable-next-line MD013 -->
![The safe-deleter template branches on host.permission_model: Claude Code gets allowed-tools and model frontmatter and an explicit ask in chat; Cursor gets globs and alwaysApply and a question in the chat panel](assets/gifs/weaft-skill.gif)

### Subagent — `code-reviewer`

[`examples/quickstart/agents/code-reviewer.md`](examples/quickstart/agents/code-reviewer.md)
shows how weaft adapts one subagent to Claude Code and Cursor. Claude Code gets a tool
allowlist and a denylist for built-in editors. Cursor gets its native `readonly` flag.

| | Claude Code | Cursor |
| --- | --- | --- |
| frontmatter | `tools: [Read, Grep, Bash]`, `model: inherit`, `disallowedTools: [Write, Edit, NotebookEdit]` | `model: inherit`, `readonly: true`, `is_background: false` |
| body line | `Use only these tools: Read, Grep, Bash.` | `You run in read-only mode; report findings without editing files.` |

`weaft lint` warns when a target drops a restriction or keeps only part of it. In this
example, `WLC003` flags the missing tool allowlist on Cursor and `WLC004` flags Bash on
Claude Code because it can still write. Both guard losses also trigger `WLC019`.
Use `--strict-migration` with `build`, `preview` or `lint` to treat those losses as errors.

`agents-md` has no subagent format, so weaft **skips it with a warning**.

<!-- markdownlint-disable-next-line MD013 -->
![code-reviewer compiled three ways with lint warnings for tool coverage and broad Bash grants](assets/gifs/weaft-subagent.gif)

## Commands

| command | what it does |
| --- | --- |
| `weaft init <name>` | scaffold a new project (`--target` repeatable, `--minimal`, `--path`) |
| `weaft build` | compile every skill + subagent for every supported target into `dist/` (`--target`, `--out`). Use `--sourcemap` to write source maps alongside the host directories. |
| `weaft build --target <id> --zip` | compile a single host to `<out>/<id>.zip`. Collections that declare shared resources can filter packages with `--plugin`. Use directory builds for `--sourcemap`. |
| `weaft import-claude <dir> --out <dir>` | turn a local Claude plugin into editable weaft source and print a JSON migration report. See the [import example](examples/README.md#import-a-claude-plugin). |
| `weaft bundle-source <dir> --out <zip>` | archive a curated source directory containing `weaft.yaml`. Write the ZIP outside the source directory. |
| `weaft preview --target <id>` | render one target to stdout without writing files |
| `weaft lint` | check required fields, targets, unused parameters, token budgets, and host capabilities (`--strict` fails on overflow). See [lint configuration](docs/src/lint-config.md) to silence advisory findings. |
| `weaft tokens` | per-target token usage |
| `weaft targets` | print the capability matrix |

Project commands accept `--manifest-path` (a `weaft.yaml` or its directory).
`import-claude` and `bundle-source` take a source directory as a positional argument. The rendering
commands — `build`, `preview`, `tokens` — also accept repeatable `--param key=value` to
override declared parameters.

### Lint installed files

`weaft lint` checks source projects defined by `weaft.yaml`. Run `weaft-lint` from any
repository to check host-native files already on disk. It works without a `weaft.yaml`.

```text
weaft-lint [PATHS...] [--root DIR] [--allow-empty] [--strict] [--format text|json|github]
```

With no paths, the linter scans the nearest directory at or above the working directory
that contains `.git`. It uses the working directory if there is no Git root. Use `--root`
to choose a different root. Relative input paths resolve from the working directory.
The linter infers hosts from the primary host associated with each discovered path unless
you set `hosts` in the config.

Put `weaft-lint.toml` at the scan root to set rule levels. This example treats YAML
frontmatter parse warnings as errors.

```toml
version = 1

[rules]
WLS004 = "error"
```

`[rules]` accepts `WL`, a rule category, or a rule ID and sets it to `off`, `warn`, or
`error`. Use `exclude` to skip root-relative path prefixes and `[ignore]` to suppress
selected rules under those prefixes. `profiles` can enable `portable`, `authoring`, or both.
A lone `.weaft-lint.toml` produces a `WLF003` notice and its contents are ignored.

The exit code is `0` when there are no errors, `1` for error findings, and `2` for tool
or configuration failures such as unknown host or rule IDs. An empty scan exits `2`
unless you pass `--allow-empty`. `--strict` promotes applicable warnings to errors.
`WLF003` stays a warning in strict mode.

Use `--emitted <host> <dir>` to check weaft build output with the selected host's
output layout. Generate and pass the optional source map to trace findings back to the
project that produced them.

```bash
weaft build --sourcemap --manifest-path examples/quickstart
weaft-lint --emitted claude-code dist/claude-code --sourcemap dist/.weaft/claude-code.sourcemap.json
```

`--sourcemap <file>` requires `--emitted`. Relative paths resolve from the working
directory. Supply the map explicitly to enable attribution. A finding in a file whose
bytes match the map lists every contributing artifact. Source paths are relative to the
weaft project root. Stale entries supply no attribution.

For completed emitted scans, the JSON v1 summary includes `sourcemap` (`none`, `used`,
`unreadable`, or `unsupported`) and `sourcemap_stale`, the number of readable emitted
files whose bytes differ from the map. These fields appear only in emitted scans.
Sidecar status has no effect on the exit code.

JSON v1 findings carry the rule ID in `rule` and the display name in `name`. Both tools
use the `WL` rule registry. Each rule belongs to one tool. See the
[generated rule reference](docs/src/lint-rules.md).

## Plugin collections

Setting `plugins_dir:` in `weaft.yaml` compiles each subdirectory under it into a per-host plugin
package (`dist/<host>/plugins/<plugin>/`) with manifests and a marketplace index. Flat projects
without `plugins_dir:` remain unchanged.

```bash
cargo run -p weaft-cli -- build --manifest-path examples/plugin-collection
```

`build`, `preview`, `tokens`, and `lint` also accept `--plugin <name>`. See
[Plugin packages](docs/src/plugin-packages.md) for the layout, `plugin.yaml` merge rules, and
per-host package table.

## Honesty notes

- **Token budgets** (8000 Claude / 6000 Cursor) are weaft's own soft **heuristics**, not
  host-documented hard limits. They drive the budget lint and the `tokens` report only.
- **Token counts** use `cl100k_base` as an **approximation** — Claude's real tokenizer is not
  public. Expect ~5–10% drift on typical English + code. Treat counts as guidance.
- **Undefined `{{ host.* }}`** access is a **hard error** (strict mode), so a capability typo
  fails the build instead of silently emitting nothing.

<!-- markdownlint-disable-next-line MD013 -->
![A skill that reads host.permision_model fails weaft build with "undefined value" and exit 1, emitting nothing; after fixing the name the build writes 10 files for 3 targets](assets/gifs/weaft-strict.gif)

<!-- markdownlint-disable-next-line MD013 -->
![weaft lint --strict: safe-deleter uses 7089 of Claude Code's 8000-token budget and 7100 of Cursor's 6000. The Cursor budget error exits 1 and the broad Bash grant stays a warning.](assets/gifs/weaft-source-lint.gif)

## Documentation

The full guide is an [mdBook](https://rust-lang.github.io/mdBook/) under
[`docs/`](docs/src/introduction.md):

- [Introduction](docs/src/introduction.md) — what weaft is and the problem it solves.
- [Quickstart](docs/src/quickstart.md) — from clone to compiled `dist/`.
- [The capability matrix](docs/src/capability-matrix.md) — every `{{ host.* }}` field and how
  targets differ.
- [Targets](docs/src/targets/index.md) — what each of the seven hosts receives, drops and limits.
- [Operation reference](docs/src/operations/index.md) — every portable operation with its output per host.
- [`weaft` commands](docs/src/reference/cli.md), [`weaft.yaml`](docs/src/reference/weaft-yaml.md),
  [frontmatter](docs/src/reference/frontmatter.md) and
  [template context](docs/src/reference/template-context.md) — options, keys and values.
- [Subagents](docs/src/subagents.md) — the tool-allowlist vs. read-only dialects.
- [Portable operations](docs/src/portable-operations.md) — operation reference and migration from vendor switches.
  Declare helpers once for the project with [project-wide imports](docs/src/portable-operations.md#project-wide-imports).
- [Plugin packages](docs/src/plugin-packages.md) — multi-plugin collections and per-host packages.
- [Port migration](docs/src/port-migration.md) — build, install and restore a matched generation.
- [Lint configuration](docs/src/lint-config.md) — `lint:` blocks, rule selectors, and suppressions.
- [Lint rules](docs/src/lint-rules.md) — look up a diagnostic ID and see an example for that rule.
- [Linter comparison (agnix)](docs/src/lint-agnix-comparison.md) — how `weaft-lint` compares with agnix.

Render it locally with `mdbook serve docs`.

## Changelog

See [`CHANGELOG.md`](CHANGELOG.md) for notable changes between releases.

## License

[MIT](LICENSE)
