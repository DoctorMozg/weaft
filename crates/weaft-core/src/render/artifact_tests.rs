use super::{agent_local_containment, render};
use crate::diag::WeftError;
use crate::ir::{Artifact, ProjectInfo};
use crate::params::ParamValues;
use crate::render::PluginView;
use crate::render::context::flat_ctx;
use crate::render::fixtures::{fixture, project, skill};
use minijinja::ErrorKind;
use std::collections::BTreeMap;
use std::path::Path;
use weaft_hosts::capability::{AGENTS_MD, CLAUDE_CODE, CURSOR, HostCapabilities, OPENCODE};
use weaft_hosts::kind::ArtifactKind;

#[test]
fn reference_role_selects_authored_local_containment() {
    let info = project();
    let params = ParamValues::default();
    let mut ctx = flat_ctx(
        &info,
        &weaft_hosts::capability::CODEX,
        &params,
        Path::new("collection"),
    );
    assert_eq!(agent_local_containment(&ctx), None);
    ctx.source_dir = Path::new("collection/plugins/author");
    ctx.plugin = Some(PluginView {
        name: "author",
        description: "",
        version: None,
    });
    assert_eq!(agent_local_containment(&ctx), Some(ctx.source_dir));
    ctx.host = &CLAUDE_CODE;
    assert_eq!(agent_local_containment(&ctx), None);
}

#[test]
fn project_info_template_context_ignores_new_keys() {
    let body = "{{ project }}";
    let plain = render(
        &skill(body),
        &flat_ctx(&project(), &CLAUDE_CODE, &BTreeMap::new(), Path::new(".")),
    )
    .unwrap();
    let with_keys = ProjectInfo {
        plugins_dir: Some(yaml_serde::Value::String("plugins".into())),
        marketplace: Some(yaml_serde::from_str("{name: m, owner: {name: o}}").unwrap()),
        ..project()
    };
    let keyed = render(
        &skill(body),
        &flat_ctx(&with_keys, &CLAUDE_CODE, &BTreeMap::new(), Path::new(".")),
    )
    .unwrap();
    assert_eq!(plain, keyed);
}

#[test]
fn renders_skill_name_and_host() {
    let s = skill("# {{ skill.name }} on {{ host.display_name }}");
    let out = render(
        &s,
        &flat_ctx(&project(), &CLAUDE_CODE, &BTreeMap::new(), Path::new(".")),
    )
    .unwrap();
    assert_eq!(out, "# demo on Claude Code");
}

#[test]
fn host_branch_differs_per_target() {
    let body = "{% if host.permission_model == \"explicit\" %}ASK{% else %}GATE{% endif %}";
    let claude = render(
        &skill(body),
        &flat_ctx(&project(), &CLAUDE_CODE, &BTreeMap::new(), Path::new(".")),
    )
    .unwrap();
    let cursor = render(
        &skill(body),
        &flat_ctx(&project(), &CURSOR, &BTreeMap::new(), Path::new(".")),
    )
    .unwrap();
    assert_eq!(claude, "ASK");
    assert_eq!(cursor, "GATE");
}

#[test]
fn undefined_capability_is_error() {
    let err = render(
        &skill("{{ host.nonexistent_field }}"),
        &flat_ctx(&project(), &CLAUDE_CODE, &BTreeMap::new(), Path::new(".")),
    )
    .unwrap_err();
    let WeftError::Render { source, .. } = err else {
        panic!("expected a render error, got {err:?}");
    };
    assert_eq!(source.kind(), ErrorKind::UndefinedError);
    assert_eq!(source.to_string(), "undefined value (in <string>:2)");
}

fn agent(body: &str) -> Artifact {
    fixture(ArtifactKind::Subagent, "demo-agent", body, "demo-agent.md")
}

const ASK_BODY: &str = "{{ ask(\"Pick one\", options=[\"a\", \"b\"]) }}";

