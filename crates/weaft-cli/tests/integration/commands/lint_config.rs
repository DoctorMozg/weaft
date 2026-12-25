use super::*;

#[test]
fn build_fails_on_missing_phase_include() {
    // ADR §5: a directory skill including a non-existent `phases/missing.md` (no such file) must
    // make `weaft build` exit non-zero — a hard render error, never silent fallback.
    let root = tmp_dir("missing-include-build");
    std::fs::create_dir_all(root.join("skills/greeter")).unwrap();
    std::fs::write(
        root.join("weaft.yaml"),
        "name: missing-include-build\nversion: 0.1.0\ntargets:\n  supported:\n    - claude-code\n",
    )
    .unwrap();
    std::fs::write(
        root.join("skills/greeter/SKILL.md"),
        "---\nname: greeter\ndescription: includes a missing phase.\n---\n{% include \"phases/missing.md\" %}\n",
    )
    .unwrap();
    let out = root.join("dist");

    weaft()
        .args(["build", "--manifest-path"])
        .arg(&root)
        .arg("--out")
        .arg(&out)
        .assert()
        .code(1)
        .stderr(predicate::str::contains(
            "template render failed for claude-code: greeter",
        ))
        .stderr(predicate::str::contains("template not found"));
    assert!(!out.exists(), "a failed render must not write output");

    drop(std::fs::remove_dir_all(&root));
}

#[test]
fn lint_config_filters_quickstart_fields() {
    for (config, kept, removed) in [
        ("{rules: {WLC003: off}}", "WLC004", "WLC003"),
        ("{rules: {WLC004: off}}", "WLC003", "WLC004"),
        (
            "{allow: {WLC003: [subagent:code-reviewer]}}",
            "WLC004",
            "WLC003",
        ),
    ] {
        let root = tmp_dir("lint-config-fields");
        std::fs::create_dir_all(root.join("agents")).unwrap();
        std::fs::copy(quickstart().join("weaft.yaml"), root.join("weaft.yaml")).unwrap();
        for name in ["code-reviewer", "other-reviewer"] {
            let source =
                std::fs::read_to_string(quickstart().join("agents/code-reviewer.md")).unwrap();
            let source = source.replace("name: code-reviewer", &format!("name: {name}"));
            std::fs::write(root.join(format!("agents/{name}.md")), source).unwrap();
        }
        add_lint_config(&root, config);
        let stderr = lint_with_config(&root, false, true);
        assert!(stderr.contains(kept), "{config}: {stderr}");
        let findings: Vec<_> = stderr
            .lines()
            .filter(|line| line.contains(removed))
            .collect();
        if config.contains("allow") {
            assert_eq!(findings.len(), 1, "{stderr}");
            assert!(findings[0].contains("other-reviewer"), "{stderr}");
        } else {
            assert!(findings.is_empty(), "{config}: {stderr}");
        }
        std::fs::remove_dir_all(root).unwrap();
    }
}

#[test]
fn lint_config_validates_rule_selectors() {
    for (config, code, terms) in [
        (
            "{rules: {tools_not_enforced: off}}",
            "WLF004",
            "tools_not_enforced",
        ),
        ("{rules: {no_such_rule: off}}", "WLF004", "no_such_rule"),
        (
            "{rules: {asset_unsupported_by_target: off}}",
            "WLF004",
            "asset_unsupported_by_target",
        ),
        ("{rules: {WLB004: off}}", "WLF004", "weaft-lint"),
        ("{rules: {WLB003: off}}", "WLF001", "WLB003"),
        ("{rules: {duplicate_name: off}}", "WLF001", "WLX001"),
        (
            "{rules: {WLC003: warn, field_not_represented: off}}",
            "WLF001",
            "WLC003",
        ),
        (
            "{allow: {WLC003: [], field_not_represented: []}}",
            "WLF001",
            "WLC003",
        ),
        ("{rules: {WLC003: quiet}}", "WLF001", "quiet"),
        ("false", "WLF001", "lint"),
        ("null", "WLF001", "lint"),
    ] {
        let root = project_with_big_instruction("lint-config-selectors", "codex", 100);
        add_lint_config(&root, config);
        let notice = code == "WLF004";
        let stderr = lint_with_config(&root, true, notice);
        let prefix = format!("{}[{code} ", if notice { "warning" } else { "error" });
        let matching: Vec<_> = stderr
            .lines()
            .filter(|line| line.starts_with(&prefix))
            .collect();
        assert_eq!(matching.len(), 1, "{config}: {stderr}");
        assert!(matching[0].contains(terms), "{config}: {stderr}");
        std::fs::remove_dir_all(root).unwrap();
    }
}

