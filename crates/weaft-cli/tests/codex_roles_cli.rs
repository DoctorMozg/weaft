//! Codex role inventory through the public CLI.

use assert_cmd::Command;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Output;
use weaft_hosts::capability::CODEX;
use weaft_hosts::tokens;

fn weaft() -> Command {
    Command::cargo_bin("weaft").unwrap()
}

fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/port_codex_roles")
        .join(name)
}

fn run(project: &Path, args: &[&str]) -> Output {
    weaft()
        .args(args)
        .arg("--manifest-path")
        .arg(project)
        .output()
        .unwrap()
}

fn stderr(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).replace('\\', "/")
}

fn copy_tree(source: &Path, dest: &Path) {
    fs::create_dir_all(dest).unwrap();
    for entry in fs::read_dir(source).unwrap() {
        let entry = entry.unwrap();
        let target = dest.join(entry.file_name());
        if entry.file_type().unwrap().is_dir() {
            copy_tree(&entry.path(), &target);
        } else {
            fs::copy(entry.path(), target).unwrap();
        }
    }
}

fn target_cell<'a>(output: &'a str, header: &str) -> &'a str {
    let mut rows = output
        .lines()
        .skip_while(|line| !line.starts_with(header))
        .skip(1);
    let codex = rows
        .next()
        .expect("matrix column header")
        .split_whitespace()
        .position(|column| column == "codex")
        .expect("Codex column");
    rows.find(|row| row.split_whitespace().next() == Some("subagent"))
        .expect("subagent row")
        .split_whitespace()
        .nth(codex)
        .expect("Codex subagent cell")
}

#[test]
fn targets_reports_codex_package_role_fold() {
    let output = weaft().arg("targets").output().unwrap();
    assert!(output.status.success(), "{}", stderr(&output));
    let report = String::from_utf8(output.stdout).unwrap();
    assert_eq!(target_cell(&report, "per-kind disposition ("), "native");
    assert_eq!(
        target_cell(&report, "plugin-scope disposition ("),
        "fold→reference-file"
    );
}