#[test]
fn ask_macro_emits_structured_tool_for_claude_skill() {
    let out = render(
        &skill(ASK_BODY),
        &flat_ctx(&project(), &CLAUDE_CODE, &BTreeMap::new(), Path::new(".")),
    )
    .unwrap();
    assert!(out.contains("AskUserQuestion"), "got: {out}");
    assert!(out.contains("Pick one"));
    assert!(out.contains("options: a, b"));
}

#[test]
fn ask_macro_uses_non_blocking_phrasing_for_cursor() {
    let out = render(
        &skill(ASK_BODY),
        &flat_ctx(&project(), &CURSOR, &BTreeMap::new(), Path::new(".")),
    )
    .unwrap();
    assert!(!out.contains("AskUserQuestion"));
    assert!(out.contains("ask question tool"));
    assert!(out.contains("keep working"));
}

#[test]
fn ask_macro_falls_back_to_prose_for_agents_md() {
    let out = render(
        &skill(ASK_BODY),
        &flat_ctx(&project(), &AGENTS_MD, &BTreeMap::new(), Path::new(".")),
    )
    .unwrap();
    assert!(!out.contains("AskUserQuestion"));
    // agents-md has no question primitive → uses the prose fallback verbatim.
    assert!(
        out.contains("Ask the user explicitly before any destructive action."),
        "got: {out}"
    );
}

#[test]
fn ask_macro_never_names_the_question_tool_in_a_claude_subagent() {
    // Claude's AskUserQuestion is unavailable to subagents: the macro degrades both when
    // flagged `subagent=true` and, via the shared render context, when unflagged.
    for (case, body) in [
        ("flagged", "{{ ask(\"Pick one\", subagent=true) }}"),
        ("autodetected", "{{ ask(\"Pick one\") }}"),
    ] {
        let out = render(
            &agent(body),
            &flat_ctx(&project(), &CLAUDE_CODE, &BTreeMap::new(), Path::new(".")),
        )
        .unwrap();
        assert!(!out.contains("AskUserQuestion"), "{case}: {out}");
        assert!(out.contains("Pick one"), "{case}: {out}");
    }
}

/// Render a subagent body on `host` with the shared fixtures.
fn render_agent_on(body: &str, host: &HostCapabilities) -> Result<String, WeftError> {
    render(
        &agent(body),
        &flat_ctx(&project(), host, &BTreeMap::new(), Path::new(".")),
    )
}

#[test]
fn top_level_flag_rules_serialize_their_key_and_emitted_name_into_field_map() {
    // ADR-0015 M-a keeps the flag rule as data a template can read; pin the serde shape
    // `canonical.top_level_flag.key` rather than only the emitted names.
    let body = "{% for rule in host.kind.field_map %}\
        {% if rule.canonical.top_level_flag is defined %}\
        {{ rule.canonical.top_level_flag.key }}={{ rule.emitted }};\
        {% endif %}{% endfor %}";
    let out = render_agent_on(body, &CLAUDE_CODE).unwrap();
    assert_eq!(out, "readonly=disallowedTools;is_background=background;");
}

#[test]
fn omitted_on_purpose_is_invisible_to_templates() {
    // The opencode subagent cell is the one with a non-empty list, so a leak would show
    // here; the sibling `disposition` render proves `host.kind` itself resolves.
    assert_eq!(
        render_agent_on("{{ host.kind.disposition }}", &OPENCODE).unwrap(),
        "native",
    );
    assert!(
        render_agent_on("{{ host.kind.omitted_on_purpose }}", &OPENCODE).is_err(),
        "omitted_on_purpose is serde-skipped, so strict undefined must reject it",
    );
}

#[test]
fn ask_macro_double_import_coexists() {
    // A skill body that already carries the explicit import must render correctly even though
    // the compiler also auto-prepends it. minijinja must tolerate the duplicate.
    let body = "{% from \"weaft/ask.j2\" import ask %}\n{{ ask(\"Pick one\") }}";
    let out = render(
        &skill(body),
        &flat_ctx(&project(), &CLAUDE_CODE, &BTreeMap::new(), Path::new(".")),
    )
    .unwrap();
    assert!(out.contains("AskUserQuestion"), "got: {out}");
    assert!(out.contains("Pick one"));
}
