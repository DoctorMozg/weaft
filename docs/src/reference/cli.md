# weaft command line

Reference for the `weaft` binary: global options, every command, parameters, and exit codes. For the standalone linter, see [weaft-lint command line](./weaft-lint-cli.md).

```bash
weaft init my-agents
weaft build --manifest-path my-agents
weaft lint --manifest-path my-agents --strict
```

## Conventions

These apply to every command.

**Streams.** `preview`, `tokens` and `targets` print their results to stdout. `import-claude`
prints a JSON migration report there. Diagnostics, including build summaries, lint findings,
warnings and errors, go to stderr. Redirect stdout of `build` and `lint` and you get nothing. Log output from the compiler is limited to warnings by default. Set `RUST_LOG` (for example `RUST_LOG=debug`) to see more on stderr.

**Exit codes.** Every command uses the same three codes.

| Code | Meaning |
| --- | --- |
| `0` | Success. Warnings do not change the code. |
| `1` | At least one error finding, or a failure: unknown target, render error, bad `--param`, missing manifest, unwritable output. |
| `2` | Usage error from the argument parser, such as an unknown flag, a missing required flag, or `--zip` without `--target`. |

**Finding lines.** Findings print as `severity[RULE name]: message (artifact → host, path)`, optionally followed by an indented `help:` line. The rule IDs link to [lint rules](../lint-rules.md). Fatal failures print a diagnostic code such as `weaft::target::unknown`, a `×` line with the cause, and an optional `help:` line.

**Default targets.** A project without `targets.supported` builds `claude-code`, `cursor`, `agents-md`, `opencode` and `codex`. `antigravity` and `pi` build only when the project lists them or you name them with `--target`. An unknown ID in `targets.supported` is a hard error for `build`, `preview` and `tokens`. `lint` reports it as a finding instead.

## Global options

| Option | Default | Meaning |
| --- | --- | --- |
| `--manifest-path <PATH>` | `weaft.yaml` | A `weaft.yaml` file or the directory that contains it. Accepted before or after the command. |
| `-h`, `--help` | | Print help. |
| `-V`, `--version` | | Print the version. |

`init`, `targets`, `import-claude` and `bundle-source` accept `--manifest-path` but ignore it. The import and bundle commands take their source as an argument.

## Shared options

`build`, `preview`, `tokens` and `lint` take `--param` and `--plugin`.

### `--param KEY=VALUE`

Overrides a parameter declared under `parameters:` in `weaft.yaml`. Repeat the flag for several parameters. Templates read the value as `params.<key>`.

```bash
weaft preview --manifest-path my-agents --target claude-code \
  --param tone=casual --param retries=3
```

Rules:

- The first `=` splits key from value, so `--param url=a=b` sets `url` to `a=b`. An empty value (`--param key=`) is allowed. A missing `=` or an empty key exits `1` with `invalid --param`.
- Precedence, lowest to highest: the declared `default`, then `--param`. If you repeat a key, the last one wins.
- The declared type decides how the text is read. `string` takes it as is. `int` must parse as a 64-bit integer. `bool` accepts `true`, `1`, `yes`, `false`, `0` and `no`. Anything else exits `1`, for example ``parameter `verbose` expects a bool value, got `maybe` ``.
- A key that is not declared is accepted as a string. A template can read it with `params.extra is defined`. `weaft lint` does not warn about it.
- In a plugin collection, each plugin resolves the parameters it declares. See [plugin packages](../plugin-packages.md).

### `--plugin NAME`

Processes only the named plugins of a [plugin collection](../plugin-packages.md). Repeat the flag to select several. An unknown name exits `1` and lists the known ones. On a flat project the only valid name is the project's own name, and it selects everything.

Merged project files such as `AGENTS.md` stay complete. Marketplace indexes are skipped with [WLP013](../rules/wlp013.md). A cross-plugin clash is still detected.

## `weaft init`

Creates a starter project in a new directory.

```text
weaft init [--target <ID>]... [--path <DIR>] [--minimal] <NAME>
```

| Option | Default | Meaning |
| --- | --- | --- |
| `<NAME>` | required | Project name. Also the directory name. |
| `--target <ID>` | `claude-code`, `cursor` | Written to `targets.supported`. Repeatable. An unknown ID is an error. |
| `--path <DIR>` | `.` | Parent directory. |
| `--minimal` | off | Write only `weaft.yaml` and `skills/hello.md`. Skips `agents/reviewer.md` and `fragments/footer.md.j2`. |

It writes files to disk and prints two lines to stderr. It exits `1` for an unknown target ID, or when the directory exists and is not empty. An existing empty directory is accepted.

