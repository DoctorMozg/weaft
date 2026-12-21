---
status: "accepted"
date: 2026-12-14
deciders: drmozg
consulted: gov-program critic panel
informed: weaft maintainers
---

# Antigravity plugin package promotion

<!-- mz-gov:agdr start -->
agdr_id: agdr-0026
timestamp: 2026-12-14T06:01:38Z
agent: gov-artifact-writer
model: gpt-6.2-sol
trigger: user-prompt
status: accepted
human_signoff: drmozg@2026-12-14T11:01:39Z
<!-- mz-gov:agdr end -->

## Context and Problem Statement

Antigravity builds nothing in plugin scope. Every Antigravity plugin cell is `PluginCell::DROP` (`antigravity_kinds` in `crates/weaft-hosts/src/capability.rs`), `ANTIGRAVITY.package` is `None`, and `Antigravity` in `crates/weaft-targets/src/antigravity.rs` has no `package_files` override. Every artifact in a collection therefore draws a drop warning and the host tree stays empty. `host_targets_cli.rs::collection_mode_drops_both_targets_even_with_pi_subagents_enabled` pins this, asserting `built 0 file(s)` (research: research.md, "Code: G1 Antigravity plugin collection" (a)).

The old Python renderer shipped a full Antigravity package per plugin: `skills/<n>/`, `agents/<n>.md`, `hooks.json`, `scripts/`, `shared/`, `references/`, `README.md`, `assets/logo.<ext>` and a root `plugin.json` with `$schema`, `name`, `displayName`, `version`, `description`, `author`, `logo`, `homepage`, `repository`, `license` and `keywords` (research: research.md, "Code: G1" (b); `antigravity_rendering.py::_write_manifest`). The port has 14 plugins with skills, 10 with agents and 3 with hooks, and none with instructions or commands.

Two accepted records hold Antigravity back. ADR-0013 §3 (`../decisions/0013-plugin-packages.md`) says "antigravity: none yet: every cell is Drop today" and lists "every antigravity cell" among promotions that need their own ADR (§12). ADR-0019's compiler contract (`../decisions/0019-antigravity-and-pi-targets.md`) says "Antigravity plugin manifests stay deferred. Promote other artifact cells only when separately verified and requested." This ADR is the record both of them require (G24).

The question: does Antigravity get a package format now, which cells does it promote, where does the manifest go, and what shape does the manifest writer have?

## Decision Drivers

- **Parity** (brief priority 1): the package holds everything the old renderer shipped that Antigravity can load.
- **Matrix as data** (brief priority 2, ADR-0002): cells, paths and manifest location are matrix data. The manifest key set is per-host data, not code branches.
- **Honest diagnostics**: weaft never writes a manifest that `agy plugin validate --strict` rejects for something weaft controls. Every kind that stays dropped keeps its warning, naming the artifact, plugin and host.
- **Determinism**: output stays byte-identical across runs (`crates/weaft-cli/tests/determinism.rs`).
- **One shape at first release**: package mode has not shipped yet. `v0.1.0` has no `plugins_dir:`, and the ADR-0013 gate lift is unreleased. A cell promoted after the first package release is a breaking shape change under ADR-0013 §12. A cell promoted before it is not, as the ADR-0013 opencode amendment §4 already established.
- **ADR-0019's verification posture**: Antigravity behavior is confirmed on a pinned CLI (Confirmation 2, `agy` 1.5.30), not taken from web docs alone. The docs pages carry no version (research: research/R7-icon-antigravity-manifest.md, "Risks and Uncertainties").

## Considered Options

Promotion scope:

- **P1. Promote skills, subagents and hooks together.**
- **P2. Promote skills first**, and subagents and hooks in later records.
- **P3. Keep Antigravity packages deferred.**
- **P4. Promote skills and verified unrestricted agents while holding hooks.** This checks package and agent discovery without the executable promotion. A public staged release would give users verified skills and agents earlier, but hook-dependent skills would lack the complete installed behavior and the later hook promotion would change the public package shape. Internal staging can use P4 and then enable hooks for one public release; a staged public release would need the later hook shape-change process.

Manifest location:

- **L1. `plugin.json` at the package root** (the proposal and the old renderer's layout).
- **L2. `.antigravity-plugin/plugin.json`**, which the docs say takes precedence over a root file.

Writing both files is not an option. When both exist, `validate` reports the root file as "shadowed". That warning fails plain `--strict` (research: research/R7-icon-antigravity-manifest.md, "Key Findings 3").

## Decision Outcome

Chosen options: **P1** (skills, subagents and hooks together) and **L1** (root `plugin.json`).

**P1** covers all three parity surfaces in the first public release. Internally, use unrestricted package fixtures while the hook and restriction approvals are pending. This gets the staging benefits of P4 without exposing incomplete hook-dependent packages as parity output. The old renderer ships eligible port skills, agents and hooks to Antigravity. Of the 14 source plugin directories, 12 qualify at the pinned baseline. If this promotion lands before the first package-mode release, its first public shape needs no WLP008 notice. Later promotion follows determination 8. P2 meets parity only after two more records and two later shape changes, and each change after release is breaking under ADR-0013 §12. P3 leaves the port with no Antigravity package and fails the brief's goal outright. P1 does not loosen any safety rule: restricted subagents stay fail-closed under ADR-0019, and hook content and executable-content review stay with [ADR-0027](0027-structured-hooks.md).

**L1** matches the old renderer, the docs' placement for standalone Antigravity plugins, and the published form of a Marketplace bundle, which "promotes" `.antigravity-plugin/plugin.json` to the root (research: research/R7-icon-antigravity-manifest.md, "Key Findings 3"). Precedence only matters when a root that several hosts share holds a second manifest. weaft writes one tree per host (`dist/antigravity/plugins/<p>/`), so no other host's manifest ever sits at that root. A root `plugin.json` is safe there (research: research/R7-icon-antigravity-manifest.md, "Key Findings 4", last bullet). L2's advantage is that a reader can recognize it from the path alone. That matters for native lint, and determination 7 covers that need without changing the emitted path.

Existing-install migration options:

| Route | Runtime parity and manifest acceptance | Ownership and rollback |
| --- | --- | --- |
| Install the prebuilt output through the existing Python owner | Verify the same emitted package with native Antigravity and the pinned Python parser. Retains Python installer upkeep during the bridge. | Replaces the managed generation under the existing owner. The effective-profile origin check and the owner's staged rollback apply. |
| Install through `agy` in a new profile | Provides independent native compatibility evidence and avoids the legacy parser. | Keeps the previous profile available for fallback and avoids adopting its managed files or raw pointers. |
| Transfer the existing profile to native ownership | Removes Python upkeep for that profile after the transfer. | Requires attribution and removal of old registrations plus a proven recovery path spanning both owners. A partial transfer can leave missing packages or mixed origins. |

Keep the existing Python installer as a bridge for compiler-output migration in eligible managed profiles. Native installation in a new profile remains a verification route and an alternative for users whose old profile cannot be migrated safely. Defer transfer of ownership in an existing profile. The compiler can replace the renderer while preserving installer ownership and runtime parity evidence.

The manifest policy compares a shared writer with per-host key filtering against explicit per-host field selection, with key-set tests under either option. Explicit selection makes unsupported fields visible in code review and avoids a runtime filter dropping a supported field. Filtering retains the shared writer and protects the host from unrelated additions. Keep filtering, backed by a positive populated fixture for every field this writer promises as well as a negative unexpected-key fixture.

### Determinations

1. **Antigravity has a package format** (C60). `ANTIGRAVITY.package` becomes `Some(PackageSpec { manifest_path: Some("plugin.json"), index_path: None, .. })`. The package root is `dist/antigravity/plugins/<p>/`, per ADR-0013 §1. [ADR-0025](0025-plugin-level-files.md)'s fields take these Antigravity values: `icon_path: Some("assets/logo.{ext}")` and `plugin_files: true`. `index_path` is `None` because Antigravity documents no marketplace index file that a publisher writes. Google builds the Marketplace bundle from the plugin itself. So `weaft.yaml`'s `marketplace:` is not required for an Antigravity-only build: ADR-0013 §11 requires it only "when any index would be written".

2. **Plugin-scope cells** (C61). The `antigravity_kinds` plugin cells become:

   | Kind | Plugin cell | Basis |
   | --- | --- | --- |
   | Skill | `PluginCell::native("skills/{name}/SKILL.md", false)` | Documented package layout. Same portable field map as project scope (`PORTABLE_SKILL_FIELDS`). |
   | Subagent | `PluginCell::native("agents/{name}.md", false)` | Documented package layout (`agents/<name>.md` or `agents/<name>/agent.md`). Same field map and `validate_artifact` as project scope. |
   | Hook | `PluginCell::native("hooks.json", true)` | Documented root `hooks.json`. Hook file content is [ADR-0027](0027-structured-hooks.md)'s decision. |
   | Instruction | `DROP` | No parity baseline: the old renderer shipped no `rules/`, and the port has no plugin instructions. Plugin `rules/` stays a later promotion. |
   | Command | `DROP` | Antigravity has no `commands/`; a foreign `commands/` draws a validate warning (research: research.md, "Api: Antigravity" Key Findings 1). |
   | McpServer | `DROP` | `supports_mcp` is false. MCP is executable content (ADR-0013 §12) and was not requested. |
   | Settings, Ignore, Plugin | `DROP` | Required by the `plugin_scope_invariants` test. The `Plugin` kind never writes a manifest; `package_files` owns it. |

   The Hook cell is `namespaced: true` under D6; its fixed identity is package-local and exact-path collisions still fail. Skills and agents keep `namespaced: false`. Antigravity's plugin namespacing of skills and agents is undocumented, and under ADR-0013 §2 and §6 a false value only makes the clash check stricter, which is safe while unproven. A probe may flip it, recorded by amendment, as ADR-0013 Amendment 2026-12-12 §2 did for Codex skills: `<unconfirmed: R7>`.

   The hook cell fixes the location (`hooks.json` at the package root) and the disposition. [ADR-0027](0027-structured-hooks.md) decides how hook sources become that file. That includes reconciling several hook sources per plugin with the `plugin_scope_invariants` rule that a Native plugin cell must not merge. [ADR-0028](0028-hook-routes-and-release-publication.md) decides event and matcher moves, and [ADR-0024](0024-per-host-script-variants.md) decides the `injectSteps` script variants. D6 must satisfy both logical-identity and final destination collision checks before the hook cell goes public. Two plugins may each declare the conventional source basename and must produce exactly one root hooks file per package. A scoped `--plugin` build still checks the contract against the collection view, with only the selected plugin published. Duplicate promoted skill or agent names still receive WLP002 under the nonspecialized namespacing rule. The project-scope hook cell remains unchanged.

3. **Subagents stay fail-closed.** A packaged subagent uses the same Antigravity validator as a project-scope one. Keep the current rejection predicate until [ADR-0029](0029-antigravity-readonly-restrictions.md) qualifies native restriction fields under ADR-0019. D9 owns the compile-owned nonconfigurable restriction diagnostic, exact authored leaf attribution and continuation/publication policy for flat and package scopes across build, host ZIP, preview, lint and tokens. That transport serves the existing rejection before permission activation. [ADR-0031](0031-conditional-frontmatter.md) supplies the authored and effective override views, including the supported description reader. [ADR-0030](0030-model-aliases-and-codex-pins.md) owns the admitted model values and [ADR-0035](0035-antigravity-main-agent.md) owns `mainAgent`. Keep the package fixture in Confirmation for the existing rejection boundary.

4. **Manifest location** (C60). weaft writes the manifest only at `plugins/<p>/plugin.json` and never writes `.antigravity-plugin/plugin.json`. A fresh output tree holds one Antigravity manifest. A reused output with a stale vendor-folder manifest can still shadow it, so parity and rollback checks use clean staging. If weaft ever emits one tree shared by several hosts, this choice must be revisited, because a root Agent Plugins manifest would then compete for the root path (research: research/R7-icon-antigravity-manifest.md, "Key Findings 4").

5. **Manifest writer base shape** (C62). Antigravity reuses `manifest_and_index` in `crates/weaft-targets/src/package.rs`, with these changes:
   - `ManifestRules` gains `schema: Option<&'static str>`. It is set to `https://antigravity.google/schemas/v1/plugin.json` for Antigravity and `None` for the other hosts, and is emitted as `"$schema"` when set.
   - `ManifestRules` gains `keys: &'static [&'static str]`, the host's documented top-level manifest keys. The writer emits only keys in this list. A negative test checks that a field exclusive to another host is absent. Independently populated positive fixtures assert each documented field the host writer promises survives, with expected keys independent of `ManifestRules.keys`. Antigravity's list is the schema's 20 keys: `$schema`, `name`, `displayName`, `display_name`, `description`, `version`, `disabled`, `logo`, `suggestedPrompts`, `suggested_prompts`, `skills`, `author`, `homepage`, `repository`, `license`, `keywords`, `extensions`, `source`, `sourcePath`, `source_path`. Validate reports unrecognized keys. By the docs' severity definitions that report is a warning, so it fails `--strict`; the severity is inferred, `<unconfirmed: R7>` (research: research/R7-icon-antigravity-manifest.md, "Key Findings 5"). The list for claude-code, cursor and codex is today's fixed set, so their output does not change. [ADR-0034](0034-manifest-and-marketplace-metadata.md) grows these lists when it adds fields.
   - The base Antigravity manifest has `$schema`, `name`, `version`, `description`, `author` (`{ name, email?, url? }`, so `author_url: true`), `homepage`, `repository`, `license` and `keywords`. Absent optional values are omitted. Keys serialize in `serde_json`'s sorted order, as for every other host. That is deterministic but differs from the old renderer's insertion order. The difference is cosmetic, since the host parses JSON.
   - `required: &["version"]`. Validate treats a missing `version` as a warning, so it would fail `--strict`. weaft reports it as a `weaft::plugin::manifest_field` build error instead (ADR-0013 §11), naming the plugin and host. Whether `description` or `author` are also needed for `--strict` is `<unconfirmed: R7>`.
   - `dependencies: false`. Antigravity has no dependency field. The diagnostic for a dependency that cannot be represented is [ADR-0034](0034-manifest-and-marketplace-metadata.md)'s.
   - `displayName` and `logo` are in Antigravity's key list, so the writer can emit them. Where their values come from is [ADR-0034](0034-manifest-and-marketplace-metadata.md)'s decision. `logo` is derived from [ADR-0025](0025-plugin-level-files.md)'s `icon_path`, so the key and the shipped file come from one value. Until [ADR-0034](0034-manifest-and-marketplace-metadata.md) lands, the manifest has no `displayName` and no `logo`. A missing `logo` is only a local validation note. The Marketplace still requires a valid logo (research: research/R7-icon-antigravity-manifest.md, "Key Findings 6"). Full manifest parity with the old renderer needs [ADR-0034](0034-manifest-and-marketplace-metadata.md).
   - `name` is the plugin directory name. ADR-0013 §5 already forces kebab-case, which satisfies Antigravity's lowercase-kebab rule and its looser schema pattern (research: research/R7-icon-antigravity-manifest.md, "Key Findings 5").

6. **What else the package carries.** Skill companions ship under `skills/<name>/` per [ADR-0021](0021-skill-companion-package-files.md). The skill cell writes a per-skill directory and `supports_assets` is true, so [ADR-0021](0021-skill-companion-package-files.md)'s gate admits Antigravity plugin scope. Plugin-level `scripts/`, `shared/`, `references/`, `README.md` and the icon at `assets/logo.<ext>` ship per [ADR-0025](0025-plugin-level-files.md). File modes follow [ADR-0021](0021-skill-companion-package-files.md) determination 7, which matches Antigravity's `scripts/` 0755 bundle convention.

7. **Lint discovery** (C64, C103). `weaft-lint` recognizes the Antigravity package layout:
   - **Manifest evidence** (`crates/weaft-lint/src/discovery.rs`). There is a new `ANTIGRAVITY_PACKAGE` reader, citing the build-plugins page with a `checked_on` date. `.antigravity-plugin/plugin.json` is evidence by path. A bare `plugin.json` that does not sit inside a vendor dot-folder is evidence only when its `$schema` is the Antigravity URI. Evidence files are already read as text in `Discovery::new`, so this needs no new I/O. A root `plugin.json` without that `$schema` stays unclassified, because it is ambiguous with a root Agent Plugins manifest (research: research/R7-icon-antigravity-manifest.md, "Key Findings 4"). weaft always writes `$schema`, so emitted and embedded lint always see weaft's output as Antigravity. With `--emitted antigravity`, the host is known and the manifest path suffices. When a package holds both files, discovery treats `.antigravity-plugin/plugin.json` as the active manifest, mirroring host precedence. Whether lint should also report the shadowed root file is `<to be resolved in discussion>`.
   - **Components inside an Antigravity package root**: `skills/*/SKILL.md` as `FileKind::AgentSkill`, `agents/*.md` and `agents/*/agent.md` as `FileKind::AntigravityAgent`, and root `hooks.json` as `FileKind::HookConfig`. The `PACKAGE_SKILLS` and `PACKAGE_HOOKS` shared-reader tables and the `shared_entry` bitmask grow from three package hosts to four. Package `hooks/hooks.json` stays a Claude/Codex/Cursor reader and is not read for Antigravity, matching the docs' foreign-file warning. The rule content applied to Antigravity `hooks.json` is [ADR-0027](0027-structured-hooks.md)’s. A native file shared by several package readers keeps its existing primary reported file kind, while each reader evaluates rules with its own effective kind. For example, a co-tenant agent can run Antigravity-agent rules and the existing Claude or Cursor agent rules. Deduplicate identical findings within host attribution. Direct-file invocation, ancestor probing, embedded and emitted inventories must recognize the supported evidence forms.
   - `crates/weaft-lint/src/hosts.rs`: `classify_format` already maps Antigravity skills and subagents. No change is needed beyond what [ADR-0027](0027-structured-hooks.md) adds for hook files. `selectable_hosts` already includes `antigravity`.

8. **Release posture.** If this promotion ships in the first release that contains package mode, it is not a shape change and emits no `WLP008`. That is the same reasoning as the ADR-0013 opencode amendment §4. If package mode ships first without it, the promotion is a breaking shape change under ADR-0013 §12, with release notes, a migration-note entry and a `WLP008` (`shape-changed`) notice naming `antigravity` and each promoted kind. Promotion also adds a host-required manifest field (`version`), which can fail collection builds that previously produced nothing for Antigravity. The release notes, package table and manifest docs identify the new version requirement, including when Antigravity is selected implicitly. The first-release migration and rollback use the following routes. Later changes follow ADR-0013 §12.

   - **Existing managed profile.** Use the pinned Python installer's local prebuilt-package entry point under the current owner. Stage the compiler-emitted package after the exact root manifest passes both the legacy parser and the native validation gate. Check the same bytes, manifest fields, paths and modes that will be installed. If the legacy parser rejects a generated package, pause that profile's bridge migration or use a clean native profile. A different manifest would require its own verified packaging choice. Keep the existing owner for each replacement, including hook and agent changes from D6/D9/D15. Keep any native install in a separately chosen profile.
   - **Effective profile and origin.** Resolve the Python installer's profile path once from `--antigravity-home`, `ANTIGRAVITY_CONFIG_DIR` or its default, in that order. Use that same resolved path for preflight, registry, package tree, direct skill registrations and the subsequent installer. Attribute raw registrations by resolved origin using the pinned pipeline checkout's known legacy roots and the complete identity inventory, including `mz-rules` and `mz-orchestrate`. A same-suffix path outside those roots does not establish ownership. Stop on unresolved potential overlaps and require owner inspection. Require zero affected raw registrations before replacing any package. The legacy pruning path only clears pointers for successfully installed identities. For a positively attributed excluded pointer, the owner can back up the profile config, remove just that pointer, preserve unrelated entries and repeat the inventory. Use a clean native profile if attribution or cleanup cannot be verified. The candidate does not edit user raw registrations.
   - **Recovery.** Before replacement, keep the prior bundle and registry snapshot. Verify the snapshot's identity and install path and the saved and live trees against the same relative-path, byte and mode digest used by the Python owner. Stop on a mismatch. Use the existing owner's staged replacement and restore the exact previous generation through the same owner. If interruption leaves inconsistent state, keep it offline while the owner restores the verified package and matching registry state, then recheck active origins and digests before allowing activation. Restore previously replaced packages in a partially completed rollout before resuming it. For a new native profile, candidate removal and switching back to the retained original profile are the recovery path.

9. **Turn-on is conditional on live verification.** ADR-0019 permits promotion "only when separately verified and requested". It is requested (the brief, GAPS.md G1). The Native cell values above take effect only in a change whose live checks under Confirmation pass on the pinned `agy` CLI. D8’s isolated package shape can be confirmed with unrestricted fixtures. The real-port activation and release gate additionally needs D9’s verified restrictions and the adjacent hooks and field decisions (D4, D6 and D7 for hooks; D10, D11 and D15 for agent fields; and D14 for manifest metadata and dependency disposition). D9 relies on D8’s package layout; it does not need public activation to run its fixtures. Record version and results by amendment before turn-on. That follows the ADR-0013 §8 precedent of verifying against a pinned release before cells turn on. If a live check contradicts a determination, such as the unknown-key severity or the precedence rule, this ADR is amended before release.

10. **Scope of the change** (C7, consequence). The promotion touches the capability matrix (Antigravity plugin cells and `PackageSpec`), the package writers (`ManifestRules`, an Antigravity `package_files`) and lint discovery. It adds no source-format key and no `ArtifactKind`.

### Amendments to existing records

- **ADR-0013 §3: amended (supersedes one row, extends the table).** The `antigravity` row "none yet: every cell is Drop today / none until its cells are promoted" is superseded. In the package: skills `skills/{name}/SKILL.md` with assets and companions, agents `agents/{name}.md`, hooks `hooks.json`. Outside the package: nothing. Manifest: `plugin.json` at the package root. "Every antigravity cell" leaves §3's list of cells that stay Drop, except instructions, commands, MCP, settings, ignore and plugin, which stay Drop.
- **ADR-0013 §10: extended.** It adds the field set for Antigravity `plugin.json` (determination 5). It adds `ManifestRules.schema` and the per-host documented-keys list, which makes "no passthrough" a checked property. The other hosts' field sets are unchanged.
- **ADR-0013 §12: satisfied for Antigravity.** This is the "own ADR" §12 requires for promoting every Antigravity cell. For the hook cell, the executable-content review is shared with [ADR-0027](0027-structured-hooks.md), which owns hook content for every host.
- **ADR-0019 "Compiler contract", Antigravity paragraph: amended (supersedes one determination).** "Antigravity plugin manifests stay deferred" is superseded by determinations 1, 4 and 5. "Promote other artifact cells only when separately verified and requested" stands, and determination 9 is how this promotion meets it. "Tool restrictions" stands unchanged for packaged agents (determination 3). The Pi paragraph's "Collection-scope cells follow the established drop rules and emit no host marketplace packages" still governs Pi, which this ADR does not touch.

### Consequences

- Good, because the 12 eligible port plugins gain Antigravity packages with their selected skills, agents and hooks, plus companions and plugin-level files through [ADR-0021](0021-skill-companion-package-files.md) and [ADR-0025](0025-plugin-level-files.md). That is old-renderer parity, apart from the manifest fields [ADR-0034](0034-manifest-and-marketplace-metadata.md) supplies.
- Good, because the shape is fixed in one step before the first package release, so Antigravity users never see a post-release `shape_changed` for these kinds.
- Good, because the documented-keys list makes "never emit an unknown manifest key" a tested property on every host, not only Antigravity.
- Good, because restricted agents keep failing by name, and the instructions, commands and MCP that stay dropped keep their warnings.
- Bad, because hooks are promoted while their firing outside the CLI is contested. A forum test (August 2026) saw plugin hooks fire only in the CLI, while the docs claim App, CLI and IDE (research: research.md, "Api: Antigravity" Key Findings 2, "Surfaces"). weaft ships hooks Antigravity documents. Whether they fire is a runtime property weaft does not control.
- Bad, because the manifest key severity, the precedence rule and the `version` warning come from docs read through a summarizer, with no live `agy` run. Determination 9 makes the turn-on wait on that run, so the promotion can slip if the CLI disagrees.
- Bad, because `version` becomes required for every plugin built for Antigravity. A `plugin.yaml` without it now fails the Antigravity host, which previously built nothing and passed.
- Bad, because bridge rollout retains the pinned Python installer and its manifest restrictions until a separately governed transfer is available.
- Bad, because native lint misses a hand-written root `plugin.json` that omits `$schema`. weaft's own output always carries it.
- Neutral, because the manifest's key order differs from the old renderer's. The JSON content is equivalent.

### Affected code and tests

- `crates/weaft-hosts/src/capability.rs`: `antigravity_kinds` plugin cells and `ANTIGRAVITY.package`. `antigravity_compiles_only_confirmed_workspace_kinds` checks project-scope cells only and is unaffected.
- `crates/weaft-hosts/src/capability/plugin_scope.rs`: `plugin_scope_cells_match_adr_0013_and_0019` gains `("antigravity", K::Skill | K::Subagent | K::Hook)` arms ahead of `_ => DROP`. `package_specs_match_adr_0013` replaces `("antigravity", None)` with the new `PackageSpec`. `plugin_scope_invariants` must still pass: `package` is `Some`, the Native layouts are relative, and the cells do not merge.
- `crates/weaft-targets/src/antigravity.rs`: a `MANIFEST_RULES` const and a `package_files` override calling `manifest_and_index`.
- `crates/weaft-targets/src/package.rs`: `ManifestRules.schema` and `ManifestRules.keys`, the filter in `build_manifest_json`, an Antigravity manifest golden, and the keys-subset test.
- `crates/weaft-cli/tests/registry_consistency.rs`: `package_hosts_override_package_files` drops `antigravity` from its "must return `Ok([])`" list. The main loop then checks the single `plugins/p/plugin.json`. Host order is unchanged.
- `crates/weaft-cli/tests/host_targets_cli.rs`: `collection_mode_drops_both_targets_even_with_pi_subagents_enabled` is split. Pi still builds 0 files. Antigravity builds a package and writes its sourcemap sidecar.
- `crates/weaft-lint/src/discovery.rs`: the reader, evidence and component entries (determination 7), with discovery unit tests for both manifest locations, the `$schema` sniff, and a both-files package.
- `crates/weaft-cli/tests/determinism.rs`: the two-plugin case gains `antigravity` in its targets.
- Unchanged: `examples/plugin-collection` pins `supported: [claude-code, cursor, codex, agents-md, opencode]`, so `package_tests.rs::install_fixture_dist_golden` and its snapshot do not change.

### Confirmation

Gathered by research, without a candidate build, installation or validation:

- Current state: all Antigravity plugin cells are Drop, `package: None`, and there is no `package_files` override. Both plugin_scope tests and the registry test pin this.
- Old renderer: root `plugin.json` and its key set (`antigravity_rendering.py` l.975–1010).
- Docs: placement and precedence, Marketplace promotion, the shadowed-root warning, the 20-key schema list, the `logo` rules and severity definitions (research: research/R7-icon-antigravity-manifest.md, "Key Findings 3", "5", "6"; research.md, "Api: Antigravity" Key Findings 1).
- Package mode is unreleased: tag `v0.1.0` contains no `plugins_dir:`.

Checks for implementation, through normal entry points:

- Before real-port activation, build a versioned unrestricted package and validate it on the pinned CLI. Exercise separate restricted-agent and hook-negative fixtures. For a restricted Antigravity target ordered before a clean host, assert a failing overall exit, unchanged pre-existing Antigravity output, and new clean-host output. Exercise the token restriction with a later valid row on the same host and a later clean host, confirming the approximation notice and failing exit. Also assert that the rejected host leaves a prior ZIP untouched and that preview reports the error without a body. Set WLC003 to `off` or `warn` in compiler lint and assert the package restriction still fails lint and independent targets continue. Exercise the two conventional hook sources across different packages with both collision checks active and with a filtered build.
- Verify local and Marketplace readiness separately. Validate the minimal generated schema/name/version manifest, probes at both possible paths, and a both-files precedence fixture. Record active manifest and shadow warning. Assert an Antigravity-only build with no marketplace block works, while missing and malformed versions fail.
- For each variant and install, use a fresh output, isolated CLI profile and empty workspace. Check negative absence before install. After install confirm candidate identity, enabled state, version, install path, expected skills/agents and a candidate-specific agent marker. Compare each port variant against its corresponding baseline in an isolated profile containing the complete eligible candidate set. Pin the old renderer/source from D4 and the imported port baseline at `4c2c86b27a7968af8ea7fef66eab043b53bd6fc9`. The old baseline is shared where it has no T3 switch. Record intentional T3 deltas, optional `author.url`/email fields where authored under the manifest contract, and cosmetic JSON member ordering. Compare parsed manifest values independently of order and reject remaining unexpected differences. Verify ZIP inventory and modes against directory output. Marketplace readiness also waits for D14’s published metadata. Check the packaged logo, its manifest reference and documented metadata using a populated strict-validation fixture. Record publishing-service acceptance separately as unverified until tested.
- Check native lint from both manifest paths and direct-file invocation, then use a mixed-host fixture with distinct Antigravity and existing Claude/Cursor agent findings. An unrelated root manifest cannot change host inference. Check emitted and embedded Antigravity inventories, including root hooks.
- Rehearse a same-owner bridge replacement in a disposable alternate profile seeded by the pinned Python installer. Confirm the emitted root manifest passes its parser and the staged replacement keeps the same owner. First exercise a normal replacement and restore the retained baseline through that owner. Then interrupt after a managed path or registry entry changes and before the rollout finishes. Recover and verify exact previous paths, bytes and modes, registry ownership, active origins and baseline hooks. Assert candidate-only registrations are absent and unrelated entries stayed intact. Run native install and removal independently in a clean profile and confirm the candidate definitions and hooks disappear after removal.
- In the disposable alternate-profile fixture seed a valid managed registry, a positively attributed raw entry from an eligible plugin, both excluded plugin identities, and an unrelated entry with the same path suffix. Verify the effective-profile preflight detects the three affected raw origins even when legacy doctor reports success. Verify it refuses before changing packages or the registry. Demonstrate the owner-controlled cleanup and repeat the inventory before testing the bridge. Preserve the unrelated entry. Add an unresolved-origin case that stops replacement and allows use of a clean profile.

- `weaft build --manifest-path <port>` with `antigravity` selected, default and `--param t3=true`: compare the 12 eligible packages selected by effective targets at the pinned revisions. Assert `mz-rules` and `mz-orchestrate` are absent in both built and installed variants. Each surviving package has its manifest, its eligible skill and agent paths, and eligible hook packages have `hooks.json` (content per [ADR-0027](0027-structured-hooks.md)). No `.antigravity-plugin/` directory exists anywhere in `dist/antigravity`. The skill and agent file lists match the old renderer's tree per plugin.
- `agy plugin validate --strict --json dist/antigravity/plugins/<p>` on the pinned CLI (`agy` 1.5.30, ADR-0019 Confirmation 2, or the version recorded at turn-on) exits 0 for every eligible emitted package. Record `.manifest` == `plugin.json` and zero warnings. A probe manifest with one extra key confirms the unknown-key severity, and a probe without `version` confirms that warning. Both remain to be run: `<unconfirmed: R7>`.
- In the isolated profile, install each built candidate with `agy plugin install` from its local path. Its skills are listed, and a scratch `invoke_subagent` launch of an unrestricted packaged agent resolves the packaged definition. Restricted-agent and hook behavior are checked under [ADR-0029](0029-antigravity-readonly-restrictions.md) and [ADR-0027](0027-structured-hooks.md).
- A collection fixture with a restricted agent (`tools:` set) still fails the Antigravity target with `SubagentRestriction`, naming the agent. A fixture with a plugin instruction and a command builds the package, and `weaft lint` reports one drop warning each, naming the artifact, plugin and `antigravity`.
- A fixture plugin without `version`: the Antigravity host fails with `weaft::plugin::manifest_field`, naming the plugin, and writes no file for that host. The other selected hosts still build (ADR-0013 §11).
- `weaft-lint --emitted antigravity dist/antigravity` classifies `plugins/<p>/plugin.json` as a plugin manifest, `skills/*/SKILL.md` as an agent skill and `agents/*.md` as an Antigravity agent. Native `weaft-lint` on a hand-made tree recognizes `.antigravity-plugin/plugin.json` by path, and recognizes a root `plugin.json` only when it has the Antigravity `$schema`.
- Neighboring behavior: `weaft build --manifest-path examples/plugin-collection` is byte-identical to before, since it does not select Antigravity. The claude-code, cursor and codex manifest goldens in `package.rs` are unchanged under the key-list filter. Project-scope Antigravity output (`host_targets_cli.rs::antigravity_emits_modular_rules_skills_and_subagents`) is unchanged.
- `crates/weaft-cli/tests/determinism.rs`: two-build byte identity, no absolute paths and sourcemap identity hold with `antigravity` in the two-plugin fixture.

### Isolated handoff and installer bridge observations

The skill-only `mz-handoff` v0.93.0 fixture passed strict validation on `agy` 1.6.1 for `t3=false` and `t3=true`. The installed interactive clear and compact results are recorded in [ADR-0042](0042-mozg-hook-runtime.md#explicit-handoff-on-agy-161).

The Python installer at [v0.93.0](https://github.com/DoctorMozg/claude-pipelines/commit/030f3957e2846de1758897faa2ed00d2b10b4c95) accepted both compiler-emitted manifests in disposable profiles. It replaced the legacy handoff package under the existing owner and restored the baseline to the same install path with the original file bytes, modes and registry entry. Native discovery listed a single active handoff skill throughout replacement and showed the legacy hook group again after restore.

Stopping the installer after it moved the staged tree but before writing the registry left the candidate tree paired with the baseline registry. The owner refused a normal overwrite of that state. With the profile offline, restoring the retained tree against the verified registry recovered the baseline bytes, modes and hook files and preserved unrelated registrations.

The origin rehearsal detected the eligible handoff registration, the excluded `mz-rules` and `mz-orchestrate` registrations, and an unresolved path before replacement. The legacy `doctor` command exited zero even with those entries present. The [port rollout preflight](https://github.com/DoctorMozg/mozg-pipelines-weaft/pull/3) reproduced this refusal before any profile or package changes. Its documented replacement sequence passed the same resolved profile to the pinned installer, preserved an unrelated registration with the same suffix, and replaced the complete `mz-workspace` package after the test profile was cleared of overlap. Both T3 modes passed.

These observations qualify the isolated handoff and replacement checks. The [merged port at `2b36dad`](https://github.com/DoctorMozg/mozg-pipelines-weaft/commit/2b36dad1b7a57d8a59149ed3061a98ab260e0c42) still emitted zero Antigravity packages in either T3 mode, with 714 restricted-agent findings and six hook qualification errors per build. The complete port still needs an installed candidate set and the activation sign-off. Restricted roles and unqualified hooks remain gated.

Building the 12 eligible packages separately produced one complete package in both T3 modes. `mz-workspace` passed strict validation, installed with all three skills and no agents or hooks, and uninstalled cleanly in fresh profiles. `mz-handoff` and `mz-memory` were held by hook qualification. The other nine had restricted-agent errors, including `mz-base` and `mz-knowledge`, which also had hook errors.

## Pros and Cons of the Options

### P1. Skills, subagents and hooks together (chosen)

- Good, because it meets parity with the old renderer's package contents.
- Good, because one promotion before the first package release avoids later `WLP008` shape changes.
- Good, because each cell keeps its existing safety rule: fail-closed agents (ADR-0019), and hook content and executable-content review in [ADR-0027](0027-structured-hooks.md).
- Bad, because the hook cell's output depends on [ADR-0027](0027-structured-hooks.md), [ADR-0028](0028-hook-routes-and-release-publication.md) and [ADR-0024](0024-per-host-script-variants.md), so the package is complete only once they land.
- Bad, because it promotes hooks whose firing outside the CLI is contested.

### P2. Skills first

- Good, because skills are the best-understood cell: the portable `SKILL.md` already ships in project scope, and they have no executable surface.
- Good, because it needs no wait on hook or agent decisions.
- Bad, because the 10 agent plugins and 3 hook plugins in the port miss parity until later records land.
- Bad, because each later promotion after the first package release is a breaking shape change with a `WLP008` notice (ADR-0013 §12).
- Neutral, because the manifest writer, lint discovery and `PackageSpec` are needed either way, so the infrastructure cost is the same.

### P3. Keep deferred

- Good, because it changes nothing and carries no verification risk.
- Bad, because the port gets no Antigravity package, so the program's parity goal fails for one of its three hosts.
- Bad, because the gap stays hidden behind a wall of drop warnings, one per artifact.

### L1. Root `plugin.json` (chosen)

- Good, because it matches the old renderer, the docs' standalone placement and the Marketplace bundle's published form.
- Good, because weaft's per-host trees mean no second manifest can shadow it.
- Bad, because a root `plugin.json` is ambiguous for native lint without content sniffing (determination 7).
- Bad, because a future multi-host shared tree would need it revisited.

### L2. `.antigravity-plugin/plugin.json`

- Good, because it wins precedence and is unambiguous by path, for both hosts and lint.
- Good, because it would survive a move to a shared multi-host tree.
- Bad, because it departs from the old renderer's installed layout and from the form the Marketplace publishes.
- Bad, because it solves a co-tenancy problem weaft's output does not have.

## More Information

- Claims backed: C7 (consequence: matrix, package writers, lint), C60, C61, C62 (base shape and key support; `displayName` and `logo` values via [ADR-0034](0034-manifest-and-marketplace-metadata.md)), C63, C64, C103.
- Related, not amended: ADR-0002 (`../decisions/0002-field-mapping-escape-hatch-tiers.md`) tier order. The `$schema` constant and key list are per-host data in `ManifestRules`, with no `FieldTransformSet` or `post_emit`.

## Links

- Part of: [Design 0001](../design/0001-mozg-pipelines-port-support.md)
- Depends on: [ADR-0021](0021-skill-companion-package-files.md)
- Depends on: [ADR-0025](0025-plugin-level-files.md)
- Amends: ADR-0013 §3 (`../decisions/0013-plugin-packages.md`): supersedes the "antigravity: none yet" row and adds the Antigravity package cells and manifest
- Amends: ADR-0013 §10 (`../decisions/0013-plugin-packages.md`): extends field sets with Antigravity and the per-host documented-keys list
- Amends: ADR-0013 §12 (`../decisions/0013-plugin-packages.md`): is the own ADR §12 requires for every Antigravity cell
- Amends: ADR-0019 "Compiler contract" (`../decisions/0019-antigravity-and-pi-targets.md`): supersedes "Antigravity plugin manifests stay deferred"; the verification-and-request rule stands
