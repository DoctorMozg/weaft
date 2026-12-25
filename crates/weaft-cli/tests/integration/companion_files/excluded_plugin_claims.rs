use super::*;

const EXCLUDED_COMPANION: &str = "plugins/other/skills/authored-other/references/guide.md";

const EXCLUDED_ASSET: &str = "plugins/other/assets/references/guide.md";

fn collection_with_earlier_parameter() -> Project {
    let project = collection_with_merged_sibling();
    project.write(
        "plugins/other/plugin.yaml",
        project.read("plugins/chosen/plugin.yaml"),
    );
    project.write(
        "plugins/alpha/plugin.yaml",
        "version: 1.0.0\ndescription: Reviews files.\nauthor: {name: Fixture}\ntargets: {supported: [agents-md]}\nparameters:\n  fast: {type: bool, default: false}\n",
    );
    project.skill(
        "plugins/alpha/skills/first/SKILL.md",
        "first",
        "Initial earlier skill.",
    );
    project
}

fn add_unrelated_companion(project: &Project) -> &'static str {
    project.write(
        "plugins/unrelated/plugin.yaml",
        project.read("plugins/other/plugin.yaml"),
    );
    project.write(
        "plugins/unrelated/skills/unrelated/SKILL.md",
        "---\nname: unrelated\ndescription: Reviews files.\ntargets: {supported: [claude-code]}\n---\nUnrelated skill.\n",
    );
    let unrelated = "plugins/unrelated/skills/unrelated/scripts/unrelated##unknown.sh";
    project.write(unrelated, "Inert fixture.\n");
    unrelated
}

fn filtered_merged_contributor_failures(project: &Project, filter: &[&str]) -> Vec<String> {
    let mut failures = Vec::new();
    for command in ["build", "preview", "lint"] {
        for params in [&[][..], &["--param", "fast=true"][..]] {
            if command == "lint" && !params.is_empty() {
                continue;
            }
            let result = project
                .cmd(command)
                .args(filter)
                .args(params)
                .output()
                .unwrap();
            let log = stderr(&result);
            if !result.status.success() || log.contains("WLP019") {
                failures.push(format!("filtered {command} {params:?}: {log}"));
            } else if command == "preview" {
                assert!(
                    String::from_utf8_lossy(&result.stdout).contains("MERGED SIBLING"),
                    "{result:?}"
                );
            } else if command == "build" {
                assert!(
                    String::from_utf8_lossy(&project.read("out/agents-md/AGENTS.md"))
                        .contains("MERGED SIBLING")
                );
            }
        }
    }
    failures
}

fn assert_excluded_companion_collision(expr: &str) {
    let project = collection();
    project.write(EXCLUDED_COMPANION, when(expr, "{{ broken"));
    project.write(EXCLUDED_ASSET, "Existing asset.\n");
    let result = project
        .cmd("build")
        .args(["--plugin", "chosen"])
        .assert()
        .code(1);
    let output = stderr(result.get_output()).replace('\\', "/");
    assert!(
        output.lines().any(|line| line.contains(EXCLUDED_COMPANION)
            && line.contains(EXCLUDED_ASSET)
            && line.contains("WLP015")),
        "{expr}: {output}"
    );
    assert!(!output.contains("undefined"), "{expr}: {output}");
    assert!(!project.exists("out/claude-code"), "{expr}");
}

