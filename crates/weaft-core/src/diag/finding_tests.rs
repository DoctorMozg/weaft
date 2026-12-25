use super::Diagnostic;
use weaft_hosts::kind::ArtifactKind;
use weaft_hosts::rules::{WLB001, WLB003, WLC001};

#[test]
fn displays_artifact_name() {
    let diagnostic =
        Diagnostic::warning(&WLC001, "dropped").with_artifact(ArtifactKind::Settings, "settings");

    assert_eq!(diagnostic.display_context(), " (settings)");
    assert!(diagnostic.artifact.as_ref().is_some_and(|artifact| {
        artifact.kind == ArtifactKind::Settings && artifact.name == "settings"
    }));
}

#[test]
fn displays_artifact_name_and_host() {
    let diagnostic = Diagnostic::warning(&WLB001, "over budget")
        .with_artifact(ArtifactKind::Skill, "review")
        .with_host("claude-code");

    assert_eq!(diagnostic.display_context(), " (review → claude-code)");
    assert_eq!(diagnostic.host.as_deref(), Some("claude-code"));
}

#[test]
fn displays_emitted_location_without_artifact() {
    let diagnostic = Diagnostic::error(&WLB003, "over byte limit").with_location("AGENTS.md");

    assert_eq!(diagnostic.display_context(), " (AGENTS.md)");
    assert!(diagnostic.artifact.is_none());
    assert_eq!(diagnostic.location.as_deref(), Some("AGENTS.md"));
}
