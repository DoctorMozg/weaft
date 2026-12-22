# Portable operations

Import helpers from `weaft/ops.j2` in a skill, subagent or instruction template,
or declare them once for the whole project with
[`template_imports`](#project-wide-imports). At build time, weaft checks the
selected host profile and project inventory and renders instructions for the
agent. The host makes runtime decisions about installed tools, permissions
and model access. Existing `ask` and `host.supports` remain available.

## Migrate a vendor switch

For a skill targeting Claude Code and OpenCode, replace the literal names in
this template:

```jinja
Use `{{ "Read" if host.id == "claude-code" else "read" }}` to inspect the file.
```

Use the canonical tool name and make the missing-tool behavior explicit:

```jinja
{% from "weaft/ops.j2" import supports, require_tool %}
{% if supports("read_file") %}
{{ require_tool("read_file") }}
{% else %}
Ask the user for the file contents before continuing.
{% endif %}
```

Use `tool("read_file")` when you need just the host's tool name. Replace a
model name switch with a role profile and `model()`. Keep project-specific
routing such as T3, retries and memory policy in your own templates.

Run `weaft targets --operations` to compare top-level and subagent support.
Preview each target you publish, run `weaft lint`, and inspect the rendered
fallback branches. [WLT007](rules/wlt007.md) suggests equivalent replacements
for some literal switches in opted-in templates. [WLT006](rules/wlt006.md)
identifies the source and host when an explicit fallback is used.

```sh
weaft preview --target codex --manifest-path examples/portable-operations
weaft lint --manifest-path examples/portable-operations
weaft build --manifest-path examples/portable-operations --out /tmp/weaft-triage
```

The [triage example](../../examples/portable-operations/README.md) shows
approval followed by advisory delegation and an optional project-authored T3
route.

## Project-wide imports

Declare shared helpers once in the root `weaft.yaml`. Rendered templates can
then call them by their bare names
([ADR-0043](../decisions/0043-project-template-imports.md)).

```yaml
# weaft.yaml
name: demo
version: 0.1.0
targets:
  supported: [claude-code, codex]
parameters:
  t3:
    type: bool
    default: false
    description: Route plan approval through T3 Code.
template_imports:
  - from: weaft/ops.j2
    names: [delegate, remember, supports]
  - from: fragments/approvals.j2
    names: [approve_plan]
```

Each entry binds `names` from the module at `from`. The field belongs to the
root manifest only. Plugins in a collection inherit it, and putting it in a
`plugin.yaml` is a manifest error. It stays out of the template's `project`
view.

### Share a T3 approval wrapper

A project fragment can wrap a stock helper under its public name. This one
imports the original `approve_plan` under the private alias `_base` and adds a
T3 step when the `t3` parameter is on:

```jinja
{# fragments/approvals.j2 #}
{%- from "weaft/ops.j2" import approve_plan as _base -%}
{%- macro approve_plan(question="Approve this plan?", action="") -%}
{%- if params.t3 -%}
Show the plan with `{{ "mcp__t3-code__send_to_user" if host.id == "claude-code" else "send_to_user" }}` before asking.
{% endif -%}
{%- if caller is defined -%}{{ _base(question, caller=caller) }}{%- else -%}{{ _base(question, action) }}{%- endif -%}
{%- endmacro -%}
```

A skill then needs no import at all:

```jinja
---
name: build
description: Build a feature.
---
{{ approve_plan() }}
```

Set the project parameter with `--param`.

```sh
weaft build --manifest-path . --param t3=true
weaft build --manifest-path . --param t3=false
weaft lint --manifest-path . --param t3=true
weaft lint --manifest-path . --param t3=false
```

Lint evaluates one environment per run. An invalid override reports WLT001 and
skips rendering for the affected units. WLT007 keeps its portable-operation
opt-in and skips model leaves guarded by parameters.

With `t3=true`, the Claude Code skill gets
``Show the plan with `mcp__t3-code__send_to_user` before asking.``
ahead of the usual approval question, and the Codex skill names `send_to_user`.
With `t3=false`, both get the plain question.

### Precedence and scope

- An explicit import in a template wins. A body with
  `{% from "weaft/ops.j2" import approve_plan %}` uses the stock helper.
- Each declared module is evaluated on its own, in manifest order, before any
  name is bound. One module never sees another module's alias or names, so the
  wrapper's `_base` stays private.
- Templates the body includes or imports see the bound names, the same as any
  other variable in that render.
- Every selected name has to be exported by its own module and callable, in
  every render that applies the prelude, even where the body never calls it.
  A missing or non-callable export fails the render with
  ``template_imports[1]: `approve_plan` is not exported by `fragments/approvals.j2` ``
  or ``…is not callable``.

The bound names reach skills, subagents, instructions, skill companions and
rendered plugin Markdown, README templates included. Raw files, frontmatter,
`when:` conditions and dropped commands don't get them. An omitted companion
never evaluates a declared module.

Declared modules see `ask` and `dispatch` exactly where an explicitly imported
module would:

| Entry point | `ask` | `dispatch` |
| --- | --- | --- |
| Skill, subagent, skill companion | yes | yes |
| Rendered plugin Markdown | no (the usual plugin-Markdown error) | yes |
| Instruction | no | no |

### Names and paths

`load_project` checks every entry before anything renders. A failure reads
``template_imports[<entry>]: <message>`` with code `weaft::project::template_imports`.

- `names` must be a non-empty list of identifiers. The compiler rejects private names
  starting with `_`, `ask` and `dispatch` (reserved for their existing imports),
  the context names `skill`, `agent`, `project`, `host`, `params` and `plugin`,
  Jinja words such as `loop`, `caller`, `self`, `true`, `none`, `in` and `not`,
  compiler globals such as `range`, `dict`, `namespace`, `debug`, `host_is`
  and `weaft_codex_dispatch`, and any name declared twice.
- From `weaft/ops.j2`, only the public operations documented in the
  [operation reference](#operation-reference) are allowed.
- A project module must be a regular file under `fragments/`, written as
  `fragments/` followed by segments of letters, digits, `.`, `_` and `-`.
  The compiler rejects `.` and `..` segments, raw `##` variants, duplicate
  `from` values, files guarded by `when:`, and include cycles.
- No symlinks. Every path component from `fragments` down, the directory
  itself included, must be a real directory or file, for the declared module
  and for each `fragments/` file it reaches through a literal `include`,
  `import`, `from` or `extends`. A link fails with
  `template_imports[1]: symlink: fragments/link.j2`.

These rules hold for flat projects and collections alike. A literal
`fragments/` dependency must exist at load time, even when its include uses
`ignore missing`. Dynamic targets still use the normal template loader.

### Lint scope

- [WLT002](rules/wlt002.md) reads declared fragments and the `fragments/` files
  they reach, so a parameter used only inside a wrapper counts as used.
- [WLT004](rules/wlt004.md) and [WLT005](rules/wlt005.md) scan declared
  fragments for every skill, as if each skill imported them explicitly.
- [WLT007](rules/wlt007.md) covers every artifact of the project and its
  plugins once `weaft/ops.j2` itself is declared. Declaring only project
  fragments leaves its scope unchanged.
- [WLT006](rules/wlt006.md) fallback warnings still appear at render time.
  WLC006 and WLC007 still inspect direct question usage in each body.

### Compiler version and rollback

Pin a weaft release that supports `template_imports` in CI, in the
`DoctorMozg/weaft` Action and on every machine that builds. Older compilers don't reject the
unknown key. They ignore it, and every bare call that a render reaches fails
with `unknown function`.

To roll back:

1. Restore the explicit `{% from … import … %}` lines in every template that
   uses a declared name.
2. Check shared fragments and conditional branches too. A call that only runs
   under one parameter value or host is easy to miss.
3. Remove `template_imports` from `weaft.yaml`.
4. Rebuild every host and parameter profile you publish and compare the output.

Rust code that builds `weaft_core::ir::ProjectInfo` with a struct literal has
to add the new public field. `ProjectInfo` has no `Default`, so write it out:

```rust,ignore
let info = ProjectInfo {
    // ...existing fields...
    template_imports: Vec::new(),
};
```

Projects loaded through `load_project` need no change.
Rust code that exhaustively matches `WeftError` must also handle
`WeftError::TemplateImport { entry, message }`.

## Support and availability

| Query | Result |
| --- | --- |
| `supports(operation)` | True for `native` and equivalent `adapted` support in the current context. |
| `available(kind, name)` | Whether the effective target and package can address the artifact or declared configuration after filtering. Kinds are `skill`, `subagent`, `command`, `asset`, `mcp` and `tool`. |
| `tool(name)` | Verified host tool name. Fails when no mapping applies in the current context. |

`prose` means the compiler can express an instruction. `unsupported` means no
portable route exists for that profile. `unverified` means the compiler lacks
evidence for the required behavior. All three return false from `supports`.
Inventory queries leave package reachability unchanged. Reached invocations
register references and can fail on missing or ambiguous targets or cycles.
Library callers pass a `RoleLookup` to `render_scoped`. Reuse it across the
unit's templates and collect fallback diagnostics with `take_warnings()`.
On Codex, `delegate` uses the same launch schema and package graph as
`dispatch`. A qualified role such as `review:checker` selects a direct
dependency. Both calls share its prompt and selected model and effort.

## Operation reference

The imported `ask` accepts `fallback="chat"` to report a downgrade to plain
chat or `fallback="error"` to require structured input. Omitting the option
keeps the existing question behavior.

### Delegation and invocation

- `delegate(role, task="", fallback="error", independent=false, model=none, effort=none, context="fresh", isolation="shared", provider="native", inputs=none)`
  also accepts a Jinja call block for the task. It resolves an eligible role and
  instructs the agent to verify the launch schema, permissions and selection,
  then collect a complete result. `fallback="inline"` permits the caller to
  do ordinary work itself when the role or delegation is unavailable. Independent
  work or a specified model, effort or input list requires delegation.
  The portable route accepts a native provider, fresh context and a shared
  checkout by default. Other providers and inherited context fail.
  `supports("delegate_worktree")` reports native worktree launch support for
  top-level Claude Code. `isolation="worktree"` renders instructions for a
  native `Agent` launch with that option. The caller must verify the Git checkout,
  unchanged approved HEAD, existing effective `worktree.baseRef: head` setting,
  and native creation without a replacing hook. weaft leaves runtime settings and permissions
  untouched. Unsupported hosts and subagent callers fail at render time.
  A shared checkout or inline execution cannot satisfy a worktree request.
  Claude Code 2.1.352 was tested with the approved HEAD and a different remote
  default commit. [Claude Code worktree behavior](https://code.claude.com/docs/en/worktrees#choose-the-base-branch).
- `parallel(tasks=[], fallback="error")` also accepts a call block.
  `fallback="sequential"` opts into collecting results one at a time.
  `background(role, task)`, `wait(agents)`, `send_message(agent, message)`,
  `resume_agent(agent, message)` and `cancel_agent(agent)` require verified
  lifecycle support for the current host and context. `handoff(role, context)`
  uses ordinary delegation.
- `invoke_skill(name, args="")` and `invoke_command(name, args="")` resolve an
  eligible artifact and emit invocation instructions. `arguments()` describes
  the incoming arguments in the host's dialect.
- `require_tool(name)` requests a runtime check of a mapped tool.
  `discover_tool(name)` requests discovery and schema inspection.
  `require_mcp(server)` resolves a configured server and asks the agent to verify
  the connection. `mcp_tool(server, name)` also asks it to resolve the server's
  advertised tool name.
- `tool(name, fallback=none)` resolves a verified tool for the render context or
  prints the supplied fallback text. `tool_label(name, fallback=none)` names a
  native tool in prose, including when it cannot be used in the current context.
  Labels and fallbacks leave tool grants and capability checks unchanged.
- `launch_mode("foreground")` or `launch_mode("background")` renders the
  corresponding flag or wait instruction for Claude Code, Codex, or Antigravity.
  Check the actual launch schema and verify completion separately.

### Paths and assets

- `skill_path(name)` resolves a skill path. `skill_dir()` resolves the current
  skill's directory. `asset_path(path)` resolves a bundled skill asset relative to
  the source assets directory. Use `asset_path("schema.json")` for `assets/schema.json`.
- `read_asset(path, fallback="error")` emits a read instruction when the asset
  can ship. Set `fallback="embed"` to include the source text or
  `fallback="omit"` to skip optional material. `run_script(path, args=[])`
  emits instructions to run a bundled script with separate arguments.
- `instructions_path(scope="project")`, `rules_dir()`, `skills_dir()`,
  `memory_dir()`, `plugin_root()` and `plugin_manifest()` resolve registered
  locations. Unknown locations fail resolution. Plugin helpers require a plugin
  context. On Antigravity, `instructions_path()` points to the workspace's root
  `AGENTS.md`. The compiler's native rule-file layout is `.agents/rules/`.
- Use `plugin_root(scope="runtime")` and `skill_dir(scope="runtime")` for commands
  described in an installed plugin or skill. Claude Code uses its native
  substitutions. Codex and Antigravity emit a reference the workflow must
  resolve to the installed location before issuing a command.
  `plugin_manifest(scope="relative")` returns the manifest path within its package.
  The default scope continues to return compiler output locations.

### Questions, permissions and workflow

- `choose(question, options, recommended=none, multi=false)`,
  `ask_many(questions)` and `notify(message)` render host-appropriate questions
  and messages. Each entry in `questions` is a string or a mapping with
  `question` and optional `options` and `multi`.
- `confirm(question, action="", enforce=false)`,
  `require_approval(question, action="", enforce=false)` and
  `approve_plan(question="Approve this plan?", action="", enforce=false)`
  accept an action string or call block. They instruct the agent to proceed only
  after explicit human approval. Silence, refusal, cancellation or ambiguity
  stop the workflow.
- `readonly(enforce=false)` and `restrict_tools(tools, enforce=false)` emit
  advisory restrictions. These and the approval helpers reject `enforce=true`.
  Use supported native role metadata or host policy for mandatory enforcement.
  Check effective permissions at launch and stop if the role cannot honor them.
- `plan(goal="")` and `enter_plan_mode()` emit planning instructions.
  Task-list instructions come from `task_create(title, detail="")`,
  `task_start(task)`, `task_update(task, detail)`, `task_get(task)`,
  `task_list()`, `task_stop(task, reason="")`, `task_done(task)` and
  `task_blocked(task, reason)`.
- `checkpoint(path)`, `save_context(path)`, `restore_context(path)`,
  `summarize_context(focus="")` and `remember(detail, path="")` emit
  instructions for preserving and recovering context.

## Model profiles

Set a tier on the role and map it to native model identifiers in `weaft.yaml`.
Use identifiers that your chosen host and provider actually accept.

```yaml
# weaft.yaml
model_profiles:
  standard:
    claude-code: { model: sonnet }
    codex: { model: gpt-5, reasoning_effort: medium }
```

```yaml
# agents/reviewer.md frontmatter
name: reviewer
description: Inspect the final changes.
model_tier: standard
targets:
  codex: { model_reasoning_effort: high }
```

The tiers are `light`, `standard`, `advanced`, `flagship` and `inherit`.
Explicit tiers require a host mapping or compatible pin. `inherit` rejects
conflicting model pins. Opt in through `model_tier` or `reasoning_effort`.
Roles using legacy metadata alone retain their existing pins. Compile-time
resolution uses the native override, role metadata and project mapping, in that
order. Effort resolves independently and currently has native profile fields on
Claude Code and Codex. `model(role=none)`, `model_tier(role=none)` and
`reasoning_effort(role=none)` read the same resolved profile used for metadata.
Omit the role when calling them from that subagent's template.
`model(tier="advanced")` reads the current host's explicit project mapping for
instruction text. It requires a mapping, except for `inherit`, and cannot be
combined with a role. This lookup leaves the role's emitted pin and launcher
checks unchanged.

A delegation-time model or effort must agree with the emitted selection. Check
late requests against the installed pin, inherited constraints and launch schema
before spawning. If the selection cannot be verified or honored, stop. Flagship
launches require explicit user selection. Access through a chat picker supplies
no evidence of access through the agent launcher.

## Hook evidence

The Rust replay API `select_event` accepts `Error`, `Warn`, `Drop` or
`Replace(event)` for an unavailable event. A replacement must be eligible
itself and retains its own event identity. No portable route is installed.

Codex `after_file_change` is replay-only. The replay adapter accepts a Codex
`PostToolUse` event for `apply_patch` only after success is established.
It calls the handler once per distinct normalized, in-workspace Markdown
destination in first-seen order for that event. Moves use the final destination.
Deletions and edits outside the workspace are excluded. Ambiguous outcomes are
errors.

The test runner passes versioned JSON with `version`, `event`, `handler`,
`session_id`, `tool_use_id` and `path`. The handler can return
`{"version":1,"context":"..."}`. Replay combines context in order and reports
handler failures, invalid responses and timeouts.

Portable hook packaging requires pinned host evidence. Replay establishes the
adapter's behavior for fixtures. Normal installation, host-enforced timeouts and the remaining event
contracts still require verification.
Keep using verified native hook variants for production routes. Treat prompt
submission and answer receipt, or a stop attempt and session end, as distinct
events.

### Reproduce the hook checks

Run these from the repository root on Linux with a trusted checkout of
`mozg-pipelines-weaft` next to this repository. The commands execute its
scripts under your account. They use temporary directories and synthetic
notes, tasks and transcripts. They need Python 3.10+, Bash, Git, jq, awk
unzip and GNU coreutils. The checked Mozg revision was `4c2c86b`.

```sh
cargo build -p weaft-cli
cargo test -p weaft-targets --test portable_hooks
cargo run -p weaft-targets --example replay_knowledge -- ../mozg-pipelines-weaft/plugins/mz-knowledge
python3 scripts/replay-mozg-hooks.py --weaft target/debug/weaft --plugins ../mozg-pipelines-weaft/plugins
```

- The knowledge example copies the normalizer and its AWK helper, runs the
  local command and checks the changed bytes and combined context. Disposable
  stand-ins exercise nonzero exit and timeout handling.
- The Python check compiles the three native Claude plugins into directory,
  filtered and ZIP outputs. It verifies registrations, script bytes and
  executable modes, then supplies synthetic events to the installed scripts.
  It checks note normalization, prompt injection, answer journaling, recursive
  Stop, compaction and session-end capture with memory compression disabled.
- `render_after_file_change_routes` coalesces equivalent matcher aliases per
  handler in declaration order. Overlapping registrations for one handler
  with conflicting deadlines fail before replay.

The recorded fixture comes from Codex CLI 0.177.4 on Linux. A local fixture
server supplied scripted tool calls to an ephemeral CLI session. A temporary
recording hook captured the CLI's own events with the automation hook trust
override. Session identifiers and local paths were replaced. The successful
patch moved one file and added another. Its response listed the addition
first. A subsequent failed patch emitted only the pre-tool event.

`ReplayAdapter::replay_recorded` checks that version, a local target, a
successful response and a matching list of actions and paths. It preserves
patch order for dispatch. Use `replay` for synthetic outcomes. Neither check
establishes normal plugin trust, installation from compiler output or
equivalence on another CLI version.

A separate Linux check used Codex CLI 0.179.0 and a disposable profile.
Codex installed the compiler-built `mz-handoff` 0.84.0 plugin from a local
marketplace. Both native hooks started untrusted. After individual approval
through `/hooks`, a scripted turn received the synthetic open handoff in its
startup context and Stop consumed the session's pending marker. This checks
native hook installation and execution only. Codex transcript compaction
and generated file-change adapters remain unverified in that test.