#[test]
fn lint_config_budget_levels_and_non_configurable_conflicts() {
    for (config, strict, success, expected, absent) in [
        (
            "{rules: {token_budget: off}}",
            false,
            true,
            "warning[WLX002",
            "warning[WLB00",
        ),
        (
            "{rules: {token_budget: warn}}",
            true,
            false,
            "warning[WLB001",
            "error[WLB001",
        ),
        (
            "{rules: {token_budget: off, WLB002: warn}}",
            false,
            false,
            "error[WLF001",
            "",
        ),
        (
            "{rules: {WLX: off}}",
            false,
            false,
            "error[WLX001",
            "warning[WLF004",
        ),
    ] {
        let root = strict_lint_project_at("lint-config-budgets");
        if config.contains("WLX:") {
            let source = std::fs::read_to_string(root.join("skills/dup.md")).unwrap();
            std::fs::write(root.join("skills/another.md"), source).unwrap();
        }
        add_lint_config(&root, config);
        let stderr = lint_with_config(&root, strict, success);
        assert!(stderr.contains(expected), "{config}: {stderr}");
        assert!(
            absent.is_empty() || !stderr.contains(absent),
            "{config}: {stderr}"
        );
        if config.contains("token_budget: warn") {
            assert!(stderr.contains("warning[WLB002"), "{stderr}");
        }
        if config.contains("WLX:") {
            assert!(stderr.contains("error[WLX001"), "{stderr}");
            assert!(stderr.contains("warning[WLX002"), "{stderr}");
            assert!(!stderr.contains("warning[WLF004"), "{stderr}");
        }
        std::fs::remove_dir_all(root).unwrap();
    }
}

#[test]
fn lint_config_allow_uses_artifact_kind() {
    for (config, success, expected, absent) in [
        (
            "{allow: {WLC001: [x]}}",
            false,
            &["error[WLF001", "skill:x", "subagent:x"][..],
            &[][..],
        ),
        (
            "{allow: {WLC001: [subagent:x]}}",
            true,
            &["skill `x` targets", "settings `settings` targets"],
            &["subagent `x` targets"],
        ),
        (
            "{allow: {WLC001: [manifest:settings]}}",
            true,
            &["skill `x` targets", "subagent `x` targets"],
            &["settings `settings` targets"],
        ),
        (
            "{allow: {WLC001: [skill:missing], WLT002: [skill:x]}}",
            true,
            &[
                "warning[WLF004",
                "skill:missing",
                "warning[WLT002",
                "skill `x` targets",
            ],
            &[],
        ),
    ] {
        let root = lint_config_drop_fixture("lint-config-allow");
        add_lint_config(&root, config);
        let stderr = lint_with_config(&root, false, success);
        for term in expected {
            assert!(
                stderr.contains(term),
                "{config}: missing {term} in {stderr}"
            );
        }
        for term in absent {
            assert!(
                !stderr.contains(term),
                "{config}: unexpected {term} in {stderr}"
            );
        }
        std::fs::remove_dir_all(root).unwrap();
    }
}

#[test]
fn lint_config_applies_specific_levels_before_artifact_allowances() {
    for (config, success, expected, absent) in [
        (
            "{rules: {dropped: error}}",
            false,
            &["error[WLC001", "warning[WLF004"][..],
            &[][..],
        ),
        (
            "{rules: {WL: error, WLC: warn, WLC001: error, WLT002: off}, allow: {WLC: [skill:x, subagent:x, manifest:settings]}}",
            true,
            &[],
            &["WLC001", "WLT002"],
        ),
        (
            "{rules: {WLC001: error, WLC: warn, WL: off}}",
            false,
            &["error[WLC001"],
            &["WLT002"],
        ),
    ] {
        let root = lint_config_drop_fixture("lint-config-precedence");
        add_lint_config(&root, config);
        let stderr = lint_with_config(&root, false, success);
        for term in expected {
            assert!(
                stderr.contains(term),
                "{config}: missing {term} in {stderr}"
            );
        }
        for term in absent {
            assert!(
                !stderr.contains(term),
                "{config}: unexpected {term} in {stderr}"
            );
        }
        std::fs::remove_dir_all(root).unwrap();
    }
}

