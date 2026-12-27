# Frontmatter

Skills, subagents, and instructions are Markdown files that start with a YAML block between
`---` lines. [Commands](#command) can omit that block. The Markdown body is a template.
weaft reads the frontmatter as typed YAML.

```markdown
---
name: review
description: Review a change.
when: host_is("claude-code", "cursor")
targets:
  supported: [claude-code, cursor]
  claude-code:
    allowed_tools: [Read, Grep]
    when:
      deep:
        model: opus
---
Review the change.
```

Hooks are not Markdown. They live in `hooks/hooks.json`, see [Hooks](./hooks.md).

## Common keys

| Key | Type | Required | Meaning |
| --- | --- | --- | --- |
| `name` | string | yes | Output name. Must match `[a-z0-9][a-z0-9._-]*` ([WLS002](../rules/wls002.md)). |
| `description` | string | yes | What the artifact is for. |
| `targets` | map | no | `supported` list plus per-host override blocks. |
| `when` | string | no | Expression that includes or excludes the artifact. |
| `kind` | string | no | Overrides the folder's kind: `instruction`, `skill`, `subagent`, `command`. |

For skills, subagents, and instructions, missing frontmatter fails with
`is missing its frontmatter block`. Omitting `name` or `description` fails with
`missing field`. A blank required value is [WLS001](../rules/wls001.md).

### targets

`targets.supported` narrows the hosts for one artifact, inside the project's list. An empty
intersection is [WLC002](../rules/wlc002.md). Every other key under `targets` must be a host ID
and holds that host's override block.

### when

`when` is a YAML string holding a Boolean expression over `host` and `params`. A false result
leaves the artifact out for that host before rendering. Use `host_is("claude-code", "codex")` to
match hosts and a declared `bool` parameter to match builds. It is allowed on instructions, skills,
subagents and commands. Other kinds fail with ``when` is not supported for <kind>``.

| Mistake | Result |
| --- | --- |
| `when: 3` | `` `when` must be a YAML string containing an expression `` |
| Expression not Boolean, or an undeclared parameter | `WLT001`: `` `when:` must return a Boolean, got undefined; declare its parameter with `type: bool` `` |

### kind

`kind:` moves a file into another kind. The value is one of the nine kind names. Anything else lists
them in the error. `kind: hook` fails because hooks are not read from Markdown. A plugin cannot
declare `settings`, `mcp_server`, `plugin` or `ignore` this way.

## Override blocks

`targets.<host>` holds values for fields only that host reads. They keep the host's native shape, so
a list stays a list.

```yaml
targets:
  claude-code:
    allowed_tools: [Read, Grep]
  codex:
    description: Codex-specific text.
```

Each host reads a fixed set of keys. Write the weaft key (`allowed_tools`, `max_turns`). The emitted
forms are `allowed-tools` and `maxTurns`.

### Conditional overrides

`when.<param>` inside a host block applies keys when a declared `bool` parameter is true.

```yaml
targets:
  claude-code:
    tools: [Read]
    when:
      t3:
        tools: [Read, Bash]
```

- The effective block is the direct keys, with each true branch laid over them key by key.
- A key in a true branch replaces the whole direct value. Lists are not appended.
- `<param>` must be declared as `type: bool`. A declared parameter with no default is false.
- A branch must be a map. Nested `when` is rejected.
- Two true branches may not set the same key. This is [WLC016](../rules/wlc016.md), an error that
  withholds that host:

```text
error[WLC016 conditional-override]: `targets.codex.when.deep.model_reasoning_effort` and
`targets.codex.when.fast.model_reasoning_effort` set `model_reasoning_effort` because `deep` and
`fast` are true; only one active branch may set a key
```

Branches are checked even when inactive. `when` is reserved in a host block, so it cannot hold
template data.

## Keys by kind

### Skill

Keys sit under `targets.<host>`, except `name` and `description`.

| Key | Where | claude-code | cursor | opencode | codex | antigravity | pi | agents-md |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| `name` | top | `name` | not emitted | `name` | `name` | `name` | `name` | no |
| `description` | top | yes | yes | yes | yes, override first | yes, override first | yes | no |
| `allowed_tools` | override | `allowed-tools` | no | `allowed-tools` | `allowed-tools` | no | no | no |
| `model` | override | `model` | no | `model` | `model` | no | no | no |
| `argument_hint` | override | `argument-hint` | no | no | no | no | no | no |
| `disable_model_invocation` | override or top (`disable-model-invocation` / `disable_model_invocation`) | `disable-model-invocation` | no | no | no | no | no | no |
| `user_invocable` | override or top (`user-invocable` / `user_invocable`) | `user-invocable` | no | no | no | no | no | no |
| `disallowed_tools` | override or top (`disallowed-tools` / `disallowed_tools`) | `disallowed-tools` | no | no | no | no | no | no |
| `paths` | override or top (`paths`) | `paths` | no | no | no | no | no | no |
| `hooks` | override or top (`hooks`) | `hooks` | no | no | no | no | no | no |
| `context` | override or top (`context`) | `context` | no | no | no | no | no | no |
| `agent` | override or top (`agent`) | `agent` | no | no | no | no | no | no |
| `globs` | override | no | `globs` | no | no | no | no | no |
| `always_apply` | override | no | `alwaysApply` | no | no | no | no | no |

"Override first" means `targets.<host>.description` wins over the top-level value on that host.
For Claude Code skill guard fields (`disable_model_invocation`, `user_invocable`,
`disallowed_tools`, `paths`, `hooks`, `context`, `agent`), an active `targets.claude-code`
override wins (and an explicit `null` clears the top-level value); otherwise weaft falls back to
the documented top-level key. Top-level `disallowed-tools` and `paths` accept either a string
(comma-separated) or a list of strings. Cursor writes a `.mdc` rule and omits the name.
`agents-md` merges the body into `AGENTS.md` with no frontmatter. Cursor ignores `description`
and `globs` when `alwaysApply: true` ([WLC008](../rules/wlc008.md)). Targets that cannot enforce
an authored guard report [WLC019](../rules/wlc019.md).

### Subagent

Subagents take top-level keys, plus override blocks for host-only keys.

| Key | Where | claude-code | cursor | opencode | codex | antigravity | pi |
| --- | --- | --- | --- | --- | --- | --- | --- |
| `name` | top | yes | yes | no | yes | yes | yes |
| `description` | top | yes | yes | yes | override first | override first | yes |
| `tools` | top | `tools`, override first | no | no | no | error | `tools` |
| `model` | top | yes | yes | yes | no, use `targets.codex.model` | alias mapped, override first | no |
| `readonly` | top, flag | `disallowedTools` | `readonly` | no | no | error | read-only `tools` |
| `disallowed_tools` | override or top (`disallowedTools` / `disallowed_tools`) | `disallowedTools` | no | no | no | no | no |
| `hooks` | override or top (`hooks`) | `hooks` (project scope only) | no | no | no | no | no |
| `permission_mode` | override or top (`permissionMode` / `permission_mode`) | `permissionMode` (project scope only) | no | no | no | no | no |
| `is_background` | top, flag | `background: true` | `is_background` | no | no | no | no |
| `main_agent` | top | no | no | no | no | `mainAgent`, default `false` | no |
| `effort` | top | `effort`, override first | no | no | no | no | no |
| `model_tier`, `reasoning_effort` | top | profile | profile | profile | profile | profile | no |
| `max_turns`, `color`, `omit_claude_md`, `memory`, `isolation` | override | `maxTurns`, `color`, `omitClaudeMd`, `memory`, `isolation` | no | no | no | no | no |
| `model`, `model_reasoning_effort` | override | no | no | no | `model`, `model_reasoning_effort` | no | no |

Notes:

- `claude-code` combines `readonly: true` and `disallowed_tools` (`disallowedTools`) under one
  deduplicated `disallowedTools` key. Plugin-packaged Claude subagents omit `hooks` and
  `permissionMode` because Claude Code ignores them in plugin scope (and report
  [WLC019](../rules/wlc019.md) when restrictive).
- `opencode` always writes `mode: subagent`. The name comes from the file name.
- `codex` writes `developer_instructions` from the rendered body. `is_background` is dropped on
  purpose with no warning on `codex` and `opencode`.
- `antigravity` accepts only `description` and `model` under `targets.antigravity`. A tool list,
  `readonly: true` or any other key there is a [WLC018](../rules/wlc018.md) error that withholds the
  host. `model` maps `opus` and `fable` to `pro`, `haiku` to `flash`, `sonnet` and `inherit` to
  `inherit`. Other values warn with [WLC017](../rules/wlc017.md).
- `pi` emits subagents only with `targets.pi.subagents: pi-subagents-0.90.0` in `weaft.yaml`.
- `model_tier` and `reasoning_effort` resolve through the project's
  [`model_profiles`](./weaft-yaml.md#model_profiles).
- `model`, `tools` and `readonly` are type-checked when the file loads. `tools: Read` fails with
  `expected a sequence`, and `model: true` fails and asks you to quote the id.

See [Subagents](../subagents.md) for the field-by-field behavior of `readonly` and `is_background`.

### Instruction

No keys beyond the common ones are read on any host. Claude Code, `agents-md` and Codex merge the body
into `CLAUDE.md` or `AGENTS.md`. Antigravity writes `.agents/rules/<name>.md` with `trigger: always_on`.
Cursor, opencode and Pi drop instructions ([WLC001](../rules/wlc001.md)).

### Command

Claude Code emits `commands/<name>.md` in the target output or plugin root. A command can omit
`name`, in which case weaft uses the source filename stem. It can also omit `description` or the
whole frontmatter block.

Put Claude's documented command keys directly in the header with their native spelling. For
example, use `argument-hint`, `allowed-tools`, `disallowed-tools`,
`disable-model-invocation`, and `user-invocable`. The compiler uses `name` to choose the output
filename. Only the filename supplies the command name in Claude Code. The emitted file excludes
`name`, `paths`, and compiler metadata such as `when` and `targets`. Other hosts report
[WLC001](../rules/wlc001.md) for selected commands.

See [Claude Code's command frontmatter](https://code.claude.com/docs/en/skills#choose-where-skills-load).

## Unknown and unsupported keys

`weaft build` and `weaft preview` ignore unknown frontmatter without a message. `weaft lint` reports them:

| Situation | Rule | Example |
| --- | --- | --- |
| Top-level key no host reads | [WLC005](../rules/wlc005.md) | `unknown field `read_only``, help `Did you mean `readonly`?` |
| Override key no host reads | [WLC005](../rules/wlc005.md) | ``unknown field `targets.claude-code.allowed-tools```, help names `allowed_tools` |
| Key some host reads, but not this one | [WLC003](../rules/wlc003.md) | `does not emit the authored `model` field for `codex`` |
| Key written in the wrong place | [WLC003](../rules/wlc003.md) or [WLC005](../rules/wlc005.md) | top-level `allowed_tools` is WLC003 on every host, top-level `argument_hint` is WLC005 |
| Host ID that does not exist | [WLF002](../rules/wlf002.md) | error; in `targets.supported` it also fails `build`, `preview` and `tokens` |

These are warnings and stay warnings under `--strict`. Merged instructions are exempt from
unknown-key checks. A misspelled top-level key within edit distance 2 of a known key gets a
suggestion. A top-level key such as `max_turns` is an override-only key, so use it under
`targets.claude-code`.