#[test]
fn selected_plugins_host_excluded_companion_names_survive_a_parameter_error_once() {
    let project = collection_with_bool_parameter();
    for skill in ["a-earlier", "z-later"] {
        project.write(
            &format!("plugins/chosen/skills/{skill}/SKILL.md"),
            format!("---\nname: {skill}\ndescription: Reviews files.\ntargets: {{supported: [claude-code]}}\n---\nReview files.\n"),
        );
    }
    project.cmd("build").arg("--sourcemap").assert().success();
    let codex = ["--target", "codex"];
    project
        .cmd("build")
        .args(codex)
        .arg("--zip")
        .assert()
        .success();
    let out = project.scratch.join("out");
    let before = inventory(&out);
    let malformed = [
        "plugins/chosen/skills/a-earlier/scripts/earlier##unknown.sh",
        "plugins/chosen/skills/z-later/scripts/later##unknown.sh",
    ];
    for path in malformed {
        project.write(path, "Inert fixture.\n");
    }
    let zip_result = with_bad_parameter(&project, "build", &["--target", "codex", "--zip"]);
    assert_eq!(inventory(&out), before);

    project.write(
        "plugins/other/skills/authored-other/scripts/excluded##unknown.sh",
        "Inert fixture.\n",
    );
    let mut failures = Vec::new();
    for command in ["build", "preview"] {
        let result = with_bad_parameter(
            &project,
            command,
            &["--target", "codex", "--plugin", "chosen"],
        );
        if let Some(log) = missing_companion_names(&result, "codex", "chosen", &malformed) {
            failures.push(format!("{command}: {log}"));
        }
        assert_eq!(inventory(&out), before, "{command}");
    }
    if let Some(log) = missing_companion_names(&zip_result, "codex", "chosen", &malformed) {
        failures.push(format!("ZIP: {log}"));
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

#[test]
fn parameter_failure_keeps_host_excluded_names_from_a_later_selected_plugin() {
    let project = collection_with_bool_parameter();
    project.write(
        "plugins/other/plugin.yaml",
        "version: 1.0.0\ndescription: Reviews files.\nauthor: {name: Fixture}\ntargets: {supported: [claude-code]}\n",
    );
    let target = ["--target", "codex"];
    let filtered = [
        "--target", "codex", "--plugin", "chosen", "--plugin", "other",
    ];
    let zip = ["--target", "codex", "--zip"];
    project
        .cmd("build")
        .args(target)
        .arg("--sourcemap")
        .assert()
        .success();
    project.cmd("build").args(zip).assert().success();
    let out = project.scratch.join("out");
    let before = inventory(&out);
    project.skill(
        "plugins/chosen/skills/chosen/SKILL.md",
        "chosen",
        "Updated selected skill.",
    );
    let malformed = [
        "plugins/other/skills/authored-other/scripts/later##unknown.sh",
        "plugins/other/skills/authored-other/scripts/another##unknown.sh",
    ];
    for path in malformed {
        project.write(path, "Inert fixture.\n");
    }

    let mut missing = Vec::new();
    for (command, flags) in [
        ("build", &filtered[..]),
        ("preview", &filtered),
        ("build", &zip),
    ] {
        assert_companion_names_only(
            project.cmd(command).args(flags),
            "[other] `codex`",
            &malformed,
        );
        let combined = with_bad_parameter(&project, command, flags);
        if let Some(log) = missing_companion_names(&combined, "codex", "other", &malformed) {
            missing.push(format!("{command} {flags:?}: {log}"));
        }
        assert_eq!(inventory(&out), before);
    }
    assert!(missing.is_empty(), "{}", missing.join("\n"));
}

#[test]
fn parameter_failure_keeps_later_merged_names_without_expanding_the_normal_filter() {
    let project = collection_with_earlier_parameter();
    let zip = ["--target", "agents-md", "--zip"];
    project.cmd("build").arg("--sourcemap").assert().success();
    project.cmd("build").args(zip).assert().success();
    let out = project.scratch.join("out");
    let mut before = inventory(&out);
    project.skill(
        "plugins/alpha/skills/first/SKILL.md",
        "first",
        "Updated earlier skill.",
    );
    project.skill(
        "plugins/chosen/skills/chosen/SKILL.md",
        "chosen",
        "Updated healthy skill.",
    );

    let malformed = "plugins/other/skills/authored-other/scripts/merged##unknown.sh";
    project.write(malformed, "Inert fixture.\n");
    assert_companion_names_only(
        project.cmd("build").args(zip),
        "[other] `agents-md`",
        &[malformed],
    );
    assert_eq!(inventory(&out), before);
    let combined_zip = with_bad_parameter(&project, "build", &zip);
    assert_eq!(inventory(&out), before);

    let unrelated = add_unrelated_companion(&project);
    let filter = ["--plugin", "alpha", "--plugin", "chosen"];
    let combined_preview = with_bad_parameter(&project, "preview", &filter);
    assert_eq!(inventory(&out), before);
    let combined_build = with_bad_parameter(&project, "build", &filter);

    let mut after = inventory(&out);
    for entries in [&mut before, &mut after] {
        entries.retain(|path, _| path.contains("agents-md"));
    }
    assert_eq!(after, before);
    let healthy = project.read("out/claude-code/plugins/chosen/skills/chosen/SKILL.md");
    let mut failures = Vec::new();
    if !String::from_utf8_lossy(&healthy).contains("Updated healthy skill.") {
        failures.push("later Claude Code host did not publish the updated skill".into());
    }
    for (command, result) in [
        ("ZIP", combined_zip),
        ("preview", combined_preview),
        ("build", combined_build),
    ] {
        if let Some(log) = missing_companion_names(&result, "agents-md", "other", &[malformed]) {
            failures.push(format!("{command}: {log}"));
        }
        assert!(!stderr(&result).contains(unrelated), "{result:?}");
    }

    failures.extend(filtered_merged_contributor_failures(&project, &filter));
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

#[test]
fn excluded_plugin_reserves_companion_claims_without_evaluating_them() {
    assert_excluded_companion_collision("params.unknown");
}

#[test]
fn excluded_plugin_reserves_even_a_false_companion_claim() {
    assert_excluded_companion_collision("host_is(\"codex\")");
}

#[test]
fn included_false_companion_cannot_collide_with_an_existing_asset() {
    let project = collection();
    project.write(EXCLUDED_COMPANION, when("host_is(\"codex\")", "{{ broken"));
    project.write(EXCLUDED_ASSET, "Existing asset.\n");
    project.cmd("build").assert().success();
    let output = inventory(&project.scratch.join("out/claude-code"));
    let matching: Vec<_> = output
        .iter()
        .filter(|(path, _)| path.ends_with("skills/other/references/guide.md"))
        .map(|(_, bytes)| bytes.as_deref())
        .collect();
    assert_eq!(
        matching,
        [Some(b"Existing asset.\n".as_slice())],
        "{output:?}"
    );
}

#[test]
fn included_companion_collision_preserves_collection_directory_and_sidecar() {
    let project = collection();
    project.write(EXCLUDED_COMPANION, "Previous guide.\n");
    project.cmd("build").arg("--sourcemap").assert().success();
    let before = inventory(&project.scratch.join("out/claude-code"));
    let map = project.read("out/.weaft/claude-code.sourcemap.json");
    assert_eq!(
        before["plugins/other/skills/other/references/guide.md"].as_deref(),
        Some(b"Previous guide.\n".as_slice())
    );

    project.write(EXCLUDED_COMPANION, "New companion guide.\n");
    project.write(EXCLUDED_ASSET, "Conflicting asset.\n");
    let result = project.cmd("build").arg("--sourcemap").assert().code(1);
    let output = stderr(result.get_output()).replace('\\', "/");
    assert!(
        output.lines().any(|line| line.contains(EXCLUDED_COMPANION)
            && line.contains(EXCLUDED_ASSET)
            && line.contains("claude-code")
            && line.contains("WLP015")),
        "{output}"
    );
    assert_eq!(inventory(&project.scratch.join("out/claude-code")), before);
    assert_eq!(project.read("out/.weaft/claude-code.sourcemap.json"), map);
}

#[test]
fn unselected_plugin_conditions_are_not_evaluated_on_filtered_build_or_preview() {
    let project = collection();
    project.write(EXCLUDED_COMPANION, when("params.unknown", "{{ broken"));
    project
        .cmd("build")
        .args(["--plugin", "chosen"])
        .assert()
        .success();
    let result = project
        .cmd("preview")
        .args(["--plugin", "chosen", "--target", "claude-code"])
        .assert()
        .success();
    let preview = std::str::from_utf8(&result.get_output().stdout).unwrap();
    assert!(preview.contains("skills/chosen/SKILL.md"), "{preview}");
    assert!(!preview.contains("skills/other/"), "{preview}");
}

#[test]
fn large_standalone_companions_are_outside_skill_tokens_and_the_codex_instruction_cap() {
    let project = Project::new(TWO_HOSTS);
    let bytes = b"data\n".repeat(32_768);
    project.write("skills/review/data/blob.txt", &bytes);
    let long_body = "word iteration breaks token limits\n".repeat(9_000);
    project.write(COMPANION, format!("{{{{ host.id }}}}\n{long_body}"));
    let result = project.cmd("lint").arg("--strict").assert().success();
    assert!(
        !stderr(result.get_output()).contains("WLB001"),
        "{:?}",
        result.get_output()
    );
    project.cmd("build").assert().success();
    assert_eq!(
        project.read(&format!("out/claude-code/{COMPANION}")),
        format!("claude-code\n{long_body}").as_bytes()
    );
    assert_eq!(
        project.read("out/codex/.agents/skills/review/data/blob.txt"),
        bytes
    );
    let instructions = "instructions/limits.md";
    let header = "---\nname: limits\ndescription: Workspace instructions.\n---\n";
    project.write(instructions, format!("{header}{}\n", "a".repeat(32_767)));
    project.cmd("build").assert().success();
    let at_limit = project.read("out/codex/AGENTS.md");
    assert_eq!(at_limit.len(), 32_768);

    project.write(instructions, format!("{header}{}\n", "a".repeat(32_768)));
    let result = project.cmd("build").assert().code(1);
    let output = stderr(result.get_output());
    assert!(
        output.contains("WLB003") && output.contains("AGENTS.md"),
        "{output}"
    );
}

#[test]
fn dropped_package_skill_retains_its_parent_warning_without_a_sidecar() {
    let project = collection();
    project.write(
        "weaft.yaml",
        format!("{ROOT}{}", COLLECTION.replace("claude-code", "antigravity")),
    );
    project.write(EXCLUDED_COMPANION, when("params.unknown", "{{ broken"));
    let result = project
        .cmd("build")
        .args(["--target", "antigravity", "--sourcemap"])
        .assert()
        .success();
    let output = stderr(result.get_output());
    assert!(
        output.lines().any(|line| line
            == "warning[WLC001 dropped]: [other] skill `other` skipped: host `antigravity` cannot represent its kind (other)"),
        "{output}"
    );
    assert!(!output.contains("companion-skipped"), "{output}");
    assert!(!project.exists("out/.weaft/antigravity.sourcemap.json"));
}
