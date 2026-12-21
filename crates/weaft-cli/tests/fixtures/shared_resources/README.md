# Shared-resource package parity fixture

The physical-copy and declared-resource forms describe the same collection. The two entry file include paths differ because local files use the plugin root and shared files use the declared source directory.

The expected paths, payloads and modes in `expected.json` are from weaft commit `b9945253fb8405a78128ba3dfc2147379380d769`, built from a Git archive. In `physical/`, run these for Claude Code and Codex with both `t3=false` and `t3=true`.

```sh
weaft build --zip --target "$host" --param "t3=$t3" --out "$scratch"
weaft preview --target "$host" --param "t3=$t3"
weaft tokens --target "$host" --param "t3=$t3"
weaft lint
```

The physical fixture has 14 and 16 shared file members on Claude Code and 21 and 24 on Codex. The old compiler exits successfully on the declared-resource form and omits all shared members. The raw fixture uses an embedded NUL so Git preserves its CRLF bytes under the repository's text normalization.
