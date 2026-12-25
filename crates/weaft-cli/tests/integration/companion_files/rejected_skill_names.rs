use super::*;

fn malformed_companion_name_control(project: &Project) -> Vec<String> {
    let malformed = "plugins/chosen/skills/chosen/scripts/demo##unknown.sh";
    project.write(malformed, "Inert fixture.\n");
    let bad_name = project
        .cmd("build")
        .args(["--param", "fast=false"])
        .output()
        .unwrap();
    let name_log = stderr(&bad_name).replace('\\', "/");
    assert_eq!(bad_name.status.code(), Some(1), "{name_log}");
    assert!(!name_log.contains(BAD_FAST_PARAM), "{name_log}");
    let name_errors: Vec<_> = name_log
        .lines()
        .filter(|line| line.starts_with("error[WLP019 "))
        .map(str::to_owned)
        .collect();
    assert_eq!(name_errors.len(), 2, "{name_log}");
    for host in ["codex", "claude-code"] {
        assert!(
            name_errors.iter().any(
                |line| line.contains(&format!("[chosen] `{host}`")) && line.contains(malformed)
            ),
            "{name_log}"
        );
    }
    name_errors
}

fn invalid_unit_parameter_control(project: &Project) {
    let bad_param = project
        .cmd("build")
        .args(["--param", "fast=maybe"])
        .output()
        .unwrap();
    let log = stderr(&bad_param);
    assert_eq!(bad_param.status.code(), Some(1), "{log}");
    assert!(
        log.contains(BAD_FAST_PARAM) && !log.contains("WLP019"),
        "{log}"
    );
}

#[test]
fn rejected_skill_override_keeps_its_companion_name_error() {
    let project = collection();
    let skill = "plugins/chosen/skills/chosen/SKILL.md";
    let malformed = "plugins/chosen/skills/chosen/scripts/demo##unknown.sh";
    let sibling = "plugins/other/skills/authored-other/scripts/other##unknown.sh";
    let build = || {
        project
            .cmd("build")
            .args(["--plugin", "chosen"])
            .output()
            .unwrap()
    };
    let host_dir = project.scratch.join("out/claude-code");
    let control = build();
    assert!(control.status.success(), "{}", stderr(&control));
    let before = inventory(&host_dir);

    project.write(malformed, "Inert fixture.\n");
    project.write(sibling, "Inert fixture.\n");
    let name_only = build();
    let name_log = stderr(&name_only).replace('\\', "/");
    assert_eq!(name_only.status.code(), Some(1), "{name_log}");
    assert!(!name_log.contains("WLC016"), "{name_log}");
    let names = companion_name_lines(&name_log);
    assert_eq!(names.len(), 1, "{name_log}");
    assert!(
        names[0].contains("[chosen] `claude-code`") && names[0].contains(malformed),
        "{name_log}"
    );

    project.write(
        skill,
        "---\nname: chosen\ndescription: Reviews files.\ntargets:\n  claude-code: {when: {ghost: {allowed_tools: [Read]}}}\n---\nReplacement body.\n",
    );
    let failed = build();
    let log = stderr(&failed).replace('\\', "/");
    assert_eq!(failed.status.code(), Some(1), "{log}");
    let overrides: Vec<_> = log
        .lines()
        .filter(|line| line.starts_with("error[WLC016 "))
        .collect();
    assert_eq!(overrides.len(), 1, "{log}");
    assert!(
        overrides[0].contains("[chosen]")
            && overrides[0].contains("targets.claude-code.when.ghost")
            && overrides[0].ends_with(&format!("(chosen → claude-code, {skill})")),
        "{log}"
    );
    assert_eq!(companion_name_lines(&log), names, "{log}");
    assert!(!log.contains(sibling), "{log}");
    assert_eq!(inventory(&host_dir), before);

    fs::remove_file(project.scratch.join(malformed)).unwrap();
    project.skill(skill, "chosen", "Review files.");
    let restored = build();
    assert!(restored.status.success(), "{}", stderr(&restored));
    assert!(
        !stderr(&restored).contains("WLP019"),
        "{}",
        stderr(&restored)
    );
    assert_eq!(inventory(&host_dir), before);
}

