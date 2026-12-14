---
status: "accepted"
date: 2026-12-14
deciders: drmozg
consulted: gov-program critic panel
informed: weaft maintainers, mozg-pipelines plugin maintainers
---

# Manifest and marketplace fields, plugin dependencies on hosts without them, and the Codex manifest path

<!-- mz-gov:agdr start -->
agdr_id: agdr-0034
timestamp: 2026-12-14T07:06:22Z
agent: gov-artifact-writer
model: gpt-6.2-sol
trigger: user-prompt
status: accepted
human_signoff: drmozg@2026-12-14T11:01:39Z
<!-- mz-gov:agdr end -->

## Context and Problem Statement

`plugin.yaml` is a closed schema. `PluginManifest` in `crates/weaft-core/src/plugin/mod.rs` is `#[serde(deny_unknown_fields)]` and allows `description`, `version`, `targets`, `mcp_servers`, `parameters`, `author`, `homepage`, `repository`, `license`, `keywords` and `dependencies`. `Marketplace`, `Owner`, `Author` and `PluginTargets` are closed the same way. `build_manifest_json` in `crates/weaft-targets/src/package.rs` writes a fixed key set (`author`, `dependencies` when the host's `ManifestRules.dependencies` is true, `description`, `homepage`, `license`, `repository`, `version`, `keywords`, `name`). `build_index_json` writes `name`, `owner` and per-plugin entries with `description`, `name`, `source` and `version` (research: research.md, "Code: G9 Manifest fields" (a)). ADR-0013 §10 and §11 (`../decisions/0013-plugin-packages.md`) fixed those sets and rejected passthrough (Q-meta). Any new key needs ADR-level sign-off (ADR-0012 item 6, `../decisions/0012-plugin-collections.md`; ADR-0013 §11 and §12).

The old renderers wrote more metadata than that, and the port needs it (GAPS.md G9):

- Claude `plugin.json`: `displayName`, `documentationUrl`, `supportUrl`, `privacyPolicyUrl`, `termsOfServiceUrl` (`claude-mozg-pipelines/plugins/mz-base/.claude-plugin/plugin.json`). Claude `marketplace.json`: `metadata.description`, `metadata.version` and a per-plugin `category` (`"development"`).
- Codex: an Agent Plugins root `plugin.json` with `$schema` and `extensions["com.openai"].interface` holding `displayName`, `shortDescription`, `longDescription`, `developerName`, `category` (`"Developer Tools"`), `capabilities` and `defaultPrompt` (`rendering.py::_write_manifest`, l.533-552).
- Antigravity: `displayName` and `logo` (`antigravity_rendering.py::_write_manifest`, l.979-993).
- Codex and Antigravity: a `mozg-dependencies.json` side file (`render_common.py`, l.240-276) with `schema_version: 1` and one install instruction per dependency. Generated Codex and Antigravity delegation prose cited it ("as declared in mozg-dependencies.json", `rendering.py` l.642, `antigravity_rendering.py` l.1083).

Today weaft drops a declared `dependencies` list on every host except Claude without saying so. Codex `MANIFEST_RULES` has `dependencies: false` and nothing reports the loss. ADR-0018 (`../decisions/0018-embedded-weaft-lint-and-extended-rules.md`, "Discovery and plugin dependencies") emits the list to Claude only and says nothing about other hosts.

The Codex manifest path is also unsettled on the record. weaft writes `.codex-plugin/plugin.json` (`CODEX.package` in `crates/weaft-hosts/src/capability.rs`). ADR-0013 §10 still says "codex `plugin.json`". The ADR-0013 Amendment (2026-12-12) §2 moved the path to `.codex-plugin/plugin.json`, but that amendment is `proposed` and its sign-off is PENDING. Its stated reason, "Codex `0.173.0` ignores root `plugin.json`", is only half right (research: research/R1-codex-manifest-hooks.md, "Key Findings 2").

The question: which new manifest and index fields does the source carry, where are they emitted, what happens to dependencies on hosts with no dependency field, and which Codex manifest path and format are authoritative?

## Decision Drivers

- **Parity** (brief priority 1). Installed packages carry the listing metadata the old renderers wrote, wherever the host reads it.
- **Matrix as data** (brief priority 2, ADR-0002). Which host takes which field, under which key, is per-host data. Per-host code branches are not.
- **Honest diagnostics.** A value the author set that a host cannot carry draws a warning naming the field, the plugin and the host. weaft never writes a key the host's validator reports as unknown. Antigravity's validator reports unknown keys, and by its own severity definitions that is a warning that fails `--strict` (research: research/R7-icon-antigravity-manifest.md, "Key Findings 5").
- **Determinism.** Manifests and indexes stay byte-identical across runs (`crates/weaft-cli/tests/determinism.rs`).
- **One-way source keys.** A `plugin.yaml` key cannot be withdrawn after release without breaking sources (ADR-0012 item 6, ADR-0013 §11). Add the fewest keys that meet parity, and type every one of them.
- **Installed Codex behavior over path parity** (C94). The Codex manifest must make skills, metadata and plugin hooks load on the Codex versions weaft supports.

## Considered Options

Field model:

- **F1. Typed per-field keys**, emitted where the host's manifest defines the field, with a warning on every other package host. Codex-only `interface` fields sit in a typed `targets.codex.interface` block (the proposal).
- **F0. Keep the fixed manifest fields.** Preserves today's source contract and bytes, and leaves requested listing metadata and dependency drops unrepresented.
- **F1-Claude. Typed Claude-specific placement.** Put `documentation_url`, `support_url` and the Claude marketplace category in a typed `targets.claude-code` block. Keep genuinely shared fields top-level.
- **F2. Per-host raw blocks**, such as `targets.<host>.manifest: { ... }`, merged verbatim into that host's manifest.

Dependencies on hosts without a dependency field:

- **D-0. Keep silent omission.** Avoid new diagnostics while leaving authors unaware of missing dependency metadata.
- **D-a. Drop with a warning** (the proposal).
- **D-b. Write a weaft side file** (`mozg-dependencies.json` or a renamed equivalent) into each package.

Codex manifest path and format:

- **X1. Legacy `.codex-plugin/plugin.json`**, the current output.
- **X2. Root Agent Plugins `plugin.json`** with the agent-plugins.org `$schema` and `extensions["com.openai"]`, the old renderer's form.
- **X3. Both files.**

## Decision Outcome

Chosen options: **F1**, **D-a** and **X1**.

**F1 over F2.** F2 is the passthrough ADR-0013 Q-meta already rejected: unvalidated, host-specific, and rejected by strict schemas. It also defeats [ADR-0026](0026-antigravity-plugin-packages.md)'s documented-keys check. A raw block can put any key into the Antigravity manifest and fail `--strict`. F1 shares values across hosts where their fields mean the same thing. One `privacy_policy_url` feeds Claude's `privacyPolicyUrl` and Codex's `interface.privacyPolicyURL`. One `display_name` feeds Claude `displayName`, Codex `interface.displayName` and Antigravity `displayName`. Each value is written once, validated once, and the drop warning comes from the same table as emission. F2's real advantage is that a new host field needs no weaft release. Against a one-way source schema, that is the wrong trade.

**F1 over F0 and F1-Claude.** F0 leaves the metadata gap open. Typed host blocks avoid warnings for values intended only for Claude, and would be preferable for a source that wants to express such restricted intent. Keep the top-level fields as portable listing metadata requests, including documentation and support URLs that currently have one verified consumer. That lets another host read an already-authored field when its format gains support, and warnings show which metadata a multi-host distribution omits today. This makes the top-level placement a public source commitment. Codex and Claude categories already use distinct vocabularies, so keep the Codex category in its typed native block. Deriving `long_description` from `description` or `developer_name` from `author.name` would reduce repetition but can misstate scope or attribution. Keep explicit values, including when a field is omitted.

**D-a over D-b.** No host reads the side file. Codex has no plugin-to-plugin dependency mechanism in its docs, the Agent Plugins spec or its manifest struct. Antigravity documents none either (research: research.md, "Api: Codex" 3; "Api: Antigravity" Key Findings 1). The old file's one in-package consumer was the generated delegation prose. [ADR-0033](0033-codex-subagent-packaging.md) replaces that prose and copies every dependency role a skill dispatches into the dispatching package, so the package no longer needs a pointer to its dependencies at run time. A side file would also create a new weaft-owned format that outlives the release that introduces it. Its only reader would be an installer outside the compiler (M5, G9). Codex self-contained role references come from D13. Antigravity still needs the required native dependency packages installed, as documented in the port README.

**X1 over X2 and X3.** Codex reads root `plugin.json` only when its `$schema` starts with `https://agent-plugins.org/schemas/`. Otherwise it falls through to `.codex-plugin/plugin.json` and reads it in Legacy format (research: research/R1-codex-manifest-hooks.md, "Key Findings 1"). The deciding difference is hooks:

| | X1 Legacy `.codex-plugin/plugin.json` | X2 Root Agent Plugins `plugin.json` |
| --- | --- | --- |
| Plugin hooks | Top-level `hooks` key, or auto-discovered `hooks/hooks.json`, on every checked version (0.173.0, 0.174.0, 0.175.0, 0.177.4; 0.146-0.172 inferred) | None at all up to 0.174.0. From 0.175.0 (released 2026-12-09), only an explicit inline `extensions["com.openai"].hooks`, with no default discovery |
| Skill discovery | Recursive | Direct children only |
| Default MCP file | `.mcp.json` | `./mcp.json` |
| Listing metadata | Top-level `interface` | `extensions["com.openai"].interface` |
| `$schema` | Not read | Required; `null` optional fields rejected |
| Current weaft output | Yes; the amendment verified it live on `codex 0.173.0` | No; a layout change |

(research: research/R1-codex-manifest-hooks.md, "Key Findings 4", "Key Findings 7")

X1 loads hooks on every version checked. X2 would set a floor of a five-day-old release for [ADR-0027](0027-structured-hooks.md)'s hooks and change two discovery defaults. X3 adds portable Agent Plugins metadata but improves no checked version's hook support. With `$schema` present, root wins and the overlay's `hooks` key is discarded. Without it, the root file is dead weight (research: research/R1-codex-manifest-hooks.md, "Key Findings 6").

### Determinations

1. **New `plugin.yaml` keys** (C79). All are optional and typed, and `PluginManifest` stays `deny_unknown_fields`:

   | Key | Type | Validation (`weaft::plugin::manifest_value`, WLP006) |
   | --- | --- | --- |
   | `display_name` | string | non-empty |
   | `category` | string | non-empty; free-form (Claude's entry `category` is free-form) |
   | `documentation_url`, `support_url`, `privacy_policy_url`, `terms_of_service_url` | string | `https://` URL. Claude's docs require `https://` for the directory fields (research: research.md, "Api: Claude Code" 2.2). The existing `is_valid_url` scheme check is too loose for them. |
   | `targets.codex.interface` | typed map, `deny_unknown_fields`: `short_description`, `long_description`, `developer_name`, `category`, `capabilities` (string list), `default_prompt` (string list), `website_url`, `brand_color` | `website_url` as `https://` URL; `brand_color` as `#RRGGBB` hex |

   `PluginTargets` gains an optional `codex` entry holding `interface`. Per-host settings then live under `targets.<host>`, the same convention artifact frontmatter uses for override blocks. Source keys are snake_case. Host keys keep each host's casing, which is deliberate: Claude `privacyPolicyUrl`, Codex `privacyPolicyURL`.

   **No `icon` key.** C79's `icon` is met by [ADR-0025](0025-plugin-level-files.md)'s fixed-name `icon.<ext>` file at the plugin root. The manifest value uses the optional resolved icon destination from [ADR-0025](0025-plugin-level-files.md) (determination 2), so the file and the key that names it come from one source. A second, author-written path could disagree with the shipped file. This narrows C79's wording: "`icon`" is a manifest field weaft writes, not a source key.

   Not added: `interface.logo`, `interface.composerIcon`, `interface.logo_dark` and `screenshots`. The old renderer shipped no Codex icon, so Codex `icon_path` stays `None` as [ADR-0025](0025-plugin-level-files.md) set it. Antigravity `suggestedPrompts` is not added either, because the old renderer did not write it. Each can come later through the same table under its own sign-off. Codex 0.173.0 and 0.177.4 collapse whitespace, discard blank or over-512-Unicode-scalar prompts and retain at most three valid prompts. Under WLP006, reject an authored Codex list with more than three entries, an entry that normalizes to empty, or an entry longer than 512 Unicode scalars after the same whitespace normalization. Name the authored plugin, field and invalid list position where applicable. Emit admitted strings as authored and verify the normalized values Codex displays. [0.173.0 parser](https://github.com/openai/codex/blob/rust-v0.173.0/codex-rs/core-plugins/src/manifest.rs#L447-L518), [0.177.4 parser](https://github.com/openai/codex/blob/rust-v0.177.4/codex-rs/core-plugins/src/manifest.rs#L447-L518)

   No derived defaults. `long_description` does not fall back to `description`, and `developer_name` does not fall back to `author.name`, as the old renderer's did. The manifest holds exactly what the author wrote, so output can be predicted from `plugin.yaml` without per-host derivation code. For parity the port sets these values explicitly.

2. **Emission table** (C80). `ManifestRules` gains a per-host field table: canonical field → host key path → value form. Retain D8's top-level manifest key check. Independently pin expected nested interface and marketplace paths and values, so an incorrectly spelled destination cannot be approved by the same table that writes it. The existing `dependencies: bool` folds into the table, so the dependency warning (determination 4) comes from the same rule as every other field:

   | Source | claude-code `.claude-plugin/plugin.json` | claude-code index entry | codex `.codex-plugin/plugin.json` | antigravity `plugin.json` ([ADR-0026](0026-antigravity-plugin-packages.md)) | cursor, opencode |
   | --- | --- | --- | --- | --- | --- |
   | `display_name` | `displayName` | none | `interface.displayName` | `displayName` | warn |
   | icon file ([ADR-0025](0025-plugin-level-files.md)) | `icon`: `"./" + icon_path` | none | none (`icon_path` `None`) | `logo`: `icon_path` as a bare relative path, the old renderer's and the docs example's form | none (`icon_path` `None`) |
   | `documentation_url` | `documentationUrl` | none | warn | warn | warn |
   | `support_url` | `supportUrl` | none | warn | warn | warn |
   | `privacy_policy_url` | `privacyPolicyUrl` | none | `interface.privacyPolicyURL` | warn | warn |
   | `terms_of_service_url` | `termsOfServiceUrl` | none | `interface.termsOfServiceURL` | warn | warn |
   | `category` | none | `category` | warn; hint names `targets.codex.interface.category` | warn | warn |
   | `targets.codex.interface.category` | not read | not read | `interface.category` and Codex index entry `category` | not read | not read |
   | other `targets.codex.interface.*` | not read | not read | `interface.{shortDescription, longDescription, developerName, capabilities, websiteURL, defaultPrompt, brandColor}` | not read | not read |
   | `dependencies` | `dependencies` (ADR-0018) | none | warn | warn | warn |

   - The Claude directory fields go to `plugin.json` only. Claude's validator reports them as unknown in a marketplace entry (research: research.md, "Api: Claude Code" 2.2; research/R7-icon-antigravity-manifest.md, "Key Findings 1"). `category` goes to the index entry only, because it is an entry field and not a `plugin.json` field (research: research.md, "Api: Claude Code" 2.1, 2.5).
   - Codex's `interface` object is written when any of its inputs is set. Top-level `category` does not flow into `interface.category`, because the vocabularies differ: the old values were `"development"` for Claude and `"Developer Tools"` for Codex. The Codex warning names the block key that would carry it.
   - The chosen, emitted icon destination is an optional package input supplied after D5 selection. Assert that a supplied path is in the final package inventory. Derive the Claude and Antigravity manifest references from that path. Icon absence leaves the field absent, and an icon alone never qualifies a package. The capability path template cannot serve as the resolved path. A row marked "none" refers to a field supplied at another level or to the following icon exception.

   - **Icon diagnostics.** The selected matrix keeps Codex `icon_path` at `None`, preserving the legacy port’s package shape. If a selected package has an authored icon that the host cannot place, [ADR-0025](0025-plugin-level-files.md) reports the source path through `plugin-files-skipped`, its grouped, non-escalating file-placement advisory. The placement pass can list the README and icon in one Cursor or OpenCode package finding. The manifest-field pass leaves that file reporting to D5. A diagnostic coverage change uses the shared placement pass, its fixtures and rule reference, with no source or package migration. A silent omission would preserve a quieter default but would leave an authored source file unaccounted for under C13 (G6). Adding Codex icon support would require a manifest-field and layout decision, with independent installed evidence.
   - When authored, copy `targets.codex.interface.category` into the Codex marketplace entry as well as the manifest interface. Both tagged marketplace readers accept an absent category and prefer a supplied index category. Omission would preserve old bytes for authored categories but would skip the documented listing field. Emitting from the same typed native value keeps both views aligned. Omit the index field when absent and preserve existing bytes in that case. [0.173.0 marketplace reader](https://github.com/openai/codex/blob/rust-v0.173.0/codex-rs/core-plugins/src/marketplace.rs#L892-L903), [0.177.4 marketplace reader](https://github.com/openai/codex/blob/rust-v0.177.4/codex-rs/core-plugins/src/marketplace.rs#L881-L892)
   - Hosts without a package format (agents-md, pi, and antigravity until [ADR-0026](0026-antigravity-plugin-packages.md) lands) attempt nothing and warn nothing, as in [ADR-0025](0025-plugin-level-files.md). A plugin excluded from a host by `targets.supported` draws no warning for that host.
   - Absent values are omitted. Keys serialize in `serde_json`'s sorted order, nested `interface` included. The manifest and index are byte-identical when none of the new values, including a selected icon or marketplace metadata, are present.

3. **Marketplace index** (C81). `weaft.yaml`'s `marketplace:` gains optional `description` and `version`. The Claude index writes them as `metadata.description` and `metadata.version`, the old renderer's form. Claude documents this location as an alternate to the top-level keys, and neither form is deprecated (research: research.md, "Api: Claude Code" 2.5). `version` is semver-checked under WLP006. Each Claude index entry gains `category` from the plugin's `category`. The Codex and Cursor indexes do not take `marketplace.description` or `marketplace.version`. Each selected host that writes an index without support for an authored marketplace value draws one warning per field. Filtered commands omit index-scoped findings when they omit the index; package-scoped findings still cover the selected package. WLP018 continues comparing `metadata.version` against local plugin versions under the authoring profile, including valid independent version numbers. Claude `renames`, also listed in GAPS.md G9, is not added. It is append-only marketplace history rather than plugin metadata, and a chain that does not resolve fails `validate` (research: research.md, "Api: Claude Code" 2.6). It needs its own decision.

4. **Drop warning** (C80, C82). An authored listed metadata field or dependency with no supported destination for a host that builds the plugin draws a warning. Existing omissions outside this field set keep their behavior. There is one warning per (host, field), naming every affected plugin in sorted order, plus the hint where one exists. Grouping keeps the port at a handful of lines instead of one per plugin and field: 14 plugins × 2 URL fields × 2 hosts would be 56 lines. The warning gets a new `WLP` rule, `<to be assigned>`, configurable and not escalated by `--strict`, with the same columns as WLP012 `target-skipped`. Compare returning files and warnings together from the public target trait with collecting advisories in the existing shared package stage. An atomic return would give direct trait callers the same diagnostics in one operation but would change all host implementations and consumers. The requested advisory behavior is on the compiler command paths. Keep the trait result and its fatal error channel. Have the common package stage call a shared metadata diagnostic pass using the same host rules consumed by JSON manifest writers and defining eligibility for the OpenCode inline writer. Its inputs are selected packages, final inventory and the selected index. The stage retains warnings with successful files through directory build, host ZIP, preview and lint. Under filtering, continue package warnings and omit index warnings when no index is written. Existing category-level lint configuration can suppress or promote the advisory, including on pre-existing dependency declarations. Build, host ZIP and preview retain successful files with the advisory. Direct Rust callers retain the writer return and can use the shared diagnostic pass. Only successful diagnostic delivery changes here. Before the first package-shipping tag this can ship as the initial behavior. After it, use ADR-0013 §12 release and migration notes and the one-release WLP008 notice for changed shapes.

5. **Dependencies on Codex and Antigravity** (C82, C83). They are dropped with determination 4's warning. No `mozg-dependencies.json` or other side file is written. Claude emission is unchanged from ADR-0018, and WLP016 keeps its Claude-only scope. Cursor and opencode warn under the same rule, since neither manifest field set carries `dependencies`.

6. **Codex manifest path and format** (C93, C94). The authoritative Codex manifest is `.codex-plugin/plugin.json` in Legacy format, at `dist/codex/plugins/<p>/.codex-plugin/plugin.json`:
   - weaft writes no root `plugin.json` into a Codex package and no `$schema` into the Codex manifest. Publish from a clean staged tree and reject any root `plugin.json` entry in the staged Codex package, including a schema-qualified file, symlink or nonregular entry. Retain the known-good installed generation. Activation and restoration use the verified version bump or reinstall procedure for the selected manifest format. [ADR-0026](0026-antigravity-plugin-packages.md)'s `ManifestRules.schema` is `None` for Codex.
   - Codex listing metadata goes in the top-level `interface` object (determination 2). Under Legacy, the hooks reference is the top-level `hooks` key. Whether weaft writes it explicitly or relies on `hooks/hooks.json` auto-discovery is [ADR-0027](0027-structured-hooks.md)'s decision. R1 notes an explicit value is harmless and guards against a future change to default discovery.
   - **Minimum Codex version: 0.173.0.** That is the version the amendment verified live, and the lowest version R1 read for both detection and Legacy hook loading. Versions 0.146-0.172 are expected to work but unverified, and weaft does not claim them. The release notes and the codex section of the docs state the floor.
   - C94 is reworded. The old root path is not kept for parity, because parity targets installed behavior. On 0.173 the old renderer's root manifest, with `$schema`, loaded no plugin hooks at all. Legacy loads them on every checked version.
   - **Revisit trigger.** A Codex deprecation notice for the Legacy format, which the docs call a "compatibility fallback" with no removal notice found (research: research/R1-codex-manifest-hooks.md, "Risks and Uncertainties"). A move to X2 would then be a shape change under ADR-0013 §12, with a floor of 0.175.0, `extensions["com.openai"]` for `interface` and hooks, and a `./mcp.json` MCP default for any future Codex MCP cell.

7. **How the ADR-0013 amendment's Codex question closes.** The amendment's §2 "Manifest path amended (items 3 & 10)" bullet is decided by this ADR, not by the amendment's pending sign-off. When this ADR is accepted:
   - ADR-0013 §3’s Codex manifest-location column and §10’s Codex field-set path are superseded by determination 6. Other §3 columns stand.
   - The amendment bullet gets a one-line pointer, "Decided by ADR-NNNN (Legacy `.codex-plugin/plugin.json`, Codex ≥ 0.173.0)". Its factual claim is corrected to "Codex ignores a root `plugin.json` that lacks an agent-plugins.org `$schema`".
   - The amendment's other parts are not covered and keep their own pending sign-off: §1 flat `{{ plugin.* }}`, the namespace probe, §3 gate lift and the waivers.

8. **Scope of the change** (C7, consequence). It touches the source format (new `plugin.yaml` and `marketplace:` keys), the package writers and public package inputs (`ManifestRules` field table, `build_manifest_json`, `build_index_json`, `Target::package_files`) and lint (one new rule plus `RULES_REFERENCE`). It does not touch the capability matrix cells, the emit stage or any `ArtifactKind`.

### Amendments to existing records

- **ADR-0012 item 6 and ADR-0013 §11: extended.** `plugin.yaml`'s closed key list gains `display_name`, `category`, the four directory URLs and `targets.codex.interface`. `weaft.yaml` `marketplace:` gains `description` and `version`. No passthrough, as before (Q-meta stands). New WLP006 value rules: `https://` for the directory URLs and `website_url`, hex for `brand_color`, semver for `marketplace.version`.
- **ADR-0013 §3 and §10: manifest location superseded.** Section 3’s Codex row changes only its manifest-location column to the Legacy path.
- **ADR-0013 §10: extended.** The field sets grow per determination 2, and the Claude index gains `metadata` and entry `category`, and the Codex index gains its native entry `category`. Update the package input contract with its optional resolved icon path. Keep the trait result signature and route advisories through the common package stage. The codex line's path "`plugin.json`" is superseded by `.codex-plugin/plugin.json` in Legacy format (determination 6).
- **ADR-0013 Amendment (2026-12-12) §2, manifest-path bullet: decided here** (determination 7). This ADR does not sign the rest of the amendment.
- **ADR-0018 "Discovery and plugin dependencies": extended.** "Emit a nonempty array only to Claude's `.claude-plugin/plugin.json`" stands. Every other package host now warns (determination 5) instead of dropping silently.

### Consequences

- Good, because the port's Claude, Codex and Antigravity packages regain the listing metadata the old renderers wrote, from one typed source.
- Good, because shared values (display name, privacy and terms URLs) are written once and land under each host's own key and casing.
- Good, because the field table drives both emission and warnings, and [ADR-0026](0026-antigravity-plugin-packages.md)'s keys-subset test makes "never write an unknown manifest key" a checked property for the new fields.
- Good, because a declared dependency no longer vanishes silently on Codex.
- Good, because the Codex path question gets a signed answer with a version floor and a revisit trigger.
- Bad, because plugin fields, marketplace fields and the configurable warning selector are public from the first package-shipping tag, including a release candidate. Retirement follows the source and rule deprecation procedures. Rollback pairs the earlier compiler with compatible source and lint configuration, or restores the retained package generation under ADR-0013 §12.
- Bad, because an older weaft rejects a `plugin.yaml` that uses the new keys (`deny_unknown_fields`).
- Bad, because authors repeat `developer_name` and `long_description` per plugin where the old renderer derived them.
- Bad, because builds that declare `dependencies` and select Codex now print a warning that was absent before.
- Bad, because weaft stays on a format Codex calls a "compatibility fallback". Determination 6's revisit trigger exists for that reason.
- Neutral, because the installed tree loses `mozg-dependencies.json`. No host read it, and [ADR-0033](0033-codex-subagent-packaging.md) removes the prose that cited it.

### Affected code and tests

- `crates/weaft-core/src/plugin/mod.rs`: new `PluginManifest` fields; `PluginTargets.codex` with a `CodexInterface` struct (`deny_unknown_fields`); `Marketplace.description` and `version`. Parse tests for each key, unknown keys inside `interface`, and an unknown host under `targets`.
- `crates/weaft-targets/src/package.rs`: the `ManifestRules` field table; `build_manifest_json` writes from the table and reads D5's optional resolved icon destination on the package input. Update `PluginPackage` constructors for this new path and propagate it from the final inventory; `build_index_json` writes `metadata` and the entry `category`; `validate_manifest_values` adds the new value rules; the drop warning. Existing goldens (`claude_manifest_full_golden`, `claude_manifest_minimal`, `cursor_manifest_drops_author_url`, `codex_requires_version_description_author`, `index_sorted_skips_empty_and_styles_source`) stay byte-identical. New goldens cover a full Claude manifest with directory fields and icon, a Codex manifest with `interface`, an Antigravity manifest with `displayName` and `logo`, and a Claude index with `metadata` and `category`.
- `crates/weaft-targets/src/claude_code.rs`, `codex.rs`, `cursor.rs`, `opencode_plugin.rs`, and `antigravity.rs` with [ADR-0026](0026-antigravity-plugin-packages.md): per-host `MANIFEST_RULES` tables.
- `crates/weaft-hosts/src/rules.rs`: the new WLP rule. `crates/weaft-lint` `RULES_REFERENCE` is regenerated (`WEAFT_LINT_BLESS=1 cargo test -p weaft-lint rules_reference`), along with the lint rule docs.
- `crates/weaft-hosts/src/capability.rs` and `capability/plugin_scope.rs`: no change. `CODEX.package` already names `.codex-plugin/plugin.json`, and `package_specs_match_adr_0013` keeps pinning it.
- `crates/weaft-cli/tests/package_tests.rs` (`install_fixture_dist_golden`) and `crates/weaft-cli/tests/determinism.rs`: unchanged while `examples/plugin-collection` sets none of the new keys. If the example gains them, the snapshot diff is reviewed under `INSTA_UPDATE=always`.
- `registry_consistency.rs` constructs `PluginPackage`. Update it, the CLI package-stage constructor, target fixtures and direct trait caller documentation for the optional resolved icon field. Update public `PluginManifest`, `PluginTargets` and `Marketplace` construction sites for their new typed fields. The workspace minor release rule covers affected public Rust inputs. YAML compatibility and emitted-byte parity follow their separate source and emission rules.

### Confirmation

Gathered by research, with no build or host run in this program:

- The current closed schema, writer key set and Codex `dependencies: false` with no warning (code read above; research: research.md, "Code: G9" (a)).
- The old renderers' field sets and the side file (`rendering.py`, `antigravity_rendering.py`, `render_common.py`, the mz-base `plugin.json` and `marketplace.json`).
- Codex detection order, the Legacy vs Agent Plugins hook gating per version, and the format defaults, read from tagged source (research: research/R1-codex-manifest-hooks.md, "Key Findings 1-7").
- Claude's directory fields being `plugin.json`-only and the v2.1.281 validator floor. Antigravity's 20-key list and unknown-key severity, the latter inferred (research: research/R7-icon-antigravity-manifest.md, "Key Findings 1", "Key Findings 5").

Checks for implementation, through normal entry points:

- `weaft build --manifest-path <port>` (default and `--param t3=true`), with the port's `plugin.yaml` files carrying the new keys:
  - `dist/claude-code/plugins/<p>/.claude-plugin/plugin.json` matches the old mz-base manifest's key set plus `icon: "./.claude-plugin/icon.png"`.
  - `dist/claude-code/.claude-plugin/marketplace.json` has `metadata.{description,version}` and per-entry `category`.
  - `dist/codex/plugins/<p>/.codex-plugin/plugin.json` has a top-level `interface` equal to the old renderer's values, has no `$schema`, and no root `plugin.json` exists in any Codex package.
  - With [ADR-0026](0026-antigravity-plugin-packages.md), the Antigravity `plugin.json` has `displayName` and `logo: "assets/logo.png"`.
  - The build prints one grouped drop warning per (host, field) and no per-plugin repeats.
- `claude plugin validate --strict` on each Claude package and on the marketplace root passes on Claude Code ≥ 2.1.281 (the amendment's `claude 2.1.345` qualifies). Remains to be run.
- On `codex 0.173.0` and on the latest release (0.177.4 when researched): `codex plugin add <p>@<marketplace>` from the built marketplace installs the plugin, the cached manifest keeps `interface`, and the plugin list shows `displayName`. That Legacy reads top-level `interface` rests on the manifest struct and the overlay rule (research: research.md, "Api: Codex" 1; research/R1-codex-manifest-hooks.md, "Key Findings 3"). It has not been observed live: `<unconfirmed: R1>`. With [ADR-0027](0027-structured-hooks.md)'s hooks present, a hook fires on both versions.
- Validate the exact populated Antigravity candidate with native strict validation and the pinned Python manifest parser from D8 before claiming existing-profile bridge compatibility. Confirm there is no unknown-key warning and the manifest excludes Claude-only keys. Both live checks remain pending.
- Fixture collection: plugin A declares `dependencies: [b]`, `documentation_url` and `category`, and selects claude-code, codex and cursor. Claude's manifest carries `dependencies` and `documentationUrl`, and its index carries `category`. Codex and Cursor each warn once for `dependencies` and `documentation_url`, naming `a`. Codex also warns for `category`, with the `targets.codex.interface.category` hint. No `*-dependencies.json` file exists anywhere in `dist/`. `weaft lint` reports the same warnings under the new rule ID.
- For 0.173.0 and the chosen current Codex floor/ceiling fixtures, compare index and effective listing category with and without the native authored value, including absent-category byte parity. Verify Legacy loads the expected hooks from clean staging. Seed the old renderer's schema-qualified root manifest as the installed generation under the same identity. Reinstall or version-bump into clean Legacy output, verify the loaded manifest and expected hooks and restore the old generation through the same publication route. For a repository marketplace, verify the restored active cache under a fresh version. For local-path installs verify owner reinstall. A stale root manifest entry fails the clean-staging check, including a symlink or nonregular entry.
- Check three and four Codex default prompts, 512 and 513 Unicode scalars after normalization, blank prompts, repeated whitespace and multibyte text. Verify effective normalized interface values in addition to installed manifest bytes. Use independently expected manifest and marketplace paths for every authored field. Confirm the host recognizes all promised Codex interface values, including those intentionally normalized by its parser.
- Exercise icons absent, `.png` and one other admitted extension in Claude and Antigravity manifests. Confirm each selected path names a copied output and the no-artifact fixture still builds no package. Pass a root icon through a Codex-selected fixture and assert no Codex icon or pointer and exactly one [ADR-0025](0025-plugin-level-files.md) file-placement advisory naming the host, plugin and icon path, with zero icon-related manifest-metadata findings. Repeat on package-file-disabled hosts with an icon and README to confirm the shared warning and absence of a second manifest-metadata warning. Exercise grouped warnings with OpenCode inline output, directory build, unfiltered host ZIP, preview and lint. Cover plugin filtering in directory build, preview and lint. Assert intact files, one sorted manifest-metadata warning per applicable field and host, one `plugin-files-skipped` advisory per affected emitted plugin and host, and no index warning when the selected output has no index. An independent marketplace version produces the existing WLP018 authoring finding.
- Value errors: `documentation_url: http://x`, `brand_color: red` and `marketplace.version: 1.0` each fail with WLP006, naming the plugin, host and field. An unknown key under `targets.codex.interface` fails parse.
- Neighboring behavior: `weaft build --manifest-path examples/plugin-collection` and `examples/quickstart` are byte-identical to before. `crates/weaft-cli/tests/determinism.rs` passes with a two-plugin fixture that sets every new key.

## Pros and Cons of the Options

### F1. Typed per-field keys with a typed Codex `interface` block (chosen)

- Good, because every value is validated where it enters (URL scheme, hex, semver) and fits Antigravity's strict schema.
- Good, because one value feeds every host field with the same meaning, under that host's casing.
- Good, because the drop warning comes from the same table as emission, so a dropped value cannot go unreported.
- Good, because it follows ADR-0013 Q-meta's accepted rationale and its `targets.<host>` placement matches artifact override blocks.
- Bad, because each new host field needs a weaft release and sign-off, since the keys are one-way.
- Bad, because the Codex block duplicates fields Codex shares with no other host. Six of eight interface fields have no counterpart elsewhere.

### F2. Per-host raw blocks

- Good, because authors can set any host field, including future ones, without a weaft change.
- Good, because the source has one key per host instead of a growing typed list.
- Bad, because it is the passthrough ADR-0013 Q-meta rejected: no validation, and host-specific spelling in the source.
- Bad, because a raw key outside Antigravity's 20-key list fails `agy plugin validate --strict`, and [ADR-0026](0026-antigravity-plugin-packages.md)'s keys-subset test cannot cover author-supplied keys.
- Bad, because shared values (display name, privacy URL) are written once per host and can drift.
- Bad, because weaft cannot warn about a dropped value it does not model.

### D-a. Drop with a warning (chosen)

- Good, because nothing is emitted that no host reads, and the loss is reported by name.
- Good, because it adds no weaft-owned file format to the installed tree.
- Bad, because a user installing from the Codex or Antigravity marketplace gets no machine-readable hint to install the dependency. The plugin's README is the place for that.

### D-b. Weaft side file

- Good, because the installed tree matches the old renderer's, and an external installer could read the list.
- Neutral, because [ADR-0033](0033-codex-subagent-packaging.md) already makes Codex packages self-contained for dispatched roles, so the file's original reason is gone.
- Bad, because no host reads it. It is a new weaft-owned format (`schema_version: 1`) frozen at first release.
- Bad, because its only consumer would be an installer outside the compiler (M5, G9).

### X1. Legacy `.codex-plugin/plugin.json` (chosen)

- Good, because plugin hooks load on every checked Codex version (0.173.0-0.177.4).
- Good, because it is weaft's current output, verified live on `codex 0.173.0`, so it is no shape change.
- Good, because recursive skill discovery and the `.mcp.json` default match weaft's other hosts.
- Bad, because the docs call it a "compatibility fallback", so a future deprecation would force a migration.
- Bad, because the portable Agent Plugins metadata is not in the form other Agent Plugins readers might share.

### X2. Root Agent Plugins `plugin.json`

- Good, because it is the format Codex now documents first, and portable fields sit in a vendor-neutral schema.
- Good, because it matches the old renderer's path.
- Bad, because plugin hooks need Codex ≥ 0.175.0, released 2026-12-09, and load only from an explicit `extensions["com.openai"].hooks`.
- Bad, because it changes skill discovery to direct children and the MCP default to `./mcp.json`, and requires `$schema` with no `null` optional values.
- Bad, because moving now is a layout change with no installed-behavior gain on any checked version.

### X3. Both files

- Good, because Codex < 0.146 and ≥ 0.146 each find a manifest.
- Bad, because with `$schema` root wins and the overlay's `hooks` is discarded, and without it the root file is dead weight. Hooks are no better on any version.
- Bad, because two manifests can drift and double the writer surface.

## More Information

- Claims backed: C7 (consequence: source format, package writers, lint), C79 (narrowed: icon via [ADR-0025](0025-plugin-level-files.md)'s file, not a source key), C80, C81, C82, C83 (resolved to D-a), C93 (with the corrected reason), C94 (reworded per determination 6).
- Not covered here: the marketplace `owner.url` the old index carried (weaft's `Owner` has `name` and `email`), Claude `renames` (determination 3), and unrelated index fields.
- Related, not amended: ADR-0002 (`../decisions/0002-field-mapping-escape-hatch-tiers.md`). Field placement is per-host table data in `ManifestRules`, with no `FieldTransformSet` and no `post_emit`.

## Links

- Part of: [Design 0001](../design/0001-mozg-pipelines-port-support.md)
- Depends on: [ADR-0026](0026-antigravity-plugin-packages.md)
- Depends on: [ADR-0025](0025-plugin-level-files.md)
- Amends: ADR-0012 item 6 (`../decisions/0012-plugin-collections.md`): extends the closed `plugin.yaml` key list
- Amends: ADR-0013 §§3 and 10 (`../decisions/0013-plugin-packages.md`): extends field sets and index; supersedes the codex manifest path "`plugin.json`" with Legacy `.codex-plugin/plugin.json`
- Amends: ADR-0013 §11 (`../decisions/0013-plugin-packages.md`): extends metadata keys and value rules
- Amends: ADR-0013 Amendment (2026-12-12) §2 (`../decisions/0013-plugin-packages.md`): decides the pending manifest-path bullet and corrects its reason
- Amends: ADR-0018 "Discovery and plugin dependencies" (`../decisions/0018-embedded-weaft-lint-and-extended-rules.md`): extends Claude-only emission with a drop warning on every other package host
