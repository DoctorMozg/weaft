# weaft-hosts

Shared host capability registry and `WL` rule registry for `weaft` and `weaft-lint`.

This crate provides the core domain definitions shared across the workspace:

- **Host capabilities**: the `(host, kind)` capability matrix for supported coding-agent hosts.
- **File kinds**: the closed set of host-native configuration file kinds.
- **Token and budget accounting**: approximate token counting and per-host budget checks.
- **`WL` rule registry**: metadata and definitions for `weaft-lint` (`WL*`) rules.
- **Sourcemap and serialization helpers**: sourcemap tracking and format selection utilities.

## Stability

`weaft-hosts` is published as a `0.x` support crate for `weaft-lint` (ADR-0011 D15). It carries no
Rust API stability guarantee across `0.x` releases, and breaking changes may occur in minor or
patch versions.

The stable user-facing contract is the `weaft-lint` CLI, `weaft-lint.toml` configuration format,
JSON v1 output schema, and exit codes.

## Documentation

Repository and full documentation: <https://github.com/doctormozg/weaft>

## License

Dual-licensed under `AGPL-3.0-only` (see [`LICENSE`](./LICENSE)) and a commercial license
alternative (see [`LICENSE-COMMERCIAL.md`](./LICENSE-COMMERCIAL.md)).
