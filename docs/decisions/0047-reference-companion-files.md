---
status: "accepted"
date: 2026-12-24
deciders: drmozg
---

# Reference companion files where they ship, copy them in elsewhere

<!-- mz-gov:agdr start -->
agdr_id: agdr-0047
timestamp: 2026-12-24T01:23:06Z
agent: gov-artifact-writer
model: claude-opus-5-6
trigger: user-prompt
status: accepted
human_signoff: drmozg@2026-12-24T01:51:32Z
<!-- mz-gov:agdr end -->

## Context and Problem Statement

A large skill is often split into files such as `phases/research.md`. weaft gives authors two ways to use them, and neither works on every host:

- `{% include "phases/research.md" %}` copies the text into the skill on every host, so the agent loads all of it even where it could open the file when needed.
- Writing "Read `phases/research.md`" keeps the skill small. The file ships next to the skill as a companion (ADR-0021) on Claude Code, Codex, Antigravity and Pi. On Cursor, OpenCode and AGENTS.md it doesn't ship, so the instruction points at nothing. The build only warns that a companion was skipped (WLC015).

Putting both behind `{% if host.supports_assets %}` fails too: a literal include keeps the file from shipping on every host, including those where the skill says to read it.

How can one line refer to the file where the host has it and copy its text in everywhere else? RFD-0004 asked this in June 2026, before weaft shipped companions, and was never settled.

## Decision Drivers

- Existing projects keep byte-identical output, and `{% include %}` doesn't change.
- The line never points the agent at a file that isn't there.
- Copying doesn't change what a companion says, compared with shipping it.
- weaft claims only the host support it has evidence for.
- Little new machinery, because template syntax becomes a public contract with `v0.2.0-rc.1`.

## Considered Options

- A. A new operation, `read_companion(path)`
- B. Extend `read_asset` to companion files
- C. Change `{% include %}`, or add `{% include … lazy %}` or `{% part %}` (RFD-0004 B, B′ and its pre-render variant D)
- D. A project macro that prints "Read …" or includes a computed path, which works today
- E. A `phases:` list in `weaft.yaml` (RFD-0004 E)
- F. Keep things as they are

## Decision Outcome

Chosen option: A. It leaves `{% include %}` and `read_asset` as they are, and is an ordinary function call, so no new syntax or manifest field is needed.

The closest rival is the macro (D). It does most of the job today with no compiler work, where A needs a fair amount. A is still worth it because the macro warns on every build, reports copied files as skipped, can't use files with a `when:` header, and has to be written correctly in every project. If those costs seem small, D plus a page in the guide is a reasonable choice.

```jinja
## Research
{{ read_companion("phases/research.md") }}
```

For the public targets that means today:

| Scope | Refers to the file | Copies the text in | Skill isn't built, so the call never runs |
| --- | --- | --- | --- |
| Project | Claude Code, Codex, Antigravity, Pi | Cursor, OpenCode, AGENTS.md | none |
| Plugin collection | Claude Code, Codex | Cursor, OpenCode, AGENTS.md | Antigravity, Pi |

A reference reads ``Read `phases/research.md` in this skill's directory.``

1. **When it refers and when it copies.** It refers to the file exactly where weaft ships that skill's companions (ADR-0021, rule 5), and copies the text in on every other host that builds the skill. A project can't change it, and no capability field is added. This rule is the contract; the table shows where it leads today.
2. **Path.** The path is relative to the skill's directory, also when the call is in a companion or in a fragment the skill uses. The path can be computed, for example in a loop. For a file with `##host` variants, use the plain name; weaft picks the host's variant.
3. **Copied text.** weaft renders it the way it renders a companion file, in the skill's context, with the same host and parameters, and drops the trailing newline. The text differs from the file only where the companion itself depends on this choice: through a nested `read_companion` call or `supports("read_companion")`. As in a shipped companion, variables the skill sets with `{% set %}` aren't visible. Headings aren't shifted, so a call belongs on its own line.
4. **Nested calls.** A companion can call `read_companion` too. A shipped companion then contains a reference and copied text contains the nested text. If companions refer to each other in a loop, copying is an error that names the chain. Hosts that refer to files allow the loop.
5. **Errors.** The build fails, on every host that renders the call, when:
   - the file doesn't exist, isn't Markdown or has no variant for the host;
   - its `when:` condition is false there; put the call behind the same condition;
   - the same file is the target of a literal `{% include %}`, because such files don't ship;
   - the call isn't in a directory skill, its companions or a fragment they use.
