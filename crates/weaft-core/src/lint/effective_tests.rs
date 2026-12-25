//! Core lint looks up selected native model values with declared defaults, without rendering.

use crate::companions::SourceDiscovery;
use crate::diag::Severity;
use crate::lint::collect;
use crate::test_support::Tree;
use weaft_hosts::kind::ArtifactKind;
use weaft_hosts::rules::WLC017;

#[test]
fn collect_reports_rejected_effective_native_model_without_render() {
    let tree = Tree::collection("effective-lookup", "targets: {supported: [codex]}\n");
    tree.file(
        "plugins/demo/plugin.yaml",
        "description: Demo.\nversion: 0.1.0\nauthor: {name: Fixture}\nparameters:\n  fast: {type: bool, default: true}\n",
    );
    tree.file(
        "plugins/demo/agents/reviewer.md",
        "---\nname: reviewer\ndescription: Reviews files.\ntargets:\n  codex:\n    when:\n      fast:\n        model: \" gpt-6.2-sol \"\n---\n{{ host.nope }}\n",
    );
    let project = tree.load().expect("fixture loads");

    let findings = collect(&project, false, &|_| true, &SourceDiscovery::new(&project));
    let rejected: Vec<_> = findings.iter().filter(|d| d.rule() == &WLC017).collect();
    assert_eq!(rejected.len(), 1, "{findings:?}");
    let finding = rejected[0];
    assert_eq!(finding.severity, Severity::Warning);
    let artifact = finding.artifact.as_ref().expect("artifact attribution");
    assert_eq!(artifact.kind, ArtifactKind::Subagent);
    assert_eq!(artifact.name, "reviewer");
    assert_eq!(finding.plugin.as_deref(), Some("demo"));
    assert_eq!(finding.host.as_deref(), Some("codex"));
    assert!(
        finding.message.contains("targets.codex.when.fast.model"),
        "{finding:?}"
    );
    // Backticks delimit the rejected value, so its surrounding whitespace is visible.
    assert!(finding.message.contains("` gpt-6.2-sol `"), "{finding:?}");
    // Source paths come from `PathBuf::display`, which uses backslashes on Windows.
    let location = finding
        .location
        .as_deref()
        .expect("source file location")
        .replace('\\', "/");
    assert!(
        location.ends_with("plugins/demo/agents/reviewer.md"),
        "{finding:?}"
    );
}