#[test]
fn rejected_skill_discovery_error_keeps_later_companion_name_error() {
    let project = collection();
    let later = "plugins/chosen/skills/later/SKILL.md";
    project.skill(later, "later", "Review files.");
    let build = || {
        project
            .cmd("build")
            .args(["--plugin", "chosen"])
            .output()
            .unwrap()
    };
    let host_dir = project.scratch.join("out/claude-code");
    let control = build();
    assert!(control.status.success(), "{}", stderr(&control));
    let before = inventory(&host_dir);

    project.write(
        "plugins/chosen/skills/chosen/SKILL.md",
        "---\nname: chosen\ndescription: Reviews files.\ntargets:\n  claude-code: {when: {ghost: {allowed_tools: [Read]}}}\n---\nReview files.\n",
    );
    let nested = "plugins/chosen/skills/chosen/references/SKILL.md";
    let malformed = "plugins/chosen/skills/later/scripts/demo##unknown.sh";
    let excluded = "plugins/other/skills/authored-other/scripts/other##unknown.sh";
    project.write(nested, "Nested fixture.\n");
    project.write(malformed, "Inert fixture.\n");
    project.write(excluded, "Inert fixture.\n");

    let failed = build();
    let log = stderr(&failed).replace('\\', "/");
    assert_eq!(failed.status.code(), Some(1), "{log}");
    let companion_names = companion_name_lines(&log);
    assert_eq!(companion_names.len(), 1, "{log}");
    assert!(
        companion_names[0].contains("[chosen] `claude-code`")
            && companion_names[0].contains(malformed),
        "{log}"
    );
    assert!(
        log.lines().any(|line| line.starts_with("error[WLT001 ")
            && line.contains("[chosen]")
            && line.contains("nested SKILL.md")
            && line.ends_with(&format!("({nested} → claude-code)"))),
        "{log}"
    );
    assert!(log.contains("error[WLC016 "), "{log}");
    assert!(!log.contains(excluded), "{log}");
    assert_eq!(inventory(&host_dir), before);
}

#[test]
fn malformed_companion_name_survives_an_independent_unit_parameter_error() {
    let project = collection_with_bool_parameter();
    project.cmd("build").arg("--sourcemap").assert().success();
    let zip = &["--target", "codex", "--zip"][..];
    project.cmd("build").args(zip).assert().success();
    let out = project.scratch.join("out");
    let before = inventory(&out);

    invalid_unit_parameter_control(&project);
    assert_eq!(inventory(&out), before);
    let name_errors = malformed_companion_name_control(&project);
    project.skill(
        "plugins/other/skills/authored-other/SKILL.md",
        "other",
        "Review the updated files.",
    );

    let mut missing = Vec::new();
    for (command, args, host_count) in [
        ("build", &["--sourcemap"][..], 2),
        ("build", zip, 1),
        ("preview", &["--target", "codex"][..], 1),
    ] {
        let result = project
            .cmd(command)
            .args(args)
            .args(["--param", "fast=maybe"])
            .output()
            .unwrap();
        let log = stderr(&result).replace('\\', "/");
        assert_eq!(result.status.code(), Some(1), "{command} {args:?}: {log}");
        assert!(log.contains(BAD_FAST_PARAM), "{command} {args:?}: {log}");
        assert!(
            result.stdout.is_empty(),
            "{}",
            String::from_utf8_lossy(&result.stdout)
        );
        let expected = name_errors
            .iter()
            .filter(|line| host_count == 2 || line.contains("`codex`"))
            .map(String::as_str)
            .collect::<Vec<_>>();
        let actual = log
            .lines()
            .filter(|line| line.starts_with("error[WLP019 "))
            .collect::<Vec<_>>();
        if actual.len() != expected.len() || !expected.iter().all(|line| actual.contains(line)) {
            missing.push(format!("{command} {args:?}: {log}"));
        }
        assert_eq!(inventory(&out), before);
    }
    assert!(
        missing.is_empty(),
        "missing companion name diagnostics\n{}",
        missing.join("\n")
    );
}

