use super::*;

fn assert_empty_render_lint_warnings(output: &Output) {
    let warnings: Vec<_> = stderr(output)
        .lines()
        .filter(|line| line.contains("WLT003"))
        .collect();
    assert_eq!(warnings.len(), 2, "{output:?}");
    for filename in ["guide.md", "rendered-whitespace.md"] {
        assert!(
            warnings.iter().any(|line| line.starts_with("warning[")
                && line.contains("review")
                && line.contains(filename)
                && line.contains("claude-code")),
            "{output:?}"
        );
    }
}

#[test]
fn empty_render_warning_can_be_disabled_only_in_lint() {
    let project = Project::new(CLAUDE);
    let rendered_whitespace = "skills/review/references/rendered-whitespace.md";
    project.write(COMPANION, "{% if false %}Unused content.{% endif %}");
    project.write(
        rendered_whitespace,
        "{% if false %}Unused content.{% endif %}\n",
    );
    project.write("skills/review/references/blank.md", b"");
    project.write("skills/review/references/ws.md", b"\n");
    project.write("skills/review/data/__init__.py", b"");
    let lint = project.cmd("lint").arg("--strict").assert().success();
    assert_empty_render_lint_warnings(lint.get_output());

    project.write(
        "weaft.yaml",
        format!("{ROOT}{CLAUDE}lint: {{rules: {{empty_render: off}}}}\n"),
    );
    let lint = project.cmd("lint").assert().success();
    assert!(
        !stderr(lint.get_output()).contains("WLT003"),
        "{:?}",
        lint.get_output()
    );
    assert!(
        !stderr(lint.get_output()).contains("WLF001"),
        "{:?}",
        lint.get_output()
    );
    for subcommand in ["build", "preview"] {
        let result = project
            .cmd(subcommand)
            .args(["--target", "claude-code"])
            .assert()
            .success();
        for filename in ["guide.md", "rendered-whitespace.md"] {
            assert!(
                stderr(result.get_output())
                    .lines()
                    .any(|line| line.contains("WLT003") && line.contains(filename)),
                "{:?}",
                result.get_output()
            );
        }
    }
    for (path, contents) in [
        (COMPANION, b"".as_slice()),
        (rendered_whitespace, b"\n"),
        ("skills/review/references/blank.md", b""),
        ("skills/review/references/ws.md", b"\n"),
        ("skills/review/data/__init__.py", b""),
    ] {
        assert_eq!(project.read(&format!("out/claude-code/{path}")), contents);
    }
}

#[test]
fn tokens_remain_artifact_only_and_never_evaluate_companion_conditions() {
    let project = Project::new(CLAUDE);
    let original = project.cmd("tokens").assert().success();
    assert!(
        std::str::from_utf8(&original.get_output().stdout)
            .unwrap()
            .contains("review")
    );
    project.write(COMPANION, when("host_is(\"not-a-host\")", "{{ broken"));
    let with_companion = project.cmd("tokens").assert().success();
    assert_eq!(
        with_companion.get_output().stdout,
        original.get_output().stdout
    );
    assert_eq!(
        with_companion.get_output().stderr,
        original.get_output().stderr
    );
}

#[test]
fn unused_parameter_check_counts_eligible_companion_conditions_and_bodies() {
    let project = Project::new(&format!(
        "{CLAUDE}parameters:\n  flag: {{type: bool, default: true}}\n  word: {{type: string, default: hello}}\n  idle: {{type: string, default: idle}}\n"
    ));
    project.write(COMPANION, when("params.flag", "Say {{ params.word }}.\n"));
    project.write(
        "skills/review/data/raw.yaml",
        "literal: '{{ params.idle }}'\n",
    );
    let result = project.cmd("lint").assert().success();
    let output = stderr(result.get_output());
    let warnings: Vec<_> = output
        .lines()
        .filter(|line| line.contains("WLT002"))
        .collect();
    assert_eq!(warnings.len(), 1, "{output}");
    assert!(warnings[0].contains("idle"), "{output}");
}

#[test]
fn lint_reports_exact_companion_host_path_pairs_even_after_an_independent_render_error() {
    let project = Project::new(TWO_HOSTS);
    fs::remove_file(project.scratch.join(SKILL)).unwrap();
    project.skill("skills/authored/SKILL.md", "review", "Review the files.");
    project.write("skills/broken.md", "---\nname: broken\ndescription: Reviews files.\ntargets: {supported: [claude-code]}\n---\n{{ missing_artifact }}\n");
    project.write(
        "skills/authored/references/bad-when.md",
        when("params.undefined", "Body.\n"),
    );
    project.write(
        "skills/authored/references/bad-body.md",
        when("host_is(\"codex\")", "{{ missing_companion }}\n"),
    );

    let result = project.cmd("lint").assert().code(1);
    let output = stderr(result.get_output());
    let mut contexts: Vec<_> = output
        .lines()
        .filter_map(|line| {
            let (severity, diagnostic) = line.split_once("[WLT001 ")?;
            assert_eq!(severity, "error", "{line}");
            let (_, context) = diagnostic.rsplit_once(" (").expect("WLT001 context");
            Some(context.strip_suffix(')').expect("closing context"))
        })
        .collect();
    contexts.sort_unstable();
    assert_eq!(
        contexts,
        [
            "broken → claude-code",
            "skills/authored/references/bad-body.md → codex",
            "skills/authored/references/bad-when.md → claude-code",
            "skills/authored/references/bad-when.md → codex",
        ],
        "{output}"
    );
}

