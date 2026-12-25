//! `tool()` gives a callable name, `tool_label()` a name for prose, which can exist without one.

use super::recorded::{assert_recorded, record};
use std::path::PathBuf;
use weaft_core::ir::{Artifact, Project};
use weaft_core::params::ParamValues;
use weaft_core::render::{RenderCtx, render};
use weaft_hosts::capability::HostCapabilities;
use weaft_hosts::kind::ArtifactKind;

const TOOLS: &[&str] = &[
    "ask_user",
    "subagent",
    "read_file",
    "search_text",
    "edit_file",
    "shell",
    "web_search",
    "web_fetch",
    "send_message",
    "tool_search",
    "task_create",
    "delegate_worktree",
];

/// What both operations render in a body of `kind`, with `-` where the host has no name.
fn rendered(host: &HostCapabilities, kind: ArtifactKind, operation: &str) -> String {
    let project = Project {
        info: yaml_serde::from_str("name: example\nversion: 1").unwrap(),
        artifacts: Vec::new(),
        root: PathBuf::from("."),
        collection: None,
        warnings: Vec::new(),
    };
    let artifact = Artifact {
        kind,
        frontmatter: yaml_serde::from_str("name: demo\ndescription: Demo").unwrap(),
        source_path: PathBuf::from("demo.md"),
        body: format!(
            "tool={{{{ tool('{operation}', fallback='-') }}}} \
             label={{{{ tool_label('{operation}', fallback='-') }}}}"
        ),
    };
    let params = ParamValues::default();
    render(
        &artifact,
        &RenderCtx::for_unit(project.units()[0], host, &params),
    )
    .unwrap()
}

#[test]
fn tools_and_labels_match_the_recorded_answers() {
    let mut table =
        String::from("operation, then each host's names in a skill and in a subagent\n");
    for operation in TOOLS {
        record(&mut table, operation, |host| {
            format!(
                "skill {} | subagent {}",
                rendered(host, ArtifactKind::Skill, operation),
                rendered(host, ArtifactKind::Subagent, operation)
            )
        });
    }
    assert_recorded("tool-answers.txt", &table);
}