#[test]
fn flat_parameter_failure_keeps_companion_name_when_no_skill_renders() {
    let project = Project::new(&format!(
        "{TWO_HOSTS}parameters:\n  fast: {{type: bool, default: false}}\n"
    ));
    let build = ["--target", "codex", "--sourcemap"];
    let zip = ["--target", "codex", "--zip"];
    project.cmd("build").args(build).assert().success();
    project.cmd("build").args(zip).assert().success();
    let out = project.scratch.join("out");
    let before = inventory(&out);

    project.write(
        SKILL,
        "---\nname: review\ndescription: Reviews files.\ntargets: {supported: [claude-code]}\n---\nReview files.\n",
    );
    let malformed = "skills/review/scripts/demo##unknown.sh";
    project.write(malformed, "Inert fixture.\n");

    let mut missing = Vec::new();
    for (command, flags) in [
        ("build", &build[..]),
        ("preview", &["--target", "codex"]),
        ("build", &zip),
    ] {
        assert_companion_names_only(
            project
                .cmd(command)
                .args(flags)
                .args(["--param", "fast=false"]),
            "`codex`",
            &[malformed],
        );
        let combined = with_bad_parameter(&project, command, flags);
        let log = stderr(&combined).replace('\\', "/");
        assert_eq!(combined.status.code(), Some(1), "{log}");
        assert!(combined.stdout.is_empty(), "{combined:?}");
        assert!(log.contains(BAD_FAST_PARAM), "{log}");
        let names = companion_name_lines(&log);
        if names.len() != 1 || !names[0].contains("`codex`") || !names[0].contains(malformed) {
            missing.push(format!("{command} {flags:?}: {log}"));
        }
        assert_eq!(inventory(&out), before, "{command} {flags:?}");
    }
    assert!(missing.is_empty(), "{}", missing.join("\n"));
}

#[test]
fn merged_sibling_companion_name_survives_a_parameter_error_under_plugin_filter() {
    let project = collection_with_merged_sibling();
    project.cmd("build").arg("--sourcemap").assert().success();
    let zip = ["--target", "agents-md", "--zip"];
    project.cmd("build").args(zip).assert().success();
    let out = project.scratch.join("out");
    let before = inventory(&out);

    let malformed = "plugins/other/skills/authored-other/scripts/merged##unknown.sh";
    project.write(malformed, "Inert fixture.\n");
    let zip_result = with_bad_parameter(&project, "build", &zip);
    assert_eq!(inventory(&out), before);

    let unrelated = "plugins/other/skills/z-native/scripts/excluded##unknown.sh";
    project.write(unrelated, "Inert fixture.\n");
    project.skill(
        "plugins/chosen/skills/chosen/SKILL.md",
        "chosen",
        "Updated review.",
    );
    let preview_result = with_bad_parameter(
        &project,
        "preview",
        &["--plugin", "chosen", "--target", "agents-md"],
    );
    assert_eq!(inventory(&out), before);
    let build_result = with_bad_parameter(&project, "build", &["--plugin", "chosen"]);

    let mut after = inventory(&out);
    after.retain(|path, _| path.contains("agents-md"));
    assert_eq!(
        after,
        before
            .into_iter()
            .filter(|(path, _)| path.contains("agents-md"))
            .collect()
    );
    let mut failures: Vec<_> = [
        ("preview", &preview_result),
        ("build", &build_result),
        ("ZIP", &zip_result),
    ]
    .into_iter()
    .filter_map(|(command, result)| {
        missing_companion_names(result, "agents-md", "other", &[malformed])
            .map(|log| format!("{command}: {log}"))
    })
    .collect();
    assert!(!stderr(&build_result).contains(unrelated));
    let skill = project.read("out/claude-code/plugins/chosen/skills/chosen/SKILL.md");
    if !String::from_utf8_lossy(&skill).contains("Updated review.") {
        failures.push("later Claude Code host did not publish the updated skill".into());
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}
