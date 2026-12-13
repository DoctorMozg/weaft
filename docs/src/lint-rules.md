# Lint rules

The registry lists permanent rule IDs for `weaft` and `weaft-lint`. `Escalates` indicates whether `--strict` promotes a warning to an error.

`WLS` covers schema checks. Portable Agent Skills checks use the `WLA` category.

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
| `WLS001` | required-field | `weaft` | `WLS` | false | false | live |
| `WLS002` | invalid-name | `weaft` | `WLS` | false | false | live |
| `WLS003` | missing-skill-md | `weaft` | `WLS` | false | false | live |
| `WLS004` | yaml-parse | `weaft-lint` | `WLS` | true | true | live |
| `WLS005` | codex-config-invalid | `weaft-lint` | `WLS` | true | true | live |
| `WLS006` | required-frontmatter | `weaft-lint` | `WLS` | true | true | live |
| `WLS007` | agent-name-format | `weaft-lint` | `WLS` | true | true | live |
| `WLS008` | invalid-enum-value | `weaft-lint` | `WLS` | true | true | live |
| `WLS009` | description-listing-cap | `weaft-lint` | `WLS` | true | true | live |
| `WLX001` | duplicate-name | `weaft` | `WLX` | false | false | live |
| `WLX002` | duplicate-skill | `weaft` | `WLX` | false | true | live |
| `WLX003` | same-name-subagent | `weaft-lint` | `WLX` | true | true | live |
| `WLX004` | instruction-shadowed | `weaft-lint` | `WLX` | true | true | live |
| `WLX005` | codex-doc-unreadable | `weaft-lint` | `WLX` | true | true | live |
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
| `WLA001` | portable-unknown-key | `weaft-lint` | `WLA` | true | true | live |
| `WLA002` | portable-required | `weaft-lint` | `WLA` | true | true | live |
| `WLA003` | portable-name-format | `weaft-lint` | `WLA` | true | true | live |
| `WLA004` | portable-name-dir-mismatch | `weaft-lint` | `WLA` | true | true | live |
| `WLA005` | portable-description-length | `weaft-lint` | `WLA` | true | true | live |
| `WLA006` | portable-compatibility-length | `weaft-lint` | `WLA` | true | true | live |
| `WLA007` | portable-yaml-parse | `weaft-lint` | `WLA` | true | true | live |
| `WLM001` | prompt-frontmatter-parse | `weaft-lint` | `WLM` | true | true | live |
| `WLM002` | prompt-size | `weaft-lint` | `WLM` | true | true | live |

## weaft-lint rule specs

