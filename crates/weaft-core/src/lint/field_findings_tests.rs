use super::field_findings;
use crate::diag::Diagnostic;
use crate::lint::conditions::LintScope;
use crate::lint::hosts::registered_host;
use crate::lint::represented::check_artifact_for_hosts;
use weaft_hosts::kind::ArtifactKind::Subagent;
use weaft_hosts::rules::WLC003;

#[test]
fn represented_runs_per_unit() {
    use crate::test_support::{collection_project, prose};
    let agent = prose(Subagent, "rev", "tools: [Read]\n", "Review.");
    let mut project = collection_project(
        std::path::Path::new("/tmp/represented-units"),
        &[("alpha", vec![agent])],
    );
    project.info.targets.supported = vec!["cursor".into()];
    for plugin in &mut project.collection.as_mut().unwrap().plugins {
        plugin.info.targets.supported = vec!["cursor".into()];
    }
    let lint = LintScope {
        host_view: &registered_host,
        conditions: &Default::default(),
    };
    let found: Vec<Diagnostic> = field_findings(&project, &|_| true, lint, |unit, artifact| {
        check_artifact_for_hosts(unit, artifact, lint, |_| true)
    })
    .into_iter()
    .filter(|d| d.rule() == &WLC003)
    .collect();
    assert_eq!(found.len(), 1, "{found:?}");
    assert_eq!(found[0].plugin.as_deref(), Some("alpha"));
}

#[test]
fn tools_not_enforced_plugin_subagent() {
    use crate::test_support::{collection_project, prose};
    let agent = prose(Subagent, "rev", "tools: [Read]\n", "Review.");
    let mut project = collection_project(
        std::path::Path::new("/tmp/represented-plugin-subagent"),
        &[("alpha", vec![agent])],
    );
    project.info.targets.supported = vec!["codex".into(), "opencode".into()];
    for plugin in &mut project.collection.as_mut().unwrap().plugins {
        plugin.info.targets.supported = vec!["codex".into(), "opencode".into()];
    }
    let lint = LintScope {
        host_view: &registered_host,
        conditions: &Default::default(),
    };
    let found: Vec<Diagnostic> = field_findings(&project, &|_| true, lint, |unit, artifact| {
        check_artifact_for_hosts(unit, artifact, lint, |_| true)
    })
    .into_iter()
    .filter(|d| d.rule() == &WLC003)
    .collect();
    assert!(found.iter().all(|d| d.plugin.as_deref() == Some("alpha")));
    for (host, field) in [
        ("codex", "tools"),
        ("opencode", "tools"),
        ("codex", "description"),
    ] {
        assert_eq!(
            found
                .iter()
                .filter(|d| d.field_covers(Some(host), field))
                .count(),
            1,
            "{host} {field}: {found:?}"
        );
    }
    assert_eq!(found.len(), 3, "{found:?}");
}
