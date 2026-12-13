# Lint rules

The registry lists permanent rule IDs for `weaft` and `weaft-lint`. `Escalates` applies to `--strict` in the owning command. Embedded checks start at warning level in `weaft lint` and do not escalate under compiler strict mode.

`WLS` covers schema checks, `WLH` covers hooks, and `WLG` covers the opt-in `authoring` profile. The `portable` profile uses the `WLA` category.

Regenerate this page with `WEAFT_LINT_BLESS=1 cargo test -p weaft-lint rules_reference`.

| ID | Name | Owner | Category | Configurable | Escalates | Status |
| --- | --- | --- | --- | --- | --- | --- |
| `WLB001` | token-budget | `weaft` | `WLB` | true | true | live |
| `WLB002` | token-budget-near | `weaft` | `WLB` | true | false | live |
| `WLB003` | hard-bytes | `weaft` | `WLB` | false | false | live |
| `WLB004` | codex-chain-size | `weaft-lint` | `WLB` | true | true | live |
| `WLB005` | host-token-budget | `weaft-lint` | `WLB` | true | true | live |
| `WLC001` | dropped | `weaft` | `WLC` | true | false | live |
| `WLC002` | empty-intersection | `weaft` | `WLC` | true | false | live |
| `WLC003` | field-not-represented | `weaft` | `WLC` | true | false | live |
| `WLC004` | field-partly-represented | `weaft` | `WLC` | true | false | live |
| `WLC005` | field-unknown | `weaft` | `WLC` | true | false | live |
| `WLC006` | ask-user-unsupported | `weaft` | `WLC` | true | false | live |
| `WLC007` | ask-user-in-subagent | `weaft` | `WLC` | true | false | live |
| `WLC008` | key-ignored-by-host | `weaft-lint` | `WLC` | true | true | live |
| `WLC009` | key-rejected-by-host | `weaft-lint` | `WLC` | true | true | live |
| `WLC010` | plugin-agent-key-ignored | `weaft-lint` | `WLC` | true | false | live |
| `WLC011` | deprecated-host-key | `weaft-lint` | `WLC` | true | false | live |
| `WLC012` | unknown-or-stripped-tool | `weaft-lint` | `WLC` | true | false | live |
| `WLC013` | ungranted-tool-reference | `weaft-lint` | `WLC` | true | false | live |
| `WLC014` | unscoped-bash-grant | `weaft-lint` | `WLC` | true | false | live |
| `WLS001` | required-field | `weaft` | `WLS` | false | false | live |
| `WLS002` | invalid-name | `weaft` | `WLS` | false | false | live |
| `WLS003` | missing-skill-md | `weaft` | `WLS` | false | false | live |
| `WLS004` | yaml-parse | `weaft-lint` | `WLS` | true | true | live |
| `WLS005` | codex-config-invalid | `weaft-lint` | `WLS` | true | true | live |
| `WLS006` | required-frontmatter | `weaft-lint` | `WLS` | true | true | live |
| `WLS007` | agent-name-format | `weaft-lint` | `WLS` | true | true | live |
| `WLS008` | invalid-enum-value | `weaft-lint` | `WLS` | true | true | live |
| `WLS009` | description-listing-cap | `weaft-lint` | `WLS` | true | true | live |
| `WLS010` | duplicate-yaml-key | `weaft-lint` | `WLS` | true | false | live |
| `WLS011` | invalid-field-type | `weaft-lint` | `WLS` | true | false | live |
| `WLS012` | agent-name-filename-mismatch | `weaft-lint` | `WLS` | true | false | live |
| `WLS014` | unclosed-code-fence | `weaft-lint` | `WLS` | true | false | live |
| `WLX001` | duplicate-name | `weaft` | `WLX` | false | false | live |
| `WLX002` | duplicate-skill | `weaft` | `WLX` | false | true | live |
| `WLX003` | same-name-subagent | `weaft-lint` | `WLX` | true | true | live |
| `WLX004` | instruction-shadowed | `weaft-lint` | `WLX` | true | true | live |
| `WLX005` | codex-doc-unreadable | `weaft-lint` | `WLX` | true | true | live |
| `WLX006` | broken-artifact-path | `weaft-lint` | `WLX` | true | false | live |
| `WLX007` | unknown-dispatched-agent | `weaft-lint` | `WLX` | true | false | live |
| `WLT001` | render | `weaft` | `WLT` | false | false | live |
| `WLT002` | unused-parameter | `weaft` | `WLT` | true | false | live |
| `WLF001` | lint-config | `weaft` | `WLF` | false | false | live |
| `WLF002` | invalid-target-id | `weaft` | `WLF` | false | false | live |
| `WLF003` | config-notice | `weaft-lint` | `WLF` | false | false | live |
| `WLF004` | lint-config-notice | `weaft` | `WLF` | false | false | live |
| `WLP001` | outside-package | `weaft` | `WLP` | true | false | live |
| `WLP002` | clash | `weaft` | `WLP` | false | false | live |
| `WLP003` | bare-reference | `weaft` | `WLP` | true | false | live |
| `WLP004` | opencode-pending | `weaft` | `WLP` | true | false | live |
| `WLP005` | manifest-field | `weaft` | `WLP` | false | false | live |
| `WLP006` | manifest-value | `weaft` | `WLP` | false | false | live |
| `WLP007` | marketplace | `weaft` | `WLP` | false | false | live |
| `WLP008` | shape-changed | `weaft` | `WLP` | true | false | live |
| `WLP009` | skipped-dir | `weaft` | `WLP` | true | false | live |
| `WLP010` | unused-identity | `weaft` | `WLP` | true | false | live |
| `WLP011` | missing-plugins-dir | `weaft` | `WLP` | true | false | live |
| `WLP012` | target-skipped | `weaft` | `WLP` | true | false | live |
| `WLP013` | index-skipped | `weaft` | `WLP` | true | false | live |
| `WLP014` | inline-assets | `weaft` | `WLP` | true | false | live |
| `WLP015` | duplicate | `weaft` | `WLP` | false | false | live |
| `WLP016` | undeclared-plugin-dependency | `weaft-lint` | `WLP` | true | false | live |
| `WLP017` | plugin-symlink | `weaft-lint` | `WLP` | true | false | live |
| `WLP018` | version-drift | `weaft-lint` | `WLP` | true | false | live |
| `WLA001` | portable-unknown-key | `weaft-lint` | `WLA` | true | true | live |
| `WLA002` | portable-required | `weaft-lint` | `WLA` | true | true | live |
| `WLA003` | portable-name-format | `weaft-lint` | `WLA` | true | true | live |
| `WLA004` | portable-name-dir-mismatch | `weaft-lint` | `WLA` | true | true | live |
| `WLA005` | portable-description-length | `weaft-lint` | `WLA` | true | true | live |
| `WLA006` | portable-compatibility-length | `weaft-lint` | `WLA` | true | true | live |
| `WLA007` | portable-yaml-parse | `weaft-lint` | `WLA` | true | true | live |
| `WLM001` | prompt-frontmatter-parse | `weaft-lint` | `WLM` | true | true | live |
| `WLM002` | prompt-size | `weaft-lint` | `WLM` | true | true | live |
| `WLH001` | hook-schema-invalid | `weaft-lint` | `WLH` | true | false | live |
| `WLH002` | hook-script-missing-or-not-exec | `weaft-lint` | `WLH` | true | false | live |
| `WLH003` | hook-computed-or-inline-command | `weaft-lint` | `WLH` | true | false | live |
| `WLH004` | hook-shell-safety | `weaft-lint` | `WLH` | true | false | live |
| `WLG001` | all-caps-emphasis | `weaft-lint` | `WLG` | true | false | live |
| `WLG002` | explicit-agent-contract | `weaft-lint` | `WLG` | true | false | live |
| `WLG003` | description-hygiene | `weaft-lint` | `WLG` | true | false | live |
| `WLG004` | ask-header-length | `weaft-lint` | `WLG` | true | false | live |
| `WLG005` | skill-file-structure | `weaft-lint` | `WLG` | true | false | live |
| `WLG006` | guideline-number-citation | `weaft-lint` | `WLG` | true | false | live |
| `WLG007` | skill-description-xml | `weaft-lint` | `WLG` | true | false | live |

