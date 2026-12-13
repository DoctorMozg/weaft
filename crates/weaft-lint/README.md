# weaft-lint

`weaft-lint` lints host-native coding-agent configuration files on disk without requiring
`weaft.yaml`. It validates frontmatter, budgets, structure, and host-specific rules directly
against repository files or emitted output directories.

## Installation

```bash
cargo install weaft-lint
```

## Quick Usage

Lint coding-agent files in the current workspace:

```bash
weaft-lint
```

Lint an emitted output directory for a specific host:

```bash
weaft-lint --emitted claude-code ./out
```

Common flags:

- `--format text|json|github` — choose human-readable text, JSON v1, or GitHub Actions annotations.
- `--allow-empty` — succeed with exit code `0` when no matching host files are found.
- `--strict` — treat applicable warnings as errors.
- `--profile portable|authoring` — enable optional portability or authoring checks.

Exit codes:

- `0` — clean (no error findings).
- `1` — one or more error findings reported.
- `2` — configuration/tool error or an empty scan without `--allow-empty`.

### Configuration (`weaft-lint.toml`)

Place an optional `weaft-lint.toml` at the workspace root to pin hosts or tune rule severities:

```toml
version = 1
hosts = ["claude-code", "cursor"]
profiles = ["portable", "authoring"]

[rules]
WLB005 = "warn"
```

Native and emitted scans check recognized plugin manifests, marketplace indexes,
and hook or settings files. Automatically discovered new layouts that cannot be
read appear in the skipped inventory. New JSON v1 `kind` values are additive.
Existing strict rules also apply to newly covered layouts.

The Rust library is a workspace integration API with no public stability guarantee.

## Supported Hosts

- `claude-code`
- `cursor`
- `agents-md`
- `opencode`
- `codex`
- `antigravity`
- `pi`

Pi native scans cover nested `.pi/agents/` definitions and exclude
`*.chain.md`. Select `pi` to check shared `.agents/agents/` definitions
with Pi's field checks. For tool and extension lists, use a single
comma-separated scalar or an indented list. Pi's individually quoted
comma-separated items can load in Pi but trigger a YAML warning in the linter.

## Documentation

Full documentation, rule references, and source code are available in the
[weaft repository](https://github.com/doctormozg/weaft).

## License

Dual-licensed under `AGPL-3.0-only` (see [LICENSE](LICENSE)) or a commercial license option
(see [LICENSE-COMMERCIAL.md](LICENSE-COMMERCIAL.md)).
