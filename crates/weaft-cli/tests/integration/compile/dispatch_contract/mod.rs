mod markdown_and_host_tools;
mod native_roles;
mod pins_and_dependencies;

use super::*;

use std::path::Path;

use weaft_core::companions;

use weaft_core::ir::{Project, Unit};

use weaft_core::render::CompanionRender;

use weaft_core::render::RoleLookup;

use weaft_hosts::capability::{self, CODEX, PluginCell};

use weaft_hosts::rules::{WLC001, WLC017};

struct CollectionFixture(tempfile::TempDir);

impl CollectionFixture {
    fn new() -> Self {
        let fixture = Self(tempfile::tempdir().unwrap());
        fixture.file(
            "weaft.yaml",
            "name: dispatch-fixture\nversion: 0.1.0\nplugins_dir: plugins\n\
                 targets: {supported: [codex, claude-code]}\n\
                 marketplace: {name: local-market, owner: {name: Test}}\n",
        );
        fixture
    }

    fn file(&self, path: &str, contents: &str) {
        let path = self.0.path().join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, contents).unwrap();
    }

    fn skill(&self, body: &str) {
        self.file(
            "plugins/alpha/skills/entry/SKILL.md",
            &format!("---\nname: entry\ndescription: Dispatch fixture.\n---\n{body}"),
        );
    }

    fn role(&self, owner: &str, name: &str, extra_metadata: &str, body: &str) {
        self.file(
            &format!("plugins/{owner}/agents/{name}.md"),
            &format!("---\nname: {name}\ndescription: Test role.\n{extra_metadata}---\n{body}"),
        );
    }

    fn load(&self) -> Project {
        parse::load_project(self.0.path()).unwrap()
    }
}

fn package_codex() -> HostCapabilities {
    let mut host = CODEX;
    host.kinds.0[ArtifactKind::Subagent.index()].plugin =
        PluginCell::reference_file("roles/{name}.md");
    host
}

fn alpha(project: &Project) -> Unit<'_> {
    project
        .units()
        .into_iter()
        .find(|unit| unit.plugin_name() == Some("alpha"))
        .unwrap()
}

fn entry(unit: Unit<'_>) -> &Artifact {
    unit.artifacts()
        .iter()
        .find(|artifact| artifact.frontmatter.name == "entry")
        .unwrap()
}

#[derive(Clone, Copy)]
enum LaunchRoute<'a> {
    Native(&'a str),
    ContainingSkill(&'a str),
    Handoff(&'a str),
}

fn expected_route_prompt(route: LaunchRoute<'_>) -> String {
    let (root, role) = match route {
        LaunchRoute::Native(_) => {
            return "Put the task and its allowed inputs in `message`.\n\n".to_owned();
        },
        LaunchRoute::ContainingSkill(role) => (
            "Find and verify the installed package root from the containing skill directory.",
            role,
        ),
        LaunchRoute::Handoff(role) => (
            "Use the verified installed package root supplied as an explicit allowed input.",
            role,
        ),
    };
    format!(
        "{root} Read the complete role prompt from `roles/{role}.md` under that root. \
             Include the complete installed role prompt in `message` and pass the verified \
             installed package root as an explicit allowed input in the same message.\n\n"
    )
}

fn expected_codex_dispatch(
    route: LaunchRoute<'_>,
    model: Option<&str>,
    effort: Option<&str>,
) -> String {
    use std::fmt::Write as _;

    let mut expected = expected_route_prompt(route);
    let mut fields = match route {
        LaunchRoute::Native(role) => format!(", \"agent_type\": \"{role}\""),
        _ => String::new(),
    };
    for (key, value) in [("model", model), ("reasoning_effort", effort)] {
        if let Some(value) = value {
            let encoded = serde_json::to_string(value)
                .unwrap()
                .replace('`', "\\u0060");
            write!(fields, ", \"{key}\": {encoded}").unwrap();
        }
    }
    expected.push_str(
            "Before launching, stop if any of the following applies and report the specific reason. \
             For mandatory isolation, also report `isolation: unavailable` and keep the review gate pending.\n\n\
             - The exposed schema cannot start with fresh history.\n\
             - `message` is unavailable.\n\
             - The v2 schema lacks `task_name`.\n",
        );
    if matches!(route, LaunchRoute::Native(_)) {
        expected
            .push_str("- `agent_type` is unavailable or cannot select the named native role.\n");
    } else {
        expected.push_str(
            "- The installed package root cannot be verified.\n\
                 - The complete installed role prompt cannot be obtained.\n",
        );
    }
    for (key, value) in [("model", model), ("reasoning_effort", effort)] {
        if value.is_some() {
            writeln!(
                expected,
                "- The requested `{key}` cannot be supplied or the provider rejects it."
            )
            .unwrap();
        }
    }
    write!(
            expected,
            "\nUse the launch that matches the exposed `spawn_agent` schema. Replace `<message>` \
             with the task message and `<task-name>` with a unique task name.\n\n\
             - v1: `{{\"message\": \"<message>\", \"fork_context\": false{fields}}}`\n\
             - v2: `{{\"message\": \"<message>\", \"task_name\": \"<task-name>\", \"fork_turns\": \"none\"{fields}}}`"
        )
        .unwrap();
    expected
}

fn assert_codex_dispatch(
    rendered: &str,
    route: LaunchRoute<'_>,
    model: Option<&str>,
    effort: Option<&str>,
) {
    let expected = expected_codex_dispatch(route, model, effort);
    for prefix in ["- v1: `", "- v2: `"] {
        assert_eq!(
            launch_json(rendered, prefix),
            launch_json(&expected, prefix)
        );
    }
    assert_eq!(rendered.trim_matches('\n'), expected);
}

fn launch_json(rendered: &str, prefix: &str) -> serde_json::Value {
    let example = rendered
        .lines()
        .find_map(|line| line.strip_prefix(prefix))
        .unwrap();
    let (json, tail) = example.split_once('`').unwrap();
    assert_eq!(
        tail, "",
        "one Markdown code span must hold the complete JSON"
    );
    serde_json::from_str(json).unwrap()
}