6. **Warnings and counts.**
   - WLC015 leaves out companions that a `read_companion` call copied.
   - WLT002 reads source and can't follow a computed path. If a skill, its companions or their fragments call `read_companion`, the parameters in all of that skill's Markdown companions count as used.
   - The soft token budget and `weaft tokens` count copied text as part of the skill, wherever they count that skill today. They don't count OpenCode plugin skills today, and this ADR doesn't change that. A file the skill refers to isn't counted, as for every companion since ADR-0021.
   - Copying gives no warning (WLT006), because it is the documented result and not a fallback.
   - A copied companion that renders to nothing warns (WLT003), as a shipped one does.
   - Lint findings and source maps for copied text point at the skill, as they do for `{% include %}`. OpenCode plugin skills have no source map entry today, and that doesn't change. When source files are linted, WLG005 can still call a file under `references/` unreferenced if its path is computed.
   - WLT007 treats the call like any other operation (ADR-0046).
7. **`supports("read_companion")`** is true when a call in this skill would refer to the file, and false otherwise. In a directory skill, false means the call copies, so authors don't need to guard it. Anywhere else the answer is also false, and the call is an error (rule 5). In `weaft targets --operations`, the main table describes a directory skill in a project, and the subagent table shows the operation as unsupported.
8. **What authors can rely on.** Rules 1 to 5 and 7, and from rule 6 that copied text counts and a referred file doesn't. The wording of the reference can change, and an error can later become allowed. weaft can also start or stop shipping companions on a host, which switches that host between referring and copying. That gets a changelog entry, and in plugin packages follows ADR-0013, rule 12. A switch to copying can make a loop fail or put a skill over its token budget, and the entry says so.

**Evidence that hosts read these files.** Read on 2026-12-24; no host was run.

| Host | What its documentation says |
| --- | --- |
| Claude Code | Supporting files are "loaded when needed"; refer to them from `SKILL.md`. How a relative path is resolved isn't stated. |
| Pi | "Use relative paths from the skill directory when referring to bundled files." |
| Codex | A skill may have `references/`, loaded by progressive disclosure. How a relative path is resolved isn't stated. |
| Antigravity | `references/` are "loaded on demand". How a relative path is resolved isn't stated. One read returns at most 800 lines or 45 KiB. |

Only Pi states how the path is resolved, which is why the reference names the skill's directory. On the other three it is an assumption, the same one existing skills make when they say "Read `phases/x.md`". The operation isn't released until it has passed a trial on each of them (see Confirmation).

**OpenCode and Cursor.** This ADR doesn't change which hosts carry companions. OpenCode documents reading files next to a skill, but turning that on also starts shipping assets and companions for every existing OpenCode project, so it needs its own change and a check in the real tool. Shipping only the companions a call reaches would avoid that, but adds a second shipping rule and doesn't help OpenCode plugins. Until then `read_companion` copies there, which is correct but larger than necessary. Cursor skills are emitted as single rule files, with no directory to put a companion in.

**RFD-0004.** This decision closes it. Its answers: the table above (question 1); a plain sentence with a relative path (2); companions already use the skill's budget and host (3); files the skill refers to aren't counted, and counting them later would be a breaking change to the metric (4); no inline bodies (5); no warning for copying, because it is the documented result (6); removal follows ADR-0046's rule for operations (7); a skill benefits when a host gains support, with no edit (8). The unsigned December note in RFD-0004 kept `{% include %}` as it is and added no capability field. Both still hold, so signing this ADR replaces signing that note.

### Consequences

- Good, because one line works on every host that builds the skill, and a wrong path in it is a build error on every host.
- Good, because the rule that ships companions also decides when to refer to them, so the two can't disagree.
- Good, because existing skills don't change until an author uses the operation. As in ADR-0046, the one exception is a template that inspects weaft's own exports, such as `ops.read_companion is defined`.
- Bad, because an agent can skip reading a file. Instructions that must always apply belong in the skill itself or in an `{% include %}`.
- Bad, because only calls are protected. A copied companion that says "run `scripts/check.sh`", or links to a neighbour in plain Markdown, still points at a file that isn't there.
- Bad, because copied text can make a file too big. On Cursor it can push a skill over the 6,000-token budget, which fails a strict lint. AGENTS.md has no budget in weaft, so phases from every skill add up there without a warning, and Codex reads only the first 32 KiB of that file by default.
- Bad, because hosts that copy now render companions they skip today, so an error in one can fail the build. This happens only for files passed to `read_companion`.
- Bad, because a loop, or a `when:` that is false on one host, shows up only when that host is built. Calling it twice for one file copies the text twice.
- Bad, because authors have three similar tools: `{% include %}` always copies, `read_companion` refers where it can, and `read_asset` is for the shared `assets/` folder. The guide needs a short table.

