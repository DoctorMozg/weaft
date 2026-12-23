# Targets

A target is one host that weaft compiles your project for. This page covers how a project
selects targets and compares the seven hosts, each of which has its own page.

## Select targets

List the hosts you want in `targets.supported`.

```yaml
name: demo
version: 0.1.0
description: Target selection demo.
targets:
  supported: [claude-code, cursor]
```

`weaft build` writes one directory per host under the output directory, named by host ID:

```text
dist/
├── claude-code/
└── cursor/
```

Order matters in one place. `weaft preview` without `--target` previews the first listed host.
Repeated IDs count once.

### The default set

Without `targets.supported`, or with an empty list, a project builds five hosts: `claude-code`,
`cursor`, `agents-md`, `opencode` and `codex`. `antigravity` and `pi` build only when you list
them or pass `--target`.

```bash
weaft build
```

```text
built 5 file(s) for 5 target(s) → dist
```

`weaft init` writes an explicit list of `claude-code` and `cursor`. Pass `--target`
(repeatable) to `weaft init` to choose others.

### Pick one host for a run

`--target <id>` on `build`, `preview` and `tokens` replaces the project's list for that run.
The host does not have to be in `targets.supported`.

```bash
weaft build --target pi
```

```text
built 1 file(s) for 1 target(s) → dist
```

`weaft lint` has no `--target` flag. It checks every host the project selects.

### Narrow per artifact

An artifact limits itself to some of the selected hosts with `targets.supported` in its
frontmatter. The artifact builds for the intersection of its list and the project's hosts.

```markdown
---
name: cursor-only
description: Only for Cursor.
targets:
  supported: [cursor]
---
Cursor rule.
```

With project hosts `[claude-code, cursor]`, this skill produces `rules/cursor-only.mdc` and
nothing for Claude Code. An artifact whose list shares no host with the project builds nowhere
and draws [`WLC002`](../rules/wlc002.md). Under `--target pi`, the intersection is computed
against `pi`, so an artifact that lists `pi` builds even when the project does not.

Other keys under `targets` in frontmatter are per-host override blocks, such as
`targets.cursor.globs`. The override keys a host reads are listed on its page.

### Narrow per plugin

In a [plugin collection](../plugin-packages.md), a plugin narrows the project's hosts with
`targets.supported` in its `plugin.yaml`. A non-empty list keeps only the hosts it names, in
project order. Empty or absent inherits the project list.

```yaml
# plugins/greeter/plugin.yaml
targets:
  supported: [cursor, claude-code]
```

A plugin cannot add a host. Naming one outside the project's hosts fails the build:

```text
weaft::plugin::config

  × plugin `greeter`: targets.supported names `pi`, which the project does not
  │ support
```

The same message appears for a misspelled ID, so check the spelling first.

### Unknown IDs

An unknown ID in the project's `targets.supported` or after `--target` fails the build with
exit code 1 and a list of known IDs.

```text
weaft::target::unknown

  × unknown target: cursr
  help: known targets: claude-code, cursor, agents-md, opencode, codex,
        antigravity, pi
```

`weaft lint` reports the same mistake as an error, [`WLF002`](../rules/wlf002.md):

```text
error[WLF002 invalid-target-id]: unknown target id `cursr` (weaft.yaml)
  help: known targets: claude-code, cursor, agents-md, opencode, codex, antigravity, pi
1 error(s), 0 warning(s)
```

An unknown ID in one artifact's `targets.supported` fails the same way, also with `--target`, and
the message names the artifact:

```text
× unknown target: cursr (skill `review`)
```

An unknown `targets.<id>` override key is different. `weaft build` ignores it, and only
`weaft lint` reports `WLF002`. Run `weaft lint` in CI.

## Compare the hosts

Paths are relative to `dist/<id>/`. Kinds a host cannot represent are skipped with
[`WLC001`](../rules/wlc001.md) and no file is written. The
[capability matrix](../capability-matrix.md) has the complete per-kind table, and
`weaft targets` prints it from the compiler.

| ID | Default build | Skill | Subagent | Instructions | Packages |
| --- | --- | --- | --- | --- | --- |
| [`claude-code`](./claude-code.md) | yes | `skills/<name>/SKILL.md` | `agents/<name>.md` | `CLAUDE.md` | yes |
| [`cursor`](./cursor.md) | yes | `rules/<name>.mdc` | `agents/<name>.md` | dropped | yes |
| [`agents-md`](./agents-md.md) | yes | section of `AGENTS.md` | dropped | `AGENTS.md` | no |
| [`opencode`](./opencode.md) | yes | `.opencode/skills/<name>/SKILL.md` | `.opencode/agent/<name>.md` | dropped | yes, inlined in `index.ts` |
| [`codex`](./codex.md) | yes | `.agents/skills/<name>/SKILL.md` | `.codex/agents/<name>.toml` | `AGENTS.md` | yes |
| [`antigravity`](./antigravity.md) | no | `.agents/skills/<name>/SKILL.md` | `.agents/agents/<name>.md` | `.agents/rules/<name>.md` | no |
| [`pi`](./pi.md) | no | `.pi/skills/<name>/SKILL.md` | dropped unless the Pi subagent profile is on | dropped | no |

Antigravity and Pi package support is not available in the public registry. See
[Plugin packages](../plugin-packages.md#per-host-package-output).

`agents-md` merges every instruction and skill into one `AGENTS.md`. `codex` also writes its
instructions to `AGENTS.md`. The copies are separate: each host writes to its own `dist/<id>/`
directory.

## What to read next

- [Claude Code](./claude-code.md), [Cursor](./cursor.md), [AGENTS.md](./agents-md.md),
  [OpenCode](./opencode.md), [Codex](./codex.md), [Antigravity](./antigravity.md) and
  [Pi](./pi.md) cover layout, fields, limits and checks per host.
- [Operations](../operations/index.md) shows how portable operations render per host.
- [`weaft.yaml` reference](../reference/weaft-yaml.md) lists every manifest key.
