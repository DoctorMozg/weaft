# weaft

weaft is a capability-aware compiler for coding-agent configuration. One source
project compiles to host-specific files for Claude Code, Cursor, AGENTS.md,
OpenCode, Codex, Antigravity and Pi.

This package installs two commands:

- `weaft`: the compiler (`build`, `preview`, `lint`, `tokens`, `targets`, `init`).
- `weaft-lint`: the standalone linter for host-native and emitted files.

## Install

```bash
pip install weaft
pipx install weaft
uv tool install weaft
```

Platform wheels bundle both native executables. On a platform without a wheel,
pip installs a fallback wheel that looks for `weaft` and `weaft-lint` on `PATH`;
install them with `cargo install weaft-cli weaft-lint`.

## Usage

```bash
weaft build --manifest-path path/to/project
weaft-lint --root path/to/project
```

Source, documentation and issues: https://github.com/DoctorMozg/weaft
