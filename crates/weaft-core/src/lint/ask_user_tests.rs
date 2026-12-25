use super::*;
use crate::ir::{Artifact, Meta, ProjectInfo, Targets};
use crate::lint::test_support::artifact;
use std::collections::BTreeMap;
use std::path::PathBuf;
use weaft_hosts::kind::ArtifactKind;

const ASK: &str = "{{ ask(\"q\") }}";

fn targets(supported: &[&str]) -> Targets {
    Targets {
        supported: supported.iter().map(|s| (*s).to_string()).collect(),
        overrides: BTreeMap::new(),
    }
}

fn skill(name: &str, body: &str, supported: &[&str]) -> Artifact {
    artifact(
        ArtifactKind::Skill,
        name,
        body,
        targets(supported),
        PathBuf::from("x.md"),
    )
}

fn agent(name: &str, body: &str, supported: &[&str]) -> Artifact {
    artifact(
        ArtifactKind::Subagent,
        name,
        body,
        targets(supported),
        PathBuf::from("x.md"),
    )
}

fn project(skills: Vec<Artifact>, agents: Vec<Artifact>) -> Project {
    let artifacts: Vec<Artifact> = skills.into_iter().chain(agents).collect();
    Project {
        info: ProjectInfo {
            name: "p".into(),
            version: "0".into(),
            description: String::new(),
            meta: Meta::default(),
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
        },
        artifacts,
        root: PathBuf::from("."),
        collection: None,
        warnings: Vec::new(),
    }
}

fn emitted_rules(diags: &[Diagnostic]) -> Vec<&'static rules::Rule> {
    diags.iter().map(Diagnostic::rule).collect()
}

#[test]
fn detects_macro_and_primitive_usage() {
    assert!(uses_ask("{% from \"weaft/ask.j2\" import ask %}"));
    assert!(uses_ask("use {{ host.ask_user_primitive }} now"));
    assert!(!uses_ask("no ask here"));
}

#[test]
fn warns_when_subagent_asks_on_claude() {
    // Claude's AskUserQuestion is unavailable to subagents → in_subagent warning.
    let p = project(vec![], vec![agent("rev", ASK, &["claude-code"])]);
    assert_eq!(emitted_rules(&check(&p)), vec![&rules::WLC007]);
}

#[test]
fn warns_when_artifact_asks_on_host_without_primitive() {
    // agents-md has no question primitive → unsupported warning (skill, no subagent rule).
    let p = project(vec![skill("greet", ASK, &["agents-md"])], vec![]);
    assert_eq!(emitted_rules(&check(&p)), vec![&rules::WLC006]);
}

#[test]
fn no_warning_for_skill_on_claude_or_subagent_on_cursor() {
    // Skill on Claude: AskUserQuestion works in skills. Subagent on Cursor: the question
    // tool is available to subagents. Neither should warn.
    let p = project(
        vec![skill("greet", ASK, &["claude-code"])],
        vec![agent("rev", ASK, &["cursor"])],
    );
    assert!(check(&p).is_empty());
}

#[test]
fn silent_when_artifact_does_not_ask() {
    let p = project(vec![skill("greet", "just prose", &["agents-md"])], vec![]);
    assert!(check(&p).is_empty());
}

#[test]
fn detects_ask_calls_whatever_the_tag_spacing() {
    for body in [
        "{{ ask(\"q\") }}",
        "{{ask(\"q\")}}",
        "{{- ask(\"q\") -}}",
        "{{+ ask (\"q\") }}",
        "{{\n  ask(\"q\") }}",
        "{{ name }} {{ ask(\"q\") }}",
        "{{ (ask(\"q\")) }}",
        "{% set answer = ask(\"q\") %}",
    ] {
        assert!(uses_ask(body), "{body}");
    }
    for body in [
        "Call ask(\"q\") first",
        "{{ task(\"q\") }}",
        "{{ ask_first(\"q\") }}",
        "{{ name }} ask(\"q\")",
        "{{ ask }}",
        "{# {{- ask(\"q\") }} #}",
        "{% raw %}{{ ask(\"q\") }}{% endraw %}",
    ] {
        assert!(!uses_ask(body), "{body}");
    }
}

#[test]
fn silent_on_hosts_where_when_disables_the_artifact() {
    let mut greet = skill("greet", ASK, &["agents-md"]);
    greet.frontmatter.when = Some("false".to_owned());
    let mut rev = agent("rev", ASK, &["claude-code", "agents-md"]);
    rev.source_path = PathBuf::from("rev.md");
    rev.frontmatter.when = Some("host.id == 'claude-code'".to_owned());
    let p = project(vec![greet], vec![rev]);
    assert_eq!(emitted_rules(&check(&p)), vec![&rules::WLC007]);
}
