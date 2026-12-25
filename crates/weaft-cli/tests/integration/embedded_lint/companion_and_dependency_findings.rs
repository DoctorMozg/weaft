use super::*;

fn companion_hook(tag: &str, relative: &str) -> Fixture {
    let member = format!("skills/review/{relative}");
    let fixture = Fixture::new(
        tag,
        &format!(
            "{PROJECT}settings:\n  hooks:\n    PreToolUse:\n      - matcher: Bash\n        hooks:\n          - type: command\n            shell: bash\n            command: '\"${{CLAUDE_PROJECT_DIR}}/{member}\"'\n"
        ),
    );
    fixture.prompt("skills/authored/SKILL.md", "review", "", "Review files.");
    fixture.write(
        &format!("skills/authored/{relative}"),
        "#!/bin/sh\nexit 0\n",
    );
    fixture
}

#[test]
fn disabling_the_compiler_token_budget_does_not_unmask_the_same_native_budget() {
    let fixture = Fixture::new("budget-dedup", PROJECT);
    fixture.prompt("skills/review.md", "review", "", &" a".repeat(8_100));
    let defaults = fixture.lint(&[], 0);
    assert!(has_warning(&defaults, "WLB001"), "{defaults}");
    assert!(rule_lines(&defaults, "WLB005").is_empty(), "{defaults}");

    fixture.write(
        "weaft.yaml",
        &format!("{PROJECT}lint: {{rules: {{WLB001: off}}}}\n"),
    );
    let hidden = fixture.lint(&["--strict"], 0);
    for rule in ["WLB001", "WLB005"] {
        assert!(rule_lines(&hidden, rule).is_empty(), "{hidden}");
    }
}

#[test]
fn dependency_references_must_be_well_formed_and_unique_in_the_home_marketplace() {
    let fixture = collection("dependency-reference");
    for (entries, error) in [
        ("audit@two@three", "invalid dependency"),
        ("audit, audit@fixture-market", "duplicate dependency"),
    ] {
        fixture.write(
            "plugins/caller/plugin.yaml",
            &format!("{PACKAGE_INFO}dependencies: [{entries}]\n"),
        );
        let stderr = fixture.lint(&["--plugin", "other"], 1);
        assert!(stderr.contains(error), "{stderr}");
    }
}

#[test]
fn links_to_unclassified_files_use_the_complete_emitted_inventory() {
    let fixture = Fixture::new(
        "unclassified-link",
        &format!(
            "{PROJECT}mcp_servers: {{demo: {{command: echo}}}}\nlint: {{rules: {{WLX006: error}}}}\n"
        ),
    );
    fixture.prompt(
        "instructions/link.md",
        "link",
        "",
        "[MCP settings](.mcp.json)",
    );
    fixture.cmd("build").assert().success();
    assert!(fixture.root.join("output/claude-code/.mcp.json").is_file());
    let result = fixture.lint(&[], 0);
    assert!(rule_lines(&result, "WLX006").is_empty(), "{result}");
}

#[test]
fn authoring_checks_a_directory_skills_source_phases_before_rendering() {
    let fixture = Fixture::new(
        "source-phases",
        &format!("{PROJECT}lint: {{profiles: [authoring]}}\n"),
    );
    fixture.prompt(
        "skills/review/SKILL.md",
        "review",
        "",
        "{% include 'phases/review.md' %}",
    );
    fixture.write("skills/review/phases/review.md", &"A line.\n".repeat(401));
    let oversized = fixture.lint(&[], 0);
    assert!(
        rule_lines(&oversized, "WLG005")
            .iter()
            .any(|line| { line.contains("phases/review.md") && line.contains("400 lines") }),
        "{oversized}"
    );

    fixture.write("skills/review/phases/review.md", &"A line.\n".repeat(400));
    let within_limit = fixture.lint(&[], 0);
    assert!(
        rule_lines(&within_limit, "WLG005").is_empty(),
        "{within_limit}"
    );
}

#[test]
fn directly_invoked_executable_companion_has_no_embedded_hook_warning() {
    let fixture = companion_hook("companion-hook-executable", "scripts/check");
    let result = fixture.lint(&[], 0);
    assert!(rule_lines(&result, "WLH002").is_empty(), "{result}");
    fixture.cmd("build").assert().success();
    assert!(
        fixture
            .root
            .join("output/claude-code/skills/review/scripts/check")
            .is_file()
    );
    assert_eq!(
        fixture.installed_json("claude-code/.claude/settings.json")["hooks"]["PreToolUse"][0]["hooks"]
            [0]["command"],
        "\"${CLAUDE_PROJECT_DIR}/skills/review/scripts/check\""
    );
}

