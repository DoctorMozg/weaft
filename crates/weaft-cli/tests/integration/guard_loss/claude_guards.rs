//! Guards Claude Code documents reach its output under the documented keys.

use super::*;
use serde_json::json;

const SKILL: &str = "out/claude-code/skills/manual/SKILL.md";
const AGENT: &str = "out/claude-code/agents/rev.md";

fn built_skill(fields: &str, params: &[&str]) -> Json {
    let fixture = Fixture::flat("claude-code", "");
    fixture.skill("", "manual", fields);
    fixture.build(params).exits(0);
    fixture.emitted(SKILL)
}

fn built_agent(fields: &str) -> Json {
    let fixture = Fixture::flat("claude-code", "");
    fixture.agent("", "rev", fields);
    fixture.build(&[]).exits(0);
    fixture.emitted(AGENT)
}

/// Tool or path names, whether emitted as a YAML list or as a comma-separated string.
fn names(value: &Json) -> Vec<&str> {
    match value {
        Json::String(text) => text.split(',').map(str::trim).collect(),
        Json::Array(items) => items.iter().filter_map(Json::as_str).collect(),
        other => panic!("expected a string or a list, got {other}"),
    }
}

#[test]
fn plugin_skills_and_agents_keep_their_guards() {
    let fixture = Fixture::guards();
    fixture.build(&["--target", "claude-code"]).exits(0);
    let root = "out/claude-code/plugins/guards";

    let manual = fixture.emitted(&format!("{root}/skills/manual/SKILL.md"));
    assert_eq!(manual["disable-model-invocation"], json!(true), "{manual}");

    let forked = fixture.emitted(&format!("{root}/skills/forked/SKILL.md"));
    assert_eq!(forked["context"], json!("fork"), "{forked}");
    assert_eq!(forked["agent"], json!("Explore"), "{forked}");
    assert_eq!(forked["paths"], json!(["src/**"]), "{forked}");
    assert_eq!(
        forked["hooks"],
        json!({"PreToolUse": [{
            "matcher": "Bash",
            "hooks": [{"type": "command", "command": "echo fixture"}],
        }]}),
        "{forked}"
    );

    let rev = fixture.emitted(&format!("{root}/agents/rev.md"));
    assert_eq!(rev["tools"], json!(["Read", "Grep"]), "{rev}");
    assert_eq!(rev["disallowedTools"], json!(["Write"]), "{rev}");
    assert_eq!(rev.get("permissionMode"), None, "{rev}");
}

#[test]
fn both_top_level_spellings_emit_the_hyphenated_activation_key() {
    for (authored, key, value) in [
        (
            "disable-model-invocation: true",
            "disable-model-invocation",
            true,
        ),
        (
            "disable_model_invocation: true",
            "disable-model-invocation",
            true,
        ),
        ("user-invocable: false", "user-invocable", false),
        ("user_invocable: false", "user-invocable", false),
    ] {
        let skill = built_skill(&format!("{authored}\n"), &[]);
        assert_eq!(skill[key], json!(value), "{authored}: {skill}");
        let underscored = key.replace('-', "_");
        assert_eq!(skill.get(&underscored), None, "{authored}: {skill}");
    }
}

#[test]
fn underscored_denials_and_permission_modes_emit_the_documented_keys() {
    let agent = built_agent("disallowed_tools: [Write]\npermission_mode: plan\n");
    assert_eq!(agent["disallowedTools"], json!(["Write"]), "{agent}");
    assert_eq!(agent["permissionMode"], json!("plan"), "{agent}");
    for authored in ["disallowed-tools", "disallowed_tools"] {
        let skill = built_skill(&format!("{authored}: [Write]\n"), &[]);
        assert_eq!(
            skill["disallowed-tools"],
            json!(["Write"]),
            "{authored}: {skill}"
        );
    }
}

#[test]
fn claude_overrides_supply_each_new_guard() {
    let skill = built_skill(
        "targets:\n  claude-code:\n    disallowed_tools: [Write]\n    paths: [\"docs/**\"]\n    context: fork\n    agent: Explore\n",
        &[],
    );
    assert_eq!(skill["disallowed-tools"], json!(["Write"]), "{skill}");
    assert_eq!(skill["paths"], json!(["docs/**"]), "{skill}");
    assert_eq!(skill["context"], json!("fork"), "{skill}");
    assert_eq!(skill["agent"], json!("Explore"), "{skill}");

    let agent = built_agent(
        "targets:\n  claude-code: {disallowed_tools: [Write], permission_mode: dontAsk}\n",
    );
    assert_eq!(agent["disallowedTools"], json!(["Write"]), "{agent}");
    assert_eq!(agent["permissionMode"], json!("dontAsk"), "{agent}");
}