```text
$ weaft init demo
created weaft project at ./demo
  next: weaft build --manifest-path ./demo
$ find demo -type f
weaft.yaml
agents/reviewer.md
fragments/footer.md.j2
skills/hello.md
```

## `weaft import-claude`

Create editable weaft source from a local Claude plugin. The destination must
be a new or empty directory outside the source, with an existing parent.

```sh
weaft import-claude ./upstream --out ./port --target codex > migration.json
weaft build --manifest-path ./port --target claude-code --out ./compiled
```

The importer uses the plugin manifest when present and includes Claude Code in
the target set. Use `--marketplace FILE --entry NAME` together to apply an
explicit local marketplace entry. Repeat `--target` to add hosts and
`--include-file` to retain additional exact package-relative data files.

A plugin with a reviewed Codex hook file can pass `--codex-hooks PATH` to
select that local file. Pass `--codex-mcp` to opt into Codex package MCP for
the imported definitions. Both options require `--target codex`.

Claude hook modules and the manifest's local `types` file keep their package
paths. Review each module's runtime dependencies and use `--include-file` for
additional local files that the importer would otherwise omit.

The package README is copied verbatim by default. Pass `--rewrite-readme-links`
to update simple inline Markdown links that point to selected skills with a
new package path. The report lists each changed destination in
`readme_link_rewrites`, alongside the original reference inventory.

The JSON report on stdout records input dispositions, path moves, installed
identity changes, execute-mode evidence, unresolved references, and fields
that need author review. The import reads local data, leaving upstream bytes
intact. It can succeed with omissions. Compare the report with a fresh
compiled package before publishing.

## `weaft build`

Compiles the project and writes host files under an output directory.

```text
weaft build [--target <ID>] [--out <DIR>] [--param <KEY=VALUE>]... [--plugin <NAME>]...
            [--sourcemap | --zip] [--strict-migration]
```

