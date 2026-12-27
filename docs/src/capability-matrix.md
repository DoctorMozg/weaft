# Capability matrix

The capability matrix is weaft's load-bearing artifact. Every target is described by a
static `HostCapabilities` value (`weaft_hosts::capability` in the `weaft-hosts` crate),
serialized into your templates as `{{ host.* }}`.

| capability | claude-code | cursor | agents-md | opencode | codex |
| --- | --- | --- | --- | --- | --- |
| `supports_tool_allowlist` | yes | no | no | no | no |
| `supports_assets` | yes | no | no | no | yes |
| `supports_subagents` | yes (`Task`) | yes (`Agent`) | no | yes (`Task`) | yes |
| `agent_supports_tools` | yes | no | — | no | no |
| `agent_supports_readonly` | no | yes | — | no | no |
| `permission_model` | explicit | implicit | explicit | implicit | sandboxed |
| `ask_user_support` | structured | non_blocking | none | structured | none |
| `ask_user_in_subagents` | no | yes | — | yes | — |
| `max_skill_tokens` | 8000 | 6000 | — | — | — |
| `skill_layout` | `SKILL.md` | `.mdc` | `AGENTS.md` | `SKILL.md` | `SKILL.md` |

For Claude Code subagents, `readonly: true` emits
`disallowedTools: [Write, Edit, NotebookEdit]` and `is_background: true` emits
`background: true`. The editor denylist covers only part of the read-only restriction,
so `agent_supports_readonly` stays `no` and templates keep their prose fallback.

weaft deliberately omits `is_background` on opencode and codex. The subagent cells
record this exception in `omitted_on_purpose`. Sources checked 2026-12-10.
[OpenCode agents](https://opencode.ai/docs/agents/) ·
[Codex subagents](https://learn.chatgpt.com/docs/agent-configuration/subagents)

Run `weaft targets` to print the live matrix.

Claude Code emits native slash commands at `commands/<name>.md` in project and plugin scope.
Other hosts drop the Command kind. See [command frontmatter](./reference/frontmatter.md#command).

## Antigravity and Pi projects

| Host | Instructions | Skills | Subagents |
| --- | --- | --- | --- |
| Antigravity | `.agents/rules/<name>.md` with `trigger: always_on` | `.agents/skills/<name>/SKILL.md` with assets | Unrestricted `.agents/agents/<name>.md` dispatched by `invoke_subagent` |
| Pi | Dropped | `.pi/skills/<name>/SKILL.md` with assets | `.pi/agents/<name>.md` with the pinned extension enabled |

Use the Pi opt-in in the project manifest.

```yaml
targets:
  supported: [pi]
  pi:
    subagents: pi-subagents-0.90.0
```

With the option omitted, Pi emits skills and drops subagents. The opt-in changes
the capability view for build, preview, lint, tokens, and templates. `weaft targets`
shows the base view. The opt-in declares the expected extension contract for
the installed runtime.

Antigravity checks a 24,000-byte cap on the framed rule file. `weaft tokens`
reports rendered body sizes. Antigravity can expand includes and apply an
aggregate token budget at runtime, so host-side totals can differ. Modular rule
includes resolve from the emitted rule directory. Keep each rule independently
readable because cross-file order is unspecified.

Omitted or empty `targets.supported` selects Claude Code, Cursor, AGENTS.md, OpenCode
and Codex. Antigravity and Pi build only when the project lists them or `--target`
names them. `weaft init` lists Claude Code and Cursor.

## Plugin-scope disposition

In collection mode (`plugins_dir:`), the table shows each `(host × kind)` cell as
`package`, `package (opt-in)`, `fold→reference-file`, `project`, `inline`, `pending`, or `drop`. The `pending` label marks a
dropped cell whose host API is unavailable.
Manifest, index and icon paths apply only to hosts with public packages.

| host | instruction | skill | subagent | mcp\_server | settings | manifest / index | package icon |
| --- | --- | --- | --- | --- | --- | --- | --- |
| `claude-code` | project | package *(namespaced)* | package *(namespaced)* | package *(namespaced)* | project | `.claude-plugin/plugin.json` · `.claude-plugin/marketplace.json` | `.claude-plugin/icon.{ext}` |
| `cursor` | drop | package | package | drop | drop | `.cursor-plugin/plugin.json` · `.cursor-plugin/marketplace.json` | — |
| `codex` | project | package *(namespaced)* | fold→reference-file | [package (opt-in)](plugin-packages.md#codex-package-mcp) | drop | `.codex-plugin/plugin.json` · `.agents/plugins/marketplace.json` | — |
| `agents-md` | project | project | drop | drop | drop | — | — |
| `opencode` | drop | inline | inline | drop | drop | `plugins/<plugin>/index.ts` | — |
| `antigravity` | drop | drop | drop | drop | drop | — | — |
| `pi` | drop | drop | drop | drop | drop | — | — |

Icon extensions are lowercased. Claude Code's subdirectory placement requires strict
validation and directory acceptance before the first package-shipping tag. If either
rejects the subdirectory, the signed fallback is package-root `icon.{ext}`.
The Antigravity row stays deferred in the public registry. Its isolated candidate
uses `assets/logo.{ext}`. [Activation requires pinned runtime evidence and a signed
amendment](./plugin-packages.md#per-host-package-output).

See [Plugin packages](./plugin-packages.md) for layout and collision rules.
The Codex package fold writes plain Markdown at `roles/<name>.md` only in eligible packages.
The Codex project cell remains native TOML at `.codex/agents/<name>.toml`.

## Skill companion support

A host carries companion files when its skill cell emits a standalone skill directory
and the host has `supports_assets`.

| Scope | Hosts that carry companions |
| --- | --- |
| Flat project | Claude Code, Codex, Antigravity, Pi |
| Plugin collection | Claude Code, Codex |

If a skill survives on a host without companion placement, the compiler reports
[`WLC015`](./rules/wlc015.md) and skips its companions. A dropped skill uses its existing
placement warning.

[`read_companion`](./operations/files-and-paths.md#read_companion) follows this table. It refers to
the file on the hosts above and copies its text into the skill on every other host that builds the
skill. Antigravity and Pi build no plugin skills, so the call never runs there.

## Using it in templates

```jinja
{% if host.permission_model == "explicit" %}
{{ host.ask_user_syntax }} Confirm before deleting.
{% elif host.permission_model == "implicit" %}
Surface the file list; the host's approval UI gates the action.
{% endif %}
```

Rendering uses **strict undefined**: referencing a field that doesn't exist
(`{{ host.subagnets }}`) is a hard error, so capability typos fail the build instead of
silently producing empty output.

A host's tool names, file locations and subagent model rules aren't in `host.*`. Reach them through
the [portable operations](./portable-operations.md), such as `tool("shell")`.

## Honesty

- `max_skill_tokens` values are weaft **heuristics**, not host-documented limits.
- Token counts use `cl100k_base` as an **approximation** of Claude's non-public
  tokenizer (~5–10% drift on typical content).