#[test]
fn an_active_branch_beats_the_direct_override_which_beats_the_top_level() {
    let fields = |direct: &str| {
        format!(
            "disable-model-invocation: true\ntargets:\n  claude-code:\n    disable_model_invocation: {direct}\n    when:\n      live: {{disable_model_invocation: true}}\n"
        )
    };
    let key = "disable-model-invocation";
    let live = built_skill(&fields("false"), &["--param", "live=true"]);
    assert_eq!(live[key], json!(true), "{live}");
    let idle = built_skill(&fields("false"), &["--param", "live=false"]);
    assert_eq!(idle[key], json!(false), "{idle}");
    let cleared = built_skill(&fields("null"), &["--param", "live=false"]);
    assert_eq!(cleared.get(key), None, "{cleared}");
}

#[test]
fn agent_hooks_and_permission_modes_ship_in_projects_only() {
    for mode in ["plan", "dontAsk"] {
        let fields = format!("permissionMode: {mode}\n{HOOKS}");
        let project = built_agent(&fields);
        assert_eq!(project["permissionMode"], json!(mode), "{project}");
        assert_eq!(
            project["hooks"]["PreToolUse"][0]["matcher"],
            json!("Bash"),
            "{project}"
        );

        let collection = Fixture::collection("claude-code", &["guards"]);
        collection.agent("plugins/guards/", "rev", &fields);
        collection.build(&[]).exits(0);
        let packaged = collection.emitted("out/claude-code/plugins/guards/agents/rev.md");
        assert_eq!(packaged.get("permissionMode"), None, "{packaged}");
        assert_eq!(packaged.get("hooks"), None, "{packaged}");
    }
}

#[test]
fn readonly_joins_an_authored_denylist_under_one_key() {
    let fixture = Fixture::flat("claude-code", "");
    fixture.agent(
        "",
        "rev",
        "readonly: true\ndisallowedTools: [Bash, Write]\n",
    );
    fixture.build(&[]).exits(0);
    assert_eq!(
        fixture.emitted(AGENT)["disallowedTools"],
        json!(["Write", "Edit", "NotebookEdit", "Bash"])
    );
    let text = fixture.read(AGENT);
    assert_eq!(text.matches("disallowedTools:").count(), 1, "{text}");
}

#[test]
fn string_denials_and_paths_keep_every_name() {
    let agent = built_agent("disallowedTools: Write, Edit\n");
    assert_eq!(
        names(&agent["disallowedTools"]),
        ["Write", "Edit"],
        "{agent}"
    );
    let readonly = built_agent("readonly: true\ndisallowedTools: Bash, Write\n");
    assert_eq!(
        names(&readonly["disallowedTools"]),
        ["Write", "Edit", "NotebookEdit", "Bash"],
        "{readonly}"
    );
    let skill = built_skill(
        "disallowed-tools: Write, Edit\npaths: src/**, docs/**\n",
        &[],
    );
    assert_eq!(
        names(&skill["disallowed-tools"]),
        ["Write", "Edit"],
        "{skill}"
    );
    assert_eq!(names(&skill["paths"]), ["src/**", "docs/**"], "{skill}");
}

#[test]
fn invalid_values_at_newly_read_positions_are_omitted() {
    let skill = built_skill(
        "disable-model-invocation: \"true\"\nuser-invocable: \"false\"\ncontext: Fork\n",
        &[],
    );
    for key in ["disable-model-invocation", "user-invocable", "context"] {
        assert_eq!(skill.get(key), None, "{key}: {skill}");
    }
    let agent = built_agent(
        "disallowedTools: [Write]\ndisallowed_tools: [Edit]\npermissionMode: dontask\n",
    );
    for key in ["disallowedTools", "permissionMode"] {
        assert_eq!(agent.get(key), None, "{key}: {agent}");
    }
}

#[test]
fn a_quoted_direct_override_keeps_its_previous_output() {
    let skill = built_skill(
        "targets:\n  claude-code: {disable_model_invocation: \"true\"}\n",
        &[],
    );
    assert_eq!(skill["disable-model-invocation"], json!("true"), "{skill}");
}
