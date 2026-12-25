use super::*;

#[test]
fn detects_param_reference() {
    assert!(references_param("run {{ params.cmd }}", "cmd"));
    assert!(!references_param("run {{ params.cmdline }}", "cmd"));
    assert!(!references_param("no refs here", "cmd"));
}

#[test]
fn unused_param_counts_all_units() {
    use crate::ir::Parameter;
    use crate::test_support::{collection_project, prose};
    use weaft_hosts::kind::ArtifactKind;
    let mut project = collection_project(
        Path::new("/tmp/unused-units"),
        &[
            (
                "alpha",
                vec![prose(ArtifactKind::Skill, "a", "", "No params.")],
            ),
            (
                "beta",
                vec![prose(ArtifactKind::Skill, "b", "", "{{ params.tone }}")],
            ),
        ],
    );
    let param = || Parameter::String {
        default: None,
        description: None,
    };
    project.info.parameters.insert("tone".into(), param());
    project.info.parameters.insert("idle".into(), param());
    let plugins = &mut project.collection.as_mut().unwrap().plugins;
    for plugin in plugins.iter_mut() {
        plugin.info.parameters = project.info.parameters.clone();
    }
    plugins[0]
        .info
        .parameters
        .insert("alpha_only".into(), param());

    let found = check(&project, &SourceDiscovery::new(&project));
    let names: Vec<&str> = found.iter().map(|d| d.message.as_str()).collect();
    assert_eq!(
        names,
        [
            "parameter `alpha_only` is declared but never referenced",
            "parameter `idle` is declared but never referenced",
        ]
    );
}
