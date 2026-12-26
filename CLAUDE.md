# CLAUDE.md

This file provides guidance to Claude Code (claude.ai/code) when working with code in this repository.

## What weaft is

weaft is a **capability-aware compiler** for coding-agent configuration. One source
*project* compiles to host-specific files for seven hosts: `claude-code`, `cursor`,
`agents-md`, `opencode`, `codex`, `antigravity`, and `pi`. It handles nine artifact kinds:
instructions, skills, subagents, commands, MCP servers, settings, plugins, hooks and ignore
files. The compiler branches on a **(host × kind) capability matrix**, so one source
produces *meaningfully different* output per target (different instructions, different
frontmatter, or an honest drop warning), not just a renamed file. Read `README.md` for the
showcase demos (the `safe-deleter` skill and the `code-reviewer` subagent).

## Commands

```bash
cargo build                                   # build the workspace
cargo test                                    # unit + snapshot + CLI integration tests
cargo test -p weaft-cli safe_deleter_cursor   # run a single test by name
cargo clippy --all-targets -- -D warnings     # lint (CI-equivalent; must be clean)
cargo fmt --check                             # formatting gate (run `cargo fmt` to fix)
RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps  # docs gate

# Run the CLI
cargo run -p weaft-cli -- build   --manifest-path examples/quickstart
cargo run -p weaft-cli -- preview --target cursor --manifest-path examples/quickstart
cargo run -p weaft-cli -- lint    --manifest-path examples/quickstart   # --strict to fail on budget
cargo run -p weaft-cli -- tokens  --manifest-path examples/quickstart
cargo run -p weaft-cli -- targets                                       # print the capability matrix

# Run the standalone linter and regenerate its rule reference
cargo run -p weaft-lint -- --root examples --allow-empty  # examples contains compiler sources
WEAFT_LINT_BLESS=1 cargo test -p weaft-lint rules_reference
```

**Snapshot tests** use `insta`. After an intentional output change, regenerate with
`INSTA_UPDATE=always cargo test` and review the `.snap` diffs before committing.
Snapshots live in `crates/weaft-cli/tests/integration/**/snapshots/`.