#[test]
fn selected_package_ships_own_and_transitively_reached_roles() {
    let out = tempfile::tempdir().unwrap();
    let build = run(
        &fixture("inventory"),
        &[
            "build",
            "--plugin",
            "alpha",
            "--param",
            "deep=yes",
            "--out",
            out.path().to_str().unwrap(),
        ],
    );
    assert!(build.status.success(), "{}", stderr(&build));
    let host = out.path().join("codex");
    let package = host.join("plugins/alpha");
    let role = |name: &str| fs::read_to_string(package.join(format!("roles/{name}.md"))).unwrap();
    let local = role("local");
    assert!(local.starts_with("Caller selection: yes.\n"), "{local}");
    assert!(local.contains("roles/reviewer.md"), "{local}");
    assert!(local.contains(r#""model": "selected-model""#), "{local}");
    assert!(local.contains(r#""reasoning_effort": "high""#), "{local}");
    assert!(role("reviewer").starts_with("Source selection: true.\n"));
    assert_eq!(role("leaf"), "Leaf prompt.\n");
    assert_eq!(role("companion"), "Companion-only prompt.\n");
    assert_eq!(role("procedure"), "Procedure-only prompt.\n");
    let companion = fs::read_to_string(package.join("skills/entry/references/step.md")).unwrap();
    assert!(companion.contains("roles/companion.md"), "{companion}");
    let procedure = fs::read_to_string(package.join("shared/procedure.md")).unwrap();
    assert!(procedure.contains("roles/procedure.md"), "{procedure}");
    for absent in [
        "plugins/alpha/roles/unused.md",
        "plugins/beta",
        "plugins/gamma",
        "plugins/delta",
        ".codex/agents",
        ".agents/plugins/marketplace.json",
    ] {
        assert!(!host.join(absent).exists(), "unexpected {absent}");
    }
}

#[test]
fn preview_includes_plain_role_and_native_pin_controls_in_dispatch() {
    let output = run(&fixture("inventory"), &["preview", "--plugin", "alpha"]);
    assert!(output.status.success(), "{}", stderr(&output));
    let text = String::from_utf8(output.stdout).unwrap();
    assert!(text.contains("# === plugins/alpha/roles/leaf.md ===\nLeaf prompt.\n"));
    assert!(text.contains(r#""model": "default-model""#));
    assert!(text.contains(r#""reasoning_effort": "low""#));
    assert!(text.contains(r#""fork_context": false"#));
    assert!(text.contains(r#""fork_turns": "none""#));
    assert!(!text.contains(r#""agent_type":"#));
    assert!(!text.contains(".codex/agents/"));
}

#[test]
fn role_only_orphans_are_unrepresented_without_triggering_package_validation() {
    let scratch = tempfile::tempdir().unwrap();
    let project = scratch.path().join("project");
    copy_tree(&fixture("orphan"), &project);
    let manifest = fs::read_to_string(project.join("weaft.yaml")).unwrap();
    let metadata = project.join("plugins/orphan/plugin.yaml");
    let complete_metadata = fs::read_to_string(&metadata).unwrap();
    for marketplace in [true, false] {
        let yaml: String = manifest
            .split_inclusive('\n')
            .filter(|line| marketplace || !line.starts_with("marketplace:"))
            .collect();
        fs::write(project.join("weaft.yaml"), yaml).unwrap();
        for complete in [true, false] {
            fs::write(
                &metadata,
                if complete {
                    &complete_metadata
                } else {
                    "license: MIT\n"
                },
            )
            .unwrap();
            let out = scratch.path().join(format!("out-{marketplace}-{complete}"));
            for command in ["build", "lint"] {
                let args = if command == "build" {
                    vec![command, "--out", out.to_str().unwrap()]
                } else {
                    vec![command]
                };
                let output = run(&project, &args);
                let diagnostics = stderr(&output);
                assert!(output.status.success(), "{command}: {diagnostics}");
                assert!(
                    !diagnostics.contains("WLP005") && !diagnostics.contains("WLP007"),
                    "{command}: {diagnostics}"
                );
                assert!(
                    diagnostics.lines().any(|line| {
                        line.contains("WLC001")
                            && line.contains("has no eligible beneficiary")
                            && line.contains("codex")
                            && line.contains("plugins/orphan/agents/lone.md")
                    }),
                    "{command} marketplace={marketplace} complete={complete}: {diagnostics}"
                );
            }
            assert!(!out.join("codex/plugins/orphan").exists());
            assert!(!out.join("codex/.agents/plugins/marketplace.json").exists());
            assert!(!out.join("codex/.codex/agents/lone.toml").exists());
        }
    }
}

#[test]
fn eligible_role_beneficiary_still_requires_valid_metadata() {
    let scratch = tempfile::tempdir().unwrap();
    let project = scratch.path();
    copy_tree(&fixture("orphan"), project);
    let plugin = project.join("plugins/orphan");
    fs::create_dir(plugin.join("skills")).unwrap();
    fs::write(
        plugin.join("skills/entry.md"),
        "---\nname: entry\ndescription: Eligible package.\n---\nEntry skill.\n",
    )
    .unwrap();
    let metadata = plugin.join("plugin.yaml");
    let complete = fs::read_to_string(&metadata).unwrap();
    fs::write(&metadata, "version: 1.0.0\n").unwrap();
    let output = run(project, &["preview"]);
    assert_eq!(output.status.code(), Some(1), "{}", stderr(&output));
    assert!(
        stderr(&output)
            .lines()
            .any(|line| line.contains("WLP005") && line.contains("orphan")),
        "{}",
        stderr(&output)
    );
    assert!(output.stdout.is_empty());

    fs::write(&metadata, complete).unwrap();
    let manifest = project.join("weaft.yaml");
    let yaml = fs::read_to_string(&manifest).unwrap();
    let without_marketplace: String = yaml
        .split_inclusive('\n')
        .filter(|line| !line.starts_with("marketplace:"))
        .collect();
    fs::write(manifest, without_marketplace).unwrap();
    let output = run(project, &["preview"]);
    assert_eq!(output.status.code(), Some(1), "{}", stderr(&output));
    assert!(stderr(&output).contains("WLP007"), "{}", stderr(&output));
    assert!(output.stdout.is_empty());
}

#[test]
fn reached_role_lint_preserves_each_unread_description_position() {
    let output = run(&fixture("inventory"), &["lint", "--plugin", "alpha"]);
    let diagnostics = stderr(&output);
    assert!(output.status.success(), "{diagnostics}");
    for field in [
        "targets.codex.description",
        "targets.codex.when.inactive.description",
    ] {
        assert!(
            diagnostics.lines().any(|line| {
                line.contains("WLC003")
                    && line.contains(field)
                    && line.contains("beta")
                    && line.contains("alpha")
                    && line.contains("reviewer")
            }),
            "missing {field}: {diagnostics}"
        );
    }
    for line in diagnostics.lines().filter(|line| line.contains("WLC003")) {
        assert!(
            !line.contains("unused")
                && !line.contains("model")
                && !line.contains("reasoning_effort"),
            "{line}"
        );
    }
}

#[test]
fn reached_role_errors_and_pin_advisories_keep_source_and_beneficiary() {
    let scratch = tempfile::tempdir().unwrap();
    let project = scratch.path();
    copy_tree(&fixture("inventory"), project);
    let role_path = "plugins/beta/agents/reviewer.md";
    let role = project.join(role_path);
    let body = fs::read_to_string(&role)
        .unwrap()
        .replace("model: default-model", "model: ' rejected-model '")
        .replace(
            "Source selection: {{ params.deep }}.",
            "{{ bad_reached_prompt }}",
        );
    fs::write(role, body).unwrap();
    fs::write(
        project.join("plugins/beta/agents/unused.md"),
        "---\nname: unused\ndescription: Unused role.\n---\n{{ bad_unused_prompt }}\n",
    )
    .unwrap();
    for command in ["build", "preview", "lint"] {
        let out = project.join("out");
        let mut args = vec![command, "--plugin", "alpha"];
        if command == "build" {
            args.extend(["--out", out.to_str().unwrap()]);
        }
        let output = run(project, &args);
        let diagnostics = stderr(&output);
        assert_eq!(output.status.code(), Some(1), "{command}: {diagnostics}");
        assert!(
            diagnostics.lines().any(|line| line.contains("WLC017")
                && line.contains(role_path)
                && line.contains("alpha")),
            "{command} model advisory: {diagnostics}"
        );
        let error: String = diagnostics
            .lines()
            .filter(|line| !line.contains("WLC017"))
            .collect();
        assert!(
            error.contains("bad_reached_prompt")
                && error.contains(role_path)
                && error.contains("alpha"),
            "{command} render error: {diagnostics}"
        );
        assert!(
            !diagnostics.contains("bad_unused_prompt"),
            "{command}: {diagnostics}"
        );
        assert!(!out.join("codex").exists());
    }
}

#[test]
fn shared_beneficiary_collision_names_both_qualified_role_sources() {
    let scratch = tempfile::tempdir().unwrap();
    let project = scratch.path();
    copy_tree(&fixture("inventory"), project);
    let alpha = project.join("plugins/alpha");
    let metadata = alpha.join("plugin.yaml");
    let yaml = fs::read_to_string(&metadata)
        .unwrap()
        .replace("[beta@local-market]", "[beta@local-market, gamma]");
    fs::write(metadata, yaml).unwrap();
    fs::write(
        project.join("plugins/gamma/agents/reviewer.md"),
        "---\nname: reviewer\ndescription: Independent reviewer.\n---\nGamma prompt.\n",
    )
    .unwrap();
    fs::write(alpha.join("skills/entry/SKILL.md"), "---\nname: entry\ndescription: Entry.\n---\n{{ dispatch('beta@local-market:reviewer') }}\n\n{{ dispatch('gamma@local-market:reviewer') }}\n").unwrap();

    let output = run(project, &["preview", "--plugin", "alpha"]);
    let diagnostics = stderr(&output);
    assert_eq!(output.status.code(), Some(1), "{diagnostics}");
    assert!(
        diagnostics.lines().any(|line| {
            line.contains("WLP015")
                && line.contains("plugins/alpha/roles/reviewer.md")
                && line.contains("plugins/beta/agents/reviewer.md")
                && line.contains("plugins/gamma/agents/reviewer.md")
        }),
        "{diagnostics}"
    );
    assert!(output.stdout.is_empty());
}

#[test]
fn tokens_counts_one_rendered_source_body_for_multiple_role_copies() {
    let project = fixture("inventory");
    let output = run(&project, &["tokens"]);
    assert!(output.status.success(), "{}", stderr(&output));
    let report = String::from_utf8(output.stdout).unwrap();
    let reviewer: Vec<_> = report
        .lines()
        .filter(|line| line.contains(" reviewer (subagent):"))
        .collect();
    let out = tempfile::tempdir().unwrap();
    let built = run(&project, &["build", "--out", out.path().to_str().unwrap()]);
    assert!(built.status.success(), "{}", stderr(&built));
    let read_role = |beneficiary: &str| {
        fs::read_to_string(
            out.path()
                .join(format!("codex/plugins/{beneficiary}/roles/reviewer.md")),
        )
        .unwrap()
    };
    let body = read_role("alpha");
    assert_eq!(read_role("delta"), body);

    let count = tokens::count(&body, CODEX.tokenizer);
    assert_eq!(
        reviewer,
        [format!("  [beta] reviewer (subagent): {count} (no budget)")]
    );

    let lint = run(&project, &["lint"]);
    let diagnostics = stderr(&lint);
    assert!(lint.status.success(), "{diagnostics}");
    assert!(
        !diagnostics.contains("WLB001") && !diagnostics.contains("WLB002"),
        "{diagnostics}"
    );
}

#[test]
fn project_codex_subagent_keeps_native_description_and_pins() {
    let scratch = tempfile::tempdir().unwrap();
    let project = scratch.path();
    fs::write(
        project.join("weaft.yaml"),
        "name: native-role\nversion: 0.1.0\ntargets: {supported: [codex]}\nparameters: {deep: {type: bool, default: true}}\n",
    )
    .unwrap();
    fs::create_dir(project.join("agents")).unwrap();
    fs::write(
        project.join("agents/reviewer.md"),
        "---\nname: reviewer\ndescription: Base description.\ntargets:\n  codex:\n    description: Direct description.\n    model: fixture-model\n    model_reasoning_effort: low\n    when:\n      deep: {description: Selected description., model_reasoning_effort: high}\n---\nNative prompt.\n",
    )
    .unwrap();
    let out = project.join("out");
    let built = run(project, &["build", "--out", out.to_str().unwrap()]);
    assert!(built.status.success(), "{}", stderr(&built));
    let native = fs::read_to_string(out.join("codex/.codex/agents/reviewer.toml")).unwrap();
    for expected in [
        r#"description = "Selected description.""#,
        r#"model = "fixture-model""#,
        r#"model_reasoning_effort = "high""#,
        "Native prompt.\n",
    ] {
        assert!(native.contains(expected), "{native}");
    }
    let lint = run(project, &["lint"]);
    assert!(lint.status.success(), "{}", stderr(&lint));
    assert!(!stderr(&lint).contains("WLC003"), "{}", stderr(&lint));
}
