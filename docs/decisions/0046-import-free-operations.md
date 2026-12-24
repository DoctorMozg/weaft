---
status: "accepted"
date: 2026-12-24
deciders: drmozg
---

# Make portable operations available without an import

<!-- mz-gov:agdr start -->
agdr_id: agdr-0046
timestamp: 2026-12-24T00:55:00+04:00
agent: gov-artifact-writer
model: claude-opus-5-6
trigger: user-prompt
status: accepted
human_signoff: drmozg@2026-12-24T00:00:56Z
<!-- mz-gov:agdr end -->

## Context and Problem Statement

`ask` and `dispatch` work in a skill or subagent with no import. The other 57 public operations need `{% from "weaft/ops.j2" import … %}` in each file (ADR-0038) or a list in `template_imports` (ADR-0043). `ask` also needs an import in instructions and plugin Markdown, and `dispatch` needs one in instructions. Authors have to remember which operation belongs to which group.

How should every operation become available everywhere, without changing the output of projects that don't use them? Template syntax becomes a public contract with `v0.2.0-rc.1`, the first release, so this is best settled before it.

## Decision Drivers

- Every operation is called by its bare name, the way `ask` is today.
- In a file that defines a name, a built-in never replaces it, even by accident.
- A project that builds today keeps byte-identical output.
- The same call works in every rendered body and in the fragments it includes or imports.
- The mechanism stays small.

## Considered Options

- A. Bind every operation before each body
- B. Register operations as MiniJinja environment globals
- C. Read the template source first and bind the operations it calls
- D. A namespace, `ops.confirm()`
- E. Keep imports as they are, or shorten the opt-in with `names: all` or a line written by `weaft init`
- F. Render as today, and if a call finds nothing, bind the operations and render again
- G. Resolve each operation call where it is made

## Decision Outcome

Chosen option: G. When weaft loads a template, it changes each bare call to an operation, such as `confirm(…)`, into "call the author's `confirm` if it has a value here, otherwise the built-in one". No name is added to the template and each body is still rendered once. weaft already changes `{% include %}` tags the same way, in the same place.

```jinja
{{ confirm("Deploy?") }}                                    {# what the author writes #}
{{ __weaft_operation(confirm, "confirm")("Deploy?") }}      {# what MiniJinja runs #}
```

A call that finds a value today still gets that value. Only a call that fails today can reach the built-in. If a file defines the name itself, weaft leaves that file's calls to it alone.

1. **Scope.** The 57 names in `OPS_PUBLIC`, plus `ask` and `dispatch`, work without an import in every body weaft renders: skills, subagents, instructions, skill companions, and plugin and shared Markdown. The same goes for every fragment they include or import, at any depth. Raw files, frontmatter, `when:` conditions, commands and hooks aren't templates today and stay that way.
2. **What counts as a call.** An operation name followed by `(` inside a template tag, including `{% call confirm(…) %}`. Quoted text, comments, `{% raw %}` blocks, methods, filters, tests and macro definitions don't count. Using an operation without calling it, as in `{% set c = confirm %}`, still needs an import.
3. **Who wins.** Within one file a name is either the author's or weaft's, never both. If the file defines the name anywhere, as a macro, parameter, variable, loop variable or import, its calls to that name work, or fail, exactly as today. That includes a call placed before the definition, or a definition in a branch that doesn't run. In any other file, MiniJinja looks the name up first, so a fragment still gets a `confirm` defined by the body that includes it, and only then the built-in. The built-in is never used for a name that `template_imports` takes from a project fragment.
4. **Nothing else can see the operations.** `{% if model is defined %}` and `{{ model | default("x") }}` give the same result as today, even in a body that calls operations. A mistaken `{{ model }}` stays an error.
5. **`ask` and `dispatch`** stay bound from the start wherever they are today. `ask` also accepts `fallback`, which today needs the `weaft/ops.j2` version. Without `fallback` its text doesn't change.
6. **Existing imports stay valid.** Explicit imports and `template_imports` entries for `weaft/ops.j2` keep working with the same output.
7. **Errors.** `skill_dir()` outside a skill names the operation and says it needs a skill. Other operations keep their messages, and line numbers don't move.
8. **WLT007.** The rule that suggests portable operations keeps its two triggers: an explicit import of `weaft/ops.j2` in the body, and a `template_imports` entry for it. A third is added: the body's own source has a bare call to one of the 57 operations. It doesn't count if the body defines that name under rule 3, or `template_imports` takes it from a project fragment. Calls in fragments, `ask` and `dispatch` don't count. The rule checks the same files as today, and its suggested fix shows the bare call. WLC006 and WLC007 don't change.

