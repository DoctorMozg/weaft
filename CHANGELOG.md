# Changelog

All notable changes to this project are documented here. The format is based on
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and this project adheres to
[Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [0.3.0] - 2026-12-27

### weaft-lint

#### Fixes

- Diagnose missing dependencies of packaged hook scripts ([PR #97](https://github.com/DoctorMozg/weaft/pull/97), [SGO-252](https://linear.app/sgonai/issue/SGO-252))

### weaft (weaft-cli, weaft-core)

#### Fixes

- Diagnose unavailable skill paths and companion links in foreign output ([PR #98](https://github.com/DoctorMozg/weaft/pull/98), [SGO-258](https://linear.app/sgonai/issue/SGO-258))

#### Features

- Preserve literal package files and executable modes in directory builds, package ZIPs and source bundles ([PR #100](https://github.com/DoctorMozg/weaft/pull/100), [SGO-257](https://linear.app/sgonai/issue/SGO-257))
- Preserve native Claude slash commands and warn about same-scope skill name collisions ([PR #99](https://github.com/DoctorMozg/weaft/pull/99), [SGO-255](https://linear.app/sgonai/issue/SGO-255))
- Preserve documented Claude Code skill guards (`disable-model-invocation`, `user-invocable`, `disallowed-tools`, `paths`, `hooks`, `context`, `agent`) and subagent guards (`disallowedTools`, plus project-scope `hooks` and `permissionMode`), reading `targets.claude-code` overrides first and falling back to top-level keys ([ADR-0049](docs/decisions/0049-strict-migration-guard-loss.md)) ([PR #94](https://github.com/DoctorMozg/weaft/pull/94), [SGO-251](https://linear.app/sgonai/issue/SGO-251))
- Preserve Claude marketplace entry metadata and validate referenced Codex package icons ([PR #102](https://github.com/DoctorMozg/weaft/pull/102), [SGO-262](https://linear.app/sgonai/issue/SGO-262))
- Add `WLC019` (`guard-not-enforced`) warnings across `build`, `build --zip`, `preview` and `lint` for unenforced or invalid activation and tool guards, including merged `AGENTS.md` contributors, Claude `memory` tool additions, partial Claude `readonly`, and emitted Codex role prompts ([PR #94](https://github.com/DoctorMozg/weaft/pull/94), [SGO-251](https://linear.app/sgonai/issue/SGO-251))
- Register native plugin hooks by target and withhold builds that would retain stale or uninspectable hook registrations. Build into a fresh output directory to recover ([PR #103](https://github.com/DoctorMozg/weaft/pull/103), [SGO-256](https://linear.app/sgonai/issue/SGO-256))
- Add typed Claude plugin runtime options and opt-in Codex package MCP ([PR #101](https://github.com/DoctorMozg/weaft/pull/101), [SGO-261](https://linear.app/sgonai/issue/SGO-261))
- Add `--strict-migration` to `weaft build`, `weaft preview` and `weaft lint` to turn `WLC019` into an error, bypass `lint.rules`/`lint.allow`, exit `1`, and withhold affected targets ([PR #94](https://github.com/DoctorMozg/weaft/pull/94), [SGO-251](https://linear.app/sgonai/issue/SGO-251))
- Package native Claude workflow files, including workflow-only plugins, and report unsupported targets ([PR #96](https://github.com/DoctorMozg/weaft/pull/96), [SGO-260](https://linear.app/sgonai/issue/SGO-260))
- Import local Claude plugins from manifests and marketplace entries with a migration report ([PR #106](https://github.com/DoctorMozg/weaft/pull/106), [SGO-254](https://linear.app/sgonai/issue/SGO-254))
- Check required plugin components, registrations and references against pinned source revisions ([PR #105](https://github.com/DoctorMozg/weaft/pull/105), [SGO-259](https://linear.app/sgonai/issue/SGO-259))

#### Changes

- Combine `readonly: true` and authored `disallowedTools` under one deduplicated `disallowedTools` key on Claude Code, and omit `hooks` and `permissionMode` on plugin-packaged Claude subagents ([PR #94](https://github.com/DoctorMozg/weaft/pull/94), [SGO-251](https://linear.app/sgonai/issue/SGO-251))
- Stop reporting newly read top-level Claude guard keys as unknown (`WLC005`) while keeping unsupported override spellings such as `targets.claude-code.disallowedTools` flagged with migration help ([PR #94](https://github.com/DoctorMozg/weaft/pull/94), [SGO-251](https://linear.app/sgonai/issue/SGO-251))

#### Fixes

- Add an opt-in import rewrite for README links to relocated skills ([PR #106](https://github.com/DoctorMozg/weaft/pull/106), [SGO-254](https://linear.app/sgonai/issue/SGO-254))
- Preserve Claude native hook modules and their TypeScript contracts through import and packaging ([PR #106](https://github.com/DoctorMozg/weaft/pull/106), [SGO-256](https://linear.app/sgonai/issue/SGO-256))
- Check classic ZIP capacity before writing and document one-copy package assets under `shared/` ([PR #95](https://github.com/DoctorMozg/weaft/pull/95), [SGO-253](https://linear.app/sgonai/issue/SGO-253))

#### Breaking changes

- Emit Claude slash commands and workflows that 0.2.0 omitted. `WLP008` flags affected packages and links to the [upgrade steps](docs/src/port-migration.md#upgrade-existing-packages-to-030) ([PR #99](https://github.com/DoctorMozg/weaft/pull/99), [SGO-255](https://linear.app/sgonai/issue/SGO-255), [PR #96](https://github.com/DoctorMozg/weaft/pull/96), [SGO-260](https://linear.app/sgonai/issue/SGO-260))
- Update Rust struct literals for new package fields and handle `NativeOptIn` in exhaustive `PluginDisposition` matches ([migration guide](docs/src/port-migration.md#rust-callers), [PR #106](https://github.com/DoctorMozg/weaft/pull/106))

## [0.2.0] - 2026-12-25

### License

#### Changes

- Relicense from AGPL-3.0-only to MIT and drop the commercial license and CLA ([#26](https://github.com/DoctorMozg/weaft/pull/26))

### Distribution

#### Features

- Publish GitHub Release archives holding `weaft` and `weaft-lint` for Linux (x64, arm64; static musl), macOS (x64, arm64) and Windows (x64, arm64), with SHA-256 sidecars ([PR #22](https://github.com/DoctorMozg/weaft/pull/22), [SGO-10](https://linear.app/sgonai/issue/SGO-10))
- Publish `@doctormozg/weaft` on npm, with one optional platform package per target ([PR #22](https://github.com/DoctorMozg/weaft/pull/22), [SGO-10](https://linear.app/sgonai/issue/SGO-10))
- Publish `weaft` on PyPI as platform wheels plus a `py3-none-any` fallback that runs a native binary from `PATH` ([PR #22](https://github.com/DoctorMozg/weaft/pull/22), [SGO-10](https://linear.app/sgonai/issue/SGO-10))
- Publish `weaft-hosts`, `weaft-lint`, `weaft-core`, `weaft-targets` and `weaft-cli` on crates.io ([PR #22](https://github.com/DoctorMozg/weaft/pull/22), [SGO-10](https://linear.app/sgonai/issue/SGO-10))
- Add `install.sh` and a `DoctorMozg/weaft` GitHub Action that installs both binaries ([PR #22](https://github.com/DoctorMozg/weaft/pull/22), [SGO-10](https://linear.app/sgonai/issue/SGO-10))
- Add CI for formatting, clippy, docs, MSRV 1.85, tests on Linux, macOS and Windows, crate packaging, npm and PyPI packaging, cargo-deny, typos and shellcheck ([PR #22](https://github.com/DoctorMozg/weaft/pull/22), [SGO-10](https://linear.app/sgonai/issue/SGO-10))

#### Fixes

- Extract the Windows archive in `install.sh` with the system `tar.exe`, so Git Bash without `unzip` can install ([PR #66](https://github.com/DoctorMozg/weaft/pull/66), [SGO-10](https://linear.app/sgonai/issue/SGO-10))
- Retry failed downloads in `install.sh` and the GitHub Action, including HTTP 429 ([PR #66](https://github.com/DoctorMozg/weaft/pull/66), [SGO-10](https://linear.app/sgonai/issue/SGO-10))
- Update `serde_json` to 1.0.157, clearing three RustSec advisories against 1.0.150 ([PR #22](https://github.com/DoctorMozg/weaft/pull/22), [SGO-10](https://linear.app/sgonai/issue/SGO-10))
- Replace `serde_yaml_ng` with `yaml_serde` 0.10.7, dropping the unmaintained `unsafe-libyaml` (RUSTSEC-2024-0449); emitted YAML is byte-identical ([PR #22](https://github.com/DoctorMozg/weaft/pull/22), [SGO-10](https://linear.app/sgonai/issue/SGO-10))
- Update `pin-project-lite` from the yanked 0.2.17 to 0.2.19 ([PR #22](https://github.com/DoctorMozg/weaft/pull/22), [SGO-10](https://linear.app/sgonai/issue/SGO-10))

#### Changes

- Version every crate at the shared workspace version 0.2.0; `weaft-cli`, `weaft-core` and `weaft-targets` move from 0.1.0 ([PR #22](https://github.com/DoctorMozg/weaft/pull/22), [SGO-10](https://linear.app/sgonai/issue/SGO-10))

### weaft (weaft-cli, weaft-core)

#### Features

- Call every portable operation, `ask` and `dispatch` without an import in skills, subagents, instructions, companions, plugin Markdown and the fragments they use ([calling operations](docs/src/portable-operations.md#calling-operations), [ADR-0046](docs/decisions/0046-import-free-operations.md)) ([PR #61](https://github.com/DoctorMozg/weaft/pull/61), [SGO-211](https://linear.app/sgonai/issue/SGO-211))
- Accept `fallback` in the auto-imported `ask` ([PR #61](https://github.com/DoctorMozg/weaft/pull/61), [SGO-211](https://linear.app/sgonai/issue/SGO-211))
- Add `read_companion(path)`, which refers to a skill's companion file where the host ships it and copies the rendered text elsewhere ([`read_companion`](docs/src/operations/files-and-paths.md#read_companion), [ADR-0047](docs/decisions/0047-reference-companion-files.md)) ([PR #62](https://github.com/DoctorMozg/weaft/pull/62), [SGO-212](https://linear.app/sgonai/issue/SGO-212))
- Select rendered Markdown and project fragment `##host` variants by logical path ([PR #52](https://github.com/DoctorMozg/weaft/pull/52), [SGO-199](https://linear.app/sgonai/issue/SGO-199))
- Add installed path, explicit model tier, native tool label and launch mode operations ([PR #51](https://github.com/DoctorMozg/weaft/pull/51), [SGO-175](https://linear.app/sgonai/issue/SGO-175))
- Qualify the Mozg operations manifest for private Antigravity workspace and back-translator staging ([PR #51](https://github.com/DoctorMozg/weaft/pull/51), [SGO-177](https://linear.app/sgonai/issue/SGO-177))
- Support native worktree delegation for top-level Claude Code with the approved Git HEAD ([PR #50](https://github.com/DoctorMozg/weaft/pull/50), [SGO-178](https://linear.app/sgonai/issue/SGO-178))
- Add a fingerprint-checked `weaft package-antigravity-hooks` command for the six approved Mozg hooks ([PR #45](https://github.com/DoctorMozg/weaft/pull/45), [SGO-177](https://linear.app/sgonai/issue/SGO-177))
- Add `WLC003` for fields a target cannot represent, `WLC004` for partial representation, and `WLC005` for unknown fields. All three stay warnings under `--strict` by default ([#9](https://github.com/DoctorMozg/weaft/pull/9))
- Add a `lint:` block in `weaft.yaml` to set rule levels or suppress findings for specific artifacts in `weaft lint` ([#10](https://github.com/DoctorMozg/weaft/pull/10))
- Add `weaft build --sourcemap` to write per-host sidecars at `<out>/.weaft/<host>.sourcemap.json` ([#11](https://github.com/DoctorMozg/weaft/pull/11))
- Add `when:` headers on Markdown skill companions and on `.md` files under a plugin's `shared/` and `references/` folders; a file whose condition is false is not emitted for that host, while plugin `scripts/` and `README.md` stay raw and keep the header as text ([PR #39](https://github.com/DoctorMozg/weaft/pull/39), [SGO-93](https://linear.app/sgonai/issue/SGO-93))
- Add `##host` file variants (such as `run##codex.sh`) that replace the plain file on one host ([PR #39](https://github.com/DoctorMozg/weaft/pull/39), [SGO-93](https://linear.app/sgonai/issue/SGO-93))
- Ship plugin-root `scripts/`, `shared/`, `references/` and `README.md` in plugin packages on hosts whose package spec enables plugin files (Claude Code and Codex) ([PR #39](https://github.com/DoctorMozg/weaft/pull/39), [SGO-93](https://linear.app/sgonai/issue/SGO-93))
- Place the plugin icon at `.claude-plugin/icon.<ext>` for Claude Code; Codex, Cursor and OpenCode get no icon ([PR #39](https://github.com/DoctorMozg/weaft/pull/39), [SGO-93](https://linear.app/sgonai/issue/SGO-93))
- Add rules `WLC015` (companion-skipped), `WLT003` (empty-render, configurable as `empty_render`), `WLT004` (dynamic-include) and `WLT005` (conditional-include) ([PR #39](https://github.com/DoctorMozg/weaft/pull/39), [SGO-93](https://linear.app/sgonai/issue/SGO-93))
- Add rules `WLP019` (malformed-variant-name), `WLP020` (missing-variant-fallback), `WLP021` (plugin-entry-skipped) and `WLP022` (plugin-files-skipped) ([PR #39](https://github.com/DoctorMozg/weaft/pull/39), [SGO-93](https://linear.app/sgonai/issue/SGO-93))
- Add rules `WLC016` (conditional-override), `WLC017` (model-value-unmapped), `WLC018` (antigravity-restriction) and `WLS015` (main-agent-type) ([PR #39](https://github.com/DoctorMozg/weaft/pull/39), [SGO-93](https://linear.app/sgonai/issue/SGO-93))
- Add artifact overrides under `targets.<host>.when.<param>` for declared Boolean parameters ([PR #39](https://github.com/DoctorMozg/weaft/pull/39), [SGO-93](https://linear.app/sgonai/issue/SGO-93))
- Emit Antigravity `mainAgent` from the optional Boolean subagent field `main_agent`, defaulting to `false` ([PR #39](https://github.com/DoctorMozg/weaft/pull/39), [SGO-93](https://linear.app/sgonai/issue/SGO-93))
- Emit native Claude Code skill fields `argument-hint`, `disable-model-invocation` and `user-invocable` and subagent fields `effort`, `maxTurns`, `color`, `omitClaudeMd`, `memory` and `isolation` from canonical source keys ([PR #39](https://github.com/DoctorMozg/weaft/pull/39), [SGO-93](https://linear.app/sgonai/issue/SGO-93))
- Add project-wide `template_imports` for portable operations and fragment macros ([project-wide imports](docs/src/portable-operations.md#project-wide-imports), [PR #43](https://github.com/DoctorMozg/weaft/pull/43), [SGO-175](https://linear.app/sgonai/issue/SGO-175/make-predefined-template-operations-reusable-across-environments))
- Declare common package files once with `shared_resources` and render them for each recipient ([ADR-0044](docs/decisions/0044-shared-package-resources-and-lint-environments.md), [SGO-176](https://linear.app/sgonai/issue/SGO-176/share-package-resources-and-lint-every-build-profile)) ([PR #44](https://github.com/DoctorMozg/weaft/pull/44))
- Accept repeatable `--param KEY=VALUE` in `weaft lint` ([SGO-176](https://linear.app/sgonai/issue/SGO-176/share-package-resources-and-lint-every-build-profile)) ([PR #44](https://github.com/DoctorMozg/weaft/pull/44))
- Filter host ZIPs with `--plugin` for collections that declare shared resources ([SGO-176](https://linear.app/sgonai/issue/SGO-176/share-package-resources-and-lint-every-build-profile)) ([PR #44](https://github.com/DoctorMozg/weaft/pull/44))
- Compile plugin collections: with `plugins_dir:` in `weaft.yaml`, each plugin folder becomes a package with its manifest and marketplace index for Claude Code, Codex and Cursor ([PR #18](https://github.com/DoctorMozg/weaft/pull/18))
- Add optional `plugin.yaml` files for plugin metadata, targets, parameters and MCP servers, and a repeatable `--plugin` flag on `build`, `preview`, `tokens` and `lint` ([PR #18](https://github.com/DoctorMozg/weaft/pull/18))
- Add plugin rules `WLP001`–`WLP015` ([PR #18](https://github.com/DoctorMozg/weaft/pull/18))
- Compile plugin collections for OpenCode as generated `index.ts` plugins with skills and subagents ([PR #20](https://github.com/DoctorMozg/weaft/pull/20))
- Add plugin `dependencies` to `plugin.yaml`, emitted in the Claude Code plugin manifest ([5302371](https://github.com/DoctorMozg/weaft/commit/53023712322f20f94dc8c81db6b8407ce8e18964))
- Emit rules, skills with assets and unrestricted subagents for the `antigravity` target ([5302371](https://github.com/DoctorMozg/weaft/commit/53023712322f20f94dc8c81db6b8407ce8e18964))
- Build Antigravity and Pi only when `targets.supported` lists them or `--target` names them; projects without a list keep the other five hosts ([PR #57](https://github.com/DoctorMozg/weaft/pull/57), [SGO-10](https://linear.app/sgonai/issue/SGO-10))
- Add the `pi` target for skills with assets; subagents need `targets.pi.subagents: pi-subagents-0.90.0` ([5302371](https://github.com/DoctorMozg/weaft/commit/53023712322f20f94dc8c81db6b8407ce8e18964))
- Run the applicable `weaft-lint` rules on compiled output and authored sources in `weaft lint` ([5302371](https://github.com/DoctorMozg/weaft/commit/53023712322f20f94dc8c81db6b8407ce8e18964))
- Add `weaft build --zip` for a ready-to-unpack ZIP per host and `weaft bundle-source` for a source ZIP to compile at runtime ([2b440f6](https://github.com/DoctorMozg/weaft/commit/2b440f68b975e9000ec3dd306f46fe0c1fe05538))
- Compile plugin hooks from one `hooks/hooks.json` for Claude Code and Codex, with per-host routes and rules `WLH005`–`WLH008` ([PR #39](https://github.com/DoctorMozg/weaft/pull/39), [SGO-93](https://linear.app/sgonai/issue/SGO-93))
- Package Codex plugin subagents as role prompts under `roles/` and add the `dispatch` template macro to call them ([PR #39](https://github.com/DoctorMozg/weaft/pull/39), [SGO-93](https://linear.app/sgonai/issue/SGO-93))
- Add listing metadata to `plugin.yaml` and `marketplace:`, such as display name, category and support links, and report values a host cannot carry with `WLP023` ([PR #39](https://github.com/DoctorMozg/weaft/pull/39), [SGO-93](https://linear.app/sgonai/issue/SGO-93))
- Add portable operations in `weaft/ops.j2` for delegation, questions, approvals, paths, tools and task lists, with rules `WLT006` and `WLT007` ([PR #29](https://github.com/DoctorMozg/weaft/pull/29), [SGO-97](https://linear.app/sgonai/issue/SGO-97))
- Add `model_tier` for subagents with project-wide model mappings ([PR #29](https://github.com/DoctorMozg/weaft/pull/29), [SGO-97](https://linear.app/sgonai/issue/SGO-97))
- Add `weaft targets --operations` to list operation support by host ([PR #29](https://github.com/DoctorMozg/weaft/pull/29), [SGO-97](https://linear.app/sgonai/issue/SGO-97))
- Skip whole skills, subagents, instructions, commands and hook files with a `when` condition ([PR #40](https://github.com/DoctorMozg/weaft/pull/40), [SGO-95](https://linear.app/sgonai/issue/SGO-95))
- Run Claude Code hook scripts on Codex through a generated Python adapter with `adapt: true` ([PR #41](https://github.com/DoctorMozg/weaft/pull/41), [SGO-171](https://linear.app/sgonai/issue/SGO-171))
- Render a plugin's `README.md.j2` to `README.md` ([PR #41](https://github.com/DoctorMozg/weaft/pull/41), [SGO-171](https://linear.app/sgonai/issue/SGO-171))
- Add `weaft package-antigravity-handoff` and `weaft stage-antigravity-back-translator` for the approved Mozg packages ([PR #47](https://github.com/DoctorMozg/weaft/pull/47), [SGO-177](https://linear.app/sgonai/issue/SGO-177))
- Add `weaft stage-antigravity-workspace` for the qualified Mozg workspace skills ([PR #48](https://github.com/DoctorMozg/weaft/pull/48), [SGO-177](https://linear.app/sgonai/issue/SGO-177))
- Resolve `instructions_path()` to the root `AGENTS.md` on Antigravity ([PR #49](https://github.com/DoctorMozg/weaft/pull/49), [SGO-178](https://linear.app/sgonai/issue/SGO-178))

#### Changes

- Check bodies that call portable operations without an import in `WLT007` ([PR #61](https://github.com/DoctorMozg/weaft/pull/61), [SGO-211](https://linear.app/sgonai/issue/SGO-211))
- Leave companions copied by `read_companion` out of the `WLC015` count, and count parameters in a skill's Markdown companions as used in `WLT002` when the skill calls it ([PR #62](https://github.com/DoctorMozg/weaft/pull/62), [SGO-212](https://linear.app/sgonai/issue/SGO-212))
- Name the operation when `skill_dir()` is called outside a skill ([PR #61](https://github.com/DoctorMozg/weaft/pull/61), [SGO-211](https://linear.app/sgonai/issue/SGO-211))
- Pin the private Antigravity workspace, back-translator and handoff stagers to the Mozg port 0.93.0 sources and outputs ([#54](https://github.com/DoctorMozg/weaft/pull/54), [SGO-205](https://linear.app/sgonai/issue/SGO-205))
- Add reference pages for portable operations, targets, commands, config files, frontmatter, template values and hooks ([PR #59](https://github.com/DoctorMozg/weaft/pull/59), [SGO-209](https://linear.app/sgonai/issue/SGO-209))
- Stabilize `weaft build --sourcemap` CLI help and documentation ([#19](https://github.com/DoctorMozg/weaft/pull/19))
- Ship directory-skill companion files, which ADR-0007 left unemitted, next to `SKILL.md` on hosts that support skill assets: `.md` companions render as templates and other files are copied as is ([PR #39](https://github.com/DoctorMozg/weaft/pull/39), [SGO-93](https://linear.app/sgonai/issue/SGO-93))
- Set an explicit mode on every host file `weaft build` writes: companion, plugin and skill asset files get 0755 for a `scripts` path component or `.sh` suffix and 0644 otherwise, compiled artifacts get 0644; ZIP archives always record the mode, directory builds apply it on Unix only, and source-map sidecars and `weaft init` files keep the default mode ([PR #39](https://github.com/DoctorMozg/weaft/pull/39), [SGO-93](https://linear.app/sgonai/issue/SGO-93))
- Show skill `assets/`, skill companion and plugin files in `weaft preview`, print binary files as a byte count, and add a row for each file a `when:` header omitted ([PR #39](https://github.com/DoctorMozg/weaft/pull/39), [SGO-93](https://linear.app/sgonai/issue/SGO-93))
- Admit Codex `model_reasoning_effort` values `low`, `medium`, `high` and `xhigh` (`xhigh` added), the efforts every bundled model advertises from Codex 0.173.0 to 0.177.4; other values are omitted with `WLC017` ([PR #39](https://github.com/DoctorMozg/weaft/pull/39), [SGO-93](https://linear.app/sgonai/issue/SGO-93))
- Print merged files in `weaft preview` as `build` writes them, and exit with status 1 on errors ([775651c](https://github.com/DoctorMozg/weaft/commit/775651cb4202ea307c62092ca9da1f9f3edbf8c2))
- Keep trailing newlines from template bodies, includes and fragments in the output ([PR #28](https://github.com/DoctorMozg/weaft/pull/28), [SGO-93](https://linear.app/sgonai/issue/SGO-93))

#### Fixes

- Report the nested `SKILL.md` `WLT001` error and exit `1` in `weaft tokens` when a Markdown file inside a skipped nested-`SKILL.md` folder (or aliased into it) dispatches a role ([PR #92](https://github.com/DoctorMozg/weaft/pull/92), [SGO-232](https://linear.app/sgonai/issue/SGO-232))
- Keep the exit code of `weaft` instead of panicking when the reader of its output closes the pipe, as `| head` does ([PR #91](https://github.com/DoctorMozg/weaft/pull/91), [SGO-220](https://linear.app/sgonai/issue/SGO-220))
- Stop `WLC006` and `WLC007` from reporting a host where the `when` condition disables the artifact ([PR #91](https://github.com/DoctorMozg/weaft/pull/91), [SGO-220](https://linear.app/sgonai/issue/SGO-220))
- Report `WLC006` and `WLC007` for every bare `ask` call that renders, whatever its spacing, and not for calls inside comments or raw blocks ([PR #91](https://github.com/DoctorMozg/weaft/pull/91), [SGO-220](https://linear.app/sgonai/issue/SGO-220))
- Reject an unknown `--target` in `weaft init` before creating the project directory ([PR #91](https://github.com/DoctorMozg/weaft/pull/91), [SGO-220](https://linear.app/sgonai/issue/SGO-220))
- Point frontmatter type errors at the offending value in the file ([PR #91](https://github.com/DoctorMozg/weaft/pull/91), [SGO-220](https://linear.app/sgonai/issue/SGO-220))
- Fail the build when a source folder entry or a directory skill cannot be read, instead of skipping it ([PR #91](https://github.com/DoctorMozg/weaft/pull/91), [SGO-220](https://linear.app/sgonai/issue/SGO-220))
- Check that every asset opens before writing a host folder, so an unreadable asset leaves no partial output ([PR #91](https://github.com/DoctorMozg/weaft/pull/91), [SGO-220](https://linear.app/sgonai/issue/SGO-220))
- Omit integers above the TOML limit from Codex subagent files instead of writing them as floats ([PR #91](https://github.com/DoctorMozg/weaft/pull/91), [SGO-220](https://linear.app/sgonai/issue/SGO-220))
- Render the `subagent` launch text from `dispatch` on Pi when the project selects the subagent extension ([PR #60](https://github.com/DoctorMozg/weaft/pull/60), [SGO-210](https://linear.app/sgonai/issue/SGO-210))

#### Breaking changes

- Replace finding codes in stderr with `WL` IDs. Scripts that match the old codes must use the IDs below ([#8](https://github.com/DoctorMozg/weaft/pull/8))
- Emit `disallowedTools: [Write, Edit, NotebookEdit]` for Claude Code subagents with `readonly: true`, restricting those tools at runtime ([#9](https://github.com/DoctorMozg/weaft/pull/9))
- Emit `background: true` for Claude Code subagents with `is_background: true`, running those subagents in the background ([#9](https://github.com/DoctorMozg/weaft/pull/9))
- Move the `capability`, `kind`, `budget`, `tokens`, and `serfmt` imports from `weaft_core` to `weaft_hosts` ([#7](https://github.com/DoctorMozg/weaft/pull/7))
- Reserve `when` under every artifact `targets.<host>` block ([override migration](docs/decisions/0031-conditional-frontmatter.md#compatibility-and-migration)) ([PR #39](https://github.com/DoctorMozg/weaft/pull/39), [SGO-93](https://linear.app/sgonai/issue/SGO-93))
- Reject subagent `model` values other than YAML strings or null at parse time ([subagent source](docs/src/subagents.md#one-source), [model migration](docs/decisions/0030-model-aliases-and-codex-pins.md#consequences)) ([PR #39](https://github.com/DoctorMozg/weaft/pull/39), [SGO-93](https://linear.app/sgonai/issue/SGO-93))
- Withhold the host with `WLC016` for subagent `targets.claude-code.tools: []` or whitespace-only descriptions in supported override positions ([override validation](docs/src/rules/wlc016.md#what-it-checks)) ([PR #39](https://github.com/DoctorMozg/weaft/pull/39), [SGO-93](https://linear.app/sgonai/issue/SGO-93))
- Reject Antigravity subagent override fields other than `description` and `model` with `WLC018`, including fields in inactive `when` branches ([restriction migration](docs/src/rules/wlc018.md#example)) ([PR #39](https://github.com/DoctorMozg/weaft/pull/39), [SGO-93](https://linear.app/sgonai/issue/SGO-93))
- Emit previously ignored overrides for Codex and Antigravity descriptions and Claude Code subagent tools ([override migration](docs/decisions/0031-conditional-frontmatter.md#compatibility-and-migration)) ([PR #39](https://github.com/DoctorMozg/weaft/pull/39), [SGO-93](https://linear.app/sgonai/issue/SGO-93))
- Exit with status 1 from `weaft tokens` when validation rejects an agent ([rejected agent behavior](docs/src/rules/wlc018.md#why-it-matters)) ([PR #39](https://github.com/DoctorMozg/weaft/pull/39), [SGO-93](https://linear.app/sgonai/issue/SGO-93))
- Require a selected `&OverrideView` in `map_fields` and `Target::validate_artifact` ([Rust caller migration](crates/weaft-core/src/pipeline/map.rs#L86)) ([PR #39](https://github.com/DoctorMozg/weaft/pull/39), [SGO-93](https://linear.app/sgonai/issue/SGO-93))
- Require `template_imports: Vec::new()` in Rust `ProjectInfo` struct literals for projects without imports ([ADR-0043](docs/decisions/0043-project-template-imports.md#consequences), [PR #43](https://github.com/DoctorMozg/weaft/pull/43), [SGO-175](https://linear.app/sgonai/issue/SGO-175/make-predefined-template-operations-reusable-across-environments))
- Add `WeftError::TemplateImport` to the public Rust error enum ([Rust API migration](docs/src/portable-operations.md#compiler-version-and-rollback), [PR #43](https://github.com/DoctorMozg/weaft/pull/43), [SGO-175](https://linear.app/sgonai/issue/SGO-175/make-predefined-template-operations-reusable-across-environments))
- Require `shared_resources` in Rust `ProjectInfo` and `Collection` literals and add `WeftError::SharedResource` to exhaustive error matches ([Rust callers](docs/src/port-migration.md#rust-callers), [SGO-176](https://linear.app/sgonai/issue/SGO-176/share-package-resources-and-lint-every-build-profile)) ([PR #44](https://github.com/DoctorMozg/weaft/pull/44))
- Rename the `gemini-cli` target to `antigravity`; the old ID is rejected as unknown ([c3750e3](https://github.com/DoctorMozg/weaft/commit/c3750e342e9f0deffadd3abbdbd24bf66cfb3f9c))
- Emit OpenCode subagents with `mode: subagent` and without `name` and `tools` ([f8d85d7](https://github.com/DoctorMozg/weaft/commit/f8d85d752b9316dbf675a08a3f2b6874f88dca29))
- Print `True`, `False` and `None` when a template converts a value with `~`, `join`, `string` or `format`; values printed directly or inside lists and maps stay lowercase ([PR #34](https://github.com/DoctorMozg/weaft/pull/34), [PR #57](https://github.com/DoctorMozg/weaft/pull/57), [SGO-10](https://linear.app/sgonai/issue/SGO-10))
- Reject Markdown files under `hooks/`; declare hooks in `hooks/hooks.json` ([PR #39](https://github.com/DoctorMozg/weaft/pull/39), [SGO-93](https://linear.app/sgonai/issue/SGO-93))
- Render existing `.md` files in skill directories as templates: undefined values or literal `{{`, `{%` and `{#` can fail the build, as can frontmatter keys other than `when` ([PR #39](https://github.com/DoctorMozg/weaft/pull/39), [SGO-93](https://linear.app/sgonai/issue/SGO-93))
- Reject unknown top-level keys in `weaft.yaml`, which were ignored before ([PR #60](https://github.com/DoctorMozg/weaft/pull/60), [SGO-210](https://linear.app/sgonai/issue/SGO-210))
- Exit with status 1 from `build`, `preview` and `tokens` when an artifact's `targets.supported` names an unknown host; the artifact was skipped before ([PR #60](https://github.com/DoctorMozg/weaft/pull/60), [SGO-210](https://linear.app/sgonai/issue/SGO-210))
- Add `WeftError::UnknownArtifactTarget` to the public Rust error enum ([PR #60](https://github.com/DoctorMozg/weaft/pull/60), [SGO-210](https://linear.app/sgonai/issue/SGO-210))

| Old diagnostic code | New rule ID | PR |
| --- | --- | --- |
| `weaft::lint::required` | `WLS001` | ([#8](https://github.com/DoctorMozg/weaft/pull/8)) |
| `weaft::lint::duplicate_name` | `WLX001` | ([#8](https://github.com/DoctorMozg/weaft/pull/8)) |
| `weaft::lint::invalid_name` | `WLS002` | ([#8](https://github.com/DoctorMozg/weaft/pull/8)) |
| `weaft::lint::invalid_target_id` | `WLF002` | ([#8](https://github.com/DoctorMozg/weaft/pull/8)) |
| `weaft::lint::dropped` | `WLC001` | ([#8](https://github.com/DoctorMozg/weaft/pull/8)) |
| `weaft::emit::dropped` | `WLC001` | ([#8](https://github.com/DoctorMozg/weaft/pull/8)) |
| `weaft::lint::empty_intersection` | `WLC002` | ([#8](https://github.com/DoctorMozg/weaft/pull/8)) |
| `weaft::lint::tools_not_enforced` | `WLC003` | ([#8](https://github.com/DoctorMozg/weaft/pull/8)) |
| `weaft::lint::ask_user_unsupported` | `WLC006` | ([#8](https://github.com/DoctorMozg/weaft/pull/8)) |
| `weaft::lint::ask_user_in_subagent` | `WLC007` | ([#8](https://github.com/DoctorMozg/weaft/pull/8)) |
| `weaft::lint::token_budget` | `WLB001` (over budget), `WLB002` (approaching budget) | ([#8](https://github.com/DoctorMozg/weaft/pull/8)) |
| `weaft::budget::hard_bytes` | `WLB003` | ([#8](https://github.com/DoctorMozg/weaft/pull/8)) |
| `weaft::lint::render` | `WLT001` | ([#8](https://github.com/DoctorMozg/weaft/pull/8)) |
| `weaft::lint::duplicate_skill` | `WLX002` | ([#8](https://github.com/DoctorMozg/weaft/pull/8)) |
| `weaft::lint::missing_skill_md` | `WLS003` | ([#8](https://github.com/DoctorMozg/weaft/pull/8)) |
| `weaft::lint::unused_parameter` | `WLT002` | ([#8](https://github.com/DoctorMozg/weaft/pull/8)) |
| `weaft::lint::asset_unsupported_by_target` (v1) | `WLC001` | ([#8](https://github.com/DoctorMozg/weaft/pull/8)) |
| `weaft::lint::subagent_unsupported_by_target` (v1) | `WLC001` | ([#8](https://github.com/DoctorMozg/weaft/pull/8)) |

- Move `weaft_core::compile` and `weaft_core::dispatch` to `weaft_core::render`, and `operations::Inventory` to `render::Inventory` ([PR #79](https://github.com/DoctorMozg/weaft/pull/79), [SGO-218](https://linear.app/sgonai/issue/SGO-218))
- Take a `&ScopedCtx`, built by `RoleLookup::ctx`, instead of a `RenderCtx` and a `RoleLookup` in the `render_*_scoped` functions ([PR #79](https://github.com/DoctorMozg/weaft/pull/79), [SGO-218](https://linear.app/sgonai/issue/SGO-218))
- Move `weaft_core::overrides` to `weaft_core::pipeline::overrides`, and `RolePin` and `RolePins` to `profiles` ([PR #76](https://github.com/DoctorMozg/weaft/pull/76), [SGO-218](https://linear.app/sgonai/issue/SGO-218))
- Move the plugin collection, shared resource, model tier and template import data types to `weaft_core::ir`, `HookSourceError` to `diag`, and the file variant types to `variants`; `companions::variant_path` is now only `weaft_hosts::variants::variant_path` ([PR #76](https://github.com/DoctorMozg/weaft/pull/76), [SGO-218](https://linear.app/sgonai/issue/SGO-218))
- Move `lint::info_hosts` and `lint::unit_hosts` to `weaft_core::ir` ([PR #77](https://github.com/DoctorMozg/weaft/pull/77), [SGO-218](https://linear.app/sgonai/issue/SGO-218))
- Take a `LintRequest` in `lint::collect_with_params` and a `&FieldContext` in `FieldTransformSet::transform` ([PR #81](https://github.com/DoctorMozg/weaft/pull/81), [SGO-218](https://linear.app/sgonai/issue/SGO-218))
- Remove `WeftError::FoldChainTooDeep`, which nothing returned ([PR #71](https://github.com/DoctorMozg/weaft/pull/71), [SGO-218](https://linear.app/sgonai/issue/SGO-218))
- Remove `Target::post_emit` from `weaft-targets`; no backend used it ([ADR-0002](docs/decisions/0002-field-mapping-escape-hatch-tiers.md)) ([PR #74](https://github.com/DoctorMozg/weaft/pull/74), [SGO-218](https://linear.app/sgonai/issue/SGO-218))
- Remove `Parameter::description`, `ArtifactMeta::from_skill_meta` and `ArtifactMeta::from_agent_meta`, which nothing outside tests called ([PR #90](https://github.com/DoctorMozg/weaft/pull/90), [SGO-218](https://linear.app/sgonai/issue/SGO-218))

### weaft-hosts

#### Features

- Add `weaft-hosts` 0.1.0 (AGPL-3.0-only) with the shared host registry ([#7](https://github.com/DoctorMozg/weaft/pull/7))
- Add the shared `WL` rule registry, including `WLP001`–`WLP008` reserved for future compiler plugin findings ([#8](https://github.com/DoctorMozg/weaft/pull/8))
- Add the shared version 1 source-map type ([#11](https://github.com/DoctorMozg/weaft/pull/11))

#### Changes

- Document compiler plugin diagnostics `WLP001`–`WLP015` ([#19](https://github.com/DoctorMozg/weaft/pull/19))
- Add an optional sorted `omitted` array (`path`, `source_path`, `when`) to version 1 source maps; maps without omissions are byte-identical to before ([PR #39](https://github.com/DoctorMozg/weaft/pull/39), [SGO-93](https://linear.app/sgonai/issue/SGO-93))

#### Breaking changes

- Add the required `HostCapabilities` fields `operations` and `models`, with each host's tool names, locations and subagent model rules ([ADR-0048](docs/decisions/0048-host-operation-and-model-facts.md)) ([PR #88](https://github.com/DoctorMozg/weaft/pull/88), [SGO-218](https://linear.app/sgonai/issue/SGO-218))
- Take `&HostCapabilities` instead of the host id in `operations::location` ([PR #88](https://github.com/DoctorMozg/weaft/pull/88), [SGO-218](https://linear.app/sgonai/issue/SGO-218))
- Keep the original host's tool names, locations and model rules in a `HostCapabilities` copied under a new id; dated value tables stay tied to the registered id ([PR #88](https://github.com/DoctorMozg/weaft/pull/88), [SGO-218](https://linear.app/sgonai/issue/SGO-218))
- Move `capability::Tokenizer` to `tokens::Tokenizer`, and the JSON value type and codec from `hooks` to `ordered_json` ([PR #73](https://github.com/DoctorMozg/weaft/pull/73), [SGO-218](https://linear.app/sgonai/issue/SGO-218))

### weaft-lint

#### Features

- Add the standalone binary for host-native files with `weaft-lint.toml` configuration and text, JSON, and GitHub output. New rule findings can fail `--strict` runs ([#12](https://github.com/DoctorMozg/weaft/pull/12))
- Report invalid frontmatter YAML with `WLS004` ([#12](https://github.com/DoctorMozg/weaft/pull/12))
- Report configuration notices with `WLF003`, which stays a warning under `--strict` ([#12](https://github.com/DoctorMozg/weaft/pull/12))
- Check Codex instruction chain size (`WLB004`), invalid config (`WLS005`), and unreadable instruction files (`WLX005`) ([#13](https://github.com/DoctorMozg/weaft/pull/13))
- Check required frontmatter (`WLS006`), agent name format (`WLS007`), enum values (`WLS008`), and description listing caps (`WLS009`) ([#14](https://github.com/DoctorMozg/weaft/pull/14))
- Report ignored host keys with `WLC008`. The rejection rule `WLC009` is registered and implemented, with zero matching entries in the current host key tables ([#14](https://github.com/DoctorMozg/weaft/pull/14))
- Check same-name subagents (`WLX003`) and shadowed instructions (`WLX004`) ([#14](https://github.com/DoctorMozg/weaft/pull/14))
- Check estimated token budgets with `WLB005` ([#14](https://github.com/DoctorMozg/weaft/pull/14))
- Add `--profile portable` for Agent Skills keys, required fields, name format, directory names, description length, compatibility length, and YAML parsing (`WLA001`, `WLA002`, `WLA003`, `WLA004`, `WLA005`, `WLA006`, `WLA007`) ([#14](https://github.com/DoctorMozg/weaft/pull/14))
- Check explicitly selected prompt files for malformed frontmatter (`WLM001`) and estimated body size (`WLM002`) ([#14](https://github.com/DoctorMozg/weaft/pull/14))
- Add `--emitted HOST DIR` to check compiled files for a selected host. Compiled TOML agents and JSON configuration are reported as skipped. ([#15](https://github.com/DoctorMozg/weaft/pull/15))
- Add `--sourcemap FILE` to attribute emitted findings to source artifacts when the file hash matches the map ([#15](https://github.com/DoctorMozg/weaft/pull/15))
- Add frozen `weaft-lint.toml` v1 baseline fixture and regression test suite covering rules, exclusions, ignores, and the `portable` profile ([#19](https://github.com/DoctorMozg/weaft/pull/19))
- Add a rule coverage comparison with agnix ([#19](https://github.com/DoctorMozg/weaft/pull/19))
- Cite upstream host documentation in discovery and key tables ([#19](https://github.com/DoctorMozg/weaft/pull/19))
- Add 25 rules for plugins, hooks, tool grants, file references and authoring style: `WLC010`–`WLC014`, `WLG001`–`WLG007`, `WLH001`–`WLH004`, `WLP016`–`WLP018`, `WLS010`–`WLS012`, `WLS014`, `WLX006` and `WLX007` ([5302371](https://github.com/DoctorMozg/weaft/commit/53023712322f20f94dc8c81db6b8407ce8e18964))
- Add `--profile authoring` for the `WLG` rules ([5302371](https://github.com/DoctorMozg/weaft/commit/53023712322f20f94dc8c81db6b8407ce8e18964))
- Check Antigravity and Pi files, including with `--emitted` ([5302371](https://github.com/DoctorMozg/weaft/commit/53023712322f20f94dc8c81db6b8407ce8e18964))

#### Changes

- Remove the preview banner from `weaft-lint --version` and stabilize `--sourcemap` CLI help ([#19](https://github.com/DoctorMozg/weaft/pull/19))
- Report Codex instruction-chain failures as `WLX005` errors in default scans ([#19](https://github.com/DoctorMozg/weaft/pull/19))

#### Fixes

- Keep the exit code of `weaft-lint` instead of panicking when the reader of its output closes the pipe ([PR #91](https://github.com/DoctorMozg/weaft/pull/91), [SGO-220](https://linear.app/sgonai/issue/SGO-220))
- Accept the Claude Code hook event `TaskCreated` in `WLH001` ([PR #91](https://github.com/DoctorMozg/weaft/pull/91), [SGO-220](https://linear.app/sgonai/issue/SGO-220))
- Omit the column from `WLH001` when malformed hook JSON ends at a line break, instead of reporting column 0 ([PR #91](https://github.com/DoctorMozg/weaft/pull/91), [SGO-220](https://linear.app/sgonai/issue/SGO-220))
- Report a plugin symlink that leads back to itself in `WLP017` ([PR #91](https://github.com/DoctorMozg/weaft/pull/91), [SGO-220](https://linear.app/sgonai/issue/SGO-220))
- Print a problem shared by several hosts once in `text` and `github` output; `json` still lists it per host ([PR #91](https://github.com/DoctorMozg/weaft/pull/91), [SGO-220](https://linear.app/sgonai/issue/SGO-220))
- Stop `WLX006` from reporting an existing file when its path is followed by `)`, `]`, `!`, `?` or `:` ([PR #53](https://github.com/DoctorMozg/weaft/pull/53), [SGO-202](https://linear.app/sgonai/issue/SGO-202))
- Stop `WLX006` from reporting paths shortened with `...` ([PR #30](https://github.com/DoctorMozg/weaft/pull/30), [SGO-93](https://linear.app/sgonai/issue/SGO-93))

## [0.1.0] - 2026-05-29

### Features

- Add project model: a `weaft.yaml` info file plus `skills/`, `agents/`, `fragments/`, and optional `assets/` directories; frontmatter is YAML, bodies are Jinja2 ([6d55200](https://github.com/DoctorMozg/weaft/commit/6d552007b2c1abde9c4dbaf1edf016558c9dc21f))
- Add capability matrix (`weaft-core::capability`) for `claude-code`, `cursor`, and `agents-md`, exposed to templates as `{{ host.* }}`, including subagent capabilities (`supports_subagents`, `subagent_tool`, `agent_layout`, `agent_supports_tools`, `agent_supports_readonly`) ([6d55200](https://github.com/DoctorMozg/weaft/commit/6d552007b2c1abde9c4dbaf1edf016558c9dc21f))
- Add capability-aware skill compilation: Claude `SKILL.md` (with `allowed-tools`), Cursor `.mdc` (with `globs` / `alwaysApply`), and a single concatenated `AGENTS.md` ([6d55200](https://github.com/DoctorMozg/weaft/commit/6d552007b2c1abde9c4dbaf1edf016558c9dc21f))
- Add capability-aware subagent compilation: Claude `agents/<name>.md` (tool allowlist) and Cursor `agents/<name>.md` (`readonly` / `is_background`); `agents-md` is skipped with a warning ([6d55200](https://github.com/DoctorMozg/weaft/commit/6d552007b2c1abde9c4dbaf1edf016558c9dc21f))
- Add shared `fragments/` via Jinja `{% include %}` / `{% import %}`, with strict-undefined rendering so `{{ host.* }}` typos fail the build ([6d55200](https://github.com/DoctorMozg/weaft/commit/6d552007b2c1abde9c4dbaf1edf016558c9dc21f))
- Add parameters declared in `weaft.yaml`, overridable with `--param key=value` ([6d55200](https://github.com/DoctorMozg/weaft/commit/6d552007b2c1abde9c4dbaf1edf016558c9dc21f))
- Add CLI commands `init`, `build`, `preview`, `lint`, `tokens`, `targets` ([6d55200](https://github.com/DoctorMozg/weaft/commit/6d552007b2c1abde9c4dbaf1edf016558c9dc21f))
- Add lints: required fields, target validity (unknown id, asset/subagent unsupported), unused parameter, and a soft token budget (`--strict`) ([6d55200](https://github.com/DoctorMozg/weaft/commit/6d552007b2c1abde9c4dbaf1edf016558c9dc21f), [937abda](https://github.com/DoctorMozg/weaft/commit/937abda074a4985f77a6ef0b6e5b05f4bd0b068e))
- Add `examples/quickstart` plus snapshot and CLI integration tests ([6d55200](https://github.com/DoctorMozg/weaft/commit/6d552007b2c1abde9c4dbaf1edf016558c9dc21f))

### Changes

- Token budgets are weaft heuristics, not host-documented limits; token counts use an approximate (`cl100k_base`) tokenizer ([6d55200](https://github.com/DoctorMozg/weaft/commit/6d552007b2c1abde9c4dbaf1edf016558c9dc21f))

[0.3.0]: https://github.com/DoctorMozg/weaft/compare/v0.2.0...v0.3.0
[0.2.0]: https://github.com/DoctorMozg/weaft/compare/v0.1.0...v0.2.0
[0.1.0]: https://github.com/doctormozg/weaft/releases/tag/v0.1.0