## weaft-lint rule specs

| ID | Basis | Default | Hosts | Trigger | Source | Checked on | Counterparts |
| --- | --- | --- | --- | --- | --- | --- | --- |
| `WLB004` | hard | error | codex | The selected repo instruction chain loses bytes to Codex's cumulative project document cap. | https://github.com/openai/codex/blob/ec29bc224d01685e84c0886f2aa2b204bfa5db63/codex-rs/core/src/agents_md.rs | 2026-12-12 | WLB003 |
| `WLB005` | heuristic | warning | claude-code, cursor | A file body exceeds the weaft token budget for its kind and a selected host that reads it. Counts use an approximate tokenizer. | crates/weaft-hosts/src/capability.rs (skill token budgets, ADR-0005) | 2026-12-12 | WLB001, WLB002 |
| `WLC008` | recommendation | warning | claude-code, cursor | A selected host ignores a frontmatter key, or its documentation omits support for the `tools` key on Cursor agents. Cursor ignores `globs` and `description` when `alwaysApply: true`. Claude Code's general handling of unknown subagent fields supports a warning for `readonly`. [Cursor agent fields](https://docs.grok.com/build/agents-window/subagents#configuration-fields), [Claude Code agent fields](https://code.claude.com/docs/en/sub-agents#frontmatter-reference). | https://docs.grok.com/build/agents-window/rules#rule-anatomy | 2026-12-10 |  |
| `WLC010` | recommendation | warning | claude-code | A Claude plugin subagent declares frontmatter Claude ignores for plugin agents. | https://code.claude.com/docs/en/sub-agents | 2026-12-13 |  |
| `WLC011` | recommendation | warning | opencode | An OpenCode agent uses the legacy tools or maxSteps key. | https://opencode.ai/changelog/v1.1.1 | 2026-12-13 |  |
| `WLC012` | heuristic | warning | claude-code | A Claude subagent lists a tool excluded from dispatched agents or a probable built-in typo. | https://code.claude.com/docs/en/sub-agents | 2026-12-13 |  |
| `WLC013` | recommendation | warning | claude-code | A Claude prompt explicitly calls a tool excluded by its local tool list or lacks a relevant skill pre-approval under authoring. | https://code.claude.com/docs/en/sub-agents | 2026-12-13 |  |
| `WLC014` | heuristic | warning | claude-code | A positive Claude grant names unrestricted Bash, an interpreter wildcard, or a broad binary prefix. | https://code.claude.com/docs/en/permissions#bash | 2026-12-13 |  |
| `WLS004` | hard | error | agents-md, antigravity, claude-code, codex, cursor, opencode, pi | A leading YAML frontmatter block in a discovered host file fails to parse. Hard/error for installed Claude Code subagents, which Claude Code skips. Recommendation/warning for Claude Code skills, commands and rules, which load degraded, and for Cursor, OpenCode and other discovered host files. Explicit prompt files are outside this rule's scope. | https://code.claude.com/docs/en/sub-agents#subagent-files-claude-code-skips | 2026-12-12 |  |
| `WLS005` | recommendation | warning | codex | A repo .codex/config.toml cannot be read, is invalid TOML, or has an invalid project document cap or fallback list. | https://github.com/openai/codex/pull/8359 (project config layers, ADR-0014 section 2) | 2026-12-10 |  |
| `WLS006` | hard | error | claude-code | A native Claude Code subagent is missing name or description. Claude Code skips the file. Present but blank, null, or other non-string values warn because their loading behavior is unverified. | https://code.claude.com/docs/en/sub-agents#subagent-files-claude-code-skips | 2026-12-10 |  |
| `WLS007` | hard | error | claude-code | A Claude Code subagent name exceeds 256 characters, contains a colon, or starts with a hyphen. Claude Code skips the file. | https://code.claude.com/docs/en/sub-agents#subagent-files-claude-code-skips | 2026-12-10 |  |
| `WLS008` | recommendation | warning | claude-code | A Claude Code skill, command, or subagent field has a value outside its documented set. Model checks are advisory because provider IDs and deployment names can also be valid. [Claude Code agent fields](https://code.claude.com/docs/en/sub-agents#frontmatter-reference), [Claude Code model configuration](https://code.claude.com/docs/en/model-config), [opusplan model setting](https://code.claude.com/docs/en/model-config#opusplan-model-setting). | https://code.claude.com/docs/en/skills#frontmatter-reference | 2026-12-12 |  |
| `WLS009` | recommendation | warning | claude-code | A Claude Code skill's combined description and when_to_use exceed the default 1,536-character skill listing limit. Claude Code truncates the listing text. | https://code.claude.com/docs/en/skills#frontmatter-reference | 2026-12-10 |  |
| `WLS010` | recommendation | warning |  | A mapping repeats a key where an existing parse diagnostic does not already cover it. | https://yaml.org/spec/1.2.2/#mapping | 2026-12-13 |  |
| `WLS011` | recommendation | warning | claude-code, cursor, opencode, antigravity, pi | A documented frontmatter field has the wrong type or a verified out-of-range value. Antigravity rules also require a documented trigger and its associated fields. Antigravity and Pi agents require names and descriptions. | [Claude Code](https://code.claude.com/docs/en/sub-agents), [Antigravity rules](https://antigravity.google/docs/rules/), [Antigravity subagents](https://antigravity.google/docs/subagents/), [Pi skills](https://github.com/earendil-works/pi/blob/v1.7.0/packages/coding-agent/docs/skills.md), [Pi subagents](https://github.com/nicobailon/pi-subagents/blob/v0.90.0/docs/agents.md) | 2026-12-13 |  |
| `WLS012` | recommendation | warning | claude-code, cursor | The declared native subagent name differs from its filename stem, or an authored agent has a different name under authoring. | https://code.claude.com/docs/en/sub-agents | 2026-12-13 |  |
| `WLS014` | recommendation | warning |  | A Markdown code fence remains open when its container ends. | https://spec.commonmark.org/0.31.2/#fenced-code-blocks | 2026-12-13 |  |
| `WLX003` | recommendation | warning | cursor | Subagents in .cursor/agents/ and .claude/agents/ have the same name (or file stem when no name is set) in one project. Cursor gives .cursor/agents/ precedence when both files are loaded in the same workspace. | https://docs.grok.com/build/agents-window/subagents | 2026-12-10 |  |
| `WLX004` | hard | warning | opencode | OpenCode reads AGENTS.md ahead of a discovered CLAUDE.md in the same directory. | https://opencode.ai/docs/instructions/#claudemd-fallback | 2026-12-12 |  |
| `WLX005` | hard | error | codex | A Codex project document probe fails (e.g. a looping symlink), or a selected document cannot be read while budget remains; Codex 0.173.0 drops the entire project instruction chain. | https://github.com/openai/codex/blob/ec29bc224d01685e84c0886f2aa2b204bfa5db63/codex-rs/core/src/agents_md.rs | 2026-12-12 |  |
| `WLX006` | recommendation | warning |  | A literal Markdown link or root-relative artifact reference is absent or escapes its known root. | https://spec.commonmark.org/0.31.2/#link-destination | 2026-12-13 |  |
| `WLX007` | recommendation | warning | claude-code | A literal Claude dispatch names a missing agent in a locally evidenced plugin namespace. | https://code.claude.com/docs/en/sub-agents | 2026-12-13 |  |
| `WLP016` | recommendation | warning | claude-code | A Claude plugin dispatches to a sibling absent from its dependency declarations, or a declared local dependency is provably unavailable. | https://code.claude.com/docs/en/plugins/dependencies | 2026-12-13 |  |
| `WLP017` | hard | warning | claude-code, cursor, codex | A plugin symlink is broken or a Claude marketplace link resolves outside the copied marketplace boundary. | https://code.claude.com/docs/en/plugins/host-marketplace#share-files-within-a-marketplace-with-symlinks | 2026-12-13 |  |
| `WLP018` | recommendation | warning | claude-code | A local Claude marketplace entry and its plugin manifest disagree on the version. The authoring profile also checks the marketplace-wide version convention. | https://code.claude.com/docs/en/plugins/marketplace-reference#plugin-entries | 2026-12-13 |  |
| `WLA001` | hard | error |  | A portable skill uses a frontmatter key outside the six fields accepted by claude.ai uploads and the Skills API. | https://code.claude.com/docs/en/skills#using-skill-frontmatter-outside-claude-code | 2026-12-12 |  |
| `WLA002` | hard | error |  | A portable skill lacks a required Skills API frontmatter key, `name` or `description`. | https://platform.claude.com/docs/en/build-with-claude/skills-guide#creating-a-skill | 2026-12-12 | WLS001 |
| `WLA003` | recommendation | warning |  | A portable skill name falls outside 1–64 ASCII lowercase letters, digits, or hyphens, or has leading, trailing, or consecutive hyphens. The reference validator applies NFKC and accepts some Unicode names. | https://agentskills.io/specification#name-field | 2026-12-12 | WLS002 |
| `WLA004` | recommendation | warning |  | A portable skill name differs from its parent directory. This check compares the authored strings directly. | https://agentskills.io/specification#name-field | 2026-12-12 |  |
| `WLA005` | hard | error |  | An empty description or one longer than 1,024 characters fails the Skills API requirement. Whitespace-only strings within the limit and non-string values warn because upload behavior is undocumented. | https://platform.claude.com/docs/en/build-with-claude/skills-guide#creating-a-skill | 2026-12-12 |  |
| `WLA006` | recommendation | warning |  | A portable skill's optional compatibility value is not text or exceeds 500 characters. | https://agentskills.io/specification#compatibility-field | 2026-12-12 |  |
| `WLA007` | hard | error |  | A discovered skill's YAML frontmatter fails to parse under the portable profile. Claude skill uploads reject malformed YAML. | https://resources.anthropic.com/hubfs/The-Complete-Guide-to-Building-Skill-for-Claude.pdf#page=25 | 2026-12-12 |  |
| `WLM001` | recommendation | warning |  | An explicit prompt file has a leading YAML frontmatter block that fails to parse. | docs/decisions/0011-standalone-weaft-lint-cli.md (D4, D8) | 2026-12-12 |  |
| `WLM002` | heuristic | warning |  | An explicit prompt body exceeds 5,000 tokens using cl100k_base as an approximation. | https://agentskills.io/specification#progressive-disclosure | 2026-12-12 |  |
| `WLH001` | hard | warning | claude-code, cursor | An evidenced Claude or Cursor hook configuration has malformed JSON, a verifiably invalid field or matcher, or an unrecognized event. | https://code.claude.com/docs/en/hooks | 2026-12-13 |  |
| `WLH002` | hard | warning | claude-code, cursor | A hook invokes a missing static script in a known runtime root, or directly invokes a file with no Unix execute bit. | https://code.claude.com/docs/en/hooks#reference-scripts-by-path | 2026-12-13 |  |
| `WLH003` | recommendation | warning | claude-code, cursor | A known shell expands an unquoted hook root, or uses a computed script path or inline interpreter code covered by the authoring profile. | https://code.claude.com/docs/en/hooks#exec-form-and-shell-form | 2026-12-13 |  |
| `WLH004` | recommendation | warning | claude-code, cursor | A hook uses a provable unsafe shell idiom or returns compaction context the event does not apply. | https://code.claude.com/docs/en/hooks | 2026-12-13 |  |
| `WLG001` | convention | warning |  | Prompt prose uses all-caps emphasis outside quotations or code. | https://github.com/doctormozg/claude-mozg-pipelines/blob/8f47844/guidelines/AGENTS_GUIDELINES.md | 2026-12-13 |  |
| `WLG002` | convention | warning | claude-code | A Claude agent relies on an implicit or broad tool, model, effort or turn contract. | https://github.com/doctormozg/claude-mozg-pipelines/blob/8f47844/guidelines/AGENTS_GUIDELINES.md | 2026-12-13 |  |
| `WLG003` | convention | warning |  | A skill or agent description uses multiline block style, a transcript, or a first-person opening, or a skill listing exceeds 250 characters. | https://github.com/doctormozg/claude-mozg-pipelines/blob/8f47844/guidelines/SKILL_GUIDELINES.md | 2026-12-13 |  |
| `WLG004` | convention | warning |  | A literal AskUserQuestion header in a recognizable question snippet exceeds 12 characters. | https://github.com/doctormozg/claude-mozg-pipelines/blob/8f47844/guidelines/SKILL_GUIDELINES.md | 2026-12-13 |  |
| `WLG005` | convention | warning |  | A skill has a placeholder section or breaches a skill, phase or reference organization guideline. | https://github.com/doctormozg/claude-mozg-pipelines/blob/8f47844/guidelines/SKILL_GUIDELINES.md | 2026-12-13 |  |
| `WLG006` | convention | warning |  | Shipped prompt prose cites a guideline by rule or section number. | https://github.com/doctormozg/claude-mozg-pipelines/blob/8f47844/guidelines/AGENTS_GUIDELINES.md | 2026-12-13 |  |
| `WLG007` | convention | warning | claude-code | A Claude skill description contains angle brackets. | https://code.claude.com/docs/en/skills | 2026-12-13 |  |
