use super::*;

fn skill_fixture(tag: &str, overrides: &str) -> Fixture {
    let fixture = flat_fixture(tag, "claude-code");
    fixture.source(
        SKILL,
        "Reviews.",
        &format!("targets:\n  claude-code:\n{overrides}"),
        "Review.",
    );
    fixture
}

#[test]
fn conditional_allowed_tools_and_model_replace_the_direct_values() {
    let fixture = skill_fixture(
        "skill-fields",
        "    allowed_tools: \"Read, Grep\"\n    model: sonnet\n    when:\n      fast: {allowed_tools: [Bash], model: opus}\n",
    );
    fixture.build("base").assert().success();
    fixture
        .build("fast")
        .args(["--param", "fast=true"])
        .assert()
        .success();
    assert_eq!(
        fixture.read("base/claude-code/skills/review/SKILL.md"),
        "---\nname: review\ndescription: Reviews.\nallowed-tools: Read, Grep\nmodel: sonnet\n---\n\nReview.\n"
    );
    assert_eq!(
        fixture.read("fast/claude-code/skills/review/SKILL.md"),
        "---\nname: review\ndescription: Reviews.\nallowed-tools:\n- Bash\nmodel: opus\n---\n\nReview.\n"
    );
}

#[test]
fn a_selected_allowed_tools_list_replaces_the_direct_list() {
    let fixture = skill_fixture(
        "skill-list",
        "    allowed_tools: [Read, Grep]\n    when:\n      fast: {allowed_tools: [Bash]}\n",
    );
    fixture
        .build("fast")
        .args(["--param", "fast=true"])
        .assert()
        .success();
    assert_eq!(
        fixture.read("fast/claude-code/skills/review/SKILL.md"),
        "---\nname: review\ndescription: Reviews.\nallowed-tools:\n- Bash\n---\n\nReview.\n"
    );
}

#[test]
fn a_conditional_skill_model_must_be_a_nonempty_string() {
    let path = "targets.claude-code.when.fast.model";
    for (tag, model) in [
        ("skill-model-empty", "\"\""),
        ("skill-model-number", "3"),
        ("skill-model-list", "[opus]"),
        ("skill-model-null", "null"),
    ] {
        let fixture = skill_fixture(tag, &format!("    when:\n      fast: {{model: {model}}}\n"));
        let project = fixture.load();
        for overrides in [&[][..], &[("fast", "true")][..]] {
            let errors = errors(select_flat(&project, "review", "claude-code", overrides));
            assert_conditional_error(&errors, path, "claude-code", "review");
        }
        for fast in ["false", "true"] {
            let build = run({
                let mut command = fixture.build(fast);
                command.args(["--param", &format!("fast={fast}")]);
                command
            });
            assert_eq!(build.code, Some(1), "{model} fast={fast}: {}", build.stderr);
            let findings = lines_with(&build.stderr, "WLC016");
            assert_eq!(findings.len(), 1, "{model} fast={fast}: {}", build.stderr);
            assert!(findings[0].contains(path), "{}", build.stderr);
            assert!(
                !fixture
                    .0
                    .join(fast)
                    .join("claude-code/skills/review/SKILL.md")
                    .exists()
            );
        }
    }
}

#[test]
fn a_conditional_string_skill_model_is_accepted() {
    let fixture = skill_fixture(
        "skill-model-string",
        "    when:\n      fast: {model: claude-opus-4-1}\n",
    );
    let project = fixture.load();
    let selected = view(select_flat(
        &project,
        "review",
        "claude-code",
        &[("fast", "true")],
    ));
    assert_eq!(get(&selected, "model"), Some(json!("claude-opus-4-1")));
    fixture
        .build("fast")
        .args(["--param", "fast=true"])
        .assert()
        .success();
    let emitted = fixture.read("fast/claude-code/skills/review/SKILL.md");
    assert_eq!(
        field(&emitted, "model"),
        Some("claude-opus-4-1"),
        "{emitted}"
    );
}
