# Lint configuration

Use the `lint:` block in `weaft.yaml` to set rule levels or silence findings for
specific artifacts or enable lint profiles. To silence the Quickstart's `WLC004` warning for
`code-reviewer`, add this block to `examples/quickstart/weaft.yaml`.

```yaml
lint:
  allow:
    WLC004: [subagent:code-reviewer]
```

Run `weaft lint --manifest-path examples/quickstart` from the repository root.
The Claude Code `WLC004` advisory about partial `readonly` support for
`code-reviewer` disappears. Its `WLC019` guard-loss warning and the Cursor
warnings about the missing tool allowlist (`WLC003` and `WLC019`) still appear.

Only `weaft lint` reads this block. `weaft build` still reports its own drop
and `WLC019` warnings. `weaft preview` and `weaft tokens` also ignore the
block. When `weaft lint --strict-migration` is passed, `WLC019` stays an error
regardless of `lint.rules` or `lint.allow`.

## Profiles

Use `lint.profiles: [portable, authoring]` to enable checks beyond the defaults.
`portable` checks emitted skills against the Agent Skills specification.
`authoring` adds optional guidelines for authored and emitted prompts.

## Rule selectors

Both `rules` and `allow` take case-sensitive rule selectors.

| Selector | Matches |
| --- | --- |
| `WL` | All live, configurable rules that can run under `weaft lint` |
| `WLB` | Budget rules |
| `WLC` | Capability rules |
| `WLS` | Schema rules |
| `WLX` | Conflict rules |
| `WLT` | Template rules |
| `WLF` | Config rules |
| `WLP` | Plugin rules |
| `WLH` | Hook rules |
| `WLA` | Portable Agent Skills rules |
| `WLG` | Authoring rules |
| A full ID such as `WLC003` | One rule |

Category selectors match the applicable configurable compiler and embedded rules.
Under `rules`, set the level to `off`, `warn`, or `error`. An exact ID takes
precedence over its category, and a category takes precedence over `WL`,
regardless of key order. weaft applies these levels after `--strict`, so
`rules: {WLB001: warn}` keeps that finding at warning level in strict mode.
Embedded checks start as warnings and can be promoted with an explicit `error`.

## Artifact selectors

Under `allow`, give each rule selector a list of artifact selectors. A finding
is silenced if any entry matches both its rule and its artifact, even if
`rules` sets the finding to `error`. For findings with no associated artifact,
use `rules` to change the level of a configurable rule. Embedded findings use
artifact allowances when exactly one authored artifact contributed to the file.
Merged files with multiple contributors and generated indexes use output paths.

Use `skill:name`, `subagent:name`, `instruction:name`, `command:name`, or
`hook:name` for an artifact defined in its own file. For an artifact declared
in the manifest, use `manifest:settings`, `manifest:mcp`, `manifest:plugin`, or
`manifest:ignore`. A bare name works when it identifies exactly one declared
artifact. An ambiguous name produces a `WLF001` error.

## Configurable rules

For embedded IDs, see the [lint registry](./lint-rules.md). An exact ID that only
runs in the standalone command produces a notice in `weaft lint`.

| Rule ID | Finding |
| --- | --- |
| `WLB001` | Token budget exceeded |
| `WLB002` | Token budget nearly reached |
| `WLC001` | Target drops the artifact |
| `WLC002` | Artifact and project targets do not overlap |
| `WLC003` | Target drops the field, or does not read an override key some host reads |
| `WLC004` | Target represents only part of the field |
| `WLC005` | Unknown field, at the top level or an override position |
| `WLC006` | Target has no structured question tool |
| `WLC007` | Target's question tool is unavailable to subagents |
| `WLC015` | Host skips a surviving skill's companions |
| `WLC019` | Target cannot enforce an authored activation or tool guard (or guard value is invalid) |
| `WLT002` | Unused parameter |
| `WLT003` | Nonblank Markdown companion rendered to whitespace |
| `WLT004` | Dynamic template include |
| `WLT005` | Conditionally included file withheld from the package |

Set `lint.rules.empty_render: off` (or `WLT003: off`) to silence the empty-render warning
in `weaft lint`. Build and preview still report it.

The plugin IDs `WLP001`, `WLP003`, `WLP004`, `WLP008`, `WLP009`, `WLP010`,
`WLP011`, `WLP012`, `WLP013`, and `WLP014` are configurable in `lint:` blocks.

`WLC003` and `WLC005` also cover unread direct `targets.<host>.<key>` and conditional
`targets.<host>.when.<param>.<key>` leaves, including inactive branches, blocks for unselected
hosts and present `false`, `null` or empty values. A key some host reads is `WLC003`; any other
key is `WLC005`. Top-level coverage and its set-value check are unchanged. Levels and
allowances apply to each rule separately.

The hard byte cap (`WLB003`), schema checks (`WLS001`–`WLS003`, `WLS015`), conflicts
(`WLX001`, `WLX002`), render errors (`WLT001`), config diagnostics (`WLF001`,
`WLF002`, `WLF004`), Antigravity restrictions (`WLC018`) and fixed plugin errors (`WLP002`, `WLP005`, `WLP006`,
`WLP007`, `WLP015`) have fixed behavior. Selecting one by ID produces a
`WLF001` error.

## Config notices

Unknown rules, unknown artifacts, and categories with no configurable matches
produce a `WLF004` notice. Selectors for an inactive profile also produce this
notice. For example, `WLG: off` produces a notice when `authoring` is disabled.
`WLX: off` can suppress configurable embedded conflict findings. A `WLF004`
notice stays a warning under `--strict`.

## Legacy rule names

weaft accepts these aliases until 1.0. Each alias produces a `WLF004`
deprecation notice naming its replacement ID or IDs. Using an alias and any
of its IDs in the same map produces a `WLF001` error.

| Legacy name | Rule ID |
| --- | --- |
| `dropped` | `WLC001` |
| `empty_intersection` | `WLC002` |
| `ask_user_in_subagent` | `WLC007` |
| `ask_user_unsupported` | `WLC006` |
| `token_budget` | `WLB001` and `WLB002` |
| `unused_parameter` | `WLT002` |
| `field_not_represented` | `WLC003` |
| `field_partly_represented` | `WLC004` |
| `field_unknown` | `WLC005` |