| Option | Default | Meaning |
| --- | --- | --- |
| `--target <ID>` | every target the project builds | Build one host. Any known host ID works, even one the project does not list. |
| `--out <DIR>` | `dist` | Output directory. Each host gets `<out>/<host>/`. |
| `--param`, `--plugin` | | See [shared options](#shared-options). |
| `--sourcemap` | off | Write `<out>/.weaft/<host>.sourcemap.json` for each host that emitted a file. |
| `--zip` | off | Write `<out>/<host>.zip` instead of a directory. Requires `--target`. |
| `--strict-migration` | off | Treat [WLC019](../rules/wlc019.md) guard-loss findings as errors, exit `1`, and withhold affected targets. |

stdout is empty. stderr carries warnings and errors, then `built N file(s) for M target(s) → <out>`. Files go to disk.

```text
$ weaft build --manifest-path demo
built 4 file(s) for 2 target(s) → dist
$ find dist -type f | sort
dist/claude-code/agents/reviewer.md
dist/claude-code/skills/hello/SKILL.md
dist/cursor/agents/reviewer.md
dist/cursor/rules/hello.mdc
```

### Existing files in the output directory

`build` only adds and overwrites. It never deletes your files.

- A file at the same path as an emitted file is overwritten, including hand edits.
- A file the build no longer emits stays. If you rename a skill, the old output remains until you delete it. Use a fresh `--out` or clear the host directory first when you need an exact tree.
- Files outside the host directories are left alone.
- The one exception is the source map. Before writing a host, `build` removes that host's `<out>/.weaft/<host>.sourcemap.json`. A plain build therefore deletes a stale map, and `--sourcemap` writes a new one after all files for the host are written.

A host withheld by a plugin, hook, host-guard or strict-migration error is not written at all
(and `--zip` neither creates nor replaces its archive). Other hosts still build. See
[WLC016](../rules/wlc016.md), [WLC018](../rules/wlc018.md), [WLC019](../rules/wlc019.md) and
[WLS015](../rules/wls015.md).

### `--sourcemap`

Each map lists every emitted file with its FNV-1a hash and the source files that produced it. Pass it to [`weaft-lint --emitted`](./weaft-lint-cli.md#attributing-findings-to-sources) to trace a finding back to the authored file. The build exits `1` on `--sourcemap` with `--plugin`, because a filtered build would replace the map with a partial one. `--sourcemap` conflicts with `--zip`.

```text
$ weaft build --manifest-path demo --sourcemap --out sm
$ head -12 sm/.weaft/claude-code.sourcemap.json
{
  "version": 1,
  "files": [
    {
      "path": "agents/reviewer.md",
      "fnv1a64": "0b95acff869dd865",
      "sources": [
        {
          "artifact": "reviewer",
          "kind": "subagent",
          "source_path": "agents/reviewer.md"
        }
```

### `--zip`

Writes one archive for one host. The paths inside the archive are the same as inside `<out>/<host>/`. An existing archive is replaced. `--zip` needs `--target` and cannot be combined with `--sourcemap`. It also cannot be combined with `--plugin`, unless the project declares `shared_resources`. Violations exit `2`.

Both `build --zip` and `bundle-source` check the planned inventory against Classic
ZIP limits before creating output. A size or entry-count failure exits `1` and
preserves an existing archive.

```text
$ weaft build --manifest-path demo --zip --target cursor --out zout
built 2 file(s) → zout/cursor.zip
```

### Failures

A render error stops the build before it writes anything for the failing host.

```text
$ weaft build --manifest-path rerr
weaft::compile::render

  × template render failed for claude-code: broken
  ╰─▶ undefined value (in <string>:2)

$ echo $?
1
```

`build` reports compile findings such as dropped artifacts ([WLC001](../rules/wlc001.md)). It does not run the token-budget check, so an oversized skill builds silently. Run `weaft lint` or `weaft tokens` for that. A host's hard byte limit is a real host limit. [WLB003](../rules/wlb003.md) checks it on the final bytes. The build still writes the file but exits `1`.

## `weaft preview`

Prints what one host would receive, without writing files.

```text
weaft preview [--target <ID>] [--param <KEY=VALUE>]... [--plugin <NAME>]... [--strict-migration]
```

| Option | Default | Meaning |
| --- | --- | --- |
| `--target <ID>` | the project's first target | One host. Preview never prints more than one host. |
| `--param`, `--plugin` | | See [shared options](#shared-options). |
| `--strict-migration` | off | Treat [WLC019](../rules/wlc019.md) guard-loss findings as errors, exit `1`, and withhold preview output for the affected target. |

stdout gets a `# preview: <name> (<id>)` header, then one `# === <path> ===` section per file, sorted by path. Binary files print their size only. Files that a `when:` condition leaves out print as `(omitted: when <condition> is false)`. Warnings and errors go to stderr, and the exit code follows `build`. Nothing prints on stdout when the host is withheld.

```text
$ weaft preview --manifest-path demo --target cursor
# preview: Cursor (cursor)

# === agents/reviewer.md ===
---
name: reviewer
description: Reviews code changes for correctness and clarity. Use after writing code.
model: inherit
readonly: true
---

You are a meticulous code reviewer for demo.

You operate in read-only mode and never modify files.

## Example
Given a diff, list issues grouped by severity (critical, high, medium).


# === rules/hello.mdc ===
...
```

## `weaft lint`

Checks the source project and dry-runs the build without writing files.

```text
weaft lint [--strict] [--strict-migration] [--param <KEY=VALUE>]... [--plugin <NAME>]...
```

| Option | Default | Meaning |
| --- | --- | --- |
| `--strict` | off | Raise the escalating warnings to errors. |
| `--strict-migration` | off | Treat [WLC019](../rules/wlc019.md) guard-loss findings as errors, ignoring `lint.rules` and `lint.allow`. |
| `--param`, `--plugin` | | See [shared options](#shared-options). |

Findings and the summary go to stderr. stdout is empty. The last line is `no issues found` or `N error(s), M warning(s)`. The exit code is `1` when any error remains, otherwise `0`. Settings in the [`lint:` block](../lint-config.md) apply after `--strict`, except `--strict-migration`, which keeps `WLC019` at error regardless of `lint.rules` or `lint.allow`.

```text
$ weaft lint --manifest-path big
warning[WLB001 token-budget]: 9002/8000 tokens (113%) — over the claude-code budget (review → claude-code)
  help: trim the body or move detail into assets/ (Claude) or fragments
0 error(s), 1 warning(s)
$ echo $?
0
```

### What `--strict` changes

`--strict` raises only the warnings whose rule has `Escalates` set in the [rule table](../lint-rules.md). For the compiler these are [WLB001](../rules/wlb001.md) (token budget exceeded) and [WLX002](../rules/wlx002.md) (a flat skill shadowed by a directory skill). Every other warning stays a warning, including dropped artifacts, unrepresented fields and the 80 percent budget advisory. Errors are errors with or without the flag. There is no `--strict` on `build`, `preview` or `tokens`.

```text
$ weaft lint --strict --manifest-path big
error[WLB001 token-budget]: 9002/8000 tokens (113%) — over the claude-code budget (review → claude-code)
  help: trim the body or move detail into assets/ (Claude) or fragments
1 error(s), 0 warning(s)
$ echo $?
1
```

A render error fails with or without the flag.

```text
$ weaft lint --manifest-path rerr
error[WLT001 render]: template render failed for claude-code: broken: undefined value (in <string>:2) at `host.permision_model` (broken → claude-code)
  help: check `host.*` references and `{% include %}` paths
1 error(s), 0 warning(s)
```

`weaft lint` checks source projects. To check files already installed for a host, or build output, use [`weaft-lint`](./weaft-lint-cli.md).

## `weaft tokens`

Reports approximate token counts and budgets per host.

```text
weaft tokens [--target <ID>] [--param <KEY=VALUE>]... [--plugin <NAME>]...
```

| Option | Default | Meaning |
| --- | --- | --- |
| `--target <ID>` | every target the project builds | One host. |
| `--param`, `--plugin` | | See [shared options](#shared-options). |

The report goes to stdout. Errors and warnings go to stderr. Counts use the `cl100k_base` tokenizer as an approximation, and token budgets are weaft heuristics that do not come from any host. Byte counts, such as Codex's 32 KiB `AGENTS.md` cap, are real host limits. The exit code is `1` when a render error or invalid parameter prevents a count.

```text
$ weaft tokens --manifest-path demo
Claude Code (claude-code):
  hello: 44/8000 (1%)
  reviewer (subagent): 40 (no budget)

Cursor (cursor):
  hello: 41/6000 (1%)
  reviewer (subagent): 39 (no budget)

note: token counts are tokenizer approximations and token budgets are weaft heuristics. Byte counts measure rendered bodies.
```

## `weaft targets`

Prints the capability matrix. It reads no project.

```text
weaft targets [--operations]
```

| Option | Default | Meaning |
| --- | --- | --- |
| `--operations` | off | Add the support level of every [portable operation](../portable-operations.md), per host, for top-level and subagent context. |

Everything goes to stdout and the exit code is always `0`. The output has three tables: host features, per-kind dispositions (`native`, `fold→<kind>` or `drop`, with `·tok` or `·byte` marking a budget), and plugin-scope dispositions. See the [capability matrix](../capability-matrix.md) for what they mean.

```text
$ weaft targets
ID           NAME                 SUBAGENTS   ASSETS   TOOLS    ASK           BUDGET
claude-code  Claude Code          yes (Task)  yes      yes      structured    8000
cursor       Cursor               yes (Agent) no       no       non-blocking  6000
...

per-kind disposition (native / fold→<kind> / drop):
KIND         claude-code   cursor        agents-md     opencode      codex         antigravity   pi
instruction  native        drop          native        drop          native·byte   native·byte   drop
skill        native·tok    native·tok    native        native        native        native        native
...
```

## `weaft bundle-source`

Archives a curated source project as a ZIP, for a runtime that compiles it later.

```text
weaft bundle-source --out <ZIP> <SOURCE>
```

| Option | Default | Meaning |
| --- | --- | --- |
| `<SOURCE>` | required | A real directory (not a link) that contains `weaft.yaml`. |
| `--out <ZIP>` | required | Destination file. It must be outside `<SOURCE>`. It need not end in `.zip`. An existing file is replaced. |

It packs every file and directory under `<SOURCE>`, with no filtering, so keep the directory curated, and it refuses links and special files. Before packing, it loads the project and exits `1` on an error finding. On success it prints `bundled source project → <ZIP>` to stderr and writes only the archive.

```text
$ weaft bundle-source demo --out demo-src.zip
bundled source project → demo-src.zip
$ unzip -Z1 demo-src.zip
agents/
agents/reviewer.md
fragments/
fragments/footer.md.j2
skills/
skills/hello.md
weaft.yaml
```

## Maintainer commands for Antigravity

`package-antigravity-hooks`, `package-antigravity-handoff`, `stage-antigravity-back-translator` and `stage-antigravity-workspace` stage fixed Antigravity packages for the maintainers' own `mozg-pipelines` project. They refuse any other project and exit `1`. They are not general-purpose tools. Use `weaft build --target antigravity` for ordinary projects.

| Command | Options |
| --- | --- |
| `package-antigravity-hooks` | `--out <DIR>`: a new directory. An existing one is refused. |
| `package-antigravity-handoff` | `--out <DIR>`: a new directory. |
| `stage-antigravity-back-translator` | `--agy <PATH>`, `--out <DIR>`, `--t3`. |
| `stage-antigravity-workspace` | `--agy <PATH>`, `--out <DIR>`, `--t3`. |

`--agy` must point at the exact Antigravity CLI 1.6.1 executable for Linux x86-64 that the role was tested with. `--out` is a new, private staging directory. These commands do not install anything. `--t3` renders the T3 Code variant.

```text
$ weaft package-antigravity-handoff --manifest-path demo --out pk
  × Antigravity handoff packaging requires the approved Mozg project
```
