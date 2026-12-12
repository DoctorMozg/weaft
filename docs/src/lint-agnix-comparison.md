# Linter comparison: `weaft-lint` vs `agnix`

- **Comparison date:** `2026-12-13`
- **6-month revisit checkpoint:** `2027-06-13`
- **`agnix` baseline:** `v0.66.0` (main, checked `2026-12-09`–`2026-12-10`; rule pages `v0.65.1`, ~788 rules), as recorded in [ADR-0011](../decisions/0011-standalone-weaft-lint-cli.md) and [ADR-0014](../decisions/0014-weaft-lint-capability-codex-shadowing-sourcemap-rules.md).
- **Scope:** `weaft-lint` v1 discovered file kinds (`.claude/skills/*/SKILL.md`, `.claude/agents/**/*.md`, `.claude/commands/**/*.md`, `.claude/rules/**/*.md`, `CLAUDE.md`, `.claude/CLAUDE.md`, `CLAUDE.local.md`, `AGENTS.md`, `AGENTS.override.md`, `.cursor/rules/**/*.mdc`, `.cursor/agents/*.md`, `.opencode/skills/*/SKILL.md`, `.opencode/agent/*.md`, `.agents/skills/*/SKILL.md`, and explicit prompt files).

## Positioning summary

`agnix` (Rust, MIT/Apache-2.0) is the largest general linter for agent configuration files. Both tools attach provenance to rules (`agnix` rule pages include evidence links, "Verified On" dates, and `MUST`/`SHOULD`/`BEST_PRACTICE` levels; `weaft-lint` rule specs carry `source` URLs, `checked_on` dates, and `hard`/`recommendation`/`heuristic` bases).

`weaft-lint` differs from `agnix` in five concrete ways within the v1 file set:

1. **Default severity tied to hard host behavior (ADR-0005, ADR-0011 D8):** `weaft-lint` defaults a rule to `error` only when a cited host source confirms hard host behavior (e.g., Claude Code skipping an invalid subagent, Codex truncating an instruction chain past `project_doc_max_bytes`, or Skills API upload rejection under `--profile portable`). Recommendations and heuristics default to `warn`. By contrast, `agnix`'s `HIGH`/`MEDIUM`/`LOW` tiers express detection certainty rather than host consequence.
2. **Codex chain sizing from the loader and repo config (`WLB004`, `WLS005`, `WLX005`):** `weaft-lint` models `codex-rs/core/src/agents_md.rs` directly: root-to-directory chains bounded by `.git`, `AGENTS.override.md` shadowing `AGENTS.md`, whitespace-only files shadowing without charging bytes, repo `.codex/config.toml` precedence over linter `[codex]` config, `project_doc_fallback_filenames` trimming and platform filtering, and symlink/unreadable-document probes (`WLX005`). `agnix` `v0.66.0` compares against a constant `CODEX_BYTE_LIMIT = 32_768` and only type-checks `project_doc_max_bytes`.
3. **Cross-host shadowing (`WLX003`, `WLX004`):** `weaft-lint` detects subagent name collisions across `.cursor/agents/` and `.claude/agents/` when `cursor` is selected (`WLX003`) and `AGENTS.md` shadowing `CLAUDE.md` when `opencode` is selected (`WLX004`). `agnix`'s `CC-AG-023` compares subagent names only within one `.claude/agents/` tree.
4. **Named tokenizer budgets (`WLB005`, `WLM002`):** `weaft-lint` counts tokens with `weaft-hosts`'s named tokenizer (`cl100k_base`) and discloses the approximation. `agnix` `v0.66.0` has no tokenizer and estimates tokens as `chars / 4`.
5. **Emitted output verification with source mapping (`--emitted`, `--sourcemap`):** `weaft-lint --emitted <host> <dir> --sourcemap <file>` lints `weaft build` output using `weaft-hosts` `path_template` layouts and maps findings in merged files (`AGENTS.md`, `CLAUDE.md`) back to source artifacts via `weaft build --sourcemap`.

## Coverage by v1 file kind