#[test]
fn non_executable_companion_keeps_settings_primary_and_identifies_related_authored_file() {
    let fixture = companion_hook("companion-hook-0644", "helpers/check");
    let result = fixture.lint(&[], 0);
    let lines = rule_lines(&result, "WLH002");
    assert_eq!(lines.len(), 1, "{result}");
    let (message, location) = message_and_context(lines[0]);
    assert_eq!(location, "settings → claude-code, weaft.yaml", "{result}");
    assert_eq!(
        message,
        "PreToolUse[0].hooks[0]: direct hook script `skills/review/helpers/check` has no Unix execute bit",
        "{result}"
    );
    let related = result
        .lines()
        .skip_while(|line| *line != lines[0])
        .nth(1)
        .and_then(|line| line.strip_prefix("  help: "))
        .expect("separate help attached to the hook finding");
    for path in [
        "skills/review/helpers/check",
        "skills/authored/helpers/check",
    ] {
        assert!(
            related
                .split(|c: char| !(c.is_ascii_alphanumeric() || "/._-".contains(c)))
                .any(|token| token == path),
            "{result}"
        );
    }
}

#[test]
fn rendered_and_authored_companion_findings_use_the_companions_authored_path() {
    let fixture = Fixture::new(
        "prose-companion-attribution",
        &format!("{PROJECT}lint: {{profiles: [authoring]}}\n"),
    );
    fixture.prompt(
        "skills/authored/SKILL.md",
        "review",
        "",
        "Review files.\n{% if false %}\nRead [the guide](references/rendered.md).\n{% endif %}",
    );
    fixture.write(
        "skills/authored/phases/rendered.md",
        "{% for i in range(401) %}Review one file.\n{% endfor %}",
    );
    fixture.write(
        "skills/authored/references/rendered.md",
        "{% for i in range(101) %}Review one file.\n{% endfor %}",
    );
    fixture.write(
        "skills/authored/references/long.md",
        &"Review one file.\n".repeat(101),
    );
    let result = fixture.lint(&[], 0);
    let findings = rule_lines(&result, "WLG005");
    for (expected_message, expected_context) in [
        (
            "Phase `phases/rendered.md` exceeds 400 lines",
            "review → claude-code, skills/authored/phases/rendered.md",
        ),
        (
            "Reference `references/rendered.md` exceeds 100 lines and needs a contents list near the top",
            "review → claude-code, skills/authored/references/rendered.md",
        ),
        (
            "Reference `references/rendered.md` is unreferenced by the skill and its companion files",
            "review → claude-code, skills/authored/references/rendered.md",
        ),
        (
            "Reference `references/long.md` exceeds 100 lines and needs a contents list near the top",
            "review, skills/authored/references/long.md",
        ),
        (
            "Reference `references/long.md` is unreferenced by the skill and its companion files",
            "review, skills/authored/references/long.md",
        ),
    ] {
        assert_eq!(
            findings
                .iter()
                .filter(|line| message_and_context(line) == (expected_message, expected_context))
                .count(),
            1,
            "{expected_message} ({expected_context})\n{result}"
        );
    }
}

#[test]
#[cfg(unix)]
fn authored_companion_location_preserves_literal_unix_backslashes() {
    for (tag, skill) in [
        ("literal-skill-directory", "skills/team\\review"),
        ("literal\\project-directory", "skills/review"),
    ] {
        let fixture = Fixture::new(tag, &format!("{PROJECT}lint: {{profiles: [authoring]}}\n"));
        let companion = format!("{skill}/references/guide.md");
        fixture.prompt(&format!("{skill}/SKILL.md"), "review", "", "Review files.");
        fixture.write(&companion, "Review one file.\n");

        let result = fixture.lint(&[], 0);
        let findings = rule_lines(&result, "WLG005");
        for expected in [
            format!("review, {companion}"),
            format!("review → claude-code, {companion}"),
        ] {
            assert_eq!(
                findings
                    .iter()
                    .filter(|line| message_and_context(line).1 == expected)
                    .count(),
                1,
                "{tag}: {expected}\n{result}"
            );
        }
        assert_eq!(findings.len(), 2, "{tag}\n{result}");
    }
}

