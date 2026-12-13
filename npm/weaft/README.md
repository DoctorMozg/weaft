# @doctormozg/weaft

weaft is a capability-aware compiler for coding-agent configuration. One source project compiles to host-specific files for Claude Code, Cursor, AGENTS.md, OpenCode, Codex, Antigravity and Pi.

This package is a launcher for the prebuilt native executables.

```sh
npm install -g @doctormozg/weaft
weaft build --manifest-path .

# or without installing
npx @doctormozg/weaft build
```

Two commands are installed:

- `weaft`: the compiler (`build`, `preview`, `lint`, `tokens`, `targets`, `init`).
- `weaft-lint`: the standalone linter for host-native and emitted files.

Prebuilt binaries cover Linux (static musl), macOS and Windows on x64 and arm64. Elsewhere, use `cargo install weaft-cli`.

Documentation and source: https://github.com/DoctorMozg/weaft
