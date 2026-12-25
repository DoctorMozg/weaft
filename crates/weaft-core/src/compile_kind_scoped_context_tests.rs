//! Kind-scoped template context: host-wide facts plus `host.kind.*` cell facts plus
//! `host.supports.<kind>` booleans.
//!
//! Pins the `HostView` render-context surface: host-wide `{{ host.* }}` fields stay addressable,
//! the artifact's kind cell is exposed as `host.kind.disposition` / `host.kind.format`, and
//! `host.supports.<kind>` is true exactly when that kind's disposition is not `Drop`.
//! Strict-undefined applies, so `host.kind.<typo>` is a hard render error. Tests go through the
//! public `render_skill`/`render_agent` entry points and assert rendered output.

use super::tests::fixture;
use super::*;
use crate::ir::Targets;
use std::collections::BTreeMap;
use weaft_hosts::capability::{AGENTS_MD, CLAUDE_CODE, HostCapabilities};

fn skill(body: &str) -> Artifact {
    fixture(ArtifactKind::Skill, "demo", body, "demo.md")
}

fn project() -> ProjectInfo {
    ProjectInfo {
        name: "proj".into(),
        version: "0.1.0".into(),
        description: String::new(),
        meta: Default::default(),
        targets: Targets::default(),
        parameters: BTreeMap::new(),
        model_profiles: BTreeMap::new(),
        template_imports: Vec::new(),
        shared_resources: Vec::new(),
        settings: None,
        mcp_servers: BTreeMap::new(),
        ignore: Vec::new(),
        plugin: None,
        lint: None,
        plugins_dir: None,
        marketplace: None,
    }
}

/// Render a skill body against a host, returning the rendered string (panics on error).
/// Used where a successful render is expected so the assertion is on the output text.
fn rendered(body: &str, host: &HostCapabilities) -> String {
    render(
        &skill(body),
        &flat_ctx(&project(), host, &BTreeMap::new(), Path::new(".")),
    )
    .expect("render must succeed")
}

#[test]
fn host_wide_fact_still_resolves() {
    // Regression: host-wide facts remain addressable as `host.<field>` independently of the
    // kind sub-object (C-TEMPLATE-CONTEXT). The HostView must flatten the host fields.
    let out = rendered("{{ host.display_name }}", &CLAUDE_CODE);
    assert_eq!(out, "Claude Code");
}

#[test]
fn kind_scoped_disposition_resolves_to_the_artifacts_cell() {
    // `host.kind.disposition` must resolve to the cell for the artifact being rendered (a
    // Skill here). Claude's Skill cell is Native, which serializes snake_case to "native"
    // (every capability enum uses `rename_all = "snake_case"`).
    let out = rendered("{{ host.kind.disposition }}", &CLAUDE_CODE);
    assert_eq!(
        out, "native",
        "host.kind.disposition must be the rendered Skill cell's disposition for claude",
    );
}

#[test]
fn kind_scoped_format_resolves_to_the_artifacts_cell() {
    // The other kind-scoped fact: `host.kind.format` is the cell's SerFormat. Claude's Skill
    // cell is YamlFrontmatterMarkdown → snake_case "yaml_frontmatter_markdown".
    let out = rendered("{{ host.kind.format }}", &CLAUDE_CODE);
    assert_eq!(
        out, "yaml_frontmatter_markdown",
        "host.kind.format must be the rendered cell's serialization format",
    );
}

#[test]
fn supports_query_is_true_for_a_natively_supported_kind() {
    // C-TEMPLATE-CONTEXT: a template MUST be able to query whether a host supports a kind.
    // claude-code represents subagents natively → host.supports.subagent is true.
    let out = rendered(
        "{% if host.supports.subagent %}YES{% else %}NO{% endif %}",
        &CLAUDE_CODE,
    );
    assert_eq!(
        out, "YES",
        "claude-code supports subagents → host.supports.subagent true"
    );
}

#[test]
fn supports_query_is_false_for_a_dropped_kind() {
    // agents-md has no subagent primitive (its Subagent cell is Drop) → the support query is
    // false. This is the disposition != Drop derivation made template-visible.
    let out = rendered(
        "{% if host.supports.subagent %}YES{% else %}NO{% endif %}",
        &AGENTS_MD,
    );
    assert_eq!(
        out, "NO",
        "agents-md drops subagents → host.supports.subagent false"
    );
}

#[test]
fn unknown_kind_scoped_field_is_a_hard_render_error_while_real_ones_resolve() {
    // Strict-undefined must apply to the kind sub-object specifically: a *real* kind-scoped
    // field (`host.kind.disposition`) renders, while a typo'd sibling (`host.kind.nonexistent`)
    // is a hard error — not silent empty output. Pinning both in one test keeps the typo check
    // meaningful: it can't pass trivially because `host.kind` is wholly undefined.
    let ok = render(
        &skill("{{ host.kind.disposition }}"),
        &flat_ctx(&project(), &CLAUDE_CODE, &BTreeMap::new(), Path::new(".")),
    );
    assert!(
        ok.is_ok(),
        "a real kind-scoped field (host.kind.disposition) must resolve",
    );

    let typo = render(
        &skill("{{ host.kind.nonexistent }}"),
        &flat_ctx(&project(), &CLAUDE_CODE, &BTreeMap::new(), Path::new(".")),
    );
    assert!(
        typo.is_err(),
        "host.kind.nonexistent must be a hard render error under UndefinedBehavior::Strict",
    );
}
