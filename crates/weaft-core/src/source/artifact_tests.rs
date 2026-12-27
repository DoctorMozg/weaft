use super::*;
use std::path::Path;

#[test]
fn parses_skill_through_parse_artifact() {
    let src = "---\nname: demo\ndescription: A demo skill.\n---\nBody {{ skill.name }}\n";
    let artifact = parse_artifact(Path::new("demo.md"), src, ArtifactKind::Skill, false).unwrap();
    assert_eq!(artifact.kind, ArtifactKind::Skill);
    assert_eq!(artifact.frontmatter.name, "demo");
    assert_eq!(artifact.frontmatter.description, "A demo skill.");
    assert_eq!(artifact.body, "Body {{ skill.name }}\n");
}

#[test]
fn only_the_effective_command_kind_can_omit_its_name() {
    let path = Path::new("example.md");
    let native = "---\nkind: command\ndescription: Describes the command.\n---\nExample.\n";
    let artifact = parse_artifact(path, native, ArtifactKind::Skill, false).unwrap();
    assert_eq!(artifact.frontmatter.name, "example");
    for source in [
        "---\nkind: skill\ndescription: Describes the skill.\n---\nExample.\n",
        "---\nkind: command\ndescription: [\n---\nExample.\n",
        "---\ndescription: No closing fence.\n",
    ] {
        assert!(
            parse_artifact(path, source, ArtifactKind::Command, false).is_err(),
            "{source}"
        );
    }
}

#[test]
fn subagent_with_mistyped_tools_is_a_frontmatter_error() {
    // `tools` must be a sequence; a scalar is a type error. Validation moved to parse time, so
    // this surfaces as a span-bearing frontmatter error here rather than panicking later in
    // `ArtifactMeta::to_agent_meta` during compile.
    let src = "---\nname: rev\ndescription: Reviewer.\ntools: Read\n---\nBody.\n";
    let err = parse_artifact(
        Path::new("agents/rev.md"),
        src,
        ArtifactKind::Subagent,
        false,
    )
    .unwrap_err();
    assert!(
        matches!(err, WeftError::Frontmatter { .. }),
        "a mistyped subagent `tools` must be a frontmatter parse error, not a panic; got: {err:?}",
    );
}

#[test]
fn valid_subagent_parses_through_parse_artifact() {
    // The added Subagent validation must not reject a well-formed agent: the happy path still
    // yields a Subagent artifact whose body is preserved.
    let src = "---\nname: rev\ndescription: Reviewer.\ntools: [Read, Grep]\nmodel: inherit\n---\nYou review.\n";
    let artifact = parse_artifact(
        Path::new("agents/rev.md"),
        src,
        ArtifactKind::Subagent,
        false,
    )
    .unwrap();
    assert_eq!(artifact.kind, ArtifactKind::Subagent);
    assert_eq!(artifact.frontmatter.name, "rev");
    assert_eq!(artifact.body, "You review.\n");
    let agent = artifact.frontmatter.to_agent_meta();
    assert_eq!(agent.tools, vec!["Read", "Grep"]);
    assert_eq!(agent.model.as_deref(), Some("inherit"));
}

#[test]
fn malformed_kind_override_is_a_parse_error() {
    // A `kind:` value outside the closed ArtifactKind set must fail the load, never default.
    let path = Path::new("skills/broken.md");
    let src = "---\nname: broken\ndescription: bad kind value.\nkind: wizard\n---\nBody.\n";

    let err = parse_artifact(path, src, ArtifactKind::Skill, false).unwrap_err();
    let WeftError::Frontmatter {
        path: error_path,
        label,
        ..
    } = err
    else {
        panic!("expected a frontmatter error, got {err:?}");
    };
    assert_eq!(error_path, path);
    assert_eq!(
        label,
        "kind: unknown variant `wizard`, expected one of `instruction`, `skill`, `subagent`, \
         `command`, `mcp_server`, `settings`, `plugin`, `hook`, `ignore` at line 3 column 7",
    );
}

#[test]
fn when_on_a_kind_without_conditions_is_a_frontmatter_error() {
    use miette::Diagnostic;
    let cases = [
        ("ignore", "`when` is not supported for ignore"),
        ("settings", "`when` is not supported for settings"),
        ("mcp_server", "`when` is not supported for mcp_server"),
        ("plugin", "`when` is not supported for plugin"),
    ];
    let path = Path::new("skills").join("cond.md");
    for (kind, label) in cases {
        let src =
            format!("---\nname: cond\ndescription: d.\nkind: {kind}\nwhen: host.ok\n---\nBody.\n");

        let err = parse_artifact(&path, &src, ArtifactKind::Skill, false).expect_err(kind);
        assert_eq!(
            err.to_string(),
            format!("invalid frontmatter in {}", path.display()),
            "{kind}",
        );
        let labels: Vec<_> = err
            .labels()
            .expect("frontmatter errors carry a label")
            .map(|l| l.label().map(str::to_owned))
            .collect();
        assert_eq!(labels, [Some(label.to_owned())], "{kind}");
    }
}

#[test]
fn type_errors_point_at_the_offending_value_in_the_file() {
    use miette::Diagnostic;
    let cases = [
        (
            ArtifactKind::Skill,
            "---\nname: a\ndescription: é\nkind: wizard\n---\n",
            "wizard",
        ),
        (
            ArtifactKind::Subagent,
            "---\nname: a\ndescription: é\ntools: Read\n---\n",
            "Read",
        ),
    ];
    for (kind, src, value) in cases {
        let err = parse_artifact(Path::new("a.md"), src, kind, false).expect_err(value);
        let offsets: Vec<_> = err
            .labels()
            .expect("frontmatter errors carry a label")
            .map(|label| label.offset())
            .collect();
        assert_eq!(offsets, [src.find(value).unwrap()], "{value}");
    }
}
