# Portable operations

Import helpers from `weaft/ops.j2` in a skill, subagent or instruction template.
weaft checks the selected host profile and project inventory at build time and
renders instructions for the agent to follow. The host makes runtime decisions
about installed tools, permissions and model access. Existing `ask` and
`host.supports` remain available.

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
  checkout. Other providers, inherited context and worktree isolation fail.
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
  context.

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