| ID | Basis | Default | Hosts | Trigger | Source | Checked on | Counterparts |
| --- | --- | --- | --- | --- | --- | --- | --- |
| `WLB004` | hard | error | codex | The selected repo instruction chain loses bytes to Codex's cumulative project document cap. | https://github.com/openai/codex/blob/ec29bc224d01685e84c0886f2aa2b204bfa5db63/codex-rs/core/src/agents_md.rs | 2026-12-12 | WLB003 |
| `WLB005` | heuristic | warning | claude-code, cursor | A file body exceeds the weaft token budget for its kind and a selected host that reads it. Counts use an approximate tokenizer. | crates/weaft-hosts/src/capability.rs (skill token budgets, ADR-0005) | 2026-12-12 | WLB001, WLB002 |
| `WLC008` | recommendation | warning | claude-code, cursor | A selected host ignores a frontmatter key, or its documentation omits support for the `tools` key on Cursor agents. Cursor ignores `globs` and `description` when `alwaysApply: true`. Claude Code's general handling of unknown subagent fields supports a warning for `readonly`. [Cursor agent fields](https://docs.grok.com/build/agents-window/subagents#configuration-fields), [Claude Code agent fields](https://code.claude.com/docs/en/sub-agents#frontmatter-reference). | https://docs.grok.com/build/agents-window/rules#rule-anatomy | 2026-12-10 |  |
| `WLS004` | hard | error | agents-md, claude-code, codex, cursor, opencode | A leading YAML frontmatter block in a discovered host file fails to parse. Hard/error for installed Claude Code subagents, which Claude Code skips. Recommendation/warning for Claude Code skills, commands and rules, which load degraded, and for Cursor, OpenCode and other discovered host files. Explicit prompt files are outside this rule's scope. | https://code.claude.com/docs/en/sub-agents#subagent-files-claude-code-skips | 2026-12-12 |  |
| `WLS005` | recommendation | warning | codex | A repo .codex/config.toml cannot be read, is invalid TOML, or has an invalid project document cap or fallback list. | https://github.com/openai/codex/pull/8359 (project config layers, ADR-0014 section 2) | 2026-12-12 |  |
| `WLS006` | hard | error | claude-code | A native Claude Code subagent is missing name or description. Claude Code skips the file. Present but blank, null, or other non-string values warn because their loading behavior is unverified. | https://code.claude.com/docs/en/sub-agents#subagent-files-claude-code-skips | 2026-12-10 |  |
| `WLS007` | hard | error | claude-code | A Claude Code subagent name exceeds 256 characters, contains a colon, or starts with a hyphen. Claude Code skips the file. | https://code.claude.com/docs/en/sub-agents#subagent-files-claude-code-skips | 2026-12-10 |  |
| `WLS008` | recommendation | warning | claude-code | A Claude Code skill, command, or subagent field has a value outside its documented set. Model checks are advisory because provider IDs and deployment names can also be valid. [Claude Code agent fields](https://code.claude.com/docs/en/sub-agents#frontmatter-reference), [Claude Code model configuration](https://code.claude.com/docs/en/model-config), [opusplan model setting](https://code.claude.com/docs/en/model-config#opusplan-model-setting). | https://code.claude.com/docs/en/skills#frontmatter-reference | 2026-12-12 |  |
| `WLS009` | recommendation | warning | claude-code | A Claude Code skill's combined description and when_to_use exceed the default 1,536-character skill listing limit. Claude Code truncates the listing text. | https://code.claude.com/docs/en/skills#frontmatter-reference | 2026-12-10 |  |
| `WLX003` | recommendation | warning | cursor | Subagents in .cursor/agents/ and .claude/agents/ have the same name (or file stem when no name is set) in one project. Cursor gives .cursor/agents/ precedence when both files are loaded in the same workspace. | https://docs.grok.com/build/agents-window/subagents | 2026-12-10 |  |
| `WLX004` | hard | warning | opencode | OpenCode reads AGENTS.md ahead of a discovered CLAUDE.md in the same directory. | https://opencode.ai/docs/instructions/#claudemd-fallback | 2026-12-12 |  |
| `WLX005` | hard | error | codex | A Codex project document probe fails (e.g. a looping symlink), or a selected document cannot be read while budget remains; Codex 0.173.0 drops the entire project instruction chain. | https://github.com/openai/codex/blob/ec29bc224d01685e84c0886f2aa2b204bfa5db63/codex-rs/core/src/agents_md.rs | 2026-12-12 |  |
| `WLA001` | hard | error |  | A portable skill uses a frontmatter key outside the six fields accepted by claude.ai uploads and the Skills API. | https://code.claude.com/docs/en/skills#using-skill-frontmatter-outside-claude-code | 2026-12-12 |  |
| `WLA002` | hard | error |  | A portable skill lacks a required Skills API frontmatter key, `name` or `description`. | https://platform.claude.com/docs/en/build-with-claude/skills-guide#creating-a-skill | 2026-12-12 | WLS001 |
| `WLA003` | recommendation | warning |  | A portable skill name falls outside 1–64 ASCII lowercase letters, digits, or hyphens, or has leading, trailing, or consecutive hyphens. The reference validator applies NFKC and accepts some Unicode names. | https://agentskills.io/specification#name-field | 2026-12-12 | WLS002 |
| `WLA004` | recommendation | warning |  | A portable skill name differs from its parent directory. This check compares the authored strings directly. | https://agentskills.io/specification#name-field | 2026-12-12 |  |
| `WLA005` | hard | error |  | An empty description or one longer than 1,024 characters fails the Skills API requirement. Whitespace-only strings within the limit and non-string values warn because upload behavior is undocumented. | https://platform.claude.com/docs/en/build-with-claude/skills-guide#creating-a-skill | 2026-12-12 |  |
| `WLA006` | recommendation | warning |  | A portable skill's optional compatibility value is not text or exceeds 500 characters. | https://agentskills.io/specification#compatibility-field | 2026-12-12 |  |
| `WLA007` | hard | error |  | A discovered skill's YAML frontmatter fails to parse under the portable profile. Claude skill uploads reject malformed YAML. | https://resources.anthropic.com/hubfs/The-Complete-Guide-to-Building-Skill-for-Claude.pdf#page=25 | 2026-12-12 |  |
| `WLM001` | recommendation | warning |  | An explicit prompt file has a leading YAML frontmatter block that fails to parse. | docs/decisions/0011-standalone-weaft-lint-cli.md (D4, D8) | 2026-12-12 |  |
| `WLM002` | heuristic | warning |  | An explicit prompt body exceeds 5,000 tokens using cl100k_base as an approximation. | https://agentskills.io/specification#progressive-disclosure | 2026-12-12 |  |