#[test]
fn lint_checks_standalone_companions_after_the_parent_render_fails() {
    let project = Project::new(TWO_HOSTS);
    project.skill(SKILL, "review", "{{ missing_parent }}");
    project.write(COMPANION, when("params.undefined", "Guide.\n"));
    let body = "skills/review/references/body.md";
    project.write(body, when("host_is(\"codex\")", "{{ missing_body }}\n"));
    let good = "skills/review/references/good.md";
    project.write(good, "A short, unreferenced guide.\n");
    project.write(
        "weaft.yaml",
        format!("{ROOT}{TWO_HOSTS}lint: {{profiles: [authoring]}}\n"),
    );

    let result = project.cmd("lint").assert().code(1);
    let output = stderr(result.get_output());
    let render: Vec<_> = output
        .lines()
        .filter(|line| line.contains("error[WLT001 "))
        .collect();
    assert_eq!(render.len(), 5, "{output}");
    for (path, host) in [
        (COMPANION, "claude-code"),
        (COMPANION, "codex"),
        (body, "codex"),
    ] {
        let context = format!("({path} → {host})");
        assert_eq!(
            render
                .iter()
                .filter(|line| line.ends_with(&context))
                .count(),
            1,
            "{output}"
        );
    }
    assert!(
        !output.lines().any(|line| line.contains("WLG005")
            && line.contains("good.md")
            && line.contains(" → ")),
        "{output}"
    );
}

#[test]
fn lint_keeps_other_skills_diagnostics_after_companion_discovery_fails() {
    let project = Project::new(CLAUDE);
    project.skill("skills/broken/SKILL.md", "broken", "{{ missing_parent }}");
    let nested = "skills/broken/references/SKILL.md";
    project.write(nested, "Nested skill file.\n");
    project.skill("skills/alpha/SKILL.md", "alpha", "Review files.");
    let alpha = "skills/alpha/references/guide.md";
    project.write(alpha, when("params.undefined", "Guide.\n"));
    project.write(COMPANION, "{{ missing_body }}\n");

    let result = project.cmd("lint").assert().code(1);
    let output = stderr(result.get_output());
    let findings: Vec<_> = output
        .lines()
        .filter(|line| line.contains("error[WLT001 "))
        .collect();
    assert_eq!(findings.len(), 4, "{output}");
    for source in [alpha, nested, COMPANION] {
        let context = format!("({source} → claude-code)");
        assert!(
            findings.iter().any(|line| line.ends_with(&context)),
            "{output}"
        );
    }
}

#[test]
fn lint_retains_companion_error_alongside_backend_validation_error() {
    let project = Project::new("targets: {supported: [antigravity]}\n");
    project.write(COMPANION, when("params.undefined", "Guide.\n"));
    project.write(
        "agents/reviewer.md",
        "---\nname: reviewer\ndescription: Reviews files.\ntools: [Read]\n---\nReview files.\n",
    );
    let result = project.cmd("lint").assert().code(1);
    let output = stderr(result.get_output()).replace('\\', "/");
    assert!(
        output.lines().any(|line| line.contains("error[WLC018")
            && line.ends_with("(reviewer → antigravity, agents/reviewer.md)")),
        "{output}"
    );
    assert!(
        output.lines().any(|line| line.contains("error[WLT001")
            && line.ends_with("(skills/review/references/guide.md → antigravity)")),
        "{output}"
    );
}

#[test]
fn lint_only_reports_missing_references_in_known_inventories() {
    let project = Project::new(CLAUDE);
    project.skill(SKILL, "review", "See [guide](references/guide.md).");
    project.write(COMPANION, "Guide.\n");
    project.write("skills/review/references/SKILL.md", "Nested file.\n");
    project.skill(
        "skills/review-extra/SKILL.md",
        "review-extra",
        "See [missing](references/missing.md).",
    );

    let result = project.cmd("lint").assert().code(1);
    let output = stderr(result.get_output());
    assert!(
        output.lines().any(|line| line.contains("error[WLT001 ")
            && line.ends_with("(skills/review/references/SKILL.md → claude-code)")),
        "{output}"
    );
    let reference_findings: Vec<_> = output
        .lines()
        .filter(|line| line.contains("[WLX006 "))
        .collect();
    assert_eq!(reference_findings.len(), 1, "{output}");
    assert!(
        reference_findings[0].contains("references/missing.md"),
        "{output}"
    );
}

#[test]
fn portable_companion_collision_preserves_directory_sidecar_and_zip() {
    for (companion, asset) in [
        (COMPANION, "assets/references/Guide.md"),
        (
            "skills/review/references/café.md",
            "assets/references/cafe\u{301}.md",
        ),
        (
            "skills/review/references/group/guide.md",
            "assets/references/Group",
        ),
    ] {
        let project = Project::new(CLAUDE);
        project.cmd("build").arg("--sourcemap").assert().success();
        project
            .cmd("build")
            .args(["--target", "claude-code", "--zip"])
            .assert()
            .success();
        let before = inventory(&project.scratch.join("out"));
        project.write(companion, "Companion author.\n");
        project.write(asset, "Asset author.\n");
        for flags in [&["--sourcemap"][..], &["--target", "claude-code", "--zip"]] {
            let result = project.cmd("build").args(flags).assert().code(1);
            let output: String = stderr(result.get_output())
                .replace('\\', "/")
                .nfd()
                .collect();
            let companion: String = companion.nfd().collect();
            let asset: String = asset.nfd().collect();
            assert!(
                output.lines().any(|line| line.contains("WLP015")
                    && line.contains(&companion)
                    && line.contains(&asset)
                    && line.contains("claude-code")),
                "{output}"
            );
            assert_eq!(inventory(&project.scratch.join("out")), before);
        }
    }
}
