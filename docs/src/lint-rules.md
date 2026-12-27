# Lint rules

<!-- Regenerate with WEAFT_LINT_BLESS=1 cargo test -p weaft-lint rules_reference. -->

Find the ID from your diagnostic to see what it checks and how to address it.
`weaft lint` checks source projects and runs selected checks on compiled files.
`weaft-lint` checks host files and explicit prompts.

`Compiler lint` indicates which rules are in scope for `weaft lint`.
`Escalates` applies to `--strict` in the owning command. Embedded checks start
as warnings and keep that level under compiler strict mode.
The `portable` profile uses `WLA` and the `authoring` profile uses `WLG`.
See [Lint configuration](lint-config.md) for source project settings.

| ID | Name | Owner | Category | Compiler lint | Configurable | Escalates | Status |
| --- | --- | --- | --- | --- | --- | --- | --- |
| [`WLB001`](rules/wlb001.md) | token-budget | `weaft` | `WLB` | true | true | true | live |
| [`WLB002`](rules/wlb002.md) | token-budget-near | `weaft` | `WLB` | true | true | false | live |
| [`WLB003`](rules/wlb003.md) | hard-bytes | `weaft` | `WLB` | true | false | false | live |
| [`WLB004`](rules/wlb004.md) | codex-chain-size | `weaft-lint` | `WLB` | false | true | true | live |
| [`WLB005`](rules/wlb005.md) | host-token-budget | `weaft-lint` | `WLB` | false | true | true | live |
| [`WLC001`](rules/wlc001.md) | dropped | `weaft` | `WLC` | true | true | false | live |
| [`WLC002`](rules/wlc002.md) | empty-intersection | `weaft` | `WLC` | true | true | false | live |
| [`WLC003`](rules/wlc003.md) | field-not-represented | `weaft` | `WLC` | true | true | false | live |
| [`WLC004`](rules/wlc004.md) | field-partly-represented | `weaft` | `WLC` | true | true | false | live |
| [`WLC005`](rules/wlc005.md) | field-unknown | `weaft` | `WLC` | true | true | false | live |
| [`WLC006`](rules/wlc006.md) | ask-user-unsupported | `weaft` | `WLC` | true | true | false | live |
| [`WLC007`](rules/wlc007.md) | ask-user-in-subagent | `weaft` | `WLC` | true | true | false | live |
| [`WLC008`](rules/wlc008.md) | key-ignored-by-host | `weaft-lint` | `WLC` | true | true | true | live |
| [`WLC009`](rules/wlc009.md) | key-rejected-by-host | `weaft-lint` | `WLC` | true | true | true | live |
| [`WLC010`](rules/wlc010.md) | plugin-agent-key-ignored | `weaft-lint` | `WLC` | true | true | false | live |
| [`WLC011`](rules/wlc011.md) | deprecated-host-key | `weaft-lint` | `WLC` | true | true | false | live |
| [`WLC012`](rules/wlc012.md) | unknown-or-stripped-tool | `weaft-lint` | `WLC` | true | true | false | live |
| [`WLC013`](rules/wlc013.md) | ungranted-tool-reference | `weaft-lint` | `WLC` | true | true | false | live |
| [`WLC014`](rules/wlc014.md) | unscoped-bash-grant | `weaft-lint` | `WLC` | true | true | false | live |
| [`WLC015`](rules/wlc015.md) | companion-skipped | `weaft` | `WLC` | true | true | false | live |
| [`WLC016`](rules/wlc016.md) | conditional-override | `weaft` | `WLC` | true | false | false | live |
| [`WLC017`](rules/wlc017.md) | model-value-unmapped | `weaft` | `WLC` | true | true | false | live |
| [`WLC018`](rules/wlc018.md) | antigravity-restriction | `weaft` | `WLC` | true | false | false | live |
| [`WLC019`](rules/wlc019.md) | guard-not-enforced | `weaft` | `WLC` | true | true | false | live |
| [`WLS001`](rules/wls001.md) | required-field | `weaft` | `WLS` | true | false | false | live |
| [`WLS002`](rules/wls002.md) | invalid-name | `weaft` | `WLS` | true | false | false | live |
| [`WLS003`](rules/wls003.md) | missing-skill-md | `weaft` | `WLS` | true | false | false | live |
| [`WLS004`](rules/wls004.md) | yaml-parse | `weaft-lint` | `WLS` | false | true | true | live |
| [`WLS005`](rules/wls005.md) | codex-config-invalid | `weaft-lint` | `WLS` | false | true | true | live |
| [`WLS006`](rules/wls006.md) | required-frontmatter | `weaft-lint` | `WLS` | false | true | true | live |
| [`WLS007`](rules/wls007.md) | agent-name-format | `weaft-lint` | `WLS` | true | true | true | live |
| [`WLS008`](rules/wls008.md) | invalid-enum-value | `weaft-lint` | `WLS` | true | true | true | live |
| [`WLS009`](rules/wls009.md) | description-listing-cap | `weaft-lint` | `WLS` | true | true | true | live |
| [`WLS010`](rules/wls010.md) | duplicate-yaml-key | `weaft-lint` | `WLS` | true | true | false | live |
| [`WLS011`](rules/wls011.md) | invalid-field-type | `weaft-lint` | `WLS` | true | true | false | live |
| [`WLS012`](rules/wls012.md) | agent-name-filename-mismatch | `weaft-lint` | `WLS` | true | true | false | live |
| [`WLS014`](rules/wls014.md) | unclosed-code-fence | `weaft-lint` | `WLS` | true | true | false | live |
| [`WLS015`](rules/wls015.md) | main-agent-type | `weaft` | `WLS` | true | false | false | live |
| [`WLX001`](rules/wlx001.md) | duplicate-name | `weaft` | `WLX` | true | false | false | live |
| [`WLX002`](rules/wlx002.md) | duplicate-skill | `weaft` | `WLX` | true | false | true | live |
| [`WLX003`](rules/wlx003.md) | same-name-subagent | `weaft-lint` | `WLX` | false | true | true | live |
| [`WLX004`](rules/wlx004.md) | instruction-shadowed | `weaft-lint` | `WLX` | false | true | true | live |
| [`WLX005`](rules/wlx005.md) | codex-doc-unreadable | `weaft-lint` | `WLX` | false | true | true | live |
| [`WLX006`](rules/wlx006.md) | broken-artifact-path | `weaft-lint` | `WLX` | true | true | false | live |
| [`WLX007`](rules/wlx007.md) | unknown-dispatched-agent | `weaft-lint` | `WLX` | true | true | false | live |
| [`WLX008`](rules/wlx008.md) | same-name-claude-command | `weaft-lint` | `WLX` | true | true | false | live |
| [`WLT001`](rules/wlt001.md) | render | `weaft` | `WLT` | true | false | false | live |
| [`WLT002`](rules/wlt002.md) | unused-parameter | `weaft` | `WLT` | true | true | false | live |
| [`WLT003`](rules/wlt003.md) | empty-render | `weaft` | `WLT` | true | true | false | live |
| [`WLT004`](rules/wlt004.md) | dynamic-include | `weaft` | `WLT` | true | true | false | live |
| [`WLT005`](rules/wlt005.md) | conditional-include | `weaft` | `WLT` | true | true | false | live |
| [`WLT006`](rules/wlt006.md) | operation-fallback | `weaft` | `WLT` | true | true | false | live |
| [`WLT007`](rules/wlt007.md) | prefer-portable-operation | `weaft` | `WLT` | true | true | false | live |
| [`WLF001`](rules/wlf001.md) | lint-config | `weaft` | `WLF` | true | false | false | live |
| [`WLF002`](rules/wlf002.md) | invalid-target-id | `weaft` | `WLF` | true | false | false | live |
| [`WLF003`](rules/wlf003.md) | config-notice | `weaft-lint` | `WLF` | false | false | false | live |
| [`WLF004`](rules/wlf004.md) | lint-config-notice | `weaft` | `WLF` | true | false | false | live |
| [`WLP001`](rules/wlp001.md) | outside-package | `weaft` | `WLP` | true | true | false | live |
| [`WLP002`](rules/wlp002.md) | clash | `weaft` | `WLP` | true | false | false | live |
| [`WLP003`](rules/wlp003.md) | bare-reference | `weaft` | `WLP` | true | true | false | live |
| [`WLP004`](rules/wlp004.md) | opencode-pending | `weaft` | `WLP` | true | true | false | live |
| [`WLP005`](rules/wlp005.md) | manifest-field | `weaft` | `WLP` | true | false | false | live |
| [`WLP006`](rules/wlp006.md) | manifest-value | `weaft` | `WLP` | true | false | false | live |
| [`WLP007`](rules/wlp007.md) | marketplace | `weaft` | `WLP` | true | false | false | live |
| [`WLP008`](rules/wlp008.md) | shape-changed | `weaft` | `WLP` | true | true | false | live |
| [`WLP009`](rules/wlp009.md) | skipped-dir | `weaft` | `WLP` | true | true | false | live |
| [`WLP010`](rules/wlp010.md) | unused-identity | `weaft` | `WLP` | true | true | false | live |
| [`WLP011`](rules/wlp011.md) | missing-plugins-dir | `weaft` | `WLP` | true | true | false | live |
| [`WLP012`](rules/wlp012.md) | target-skipped | `weaft` | `WLP` | true | true | false | live |
| [`WLP013`](rules/wlp013.md) | index-skipped | `weaft` | `WLP` | true | true | false | live |
| [`WLP014`](rules/wlp014.md) | inline-assets | `weaft` | `WLP` | true | true | false | live |
| [`WLP015`](rules/wlp015.md) | duplicate | `weaft` | `WLP` | true | false | false | live |
| [`WLP016`](rules/wlp016.md) | undeclared-plugin-dependency | `weaft-lint` | `WLP` | true | true | false | live |
| [`WLP017`](rules/wlp017.md) | plugin-symlink | `weaft-lint` | `WLP` | true | true | false | live |
| [`WLP018`](rules/wlp018.md) | version-drift | `weaft-lint` | `WLP` | true | true | false | live |
| [`WLP019`](rules/wlp019.md) | malformed-variant-name | `weaft` | `WLP` | true | false | false | live |
| [`WLP020`](rules/wlp020.md) | missing-variant-fallback | `weaft` | `WLP` | true | true | false | live |
| [`WLP021`](rules/wlp021.md) | plugin-entry-skipped | `weaft` | `WLP` | true | true | false | live |
| [`WLP022`](rules/wlp022.md) | plugin-files-skipped | `weaft` | `WLP` | true | true | false | live |
| [`WLP023`](rules/wlp023.md) | manifest-metadata-skipped | `weaft` | `WLP` | true | true | false | live |
| [`WLA001`](rules/wla001.md) | portable-unknown-key | `weaft-lint` | `WLA` | true | true | true | live |
| [`WLA002`](rules/wla002.md) | portable-required | `weaft-lint` | `WLA` | true | true | true | live |
| [`WLA003`](rules/wla003.md) | portable-name-format | `weaft-lint` | `WLA` | true | true | true | live |
| [`WLA004`](rules/wla004.md) | portable-name-dir-mismatch | `weaft-lint` | `WLA` | true | true | true | live |
| [`WLA005`](rules/wla005.md) | portable-description-length | `weaft-lint` | `WLA` | true | true | true | live |
| [`WLA006`](rules/wla006.md) | portable-compatibility-length | `weaft-lint` | `WLA` | true | true | true | live |
| [`WLA007`](rules/wla007.md) | portable-yaml-parse | `weaft-lint` | `WLA` | true | true | true | live |
| [`WLM001`](rules/wlm001.md) | prompt-frontmatter-parse | `weaft-lint` | `WLM` | false | true | true | live |
| [`WLM002`](rules/wlm002.md) | prompt-size | `weaft-lint` | `WLM` | false | true | true | live |
| [`WLH001`](rules/wlh001.md) | hook-schema-invalid | `weaft-lint` | `WLH` | true | true | false | live |
| [`WLH002`](rules/wlh002.md) | hook-script-missing-or-not-exec | `weaft-lint` | `WLH` | true | true | false | live |
| [`WLH003`](rules/wlh003.md) | hook-computed-or-inline-command | `weaft-lint` | `WLH` | true | true | false | live |
| [`WLH004`](rules/wlh004.md) | hook-shell-safety | `weaft-lint` | `WLH` | true | true | false | live |
| [`WLH005`](rules/wlh005.md) | hook-route | `weaft` | `WLH` | true | false | false | live |
| [`WLH006`](rules/wlh006.md) | hook-translation-failed | `weaft` | `WLH` | true | false | false | live |
| [`WLH007`](rules/wlh007.md) | hook-empty | `weaft` | `WLH` | true | true | false | live |
| [`WLH008`](rules/wlh008.md) | hook-output-unsafe | `weaft` | `WLH` | true | false | false | live |
| [`WLG001`](rules/wlg001.md) | all-caps-emphasis | `weaft-lint` | `WLG` | true | true | false | live |
| [`WLG002`](rules/wlg002.md) | explicit-agent-contract | `weaft-lint` | `WLG` | true | true | false | live |
| [`WLG003`](rules/wlg003.md) | description-hygiene | `weaft-lint` | `WLG` | true | true | false | live |
| [`WLG004`](rules/wlg004.md) | ask-header-length | `weaft-lint` | `WLG` | true | true | false | live |
| [`WLG005`](rules/wlg005.md) | skill-file-structure | `weaft-lint` | `WLG` | true | true | false | live |
| [`WLG006`](rules/wlg006.md) | guideline-number-citation | `weaft-lint` | `WLG` | true | true | false | live |
| [`WLG007`](rules/wlg007.md) | skill-description-xml | `weaft-lint` | `WLG` | true | true | false | live |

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
| `WLX008` | recommendation | warning | claude-code | A Claude Code command and skill share a slash name in the same project or plugin scope. | https://code.claude.com/docs/en/skills#resolve-skills-that-share-a-name | 2026-12-27 |  |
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
| `WLH002` | hard | warning | claude-code, cursor, codex, antigravity | A hook invokes a missing static script in a known runtime root, or directly invokes a file with no Unix execute bit. | [Claude Code hook paths](https://code.claude.com/docs/en/hooks#reference-scripts-by-path), [Antigravity plugin lifecycle hooks](https://antigravity.google/docs/build-plugins/#lifecycle-hooks) | 2026-12-13 (Claude Code), 2026-12-18 (Antigravity) |  |
| `WLH003` | recommendation | warning | claude-code, cursor, codex, antigravity | A known shell expands an unquoted hook root, or uses a computed script path or inline interpreter code covered by the authoring profile. | [Claude Code command forms](https://code.claude.com/docs/en/hooks#exec-form-and-shell-form), [Antigravity native hook schema](https://antigravity.google/docs/hooks/#schema-and-file-format) | 2026-12-13 (Claude Code), 2026-12-18 (Antigravity) |  |
| `WLH004` | recommendation | warning | claude-code, cursor | A hook uses a provable unsafe shell idiom or returns compaction context the event does not apply. | https://code.claude.com/docs/en/hooks | 2026-12-13 |  |
| `WLG001` | convention | warning |  | Prompt prose uses all-caps emphasis outside quotations or code. | https://github.com/doctormozg/claude-mozg-pipelines/blob/8f47844/guidelines/AGENTS_GUIDELINES.md | 2026-12-13 |  |
| `WLG002` | convention | warning | claude-code | A Claude agent relies on an implicit or broad tool, model, effort or turn contract. | https://github.com/doctormozg/claude-mozg-pipelines/blob/8f47844/guidelines/AGENTS_GUIDELINES.md | 2026-12-13 |  |
| `WLG003` | convention | warning |  | A skill or agent description uses multiline block style, a transcript, or a first-person opening, or a skill listing exceeds 250 characters. | https://github.com/doctormozg/claude-mozg-pipelines/blob/8f47844/guidelines/SKILL_GUIDELINES.md | 2026-12-13 |  |
| `WLG004` | convention | warning |  | A literal AskUserQuestion header in a recognizable question snippet exceeds 12 characters. | https://github.com/doctormozg/claude-mozg-pipelines/blob/8f47844/guidelines/SKILL_GUIDELINES.md | 2026-12-13 |  |
| `WLG005` | convention | warning |  | A skill has a placeholder section or breaches a skill, phase or reference organization guideline. | https://github.com/doctormozg/claude-mozg-pipelines/blob/8f47844/guidelines/SKILL_GUIDELINES.md | 2026-12-13 |  |
| `WLG006` | convention | warning |  | Shipped prompt prose cites a guideline by rule or section number. | https://github.com/doctormozg/claude-mozg-pipelines/blob/8f47844/guidelines/AGENTS_GUIDELINES.md | 2026-12-13 |  |
| `WLG007` | convention | warning | claude-code | A Claude skill description contains angle brackets. | https://code.claude.com/docs/en/skills | 2026-12-13 |  |
