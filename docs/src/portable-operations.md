# Portable operations

Call portable operations by name in a skill, subagent or instruction template.
No import is needed: `confirm("Deploy?")` works as written
([ADR-0046](https://github.com/DoctorMozg/weaft/blob/master/docs/decisions/0046-import-free-operations.md)). At build time, weaft
checks the selected host profile and project inventory and renders instructions
for the agent. The host makes runtime decisions about installed tools,
permissions and model access. `host.supports` remains available. Use
[`template_imports`](#project-wide-imports) for project wrappers kept in
`fragments/`.

## Migrate a vendor switch

For a skill targeting Claude Code and OpenCode, replace the literal names in
this template:

```jinja
Use `{{ "Read" if host.id == "claude-code" else "read" }}` to inspect the file.
```

Use the canonical tool name and make the missing-tool behavior explicit:

```jinja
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
for some literal switches in templates that call operations. [WLT006](rules/wlt006.md)
identifies the source and host when an explicit fallback is used.

```sh
weaft preview --target codex --manifest-path examples/portable-operations
weaft lint --manifest-path examples/portable-operations
weaft build --manifest-path examples/portable-operations --out /tmp/weaft-triage
```

The [triage example](https://github.com/DoctorMozg/weaft/blob/master/examples/portable-operations/README.md) shows
approval followed by advisory delegation and an optional project-authored T3
route.

## Calling operations

Write the operation's name and a `(`. weaft calls your definition of that name
if you have one, and the built-in operation otherwise.

```jinja
{% macro notify(text) %}NOTE: {{ text }}{% endmacro %}
{{ notify("deploy started") }}
{{ confirm("Deploy?") }}
```

The first call runs the macro above, because this file defines `notify`. The
second runs the built-in `confirm`. All 60 operations in the
[operation reference](#operation-reference) work this way, `ask` and `dispatch`
included.

- **What counts as a call.** An operation name followed by `(` inside a
  template tag, including `{% call confirm("Deploy?") %}`. Quoted text, comments,
  `{% raw %}` blocks, methods, filters, tests and macro definitions don't count.
  Using a name without calling it, as in `{% set c = confirm %}`, still needs
  `{% from "weaft/ops.j2" import confirm %}`. Without it, `c("Go?")` fails with
  `value of type undefined is not callable`.
- **Where it works.** Skills, subagents, instructions, skill companions, plugin
  and shared Markdown, and every fragment they include or import, at any depth.
  Raw files, frontmatter, `when:` conditions, commands and hooks aren't
  templates, so it doesn't apply there.
- **Who wins.** A file that defines a name anywhere, as a macro, parameter,
  variable, loop variable or import, keeps its own for all its calls to that
  name. That includes a call placed before the definition, which fails as it
  always did. Any other file finds the author's value first, so a fragment
  still gets a `notify` defined by the body that includes it, and only then the
  built-in. A name that `template_imports` takes from a project fragment never
  falls back to the built-in.
- **Nothing else changes.** `{% if model is defined %}` and
  `{{ model | default("x") }}` give the same result as before, and a mistaken
  `{{ model }}` is still an error.
- **`ask` and `skill_dir`.** `ask` accepts `fallback` everywhere. `skill_dir()`
  outside a skill fails with `skill_dir() needs a skill`.

Two clashes between files can stay hidden, because both would fail without bare
names and now get the built-in instead:

- A body imports a macro from a fragment, and the macro calls `notify`.
  The body defines its own `notify` after the import. The macro still
  gets the built-in `notify`.
- The body imports `notify` from a fragment that doesn't define it, then
  includes a second fragment that calls `notify`. That fragment gets the built-in.

If an operation renders its stock text where you expected your own, look for
one of these.

## Project-wide imports

Declare project helpers once in the root `weaft.yaml`. Rendered templates can
then call them by their bare names
([ADR-0043](https://github.com/DoctorMozg/weaft/blob/master/docs/decisions/0043-project-template-imports.md)). The built-in
operations need no declaration. A `weaft/ops.j2` entry still works. Removing it
narrows [WLT007](#lint-scope). It changes output only where a template uses an
operation's name without calling it, as in `{% if model is defined %}`.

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
skips rendering for the affected units. WLT007 skips model leaves guarded by
parameters.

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

Declared modules can call any built-in operation, `ask` and `dispatch`
included, wherever they render.

### Names and paths

`load_project` checks every entry before anything renders. A failure reads
``template_imports[<entry>]: <message>`` with code `weaft::project::template_imports`.

- `names` must be a non-empty list of identifiers. The compiler rejects private names
  starting with `_`, `ask` and `dispatch`,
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
- [WLT007](rules/wlt007.md) checks a body that calls one of the 58 public
  operations by name, imports `weaft/ops.j2`, or sits in a project whose
  `template_imports` declares `weaft/ops.j2`. The declaration covers every
  artifact of the project and its plugins. Removing it narrows the rule to
  bodies that call operations. A call that the body defines itself or that
  `template_imports` takes from a project fragment doesn't count. Calls in
  fragments, `ask` and `dispatch` don't count. Declaring only project fragments
  leaves the scope unchanged.
- [WLT006](rules/wlt006.md) fallback warnings still appear at render time.
  WLC006 and WLC007 still inspect direct question usage in each body.

### Compiler version and rollback

Pin a weaft release that supports `template_imports` and bare operation calls
in CI, in the `DoctorMozg/weaft` Action and on every machine that builds.
A compiler without `template_imports` ignores the unknown key. A compiler
without bare calls fails every one a render reaches with
`unknown function: confirm is unknown`.

To roll back `template_imports`:

1. Restore the explicit `{% from … import … %}` lines in every template that
   uses a declared name.
2. Check shared fragments and conditional branches too. A call that only runs
   under one parameter value or host is easy to miss.
3. Remove `template_imports` from `weaft.yaml`.
4. Rebuild every host and parameter profile you publish and compare the output.

To go back from bare operation names to a compiler without them:

1. On the current version, add `{% from "weaft/ops.j2" import … %}` to each body
   and fragment that calls a built-in operation. Skip names a fragment gets
   from the body that includes it.
2. Rebuild every host and parameter profile and compare the output. An import
   also makes the name visible to tests such as `is defined`, so a body that
   tests an operation name can change.
3. Switch versions and rebuild again. A missed import shows up as
   `unknown function`.
4. For `ask` with `fallback`, import `ask` from `weaft/ops.j2`.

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

The [operation reference](./operations/index.md) lists every operation with its parameters,
rendered output, host support and failures.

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
