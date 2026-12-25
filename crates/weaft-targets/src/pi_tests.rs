use super::{Artifact, ArtifactKind, OverrideView, Pi, Target, WeftError};
use weaft_core::pipeline::map::map_fields;
use weaft_core::pipeline::resolve::{Scope, resolve};

fn subagent(fields: &str) -> Artifact {
    Artifact {
        kind: ArtifactKind::Subagent,
        frontmatter: yaml_serde::from_str(&format!(
            "name: reviewer\ndescription: Reviews files.\n{fields}"
        ))
        .expect("valid fixture fields"),
        body: "Review files.".to_owned(),
        source_path: "reviewer.md".into(),
    }
}

#[test]
fn nonempty_allowlist_without_read_is_rejected_before_lazy_loading_can_widen_it() {
    let error = Pi::new(true)
        .validate_artifact(&subagent("tools: [Grep, Ls]"), &OverrideView::empty())
        .expect_err("the pinned Pi extension can add read to a nonempty allowlist");
    assert!(matches!(
        error,
        WeftError::SubagentRestriction { host: "pi", .. }
    ));
    assert!(error.to_string().contains("must include Read"));
}

#[test]
fn omitted_and_empty_tools_frame_differently_for_the_pinned_parser() {
    let target = Pi::new(true);
    for (fields, expected) in [("", false), ("tools: []", true)] {
        let agent = subagent(fields);
        target
            .validate_artifact(&agent, &OverrideView::empty())
            .expect("supported tool selection");
        let resolved = resolve(&agent, target.capabilities(), Scope::Project);
        let mapped = map_fields(
            &resolved,
            &agent,
            &OverrideView::empty(),
            target.field_transforms(),
        );
        let framed = target.frame_artifact(&resolved, mapped, &agent.body);
        for key in ["tools", "extensions", "subagentOnlyExtensions"] {
            let empty = framed.lines().any(|line| {
                line.split_once(": ")
                    .is_some_and(|(field, value)| field == key && matches!(value, "''" | "\"\""))
            });
            assert_eq!(empty, expected, "{key}: {framed}");
        }
    }
}