This amends the "opt in through explicit imports" sentence of ADR-0038, the binding and WLT007 rules of ADR-0043, and the places ADR-0025, ADR-0033 and RFC-0002 say `ask` and `dispatch` are available. The rest of each stands.

### Consequences

- Good, because one rule covers every operation, and moving text between a skill and an instruction no longer breaks it.
- Good, because an operation added later can't change a body that builds without it.
- Good, because a mistake in weaft's reading of a tag most likely leaves a call unresolved, which fails the build as today. Text outside tags is never touched.
- Bad, because weaft has to recognise calls in template source. It reuses the scanner that already handles `{% include %}`, which needs tests for each form in rule 2.
- Bad, because every body now loads the built-in operations. In the prototype three small examples took almost twice as long to build (3 to 8 ms before, 6 to 13 ms after). The largest project, which already loads them everywhere, took about 8% longer (0.94 to 1.02 s before, 1.03 to 1.11 s after).
- Bad, because a clash between two files can still be hidden. Both of these fail today and would get the built-in: a body defines `confirm` after importing a macro that calls it, and a body imports a `confirm` that doesn't exist, then includes a fragment that calls it.
- Bad, because a file can't use its own `confirm` in one place and the built-in in another without an explicit import.
- Bad, because templates that inspect weaft's own internals can change: `{{ ask.arguments }}` gains `fallback`, and the new helper functions exist under reserved names starting with `__weaft_`. These are the only known exceptions to unchanged output.
- Neutral, because bare `ask` in plugin Markdown stops being an error. Its special message goes, and the four tests that expect the failure change.

**Reversibility.** Easy to undo until `v0.2.0-rc.1` is published. After that it is one-way in practice, because authors will rely on bare calls. What they can rely on is rules 1 to 6; how weaft does it can change. Withdrawing bare names takes a major version and a migration guide, as ADR-0038 and RFC-0002 already require. Adding them after rc.1 would also be compatible, so if the work isn't finished and checked in time, rc.1 ships without it.

**Going back.** To move to a weaft without bare names, first add explicit imports to each body and fragment that calls the built-in operations, on the current version. Leave out names a fragment gets from the body that includes it. Rebuild every host and parameter set and compare the output, because an import also makes the name visible to tests such as `is defined`. Then switch versions and do the same rebuild again, which finds any import that was missed. For `ask` with `fallback`, import `ask` from `weaft/ops.j2`.

### Confirmation

Observed with a prototype of about 145 lines on `f4e9ad9`:

- Output and build messages matched the current binary for the four example projects and the Mozg pipelines port (1,279 files, three hosts).
- With its 13-name `weaft/ops.j2` declaration deleted, the port still built the same 1,279 files.
- Of 1,914 tests, 1,910 passed. The other four expect bare `ask` to fail in plugin Markdown.
- Calls worked in a body, an instruction, a fragment's macro, a fragment included inside a macro, a computed include and a `{% call %}` block.
- A call before its definition, a definition in a branch that doesn't run, an omitted macro parameter and an import of a missing name all failed as they do today. A warning from a dispatched role was reported once.

Not in the prototype, to be built and tested: `ask` with `fallback`, the clearer `skill_dir()` error and the WLT007 trigger.

To check during implementation:

