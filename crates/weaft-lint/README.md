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

Exit codes:

- `0` — clean (no error findings).
- `1` — one or more error findings reported.
- `2` — configuration/tool error or an empty scan without `--allow-empty`.

### Configuration (`weaft-lint.toml`)

Place an optional `weaft-lint.toml` at the workspace root to pin hosts or tune rule severities:

```toml
version = 1
hosts = ["claude-code", "cursor"]

[rules]
WLB005 = "warn"
```

## Supported Hosts

- `claude-code`
- `cursor`
- `agents-md`
- `opencode`
- `codex`

## Documentation

Full documentation, rule references, and source code are available in the
[weaft repository](https://github.com/doctormozg/weaft).

## License

Dual-licensed under `AGPL-3.0-only` (see [LICENSE](LICENSE)) or a commercial license option
(see [LICENSE-COMMERCIAL.md](LICENSE-COMMERCIAL.md)).
