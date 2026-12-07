# Changelog

All notable changes to this project are documented here. The format is based on
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and this project adheres to
[Semantic Versioning](https://semver.org/spec/v2.0.0.html).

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

[0.1.0]: https://github.com/doctormozg/weaft/releases/tag/v0.1.0
