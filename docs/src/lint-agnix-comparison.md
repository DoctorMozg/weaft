# Linter comparison: `weaft-lint` vs `agnix`

- **Comparison date:** `2026-12-13`
- **6-month revisit checkpoint:** `2027-06-13`
- **`agnix` baseline:** `v0.66.0` (main, checked `2026-12-09`–`2026-12-10`; rule pages `v0.65.1`,
  ~788 rules), as recorded in [ADR-0011](../decisions/0011-standalone-weaft-lint-cli.md) and
  [ADR-0014](../decisions/0014-weaft-lint-capability-codex-shadowing-sourcemap-rules.md).
- **Scope:** `weaft-lint` v1 discovered file kinds (`.claude/skills/*/SKILL.md`,
  `.claude/agents/**/*.md`, `.claude/commands/**/*.md`, `.claude/rules/**/*.md`, `CLAUDE.md`,
  `.claude/CLAUDE.md`, `CLAUDE.local.md`, `AGENTS.md`, `AGENTS.override.md`,
  `.cursor/rules/**/*.mdc`, `.cursor/agents/*.md`, `.opencode/skills/*/SKILL.md`,
  `.opencode/agent/*.md`, `.agents/skills/*/SKILL.md`, and explicit prompt files).

## Positioning summary

`agnix` (Rust, MIT/Apache-2.0) is the largest general linter for agent configuration files. Both
tools attach provenance to rules (`agnix` rule pages include evidence links, "Verified On" dates,
and `MUST`/`SHOULD`/`BEST_PRACTICE` levels; `weaft-lint` rule specs carry `source` URLs,
`checked_on` dates, and `hard`/`recommendation`/`heuristic` bases).

`weaft-lint` differs from `agnix` in five concrete ways within the v1 file set:

1. **Default severity tied to hard host behavior (ADR-0005, ADR-0011 D8):** `weaft-lint` defaults
   a rule to `error` only when a cited host source confirms hard host behavior (e.g., Claude Code
   skipping an invalid subagent, Codex truncating an instruction chain past
   `project_doc_max_bytes`, or Skills API upload rejection under `--profile portable`).
   Recommendations and heuristics default to `warn`. By contrast, `agnix`'s `HIGH`/`MEDIUM`/`LOW`
   tiers express detection certainty rather than host consequence.