- Each of the 59 names, one per test body, gives the same output or error as the same body with an explicit import, in every rendered kind.
- Golden output from the pre-change binary matches for all examples and fixtures, and for a body that uses operation names in quotes, comments, raw blocks, filters, tests, `is defined`, `default` and `select("undefined")`.
- Each kind of definition in rule 3 keeps its file's calls as they are today, including the failing cases above. The two cross-file cases under Consequences are pinned as described.
- A declared fragment that calls another entry's helper never gets the built-in.
- The Mozg port without its declaration builds the same files with the final version. The four examples already import what they call, so they don't exercise this.
- A declared fragment that calls an operation works, whether or not `template_imports` lists it from `weaft/ops.j2`.
- `build`, `preview`, `lint` and `tokens` agree on a project without imports.
- Current WLT007 tests pass unchanged. A bare call turns the rule on; a project's own helper of the same name doesn't.
- Docs updated: portable operations guide, operation pages, template context, plugin packages, `weaft.yaml` reference, WLT006 and WLT007 pages, the example project and the contributor notes. They say that removing a `weaft/ops.j2` declaration also narrows WLT007 to bodies that call operations.

## Pros and Cons of the Options

### A. Bind every operation before each body

- Good, because it is the simplest to build and explain.
- Bad, because it changes projects that use no operations: `{% if model is defined %}` turns true, and `{{ model | default("x") }}` prints the macro.
- Neutral, because `ops.j2` runs in every render. Two small examples took about twice as long (4 to 7 ms, 6 to 15 ms); the other projects showed no clear change.

### B. Environment globals

- Good, because globals rank below everything else.
- Bad, because it changes `is defined` and `default` as A does.
- Bad, because MiniJinja can't expose another template's macros as globals, so each operation needs a native wrapper that forwards `{% call %}` blocks. This was read from the source, not tried.

### C. Read the source first

- Good, because bodies that call no operation are untouched, and nothing is rendered twice.
- Bad, because a called name is bound for the whole render, so other uses of it can change output that builds today. Exceptions for `is` and `default` don't cover filters such as `select("undefined")`.
- Bad, because weaft would have to follow includes, scopes and definitions itself, and would miss computed includes. MiniJinja's own analysis of undeclared names doesn't follow includes either.

### D. Namespace

- Good, because only one new name can clash, a forgotten `model` stays an error, nothing in the source is changed, and the call shows where the operation comes from.
- Bad, because it isn't a bare call. That is the only reason it loses: it misses the first driver, and `ask` and `dispatch` would differ from the rest. ADR-0043 turned it down for the same reason.

### E. Imports as today, or a shorter opt-in

- Good, because nothing changes for projects that don't opt in, and dependencies stay visible.
- Bad, because two operations work without an import in most bodies and 57 don't. A shorter opt-in helps new projects made with `weaft init`, but any other project's first bare call still fails until someone adds the line.

### F. Render again after a failed call

- Good, because output that exists today can't change, and weaft reads no template source.
- Bad, because a prototype failed in review. Operations didn't reach a fragment included inside a macro, a broken import silently got the built-in, and a role's warning could be lost because the first pass had already recorded the role.
- Bad, because it depends on the text of a MiniJinja error. MiniJinja has no hook for unknown functions, and adding one would mean waiting for a release or keeping a fork.

### G. Resolve at the call

- Good, because MiniJinja's own lookup decides who wins, in every scope and include, and nothing is rendered twice.
- Good, because only calls are affected, so other uses of a name can't change.
- Good, because a file's own names are left alone even when they have no value yet.
- Bad, because it changes template source before MiniJinja sees it, and every body pays for loading the operations.

## More Information

- Amends: [ADR-0038](0038-portable-operations.md), [ADR-0043](0043-project-template-imports.md)
- Also amends where `ask` or `dispatch` is available in [ADR-0025](0025-plugin-level-files.md), [ADR-0033](0033-codex-subagent-packaging.md) and [RFC-0002](../rfcs/0002-generalized-ask-gates.md)
- [SGO-211](https://linear.app/sgonai/issue/SGO-211)

## Provenance / Links

- **Commit**: f4e9ad9
- **Branch**: SGO-211-import-free-operations
- **PR**: [#61](https://github.com/DoctorMozg/weaft/pull/61)
- **Decision recorded**: 2026-12-24T00:00:56Z
- **Human sign-off**: drmozg@2026-12-24T00:00:56Z