#[test]
fn lint_config_cannot_hide_hard_byte_or_render_errors() {
    let root = project_with_big_instruction("lint-config-hard-bytes", "codex", 40_000);
    for config in ["{rules: {WL: off}}", "{rules: {WLB003: off}}", "false"] {
        let manifest = root.join("weaft.yaml");
        let source = std::fs::read_to_string(&manifest).unwrap();
        add_lint_config(&root, config);
        let stderr = lint_with_config(&root, false, false);
        assert!(stderr.contains("error[WLB003"), "{config}: {stderr}");
        std::fs::write(manifest, source).unwrap();
    }
    std::fs::remove_dir_all(root).unwrap();

    let root = project_with_big_instruction("lint-config-render", "codex", 100);
    add_lint_config(&root, "{rules: {render: off}}");
    std::fs::write(
        root.join("instructions/big.md"),
        "---\nname: big\ndescription: Example.\n---\n{{ host.unknown_field }}",
    )
    .unwrap();
    let stderr = lint_with_config(&root, false, false);
    assert_eq!(stderr.matches("error[WLT001").count(), 1, "{stderr}");
    assert!(stderr.contains("error[WLF001"), "{stderr}");
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn lint_config_is_ignored_by_other_commands_and_hidden_from_templates() {
    for config in ["false", "{allow: {WLC003: no-list}, rules: []}"] {
        let root = project_with_big_instruction("lint-config-ignore", "codex", 100);
        add_lint_config(&root, config);
        for args in [
            &["build", "--out", "dist", "--manifest-path"][..],
            &["preview", "--target", "codex", "--manifest-path"],
            &["tokens", "--manifest-path"],
        ] {
            weaft()
                .current_dir(&root)
                .args(args)
                .arg(&root)
                .assert()
                .success();
        }
        std::fs::write(
            root.join("instructions/big.md"),
            "---\nname: big\ndescription: Example.\n---\n{{ project.lint }}",
        )
        .unwrap();
        weaft()
            .args(["preview", "--target", "codex", "--manifest-path"])
            .arg(&root)
            .assert()
            .failure()
            .stderr(predicate::str::contains("undefined"));
        std::fs::remove_dir_all(root).unwrap();
    }
}

#[test]
fn lint_config_duplicate_yaml_keys_are_only_an_error_for_lint() {
    let root = project_with_big_instruction("lint-config-duplicate-key", "codex", 100);
    add_lint_config(&root, "{rules: {WLC003: off, WLC003: warn}}");

    weaft()
        .args(["lint", "--manifest-path"])
        .arg(&root)
        .assert()
        .failure()
        .stderr(predicate::str::contains("error[WLF001 lint-config]"))
        .stderr(predicate::str::contains("duplicate entry"))
        .stderr(predicate::str::contains("WLC003"));
    for args in [
        &["build", "--out", "dist", "--manifest-path"][..],
        &["preview", "--target", "codex", "--manifest-path"],
        &["tokens", "--manifest-path"],
    ] {
        weaft()
            .current_dir(&root)
            .args(args)
            .arg(&root)
            .assert()
            .success();
    }
    let manifest = root.join("weaft.yaml");
    let source = std::fs::read_to_string(&manifest).unwrap();
    std::fs::write(
        manifest,
        format!("{source}settings: {{example: one, example: two}}\n"),
    )
    .unwrap();
    weaft()
        .args(["preview", "--target", "codex", "--manifest-path"])
        .arg(&root)
        .assert()
        .failure()
        .stderr(predicate::str::contains("settings: duplicate entry"))
        .stderr(predicate::str::contains("lint.rules: duplicate entry").not());
    std::fs::remove_dir_all(root).unwrap();
}
