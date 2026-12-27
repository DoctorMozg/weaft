# Hooks

How to write `hooks/hooks.json`, what weaft emits for each host, and what it refuses.

A structured hook source is one Claude Code-shaped JSON file per plugin. weaft translates it for each host that ships hooks and withholds a host when a handler has no verified translation. It checks the declaration, routes and script paths. It does not check what your script does at run time, so test each packaged hook on each host.

## Where hooks live

Hooks ship only inside plugin packages. Put the file in a plugin of a [collection](../plugin-packages.md):

```text
plugins/memo/
  plugin.yaml
  hooks/hooks.json
  scripts/inject.sh
  skills/...
```

This page covers structured hooks. See [native hook packages](../plugin-packages.md#hook-packages)
for per-target registrations and Claude hook modules.

Rules for the `hooks/` folder:

- `hooks/hooks.json` is the structured hook source. It must be a regular file.
- A `hooks/*.md` file is a build error: `Markdown hook files are not read`.
- A symbolic link under `hooks/` is a build error.
- Other files under `hooks/` need a [declared package file](../plugin-packages.md#declared-package-files)
  or a native hook declaration. Undeclared files draw [WLP022](../rules/wlp022.md).
- A flat project's `hooks/hooks.json` is dropped on every host with one [WLC001](../rules/wlc001.md) per host. No hook file is written.

Scripts the hooks run belong in the plugin's `scripts/` directory. They ship with mode `0755`. See [Plugin-root files](../plugin-packages.md#plugin-root-files) and [Hook packages](../plugin-packages.md#hook-packages).

## Source format

```json
{
  "description": "Loads memory and formats edits.",
  "when": "host_is('claude-code', 'codex')",
  "hooks": {
    "<Event>": [
      {
        "matcher": "Write|Edit",
        "hooks": [
          {"type": "command", "command": "\"${CLAUDE_PLUGIN_ROOT}\"/scripts/fmt.sh", "timeout": 30}
        ]
      }
    ]
  }
}
```

| Key | Level | Meaning |
| --- | --- | --- |
| `hooks` | document | Required. Maps each event name to an array of matcher groups. |
| `description` | document | Optional string. Kept on Claude Code and Codex. |
| `when` | document | Optional expression string. When false for a host, that host gets no hook file and no warning. Stripped from the output. See [Template context](./template-context.md) for what the expression sees. |
| `matcher` | group | Optional string. What it can say depends on the event and host, see [Matchers](#matchers). |
| `hooks` | group | Required array of handlers. |
| `targets` | handler | Per-host routes, see [Routes](#routes). Removed from every output. |

Validation errors name the file and a JSON pointer. A handler without a string `type`, a `command` handler without a non-blank `command`, `targets` on a document or group, and a malformed `timeout`, `async`, `once`, `shell`, `args`, `if`, `statusMessage` or `onFailure` all stop the build. Duplicate JSON keys are an error too.

Unknown events, handler types, handler keys and document or group members are not errors in the source. They draw a [WLC005](../rules/wlc005.md) warning that they are not documented for Claude Code, and then follow the rules for each host below.

## Events

Claude Code is the source dialect. Every event it documents passes through by name:

`PreToolUse`, `PostToolUse`, `PostToolUseFailure`, `PermissionRequest`, `PermissionDenied`, `SessionStart`, `Setup`, `SessionEnd`, `Notification`, `SubagentStart`, `SubagentStop`, `PreCompact`, `PostCompact`, `PreModelSwitch`, `PostModelSwitch`, `ConfigChange`, `DirectoryAdded`, `FileChanged`, `StopFailure`, `Interrupt`, `InstructionsLoaded`, `UserPromptExpansion`, `PreSkillShellCommand`, `Elicitation`, `ElicitationResult`, `CwdChanged`, `UserPromptSubmit`, `PostToolBatch`, `Stop`, `TeammateIdle`, `TaskCreated`, `TaskCompleted`, `WorktreeCreate`, `WorktreeRemove`, `MessageDisplay`.

weaft never remaps an event on its own. On every other host, an event the host does not receive by the same name is an error until you route or drop the handler.

| Event | Claude Code | Codex | Matcher on Codex |
| --- | --- | --- | --- |
| `PreToolUse`, `PostToolUse`, `PermissionRequest` | yes | yes | Tool names: `Bash`, `apply_patch` |
| `PreCompact`, `PostCompact` | yes | yes | `manual`, `auto` |
| `SessionStart` | yes | yes | `startup`, `resume`, `clear`, `compact`, `fork` |
| `UserPromptSubmit`, `Stop`, `Interrupt`, `SessionEnd`, `SubagentStart`, `SubagentStop` | yes | yes | None |
| `PreModelRequest`, `PostModelRequest` | no | yes | None |
| Every other Claude Code event | yes | no | |

Which hosts ship hooks:

| Host | Hook output in `weaft build` |
| --- | --- |
| `claude-code` | `plugins/<plugin>/hooks/hooks.json` |
| `codex` | `plugins/<plugin>/hooks/hooks.json`, plus a `"hooks": "./hooks/hooks.json"` pointer in `.codex-plugin/plugin.json` |
| `cursor`, `agents-md`, `opencode`, `pi` | None. One WLC001 warning per plugin and host. |
| `antigravity` | None from `build`. One WLC001 warning. |

Antigravity has a hook dialect in the registry (events `SessionStart`, `Stop`, `PreInvocation`, `PostInvocation`, `PreToolUse`, `PostToolUse`, root `hooks.json`, command handlers only), but its plugin cell drops hooks. The only path that writes it is `weaft package-antigravity-hooks`, which stages the pinned, hash-checked Mozg packages. See [Plugin packages](../plugin-packages.md#approved-mozg-antigravity-bundles) and [Hook evidence](../portable-operations.md#hook-evidence).

A `targets.<host>` route for a host that does not ship hooks is never read. `weaft lint` reports it with [WLC003](../rules/wlc003.md#hook-routes-and-keys) or [WLC005](../rules/wlc005.md#hook-routes).

## Handlers

Claude Code accepts five handler types and passes the handler through unchanged, `targets` removed:

| `type` | Keys |
| --- | --- |
| `command` | `if`, `timeout`, `statusMessage`, `once`, `command`, `args`, `shell`, `async`, `asyncRewake`, `onFailure` |
| `http` | `if`, `timeout`, `statusMessage`, `once`, `url`, `headers`, `allowedEnvVars`, `onFailure` |
| `mcp_tool` | `if`, `timeout`, `statusMessage`, `once`, `server`, `tool`, `input`, `onFailure` |
| `prompt`, `agent` | `if`, `timeout`, `statusMessage`, `once`, `prompt`, `model` |

Codex runs `command` handlers only. It keeps `type`, `command`, `timeout`, `statusMessage` and `async`. Any other type or key is a [WLH006](../rules/wlh006.md) error, because weaft cannot verify what Codex would do with it. The commands are copied unchanged.

When a handler has no `timeout` and the Codex default for the event differs from the Claude Code default, weaft writes the Claude Code default into the Codex file. For example, `UserPromptSubmit` is 30 seconds on Claude Code and 600 on Codex, so a handler with no `timeout` gets `"timeout": 30`. Events with a constrained default, such as `SessionEnd` and `Interrupt`, need an explicit `timeout`, or the host fails.

### Matchers

On Claude Code a matcher passes through verbatim. On Codex it must be an exact list of names separated by `|` or `,`:

- `Edit` and `Write` become `apply_patch`. Repeated names collapse, so `Write|Edit` becomes `apply_patch`.
- On events with fixed values (`SessionStart`, compaction), each name must be one of the listed values.
- An empty matcher or `*` matches everything and is always accepted.
- A scoped matcher on an event that ignores matchers, such as `Stop`, is an error.
- A regular expression or any other token has no translation and is an error.

## Routes

A handler can carry `targets.<host>` with exactly one action. The host IDs must be registered hosts.

| Action | Effect |
| --- | --- |
| `{"drop": true}` | The host does not get this handler. |
| `{"event": "<Event>"}` | Move the handler to another event. |
| `{"replace": {"event", "matcher"?, "handler"}}` | Publish a different native handler on the host. The replacement uses the host's own keys, a native matcher, and cannot carry `targets`. |
| `{"adapt": true}` | Run your Claude Code script through weaft's adapter. Codex and Antigravity only. |

Moves and replacements are limited to pairs the host admits:

| Host | Pair | Move | Replace |
| --- | --- | --- | --- |
| `codex` | `PostToolUse` to `UserPromptSubmit` | no | yes |
| `codex` | `PostToolUse` to `PostToolUse` | no | yes |

Anything else fails with ``no eligible move from `PostToolUse` to `Stop` on codex (routes are never remapped)``. Each accepted route prints one [WLH005](../rules/wlh005.md) notice and cannot be silenced.

### `adapt`

`adapt: true` keeps your Claude Code script and wraps it. weaft adds `scripts/weaft-adapter.py` to the package and rewrites the Codex command to call it. The adapter reads Codex's native hook input, builds the Claude Code input your script expects, runs the script, and passes its `additionalContext` back to Codex. It needs `python3` on the machine that runs the hook.

Conditions:

- The handler is a `command` whose command is `"${CLAUDE_PLUGIN_ROOT}"/scripts/<name>.sh`, a direct script under `scripts/`.
- It sits in a plugin, and the script exists in the package.
- It has an explicit `timeout`, or an event with a fixed Claude Code default. The Codex timeout is one second longer.
- The only handler keys are `type`, `command`, `timeout` and `statusMessage`.
- The event and matcher are one of: `PostToolUse` with `Write`, `Edit` or `Edit|Write` (the script runs once per edited Markdown file), `PostToolUse` with no matcher or `*`, `SessionStart` with `*` or the Codex source values, `UserPromptSubmit` with no matcher.
- Your script may return only `hookSpecificOutput.additionalContext` for the same event.

Anything else is a WLH006 error: ``codex PreToolUse matcher "Bash" has no candidate adapter; use an explicit eligible route or `drop: true` ``. `scripts/weaft-adapter.py` is reserved: a plugin that ships a file with that name and uses `adapt` fails the build.

On Antigravity the adapter is accepted by the parser, but a package build withholds it until pinned host evidence exists.

## Example: Claude Code and Codex

Source, `plugins/memo/hooks/hooks.json`:

```json
{
  "description": "Loads memory and formats edits.",
  "hooks": {
    "SessionStart": [
      {
        "matcher": "startup|resume",
        "hooks": [
          {
            "type": "command",
            "command": "\"${CLAUDE_PLUGIN_ROOT}\"/scripts/inject.sh",
            "timeout": 15,
            "statusMessage": "Loading memory"
          }
        ]
      }
    ],
    "PostToolUse": [
      {
        "matcher": "Write|Edit",
        "hooks": [
          {
            "type": "command",
            "command": "\"${CLAUDE_PLUGIN_ROOT}\"/scripts/fmt.sh",
            "timeout": 30,
            "targets": {"codex": {"adapt": true}}
          }
        ]
      }
    ],
    "Notification": [
      {
        "hooks": [
          {
            "type": "command",
            "command": "\"${CLAUDE_PLUGIN_ROOT}\"/scripts/brief.sh",
            "targets": {"codex": {"drop": true}}
          }
        ]
      }
    ]
  }
}
```

`weaft build` prints one notice per route:

```text
warning[WLH005 hook-route]: [memo] codex: hook `PostToolUse` matcher `Write|Edit` at /hooks/PostToolUse/0/hooks/0 adapted to `PostToolUse` (plugins/memo/hooks/hooks.json)
warning[WLH005 hook-route]: [memo] codex: hook `Notification` at /hooks/Notification/0/hooks/0 withdrawn (drop) (plugins/memo/hooks/hooks.json)
```

Claude Code gets the source with `targets` removed, in `claude-code/plugins/memo/hooks/hooks.json`:

```json
{
  "description": "Loads memory and formats edits.",
  "hooks": {
    "SessionStart": [
      {
        "matcher": "startup|resume",
        "hooks": [
          {
            "type": "command",
            "command": "\"${CLAUDE_PLUGIN_ROOT}\"/scripts/inject.sh",
            "timeout": 15,
            "statusMessage": "Loading memory"
          }
        ]
      }
    ],
    "PostToolUse": [
      {
        "matcher": "Write|Edit",
        "hooks": [
          {
            "type": "command",
            "command": "\"${CLAUDE_PLUGIN_ROOT}\"/scripts/fmt.sh",
            "timeout": 30
          }
        ]
      }
    ],
    "Notification": [
      {
        "hooks": [
          {
            "type": "command",
            "command": "\"${CLAUDE_PLUGIN_ROOT}\"/scripts/brief.sh"
          }
        ]
      }
    ]
  }
}
```

Codex gets `codex/plugins/memo/hooks/hooks.json`. The `Notification` handler is gone, and the `PostToolUse` handler runs through the adapter with matcher `apply_patch`:

```json
{
  "description": "Loads memory and formats edits.",
  "hooks": {
    "SessionStart": [
      {
        "matcher": "startup|resume",
        "hooks": [
          {
            "type": "command",
            "command": "\"${CLAUDE_PLUGIN_ROOT}\"/scripts/inject.sh",
            "timeout": 15,
            "statusMessage": "Loading memory"
          }
        ]
      }
    ],
    "PostToolUse": [
      {
        "matcher": "apply_patch",
        "hooks": [
          {
            "type": "command",
            "command": "python3 \"${CLAUDE_PLUGIN_ROOT}/scripts/weaft-adapter.py\" codex 'PostToolUse' 'Edit|Write' 'scripts/fmt.sh' 30",
            "timeout": 31
          }
        ]
      }
    ]
  }
}
```

The Codex `plugin.json` gains `"hooks": "./hooks/hooks.json"`. Claude Code discovers
this default path automatically. Its manifest lists any additional files supplied
through [`native_hooks`](../plugin-packages.md#hook-packages).

## What is dropped or rejected

| Situation | Result |
| --- | --- |
| Event the host lacks and no route | [WLH006](../rules/wlh006.md) error for that host: ``no verified route for `Notification` on codex: it has no identity event there; add an explicit route or `drop: true` `` |
| Handler type other than `command` on Codex | WLH006 error: ``handler type `http` is not supported on codex`` |
| Key Codex does not run, such as `if` or `once` | WLH006 error: ```if` is an execution control codex does not verify; drop or route this handler`` |
| `statusMessage` on a host without it | Left out, with a [WLC003](../rules/wlc003.md) warning. Codex keeps it. |
| Scoped matcher on an event that ignores matchers | WLH006 error: ``scoped matcher `Bash` cannot reach `Stop` on codex, which ignores matchers`` |
| Move or replace to a pair the host does not admit | WLH006 error: ``no eligible replacement from `PostToolUse` to `Stop` on codex (routes are never remapped)`` |
| Event with a constrained default and no `timeout` | WLH006 error: ```SessionEnd` to `SessionEnd` on codex has a constrained default timeout; set an explicit `timeout` `` |
| Every handler dropped for a host | [WLH007](../rules/wlh007.md) warning. No hook file, manifest pointer or source map entry. |
| Stale or linked hook output in the `--out` directory | [WLH008](../rules/wlh008.md) error before anything is written for that host |
| Host that does not ship hooks | [WLC001](../rules/wlc001.md) warning, no file |

A WLH006 error withholds that host only. `weaft build` writes nothing for it, still builds the other hosts and exits with status 1. WLH005, WLH006 and WLH008 ignore rule levels and `--strict`.

`weaft lint` checks the emitted commands against the planned file modes with [WLH002](../rules/wlh002.md) and [WLH003](../rules/wlh003.md). For a hook that is already in a host's native settings, [WLH001](../rules/wlh001.md) and [WLH004](../rules/wlh004.md) apply.