**Reversibility.** Easy to undo until the first release that contains the operation. After that it is one-way in practice, like every operation: removing or redefining it takes a major version and a migration guide (ADR-0038, ADR-0046). Adding it after `v0.2.0-rc.1` would also be compatible, so if the checks below aren't finished in time, rc.1 ships without it. Signing this ADR settles RFD-0004, which rc.1 needs (ADR-0020), and it stays settled if the operation ships later.

**Going back.** An author replaces each call by hand on the current version, rebuilds every host and compares, then switches versions and does the same again:

- With a literal `{% include %}` the text is copied everywhere and the file stops shipping, so the skill grows on the four hosts that refer to it. The file now sees the skill's variables, can't have a `when:`, and files that include each other in a loop fail. All calls for one file have to change together (rule 5), and a computed path has to be written out.
- With the macro from option D both behaviours stay, along with its warnings.
- With a plain "Read …" line nothing changes on hosts that ship the file, and the pointer is dead on the rest.

### Confirmation

Observed with a prototype of about 120 lines on `c85fe9e`:

- A test skill built for five hosts. Claude Code and Codex got references and files; Cursor, OpenCode and AGENTS.md got the text. Computed paths and nested calls worked on both sides, and the skill's `{% set %}` variable didn't leak into the copied text.
- A loop, a false `when:` and a file that was also included each failed with a message naming the file.
- Output and diagnostics matched the current binary for the four example projects and the Mozg pipelines port (1,279 files). None of them uses the operation, so this shows only that existing output is unchanged.
- Of 1,931 tests, 1,929 passed. The other two check the exact list of operations.

Not in the prototype, to be built:

- `weaft lint` and `weaft tokens` render skills on their own paths and failed on the test skill. Every path that renders a skill or a companion needs its companion list, including the package checks in `tokens` and Rust callers of `render_scoped`.
- One shared rule for whether companions ship. The unused-parameter check has its own copy today.
- One shared function for rendering a companion. The prototype copied through the skill's environment, while shipped files get a new one.
- Rules 6 and 7.

To check during implementation:

- On every host and scope that copies, the copied text matches the same companion rendered for shipping. The copied side is taken from the emitted skill, and the host keeps its real settings. Companions with nested calls or `supports("read_companion")` have their own expected output.
- `build`, `preview`, `lint` and `tokens` agree on a skill that uses the operation, in project and plugin scope. For an OpenCode plugin skill, `build`, `preview` and `lint` report a bad call and `tokens` still leaves the skill out.
- Every error in rule 5 has a test, including a call from a flat skill, a subagent, an instruction and plugin Markdown.
- Rules 6 and 7 have tests on a host that refers and one that copies, and `##host` variants work on both.
- Golden output from the pre-change binary still matches for all examples and fixtures.
- Before the first release that contains the operation, an installed skill is tried on Claude Code, Codex and Antigravity, in a project and, for the first two, as a plugin. The agent starts in the project root, and has to report a word that appears only at the end of a companion, once for a call in `SKILL.md` and once for a call in a companion. The project root holds a decoy file at the same relative path, so a wrong lookup shows. On Antigravity one companion is longer than a single read. Host versions and results are recorded. If a host fails or can't be tried, the operation doesn't ship until it passes or this ADR is amended.
- Docs updated: operation pages and their counts, template context, companion guide, capability matrix, WLC015, WLT002 and WLT007 pages, target pages and the Rust callers section. The release checklist, ADR-0011, ADR-0020 and Design 0001 stop listing RFD-0004 as open. The template context page wrongly says an included file also ships as a companion; that is corrected.

**Host trial, recorded 2026-12-24.** Skills built from `d114120`, one run each, started in a project root with decoy files at the same relative paths. Every run returned all three words: one from a call in `SKILL.md`, one from a nested call and one from the last line of a 1,104-line, 73,750-byte companion. No run returned a decoy.

| Host | Model | Project | Plugin |
| --- | --- | --- | --- |
| Claude Code 2.1.352 | `claude-sonnet-5-5` | pass | pass, loaded with `--plugin-dir` |
| Codex 0.179.0 | `gpt-6.2-sol` | pass | pass, installed from a local marketplace |
| Antigravity CLI 1.6.1 | CLI default | pass | not built |