**End-to-end demo check** (the project's reason to exist — keep these diffs meaningful):

```bash
cargo run -p weaft-cli -- build --manifest-path examples/quickstart
cargo run -p weaft-lint -- --emitted claude-code dist/claude-code
diff dist/claude-code/skills/safe-deleter/SKILL.md dist/cursor/rules/safe-deleter.mdc
diff dist/claude-code/agents/code-reviewer.md      dist/cursor/agents/code-reviewer.md
```

**README images** are in the SGON brand style (`/home/drmozg/Work/Petproj/sgon-brand`). Edit the
source and rerender; never edit a `.gif` or lockup `.svg` by hand:

- `assets/gifs/<name>.gif` ← `assets/gifs/src/<name>.html`, rendered by
  `assets/gifs/src/render.sh <name>` (needs ffkit from the mozg-video ffmpeg-render plugin).
  The text in each GIF is real CLI output; if the output changes, update the page.
- `assets/hero/weaft-{paper,enamel}.webp` ← `assets/hero/src/hero.html` and its Drafting-sheet
  plate `plate-drafting.webp` (Nano Banana Pro, BRANDBOOK §9.2), rendered by `assets/hero/src/render.sh`.
- `assets/logo/weaft-mark-*.svg` is the mark (five rounded bars tracing a "w", one gold); keep it in
  sync with `MARK_BARS` in `assets/logo/src/lockup.py`, which writes `weaft-lockup-*.svg` from
  `<Archivo[wdth,wght].ttf>`. Copy the enamel lockup to `assets/gifs/src/kit/` for the GIF band.

## Architecture

The workspace has **cli → targets → core → hosts** and **cli → weaft-lint → hosts**.
Both CLI and targets also depend directly on hosts. A compile follows the seven-stage
pipeline from ADR-0001:

```
parse → resolve → render → map → serialize → emit → merge
 core     core     core    core   targets    core    cli
```

`render` is the only stage that runs templates. Every other stage reads the capability
matrix as data.

- **`weaft-hosts`**: the host registry and shared types. Every other crate depends on it.
  It is MIT. Every crate shares the workspace version.
  - `capability.rs` is **the load-bearing artifact**: one `HostCapabilities` const per host,
    registered in `by_id`/`all`. Each host carries host-wide flags plus a `kinds` table with
    one `KindCapabilities` cell per kind: `disposition` (`Native` / `Fold { into }` /
    `Drop`), `layout` (path template), `format`, `frontmatter_dialect`, `field_map` and
    `budget`. `operations` holds the host's tool names, locations and operation support, `models` its
    subagent model rules (ADR-0048).
  - `operations.rs` holds the support rules over that data and names no host.
  - `kind.rs`: the closed `ArtifactKind` set. Four prose kinds come from folders (`skills/`,
    `agents/`, `instructions/`, `commands/`), hooks from
    `hooks/hooks.json`; `mcp_servers`, `settings`, `plugin` and `ignore` are manifest-only
    singletons in `weaft.yaml`. Adding a kind is an ADR.
  - `budget.rs` defines token and byte budgets with soft or hard severity (ADR-0005).
  - `rules.rs` is the `WL` rule registry. It defines IDs, names, and strict-mode escalation.
  - `tokens.rs` counts tokens. `serfmt.rs` defines serialization formats.
- **`weaft-core`**: the compiler library.
  - `ir/`: `Project { info, artifacts, root }` holds one kind-tagged `Vec<Artifact>`.
    Per-target override blocks stay raw YAML under `targets.<id>`. The plain data types of
    plugin collections, shared resources, model profiles and template imports live here too.
  - `parse.rs`: `load_project` reads `weaft.yaml` and hands the project root to `source/`.
  - `source/`: artifact loading. It walks the kind folders (flat `name.md` or directory
    `name/SKILL.md` skills, ADR-0007), parses one file's text into an artifact and synthesizes
    manifest singletons.
  - `render/`: `render` uses minijinja with **`UndefinedBehavior::Strict`** (a
    `{{ host.* }}` typo is a hard error, by design). Templates see `host` as a kind-scoped
    view: host-wide fields, `host.kind` (the current cell) and `host.supports.<kind>`. A
    directory skill's loader root is its own directory (`phases/…` includes); `fragments/`
    resolves from the project root. Bare calls to the built-in operations
    (`render/templates/{ask,ops,workflow}.j2`) need no import: `template_imports/resolve.rs`
    rewrites them when a template loads (ADR-0046). `render/read_companion.rs` refers to a
    skill's companion file where the host ships it and copies the text elsewhere (ADR-0047).
    `render/dispatch/` resolves roles for Codex dispatch; a `RoleLookup` builds a `ScopedCtx`
    that keeps the two together, and the `render_*_scoped` entry points take it.
    `render/inventory.rs` is the per-target inventory and `render/operations/` the checked
    operation functions. `render/mod.rs` documents the file layering.
  - `pipeline/`: `resolve` (disposition per artifact × host, switched by `Scope::Project` vs
    `Scope::Package`), `overrides` (the effective `targets.<host>` view that `map` reads, plus
    Claude activation candidate selection), `denylist` (top-level fallback and string-list
    parsing/merging), `map` (canonical fields → host-keyed fields via `field_map` +
    `FieldTransformSet`), `guards/` (`WLC019 guard-not-enforced` classifier, ADR-0049), and `emit`
    (path from the layout template).
  - `plugin/`: collection discovery, `plugin.yaml` merge and plugin diagnostics. `Unit` borrows
    project-level or per-plugin state for lint and compilation.
  - `lint/`: `mod.rs` is the facade (`run`, `collect*`, `LintRequest`, config and guard entry
    points) and lists the passes: `plugin`, `required`, `targets`, `layout`, `ask_user`,
    `portable`, `represented`, `unknown_field`, `unused`, `budget`, plus `effective` and
    `field_findings`. Layers, each importing only the ones above it: `hosts`, `target_ids` →
    `conditions` (`Conditions`, `LintScope`) and `fields` → passes → `effective`, `field_findings` → `mod.rs`.
    `config` applies the manifest's `lint:` levels and allowances. Findings carry `WL` rule
    IDs through typed `&'static Rule` handles from `crates/weaft-hosts/src/rules.rs`.
    `--strict` upgrades warnings according to each rule's `escalates` column.
  - also `params.rs`, `diag/`, `fs/`, `source_text/` (frontmatter, YAML spans, template tag lexer),
    `variants.rs` and `fragments.rs`.
- **`weaft-targets`**: the `Target` trait (`id`, `capabilities`, `field_transforms`,
  `emit_artifact`, `package_files`) with one backend per host. Backends receive the
  already-rendered body; most are a few lines because layout and fields are matrix data.
  `serialize/` frames output as YAML-frontmatter Markdown, `.mdc`, plain Markdown, TOML
  or JSON.
- **`weaft-cli`**: layered `commands` → `preflight` → `compile` → `output` → `paths`, with
  `diagnostics` and `target_selection` beside them. Nothing below `commands` imports from it;
  `tests/layering/` enforces this table, the layers inside `compile/` and `compile/stage/`, and a
  400-line cap on production files.
  - `commands/` holds one module per subcommand (`build`, `preview`, `lint`, `tokens`,
    `targets`, `init`, `bundle_source`). `build/` splits into `plan.rs` (what one host writes,
    a `HostPlan`), `write.rs` (writing it, source map last), `zip.rs` and `codex_manifests.rs`.
    `tokens/` and `lint/` keep their helpers beside the command. `commands/antigravity/` holds
    the maintainer staging commands (ADR-0029, ADR-0042): `hooks`, `handoff`, `workspace`,
    `back_translator` and their shared `staging`.
  - `compile/` is the per-target compile; `driver.rs` holds the entry points and the pipeline doc.
    Layers, each importing only the ones above it: leaf helpers (`mode.rs` has `HostRun`, the
    read-only side of a compile; `site.rs`, `findings.rs`, `locations.rs`, `input.rs`, `output.rs`)
    → `state/` (what a compile builds: `Built` = findings, role guards, emissions, tokens; `Selection`) →
    `stage/` (`intake`, `render`, `hooks`, `companions/`, `plugin_files`, `roles/`; a stage takes
    `Built` when it uses findings, emissions and tokens, otherwise only the parts it uses) with
    `preselect.rs` and `name_findings.rs` → `host_build.rs` (`HostBuild` and `compile_output`) → `units.rs` (the unit loop) →
    `token_inventory.rs` → `driver.rs`. Beside them: `finish.rs` (final files after the collision
    gate), `merge.rs` (the merge stage: concatenates files that share a path (`AGENTS.md`), enforces
    hard byte budgets on the final bytes, and defines `Member`), `gate/` and `claims.rs` (collision
    gate), `package.rs` (manifests and marketplace index), `hook_publish.rs`, `hook_outputs.rs`
    (stale-hook gate), `unread_routes.rs`, `logical_duplicates.rs`, `withhold.rs`,
    `plugin_filter.rs` and `fence.rs`.
  - `output/` is everything written to disk: `write_file`, `containment.rs` (link-free writes) and
    `archive/` (`mod.rs` writes ZIPs, `inventory.rs` validates member names). `paths.rs` holds
    the path spellings and file modes. `preflight.rs` has the checks run before the host loop.
  - `build` and `preview` and `lint` all go through `compile`. `build` also copies skill `assets/`
    to the matrix-derived skill directory.
  With `--sourcemap`, `commands/build/write.rs` writes `<out>/.weaft/<host>.sourcemap.json` for each
  host that emitted at least one compiled file. Copying just the host directory leaves the
  sidecar under the output root. Plain builds remove existing sidecars for the hosts they
  build. `preview` and `weaft lint` leave sidecars untouched. The version 1 type is in
  `crates/weaft-hosts/src/sourcemap.rs`. Each entry covers a whole compiled file that
  survives asset copying. For a merged `AGENTS.md`, the entry lists all contributing
  sources in section order and includes the emitted bytes' FNV-1a hash so a reader can
  check whether the map still matches the file.
- **`weaft-lint`** has a standalone binary for host-native files and a library used by
  `weaft lint` on in-memory compiler output. Its sole internal dependency is `weaft-hosts`,
  pinned exactly to the workspace version. `hosts.rs` is the only module that imports the shared crate directly.

### Extending

- **New host**: add a `HostCapabilities` const with all nine `kinds` cells (including each
  kind's plugin-scope cell and `HostCapabilities.package`), `operations` and `models` in its own
  file under `crates/weaft-hosts/src/capability/hosts/`. Answer every tool and location slot, with
  `None` where the host documents nothing; a host built from another with `..` sets both fields
  itself. `ModelNames::DatedTable` and `EffortValues::DatedTable` need a table in
  `model_aliases.rs`. In `capability/hosts.rs`, declare the private module and re-export its const; re-export the const again in `capability.rs` and list it in
  `all()` in `capability/registry.rs`. Implement `Target` in a new module declared in
  `crates/weaft-targets/src/lib.rs` and register it at the same position in
  `crates/weaft-targets/src/registry.rs` (`crates/weaft-targets/src/registry_tests.rs` fails on order
  drift). A host that emits manifests or marketplace indexes overrides `package_files` and
  needs a `ManifestRules` entry in `crates/weaft-targets/src/package/manifest_rules.rs`.
  Update the linter's discovery table in `crates/weaft-lint/src/discovery/table.rs` and its
  selectable host list in `crates/weaft-lint/src/hosts.rs`. Cover new layouts in
  native, emitted, and embedded lint where the host supports them. Record the host's answers with
  `WEAFT_ANSWERS_BLESS=1 cargo test -p weaft-hosts -p weaft-core recorded` and review the diff.
  Some behavior is still keyed by host id: the wording in `render/templates/{ops,dispatch}.j2`, the
  Codex setup in `render/install.rs`, `FIELD_DEFAULTS` and `OVERRIDE_FIRST` in
  `capability/fields.rs`, hook routes, package validation, and checks in lint, overrides and the build
  command. Search for `host.id` and the existing host names to find them.
  `PackageSpec.icon_path` optionally places the icon at a path with `{ext}` filled
  from the lowercased source extension. `PackageSpec.plugin_files` enables
  `scripts/`, `shared/`, `references/` and `README.md` at the package root.
  Claude Code and Codex enable it. Cursor and OpenCode leave it off. Antigravity's
  isolated package capability remains deferred in the public registry.
- **Host format detail**: prefer data (a `field_map` entry or a layout template). Use a
  per-host `FieldTransformSet` only for value rewrites (ADR-0002 escape-hatch tiers).
- A host-wide field on `HostCapabilities` is visible to every template as `{{ host.* }}`
  with no other wiring, unless it is marked `#[serde(skip)]` (`operations`, `models`, `package`,
  `kinds`, `hook_dialect`, `implicit_target`).

## Repo-specific invariants (don't regress these)

- **Honesty about budgets/tokenizers.** Token budgets (e.g. 8000 Claude / 6000 Cursor
  skills) are weaft *heuristics*, not host limits; token counts use `cl100k_base` as an
  *approximation* of Claude's non-public tokenizer. Hard byte caps (codex `AGENTS.md`,
  32 KiB) are real host limits. The disclaimers in `tokens`/`targets` output and the
  README must stay.
- **Frontmatter key casing is deliberate**: Claude emits `allowed-tools` (hyphen) though
  the override key is `allowed_tools`; Cursor emits `alwaysApply` (camelCase).
- A kind a host can't represent resolves to `Drop`: **skip with a warning** naming the
  artifact and host, never emit something broken. Only declared artifacts can drop.
- **Determinism**: output is byte-identical across runs and platforms (`tests/integration/determinism/`).

## Git

Use `master` as the primary branch. Licensed MIT.

<!-- mz-gov:governance-policy v=unknown start -->
<!-- source: governance-policy.md -->
## Development Governance Policy

This project records the *why* behind substantial design decisions and keeps AI-proposed decisions traceable and human-approved. The `govern` pipeline does the work; this policy says when to reach for it.

## When governance applies

Run `/govern <the decision>` for a change that is **substantial AND ambiguous** — both must hold.

- **Substantial** — it changes externally observable behavior, a public API or wire format, a data schema or migration, a dependency, a module boundary, or the security posture; or it is **hard to reverse** (a one-way door).
- **Ambiguous** — more than one reasonable approach a competent engineer could defend.

**Exempt** (no artifact needed): a behavior-preserving refactor; an objective improvement along a numeric axis (speedup, warning removal, dependency bump with no API change); a dev-invisible / tool-internal change; a throwaway prototype or spike.

When in doubt, run `/govern` — it tells you if no artifact is needed and records a one-line exemption note. Manufacturing ambiguity that isn't there is not the goal; skipping a genuine one-way door is the failure.

## Where artifacts live

Durable governance artifacts are committed to the repository:

- `docs/decisions/` — ADRs (a decision made; record the why)
- `docs/rfcs/` — RFC/RFD (a decision still open; structure the debate)
- `docs/design/` — design docs (a decision made; specify the build)

Transient pipeline state lives under `.mz/task/` and is not committed.

## AI-provenance and human sign-off (non-negotiable)

Every governed decision carries an AI-provenance block — the proposing **agent**, the exact **model id**, a **timestamp**, and the **trigger** — and a recorded **human sign-off**. An agent **proposes**; a human **approves**. A decision artifact without a recorded sign-off is **not done**.

## How to act (be proactive)

Before you encode a substantial, ambiguous design choice into code, invoke `/govern <the decision>` yourself. Do not silently bake such a decision into a diff and leave the reasoning unrecorded — surface it through the pipeline so it gets a real artifact and a human's name on it.
<!-- mz-gov:governance-policy end -->