| v1 file kind | `weaft-lint` rules | `agnix` rule families | Comparison notes |
| --- | --- | --- | --- |
| Claude Code skills (`.claude/skills/*/SKILL.md`) | `WLS004`, `WLS008`, `WLS009`, `WLC008`, `WLB005`, `WLA001`–`WLA007` (with `--profile portable`) | `CC-SK-*`, `AS-*` | `weaft-lint` covers YAML parse (degraded `warn`), documented key/enum validation, the 1,536-char `description` + `when_to_use` listing cap, token budget, and opt-in Agent Skills portability. `agnix` covers broader style, prompt-engineering (`PE-*`), and XML/reference checks. |
| Claude Code subagents (`.claude/agents/**/*.md`) | `WLS004`, `WLS006`, `WLS007`, `WLS008`, `WLC008`, `WLB005`, `WLX003` (when `cursor` selected) | `CC-AG-*`, `XP-*` | `weaft-lint` enforces hard skip conditions (`WLS004` parse, `WLS006` missing `name`/`description`, `WLS007` name format), enum values (`permissionMode`, `memory`, `effort`, `isolation`, `color`, `model`), ignored `readonly`/`tools`, and Cursor cross-directory shadowing. `agnix` `CC-AG-023` checks within-directory duplicate names only. |
| Claude Code commands (`.claude/commands/**/*.md`) | `WLS004`, `WLS008`, `WLC008`, `WLB005` | `CC-CMD-*` | `weaft-lint` checks frontmatter parse, ignored `name`/`paths`/unknown keys, enum values, and token budget. `agnix` adds command-specific invocation and argument-hint heuristics. |
| Claude Code rules & memory (`.claude/rules/**/*.md`, `CLAUDE.md`, `.claude/CLAUDE.md`, `CLAUDE.local.md`) | `WLS004`, `WLC008`, `WLB005`, `WLX004` (when `opencode` selected) | `CC-MEM-*`, `CC-RL-*`, `XP-*` | `weaft-lint` checks rule frontmatter (`paths` accepted, other keys ignored), token budget, and OpenCode `AGENTS.md`/`CLAUDE.md` shadowing. `agnix` adds line-count, section-structure, and `@import`/reference checks (`REF-*`). |
| `AGENTS.md` & `AGENTS.override.md` (and `.codex/config.toml` for chain sizing) | `WLB004`, `WLS004`, `WLS005`, `WLX004`, `WLX005`, `WLB005` | `AGM-*`, `CDX-*`, `XP-*` | `weaft-lint` goes deeper on Codex chain sizing (`.git` root detection, `AGENTS.override.md` shadowing, whitespace-only files, `.codex/config.toml` overrides, fallback filenames, symlink/readability errors). `agnix` covers broader `AGENTS.md` content heuristics (`AGM-*`) and general Codex TOML rules (`CDX-*`). |
| Cursor rules & subagents (`.cursor/rules/**/*.mdc`, `.cursor/agents/*.md`) | `WLS004`, `WLC008`, `WLB005`, `WLX003` | `CUR-*`, `XP-*` | `weaft-lint` checks `alwaysApply: true` ignoring `description`/`globs`, undocumented `tools` on Cursor subagents, token budget, and `.cursor/agents/` vs `.claude/agents/` shadowing. `agnix` covers additional glob-syntax and rule-body checks. |
| OpenCode skills & agents (`.opencode/skills/*/SKILL.md`, `.opencode/agent/*.md`) | `WLS004`, `WLC008`, `WLB005`, `WLA001`–`WLA007` (with `--profile portable`) | `OC-*`, `AS-*` | Verified against `opencode v2.4.4`: both singular and plural directories load cleanly; skill frontmatter accepts all 7 Agent Skills / `weaft` keys without error. `agnix` `OC-*` also checks `opencode.json` schema, which is outside `weaft-lint` v1. |
| Shared Agent Skills (`.agents/skills/*/SKILL.md`) | `WLS004`, `WLC008`, `WLB005`, `WLA001`–`WLA007` (with `--profile portable`) | `AS-*`, `XP-*` | `weaft-lint` validates against the Agent Skills frontmatter table and enforces Skills API upload constraints under `--profile portable`. |
| Explicit prompt files (unmatched paths) | `WLM001`, `WLM002` | `PE-*`, `XML-*` | `weaft-lint` intentionally limits unmatched prompt files to frontmatter parse (`WLM001`) and 5,000-token heuristic sizing (`WLM002`). |

## Explicit gaps (`agnix` covers; `weaft-lint` v1 omits or defers)

Repos that rely on the following file kinds or features still benefit from running `agnix` alongside `weaft-lint`:

- **Out-of-scope file kinds in v1:** Claude Code hooks and `settings.json`, `.mcp.json` (`MCP-*`), GitHub Copilot instructions/prompts, Codex `.codex/agents/*.toml`, OpenCode `opencode.json`, Kiro (`KR-*`), Gemini / Antigravity (`GM-*`, not selectable in `weaft-lint` until its layout is researched).
- **Content and prompt-engineering heuristics:** `agnix`'s `PE-*`, `XML-*`, `REF-*`, `VER-*`, and `WS-*` families (broken markdown references, XML tag balance, vague prompt phrasing, version pin checks, whitespace style). `weaft-lint` intentionally omits subjective prose checks so findings stay tied to documented host behavior or explicit budgets.
- **Output and editor integrations:** SARIF output (deferred in ADR-0011 D12 to avoid adding a SARIF crate; `weaft-lint` ships `text`, `json`, and `github`), inline suppression comments (deferred in ADR-0011 D11), `.gitignore` walking (deferred in ADR-0011 D1), and auto-fix.
- **Licensing:** `agnix` is MIT/Apache-2.0; `weaft-lint` and `weaft-hosts` ship under AGPL-3.0-only with a commercial dual-licence option (ADR-0011 D14).

## Six-month revisit checkpoint (`2027-06-13`)

Per ADR-0011 Decision 15 and Positioning, this comparison must be repeated on **`2027-06-13`** (six months after `2026-12-13`, or six months after the first crates.io release if later).

**Retirement-toward-P2a trigger criteria:**
- Re-check every `weaft-lint` discovery entry and read-side key/value table row against current host docs for Claude Code, Cursor / Grok Build, Codex, OpenCode, and Agent Skills.
- Re-compare v1 file-kind coverage against current `agnix` and `claude plugin validate`.
- If `weaft-lint`'s general schema/frontmatter catalogue has fallen behind host docs for the file kinds it claims to cover — or if maintaining parity on single-file schema rules outweighs the value of a single config and binary — **retire general schema rules** (keeping retired IDs accepted as no-ops with `WLF003` deprecation notices per ADR-0011 D15 / ADR-0016 §4) and narrow `weaft-lint` toward **P2a** (cross-host capability, shadowing, Codex chain sizing, and `--emitted`/`--sourcemap` verification).

## ADR-0016 pre-gate category-fit audit (`crates/weaft-hosts/src/rules.rs`)

Per ADR-0016 Confirmation ("Before ADR-0011's gate, with weaft-lint: The full registry is reviewed for category fit"), all **58 live rules** in `crates/weaft-hosts/src/rules.rs` (35 owned by `weaft`, 23 owned by `weaft-lint`) were audited on `2026-12-13`:

| Category | Prefix | Count (`weaft` / `weaft-lint`) | IDs | Audit result |
| --- | --- | --- | --- | --- |
| Budget | `WLB` | 5 (3 / 2) | `WLB001`–`WLB005` | Pass. Covers token budgets, hard byte caps, and Codex chain size. |
| Capability | `WLC` | 9 (7 / 2) | `WLC001`–`WLC009` | Pass. Covers drops, field representation, ask-user support, and host key handling. `WLC009` (`key-rejected-by-host`) is confirmed live and reserved for future verified host key-rejection rows (`KeyStatus::Rejected` currently has no verified rows). |
| Schema | `WLS` | 9 (3 / 6) | `WLS001`–`WLS009` | Pass. Covers single-file frontmatter, naming, YAML parse, enum values, listing cap, and `.codex/config.toml` validity. |
| Conflict | `WLX` | 5 (2 / 3) | `WLX001`–`WLX005` | Pass. Covers duplicates, cross-host subagent/instruction shadowing, and `WLX005` (`codex-doc-unreadable`), which is confirmed in `WLX` per ADR-0016 §2 & §5 because it reports Codex chain candidate resolution/probe failures alongside chain shadowing. |
| Template | `WLT` | 2 (2 / 0) | `WLT001`–`WLT002` | Pass. `weaft`-only template render and unused-parameter checks. |
| Config | `WLF` | 4 (3 / 1) | `WLF001`–`WLF004` | Pass. Covers `weaft.yaml` `lint:` and `weaft-lint.toml` config diagnostics and notices. |
| Plugin | `WLP` | 15 (15 / 0) | `WLP001`–`WLP015` | Pass. `weaft`-only ADR-0013 plugin package rules; write-blocking errors (`WLP002`, `WLP005`, `WLP006`, `WLP007`, `WLP015`) are non-configurable. |
| Agent Skills | `WLA` | 7 (0 / 7) | `WLA001`–`WLA007` | Pass. Scope category for `--profile portable` per ADR-0016 §2. |
| Prompt | `WLM` | 2 (0 / 2) | `WLM001`–`WLM002` | Pass. Scope category for unmatched explicit prompt files per ADR-0016 §2. |

No rule requires a category move or redirect before the ADR-0011 D15 release gate.
