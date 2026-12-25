//! Dispatch calls that cannot resolve a role report the authored file, caller and host.

use super::fixtures::{defaults, describe_dispatch_error, find_artifact, newline_fixture};
use crate::render::{RenderCtx, render};
use weaft_hosts::capability::CODEX;
use weaft_hosts::kind::ArtifactKind;

#[test]
fn direct_codex_dispatch_reports_authored_file_caller_and_host() {
    let (_tree, project) = newline_fixture("{{ dispatch('reviewer') }}\n", &[]);
    let mut artifact = find_artifact(&project, ArtifactKind::Skill, "newlines").clone();
    artifact.frontmatter.name = "entry-caller".into();
    let params = defaults(&project);
    let ctx = RenderCtx::for_unit(project.units()[0], &CODEX, &params);
    let error = render(&artifact, &ctx).expect_err("Codex dispatch needs role lookup");
    let message = describe_dispatch_error(&error).replace('\\', "/");
    for detail in [
        "codex",
        "skills/newlines/SKILL.md",
        "entry-caller",
        "dispatch",
    ] {
        assert!(message.contains(detail), "{message}");
    }
    assert!(message.contains("missing role lookup context"), "{message}");
}