#[test]
#[cfg(unix)]
fn rendered_parent_location_and_sourcemap_preserve_literal_unix_backslashes() {
    let fixture = Fixture::new(
        "literal-parent-provenance",
        &format!("{PROJECT}lint: {{profiles: [authoring]}}\n"),
    );
    let skill = "skills/team\\review/SKILL.md";
    fixture.prompt(skill, "review", "", &"Review one file.\n".repeat(501));

    let result = fixture.lint(&[], 0);
    let findings = rule_lines(&result, "WLG005");
    assert_eq!(findings.len(), 1, "{result}");
    assert_eq!(
        message_and_context(findings[0]).1,
        format!("review → claude-code, {skill}"),
        "{result}"
    );

    fixture.cmd("build").arg("--sourcemap").assert().success();
    let map = fixture.installed_json(".weaft/claude-code.sourcemap.json");
    let entry = map["files"]
        .as_array()
        .unwrap()
        .iter()
        .find(|entry| entry["path"] == "skills/review/SKILL.md")
        .expect("emitted parent skill entry");
    assert_eq!(
        entry["sources"],
        json!([{ "artifact": "review", "kind": "skill", "source_path": skill }])
    );
}

#[test]
fn legacy_asset_finding_keeps_its_emitted_path_without_authored_provenance() {
    let fixture = Fixture::new(
        "legacy-asset-attribution",
        &format!("{PROJECT}lint: {{profiles: [authoring]}}\n"),
    );
    fixture.prompt("skills/authored/SKILL.md", "review", "", "Review files.");
    fixture.write(
        "assets/references/legacy.md",
        &"Review one file.\n".repeat(101),
    );
    let result = fixture.lint(&[], 0);
    let findings = rule_lines(&result, "WLG005");
    assert_eq!(findings.len(), 2, "{result}");
    for expected in [
        "Reference `references/legacy.md` exceeds 100 lines and needs a contents list near the top",
        "Reference `references/legacy.md` is unreferenced by the skill and its companion files",
    ] {
        let location = findings
            .iter()
            .map(|line| message_and_context(line))
            .find_map(|(message, location)| (message == expected).then_some(location))
            .unwrap_or_else(|| panic!("Missing {expected}\n{result}"));
        assert_eq!(
            location, "skills/review/references/legacy.md → claude-code",
            "{result}"
        );
    }
}

#[test]
fn authored_only_collection_companion_retains_plugin_and_skill_context() {
    let fixture = Fixture::new(
        "authored-collection-companion",
        &format!(
            "{}lint: {{profiles: [authoring]}}\n",
            COLLECTION.replace("claude-code, cursor, codex", "claude-code")
        ),
    );
    fixture.write("plugins/package-unit/plugin.yaml", PACKAGE_INFO);
    let source = "plugins/package-unit/skills/input-directory/phases/source-only.md";
    fixture.prompt(
        "plugins/package-unit/skills/input-directory/SKILL.md",
        "logical-skill",
        "",
        "Review files.",
    );
    fixture.write(
        source,
        &format!(
            "{{% if false %}}\n{}{{% endif %}}\nShort phase.\n",
            "Long phase.\n".repeat(401)
        ),
    );

    let result = fixture.lint(&[], 0);
    let findings = rule_lines(&result, "WLG005");
    assert_eq!(findings.len(), 1, "{result}");
    let (message, location) = message_and_context(findings[0]);
    assert_eq!(
        message, "[package-unit] Phase `phases/source-only.md` exceeds 400 lines",
        "{result}"
    );
    assert_eq!(location, format!("logical-skill, {source}"), "{result}");
    let build = fixture
        .cmd("build")
        .args(["--target", "claude-code"])
        .assert()
        .success();
    let member =
        "output/claude-code/plugins/package-unit/skills/logical-skill/phases/source-only.md";
    let contents = fs::read_to_string(fixture.root.join(member)).unwrap();
    assert_eq!(contents.trim(), "Short phase.", "{:?}", build.get_output());
}

#[test]
fn parent_skill_finding_retains_the_parent_authored_path() {
    let fixture = Fixture::new(
        "parent-skill-attribution",
        &format!("{PROJECT}lint: {{profiles: [authoring]}}\n"),
    );
    fixture.prompt(
        "skills/authored/SKILL.md",
        "review",
        "",
        &"Review one file.\n".repeat(501),
    );
    let result = fixture.lint(&[], 0);
    let lines = rule_lines(&result, "WLG005");
    assert!(
        lines.iter().any(|line| {
            let (message, location) = message_and_context(line);
            message.contains("Keep the skill")
                && location == "review → claude-code, skills/authored/SKILL.md"
        }),
        "{result}"
    );
}