2. **Codex chain sizing from the loader and repo config (`WLB004`, `WLS005`, `WLX005`):** `agnix`
   also checks Codex instruction budgets — `CDX-AG-009` flags oversized individual files and
   `CDX-AG-010` sums root-to-directory chains with `AGENTS.override.md` precedence against a fixed
   32 KiB limit ([agnix v0.59.0](https://github.com/agent-sh/agnix/releases/tag/v0.59.0),
   [`codex_chain.rs`][chain]). While `agnix` validates `project_doc_max_bytes` type and
   non-negative range (`CDX-005`) and `project_doc_fallback_filenames` (`CDX-006`), `CDX-AG-009`
   and `CDX-AG-010` still apply that fixed 32 KiB limit independently of those config settings.
   `weaft-lint` goes further by using the effective `.codex/config.toml` configuration in its
   loader model (`codex-rs/core/src/agents_md.rs`, with repo config taking precedence over linter
   `[codex]` config), handling whitespace-only shadowing without charging bytes, matching symlink
   and truncation loader behavior, and reporting unreadable-document or probe failures via
   `WLX005`.
3. **Cross-host shadowing (`WLX003`, `WLX004`):** `weaft-lint` detects subagent name collisions
   across `.cursor/agents/` and `.claude/agents/` when `cursor` is selected (`WLX003`) and
   `AGENTS.md` shadowing `CLAUDE.md` when `opencode` is selected (`WLX004`). `agnix`'s `CC-AG-023`
   compares subagent names only within one `.claude/agents/` tree.
4. **Named tokenizer budgets (`WLB005`, `WLM002`):** `weaft-lint` counts tokens with
   `weaft-hosts`'s named tokenizer (`cl100k_base`) and discloses the approximation. `agnix`
   `v0.66.0` has no tokenizer and estimates tokens as `chars / 4`.
5. **Emitted output verification with source mapping (`--emitted`, `--sourcemap`):**
   `weaft-lint --emitted <host> <dir> --sourcemap <file>` lints `weaft build` output using
   `weaft-hosts` `path_template` layouts and maps findings in merged files (`AGENTS.md`,
   `CLAUDE.md`) back to source artifacts via `weaft build --sourcemap`.

## Coverage by v1 file kind

| v1 file kind | `weaft-lint` rules | `agnix` rule families | Comparison notes |
| --- | --- | --- | --- |
| Claude Code skills (`.claude/skills/*/SKILL.md`) | `WLS004`, `WLS008`, `WLS009`, `WLC008`, `WLB005`, `WLA001`–`WLA007` (with `--profile portable`) | `CC-SK-*`, `AS-*` | `weaft-lint` covers YAML parse (degraded `warn`), documented key/enum validation, the 1,536-char `description` + `when_to_use` listing cap, the 8,000-token skill budget, and opt-in Agent Skills portability. `agnix` covers broader style, prompt-engineering (`PE-*`), and XML/reference checks. |
| Claude Code subagents (`.claude/agents/**/*.md`) | `WLS004`, `WLS006`, `WLS007`, `WLS008`, `WLC008`, `WLX003` (when `cursor` selected) | `CC-AG-*`, `XP-*` | `weaft-lint` enforces hard skip conditions (`WLS004` parse, `WLS006` missing `name`/`description`, `WLS007` name format), enum values (`permissionMode`, `memory`, `effort`, `isolation`, `color`, `experimental.cacheTtl`, `model`), ignored `readonly`/unknown keys on Claude Code (`tools` is accepted on Claude Code and flagged via `WLC008` only when `cursor` is also selected), and Cursor cross-directory shadowing (`WLX003`). `agnix` `CC-AG-023` checks within-directory duplicate names only. |
| Claude Code commands (`.claude/commands/**/*.md`) | `WLS004`, `WLS008`, `WLC008` | `CC-SK-*` | `weaft-lint` checks frontmatter parse, ignored `name`/`paths`/unknown keys, and enum values (`effort`, `context`, `shell`, `model`). `agnix` uses `CC-SK-*` for legacy commands too, including `CC-SK-027` for the same ignored `name` and `paths` frontmatter keys, alongside broader skill/command heuristics. |
| Claude Code rules & memory (`.claude/rules/**/*.md`, `CLAUDE.md`, `.claude/CLAUDE.md`, `CLAUDE.local.md`) | `WLS004`, `WLC008` (rules only), `WLX004` (`CLAUDE.md` when `opencode` selected) | `CC-MEM-*`, `XP-*` | `weaft-lint` checks YAML parse, rule frontmatter (`paths` accepted, other keys ignored via `WLC008`), and OpenCode `AGENTS.md`/`CLAUDE.md` shadowing (`WLX004`). `agnix` covers Claude rules under `CC-MEM-*` (including `CC-MEM-011` for invalid path globs and `CC-MEM-012` for unknown frontmatter keys) plus line-count, section-structure, and `@import`/reference checks (`REF-*`). |
| `AGENTS.md` & `AGENTS.override.md` (and `.codex/config.toml` for chain sizing) | `WLS004`; `WLB004`, `WLS005` (`.codex/config.toml`), `WLX005` (when `codex` selected) | `AGM-*`, `CDX-*`, `XP-*` | `weaft-lint` goes deeper on Codex chain sizing (`.git` root detection, `AGENTS.override.md` shadowing, whitespace-only files, `.codex/config.toml` overrides, fallback filenames, symlink/readability errors via `WLX005`) when `codex` is selected (a native scan containing only `AGENTS.md` infers `agents-md` per `discovery.rs:245,339` and skips Codex chain/config checks per `rules/codex.rs:109`); sibling `AGENTS.md` also triggers `WLX004` on `CLAUDE.md` when `opencode` is selected. `agnix` checks cumulative chains against 32 KiB (`CDX-AG-010`/`CDX-AG-009`), broader `AGENTS.md` content heuristics (`AGM-*`), and general Codex TOML rules (`CDX-*`). |
| Cursor rules & subagents (`.cursor/rules/**/*.mdc`, `.cursor/agents/*.md`) | `WLS004`, `WLC008`, `WLB005` (rules only) | `CUR-*`, `XP-*` | `weaft-lint` checks YAML parse, `alwaysApply: true` ignoring `description`/`globs`, undocumented `tools` on Cursor subagents, the 6,000-token rule budget (`WLB005`), and `.cursor/agents/` shadowing colliding `.claude/agents/` (reported as `WLX003` on the shadowed Claude file). `agnix` covers additional glob-syntax and rule-body checks. |
| OpenCode skills & agents (`.opencode/skills/*/SKILL.md`, `.opencode/agent/*.md`) | `WLS004`, `WLA001`–`WLA007` (skills only, with `--profile portable`) | `OC-*`, `AS-*` | Verified against `opencode v2.4.4` (`U2a_Probe_Opencode_V2`): both singular and plural agent directories load cleanly; all 7 skill keys load cleanly (`name` and `description` take effect; `license`, `compatibility`, `allowed-tools`, and `model` are silently ignored — `allowed-tools` does not constrain execution on OpenCode — and arbitrary `metadata` entries did not appear in `GET /api/skill`, though OpenCode V2 explicitly documents the reserved key `metadata.opencode/autoinvoke: false` to hide a skill from the model's available list in [OpenCode skills frontmatter](https://opencode.ai/docs/skills/#frontmatter)). All 7 rows stay `Accepted` in `keys.rs` for compiler compatibility, citing the [V2 skill migration guide](https://opencode.ai/docs/migrate-v1/#skill-files) (alongside V1's ignored-unknown-fields behavior and the `v2.4.4` probe) for `allowed-tools` and `model`. `agnix` `OC-*` also checks `opencode.json` schema, which is outside `weaft-lint` v1. |
| Shared Agent Skills (`.agents/skills/*/SKILL.md`) | `WLS004`, `WLB005` (when `cursor` selected), `WLA001`–`WLA007` (with `--profile portable`) | `AS-*`, `XP-*` | `weaft-lint` checks YAML parse, Cursor's 6,000-token skill budget when `cursor` is selected (`WLB005`), and Skills API upload constraints under `--profile portable`. Native key rows in `keys.rs` are all `Accepted` and unlisted keys are silent outside `--profile portable`. |
| Explicit prompt files (unmatched paths) | `WLM001`, `WLM002` | `PE-*`, `XML-*` | `weaft-lint` intentionally limits unmatched prompt files to frontmatter parse (`WLM001`) and 5,000-token heuristic sizing (`WLM002`). |

## Explicit gaps (`agnix` covers; `weaft-lint` v1 omits or defers)

Repos that rely on the following file kinds or features still benefit from running `agnix`
alongside `weaft-lint`:

- **Out-of-scope file kinds in v1:** Claude Code hooks and `settings.json`, `.mcp.json` (`MCP-*`),
  GitHub Copilot instructions/prompts, Codex `.codex/agents/*.toml`, OpenCode `opencode.json`,
  Kiro (`KR-*`), Gemini (`GM-*`), and Antigravity (`AGY-*`, not selectable in `weaft-lint` until
  its layout is researched).
- **Plural OpenCode agent directory (`.opencode/agents/*.md`):** `weaft-lint` v1 discovers legacy
  singular `.opencode/agent/*.md` (matching ADR-0013:677) and does not yet scan plural
  `.opencode/agents/*.md`, even though `opencode v2.4.4` loads both.
- **Content and prompt-engineering heuristics:** `agnix`'s `PE-*`, `XML-*`, `REF-*`, `VER-*`, and
  `WS-*` families (broken markdown references, XML tag balance, vague prompt phrasing, version pin
  checks, whitespace style). `weaft-lint` intentionally omits subjective prose checks so findings
  stay tied to documented host behavior or explicit budgets.
- **Output and editor integrations:** SARIF output (deferred in ADR-0011 D12 to avoid adding a
  SARIF crate; `weaft-lint` ships `text`, `json`, and `github`), inline suppression comments
  (deferred in ADR-0011 D11), `.gitignore` walking (deferred in ADR-0011 D1), and auto-fix.
- **Licensing:** `agnix` is MIT/Apache-2.0; `weaft-lint` and `weaft-hosts` ship under AGPL-3.0-only
  with a commercial dual-licence option (ADR-0011 D14).

## Six-month revisit checkpoint (`2027-06-13`)

Per ADR-0011 Decision 15 and Positioning, this comparison must be repeated on **`2027-06-13`** (six
months after `2026-12-13`, or six months after the first crates.io release if later).

**Retirement-toward-P2a trigger criteria (ADR-0011 D15):**

- Re-check every `weaft-lint` discovery entry and read-side key/value table row against current
  host docs for Claude Code, Cursor / Grok Build, Codex, OpenCode, and Agent Skills.
- Re-compare v1 file-kind coverage against current `agnix` and `claude plugin validate`.
- **Approved retirement trigger:** If `weaft-lint`'s general schema/frontmatter catalogue has
  fallen behind host docs for the file kinds it covers, **retire general schema rules** (keeping
  retired IDs accepted as no-ops with `WLF003` deprecation notices per ADR-0011 D15 / ADR-0016 §4)
  and narrow `weaft-lint` toward **P2a** (cross-host capability, shadowing, Codex chain sizing,
  and `--emitted`/`--sourcemap` verification).

Separately from the approved trigger above, the revisit should note the ongoing maintenance
tradeoff of single-file schema parity versus keeping one config and binary, as discussed in
ADR-0011.

## ADR-0016 pre-gate category-fit audit (`crates/weaft-hosts/src/rules.rs`)

Per ADR-0016 Confirmation ("Before ADR-0011's gate, with weaft-lint: The full registry is reviewed
for category fit"), all **58 live rules** in `crates/weaft-hosts/src/rules.rs` (35 owned by
`weaft`, 23 owned by `weaft-lint`) were audited on `2026-12-13`:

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

[chain]: https://github.com/agent-sh/agnix/blob/main/crates/agnix-core/src/rules/codex_chain.rs