Antigravity needed more than one read for the long companion and went back for the rest without being told to. The Claude Code plugin wasn't installed through a marketplace.

## Pros and Cons of the Options

### A. `read_companion(path)`

- Good, because every path is checked, and `when:`, variants and nested files follow the rules companions already have.
- Good, because it adds no syntax and no capability field.
- Bad, because it is one more public name and more compiler work than the prototype shows: `lint`, `tokens` and two warnings change too.
- Neutral on the name. It matches `read_asset` and the word the docs use for these files. `read_file` is already the name of a host tool in `tool("read_file")`, `read_phase` is too narrow for `references/`, and `reference` doesn't say that the text may be copied.

### B. Extend `read_asset`

- Good, because there is no new name, and a selector such as `read_asset(path, from="skill")` would keep existing calls unchanged.
- Bad, because `read_asset` copies files unrendered and fails by default where they don't ship. Companions need the opposite on both, so one name would follow two sets of rules.

### C. Change `{% include %}`, or add a tag

- Good, because authors already know `{% include %}`.
- Bad, because changing its meaning would change the output of every skill that uses it, and break files that rely on the skill's variables.
- Bad, because MiniJinja has no custom tags. `lazy` or `{% part %}` would mean rewriting template source for something a function call already does.

### D. A project macro

```jinja
{% macro phase(p) -%}
{%- if host.supports_assets -%}
{%- set _ %}{% include p %}{% endset -%}
Read `{{ p }}` in this skill's directory.
{%- else %}{% include p %}{% endif -%}
{%- endmacro %}
```

- Good, because it works today. In test builds the file shipped on Claude Code and Codex and was copied elsewhere, and the skill's `{% set %}` variables stayed hidden. The discarded include makes a mistyped path fail on hosts that refer; a simpler macro without it let the path through.
- Bad, because every build warns: WLT004 for the computed include, and WLC015 for files that were in fact copied.
- Bad, because a file with a `when:` header can't be used, and `host.supports_assets` isn't weaft's full rule for shipping, so a flat skill would get a dead pointer.
- Bad, because each project has to write and maintain it. weaft could ship the macro itself, but it would still need the compiler changes in A to fix the warnings and `when:`.
- Neutral, because weaft could make this pattern official by shipping literal include targets when they sit in an `{% else %}` (RFD-0004 C). That would reverse ADR-0021, rule 2, and change existing output.

### E. A `phases:` list in `weaft.yaml`

- Good, because weaft would know the files without reading templates.
- Bad, because the list would live in one file and the place where each phase belongs in another, and a phase couldn't depend on template logic.

### F. Keep things as they are

- Good, because it costs nothing, and the operation can be added in any later release.
- Bad, because authors must choose between large skills everywhere, dead pointers on three hosts, or the macro.

## More Information

- Amends [ADR-0021](0021-skill-companion-package-files.md), rule 5 (the WLC015 count), and [ADR-0022](0022-render-markdown-companions.md), rules 2 and 11 (a companion can now render on a host where it doesn't ship, and WLT002). ADR-0021's rule that literal include targets don't ship stands.
- Extends the operations of [ADR-0038](0038-portable-operations.md). [ADR-0046](0046-import-free-operations.md) applies: the operation needs no import, and a project's own `read_companion` wins.
- [ADR-0007](0007-skill-directory-layout.md), rules 8 and 14, stand: copied text counts in the budget, and backends still receive one rendered body.
- Closes [RFD-0004](../rfcs/0004-conditional-phase-file-inclusion.md).
- Sources: [Claude Code](https://code.claude.com/docs/en/skills), [Codex](https://developers.openai.com/codex/skills), [Antigravity](https://antigravity.google/docs/skills), [Pi](https://github.com/badlogic/pi-mono/blob/main/packages/coding-agent/docs/skills.md), [OpenCode](https://opencode.ai/docs/skills/), [Agent Skills specification](https://agentskills.io/specification).
- [SGO-212](https://linear.app/sgonai/issue/SGO-212)

## Provenance / Links

- **Commit**: c85fe9e
- **Branch**: SGO-212-reference-phase-files
- **PR**: [#62](https://github.com/DoctorMozg/weaft/pull/62)
- **Decision recorded**: 2026-12-24T01:51:32Z
- **Human sign-off**: drmozg@2026-12-24T01:51:32Z
