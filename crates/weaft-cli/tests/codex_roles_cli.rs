//! Codex role inventory through the public CLI.

use assert_cmd::Command;
use std::collections::BTreeMap;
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
    assert!(role("reviewer").starts_with("Source selection: True.\n"));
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
    for field in [DIRECT_DESCRIPTION, INACTIVE_DESCRIPTION] {
        let findings = description_findings(&diagnostics, field);
        assert_eq!(
            findings.len(),
            1,
            "expected one reached {field} finding: {diagnostics}"
        );
        let finding = findings[0];
        let message = format!("authored `{field}` field for `codex` for beneficiary `alpha`");
        assert!(
            finding.starts_with("warning[WLC003 field-not-represented]: [beta] ")
                && finding.contains(&message)
                && finding.ends_with(", plugins/beta/agents/reviewer.md)"),
            "incorrect reached attribution for {field}: {finding}"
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

#[test]
fn filtered_tokens_counts_each_shipped_role_body() {
    let project = fixture("inventory");
    let out = tempfile::tempdir().unwrap();
    let selected = ["--plugin", "alpha", "--param", "deep=yes"];
    let built = run(
        &project,
        &[
            &["build"][..],
            &selected,
            &["--out", out.path().to_str().unwrap()],
        ]
        .concat(),
    );
    assert!(built.status.success(), "{}", stderr(&built));
    let output = run(&project, &[&["tokens"][..], &selected].concat());
    assert!(output.status.success(), "{}", stderr(&output));
    let report = String::from_utf8(output.stdout).unwrap();
    let mut rows: Vec<_> = report
        .lines()
        .filter(|line| line.contains(" (subagent):"))
        .collect();
    rows.sort_unstable();
    let mut expected: Vec<_> = [
        ("alpha", "local"),
        ("beta", "companion"),
        ("beta", "procedure"),
        ("beta", "reviewer"),
        ("gamma", "leaf"),
    ]
    .into_iter()
    .map(|(owner, name)| {
        let body = fs::read_to_string(
            out.path()
                .join(format!("codex/plugins/alpha/roles/{name}.md")),
        )
        .unwrap();
        let count = tokens::count(&body, CODEX.tokenizer);
        format!("  [{owner}] {name} (subagent): {count} (no budget)")
    })
    .collect();
    expected.sort_unstable();
    assert_eq!(rows, expected);
}

#[test]
fn unfiltered_tokens_omits_orphan_role() {
    let output = run(&fixture("orphan"), &["tokens"]);
    assert!(output.status.success(), "{}", stderr(&output));
    let report = String::from_utf8(output.stdout).unwrap();
    assert!(!report.contains("lone (subagent):"), "{report}");
}

fn tree_bytes(root: &Path) -> BTreeMap<PathBuf, Vec<u8>> {
    fn collect(root: &Path, dir: &Path, files: &mut BTreeMap<PathBuf, Vec<u8>>) {
        for entry in fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                collect(root, &path, files);
            } else {
                files.insert(
                    path.strip_prefix(root).unwrap().to_path_buf(),
                    fs::read(&path).unwrap(),
                );
            }
        }
    }

    let mut files = BTreeMap::new();
    collect(root, root, &mut files);
    files
}

const INVALID_ROLE_SOURCE: &str = "plugins/beta/agents/reviewer.md";
const UPDATED_BENEFICIARY_PROMPT: &str = "Updated beneficiary prompt.";

fn invalidate_reached_override(project: &Path) {
    let manifest = project.join("weaft.yaml");
    let yaml = fs::read_to_string(&manifest)
        .unwrap()
        .replace("[codex]", "[codex, claude-code]");
    fs::write(manifest, yaml).unwrap();
    for skill in ["alpha/skills/entry", "delta/skills/other"] {
        let path = project.join(format!("plugins/{skill}/SKILL.md"));
        let body = fs::read_to_string(&path).unwrap();
        fs::write(path, format!("{body}\n{UPDATED_BENEFICIARY_PROMPT}\n")).unwrap();
    }
    let local = project.join("plugins/alpha/agents/local.md");
    let body = fs::read_to_string(&local).unwrap().replace(
        "description: Test local prompt.\n",
        "description: Test local prompt.\ntargets: {codex: {model: ' padded '}}\n",
    );
    fs::write(local, body).unwrap();
    let role = project.join(INVALID_ROLE_SOURCE);
    let body = fs::read_to_string(&role).unwrap().replace(
        "    when:\n",
        "    when:\n      ghost: {model: unreachable}\n",
    );
    fs::write(role, body).unwrap();
}

fn assert_reached_override_failure(project: &Path, args: &[&str]) {
    let output = run(project, args);
    let diagnostics = stderr(&output);
    assert_eq!(output.status.code(), Some(1), "{args:?}: {diagnostics}");
    assert!(
        diagnostics.lines().any(|line| line.contains("error[WLC016")
            && line.contains("[beta]")
            && line.contains("targets.codex.when.ghost")
            && line.contains("beneficiary `alpha`")
            && line.contains(INVALID_ROLE_SOURCE)),
        "{args:?}: {diagnostics}"
    );
    assert!(
        diagnostics
            .lines()
            .any(|line| line.contains("WLC017") && line.contains("plugins/alpha/agents/local.md")),
        "{args:?}: {diagnostics}"
    );
    assert!(output.stdout.is_empty(), "{args:?}: {output:?}");
}

#[test]
fn invalid_reached_override_withholds_only_its_host() {
    let scratch = tempfile::tempdir().unwrap();
    let project = scratch.path().join("project");
    copy_tree(&fixture("inventory"), &project);
    let filtered = scratch.path().join("filtered");
    let mapped = scratch.path().join("mapped");
    let filtered_args = ["--plugin", "alpha", "--out", filtered.to_str().unwrap()];
    let mapped_args = ["--sourcemap", "--out", mapped.to_str().unwrap()];
    let archive = scratch.path().join("archive");
    let zip_args = [
        "--zip",
        "--target",
        "codex",
        "--out",
        archive.to_str().unwrap(),
    ];
    for args in [&filtered_args[..], &mapped_args, &zip_args] {
        let seed = run(&project, &[&["build"][..], args].concat());
        assert!(seed.status.success(), "{}", stderr(&seed));
    }
    let filtered_before = tree_bytes(&filtered.join("codex"));
    let mapped_before = tree_bytes(&mapped.join("codex"));
    let sidecar = mapped.join(".weaft/codex.sourcemap.json");
    let sidecar_before = fs::read(&sidecar).unwrap();
    let zip = archive.join("codex.zip");
    let zip_before = fs::read(&zip).unwrap();

    invalidate_reached_override(&project);
    for args in [&filtered_args[..], &mapped_args, &zip_args] {
        assert_reached_override_failure(&project, &[&["build"][..], args].concat());
    }
    for args in [
        &["preview", "--target", "codex", "--plugin", "alpha"][..],
        &["lint", "--plugin", "alpha"],
    ] {
        assert_reached_override_failure(&project, args);
    }
    assert_eq!(tree_bytes(&filtered.join("codex")), filtered_before);
    assert_eq!(tree_bytes(&mapped.join("codex")), mapped_before);
    assert_eq!(fs::read(sidecar).unwrap(), sidecar_before);
    assert_eq!(fs::read(zip).unwrap(), zip_before);
    for out in [filtered, mapped] {
        let skill = fs::read_to_string(out.join("claude-code/plugins/alpha/skills/entry/SKILL.md"))
            .unwrap();
        assert!(skill.contains(UPDATED_BENEFICIARY_PROMPT), "{skill}");
    }
}

#[test]
fn filtered_lint_reports_reached_role_missing_description() {
    let scratch = tempfile::tempdir().unwrap();
    let project = scratch.path();
    copy_tree(&fixture("inventory"), project);
    let authored = "plugins/beta/agents/reviewer.md";
    let path = project.join(authored);
    let valid = fs::read_to_string(&path).unwrap();
    let missing = valid.replace("description: Test reviewer prompt.\n", "description: ''\n");

    for (description, selected, override_rule, expected) in [
        (&valid, true, false, 0),
        (&missing, false, false, 1),
        (&missing, true, false, 1),
        (&missing, true, true, 1),
    ] {
        fs::write(&path, description).unwrap();
        if override_rule {
            let manifest = project.join("weaft.yaml");
            let yaml = fs::read_to_string(&manifest).unwrap();
            fs::write(
                manifest,
                format!("{yaml}lint: {{rules: {{WLS001: off}}}}\n"),
            )
            .unwrap();
        }
        let args = if selected {
            &["lint", "--plugin", "alpha"][..]
        } else {
            &["lint"][..]
        };
        let output = run(project, args);
        let diagnostics = stderr(&output);
        let errors: Vec<_> = diagnostics
            .lines()
            .filter(|line| line.starts_with("error[WLS001 "))
            .collect();
        assert_eq!(errors.len(), expected, "{diagnostics}");
        assert_eq!(
            output.status.code(),
            Some(i32::from(expected > 0)),
            "{diagnostics}"
        );
        if selected && expected == 1 {
            for attribution in ["codex", "[beta]", "beneficiary `alpha`", authored] {
                assert!(errors[0].contains(attribution), "{diagnostics}");
            }
        }
        assert_eq!(
            diagnostics.contains("WLF001"),
            override_rule,
            "{diagnostics}"
        );
    }
}

#[test]
fn filtered_lint_ignores_missing_description_on_unreached_role() {
    let scratch = tempfile::tempdir().unwrap();
    let project = scratch.path();
    copy_tree(&fixture("inventory"), project);
    let path = project.join("plugins/beta/agents/unused.md");
    let body = fs::read_to_string(&path).unwrap();
    fs::write(
        path,
        body.replace("description: Test unused prompt.\n", "description: ''\n"),
    )
    .unwrap();
    let output = run(project, &["lint", "--plugin", "alpha"]);
    let diagnostics = stderr(&output);
    assert!(output.status.success(), "{diagnostics}");
    assert!(!diagnostics.contains("WLS001"), "{diagnostics}");
}

#[test]
fn filtered_lint_checks_authored_fields_of_reached_roles() {
    let scratch = tempfile::tempdir().unwrap();
    let project = scratch.path();
    copy_tree(&fixture("inventory"), project);
    let manifest = project.join("weaft.yaml");
    let yaml = fs::read_to_string(&manifest).unwrap();
    fs::write(
        manifest,
        format!("{yaml}lint:\n  rules: {{WLC003: error, WLC005: error}}\n"),
    )
    .unwrap();
    for name in ["reviewer", "unused"] {
        let path = project.join(format!("plugins/beta/agents/{name}.md"));
        let body = fs::read_to_string(&path).unwrap().replacen(
            "targets:",
            "model: unread-model\nmodel_reasoning_effort: high\ntargets:",
            1,
        );
        assert!(
            body.contains("model: unread-model\nmodel_reasoning_effort: high"),
            "{body}"
        );
        fs::write(path, body).unwrap();
    }

    let output = run(project, &["lint", "--plugin", "alpha"]);
    let diagnostics = stderr(&output);
    assert_eq!(output.status.code(), Some(1), "{diagnostics}");
    for (rule, message) in [
        ("WLC003", "authored `model` field"),
        ("WLC005", "unknown field `model_reasoning_effort`"),
    ] {
        assert!(
            diagnostics
                .lines()
                .any(|line| line.starts_with(&format!("error[{rule} "))
                    && line.contains("[beta]")
                    && line.contains(message)
                    && line.contains("beneficiary `alpha`")
                    && line.contains("plugins/beta/agents/reviewer.md")),
            "{diagnostics}"
        );
    }
    assert!(
        !diagnostics.contains("plugins/beta/agents/unused.md"),
        "{diagnostics}"
    );
    assert!(
        !diagnostics.contains("targets.codex.model"),
        "{diagnostics}"
    );
    assert!(
        !diagnostics.contains("targets.codex.model_reasoning_effort"),
        "{diagnostics}"
    );

    assert_tokens_ignores_reached_field_lint(project);
}

fn assert_tokens_ignores_reached_field_lint(project: &Path) {
    let tokens = run(
        project,
        &["tokens", "--target", "codex", "--plugin", "alpha"],
    );
    let report = stderr(&tokens);
    assert_eq!(tokens.status.code(), Some(0), "{report}");
    assert!(
        !report.contains("WLC003") && !report.contains("WLC005"),
        "{report}"
    );
    assert!(String::from_utf8_lossy(&tokens.stdout).contains("  [beta] reviewer (subagent):"));
}

#[test]
fn host_excluded_role_leaves_ordinary_tokens_query_unchanged() {
    let scratch = tempfile::tempdir().unwrap();
    let project = scratch.path();
    copy_tree(&fixture("orphan"), project);
    fs::remove_dir_all(project.join("plugins/orphan/agents")).unwrap();
    fs::create_dir(project.join("plugins/orphan/skills")).unwrap();
    fs::write(
        project.join("plugins/orphan/skills/entry.md"),
        "---\nname: entry\ndescription: Entry skill.\n---\nEntry prompt.\n",
    )
    .unwrap();
    let manifest = project.join("weaft.yaml");
    let yaml = fs::read_to_string(&manifest).unwrap();
    fs::write(
        &manifest,
        yaml.split_inclusive('\n')
            .filter(|line| !line.starts_with("marketplace:"))
            .collect::<String>(),
    )
    .unwrap();
    let args = ["tokens", "--target", "codex"];
    let control = run(project, &args);
    assert!(control.status.success(), "{}", stderr(&control));
    assert!(String::from_utf8_lossy(&control.stdout).contains("[orphan] entry:"));

    fs::create_dir(project.join("plugins/orphan/agents")).unwrap();
    fs::write(
        project.join("plugins/orphan/agents/excluded.md"),
        "---\nname: excluded\ndescription: Claude-only role.\ntargets: {supported: [claude-code]}\n---\nExcluded prompt.\n",
    )
    .unwrap();
    let actual = run(project, &args);
    assert_eq!(actual.stdout, control.stdout);
    assert_eq!(
        actual.status.code(),
        control.status.code(),
        "{}",
        stderr(&actual)
    );
    assert_eq!(actual.stderr, control.stderr);
}

fn prepare_token_role_errors(project: &Path) {
    copy_tree(&fixture("inventory"), project);
    let local = project.join("plugins/alpha/agents/local.md");
    let body = fs::read_to_string(&local).unwrap().replace(
        "description: Test local prompt.\n",
        "description: Test local prompt.\ntargets: {codex: {model: ' own pin '}}\n",
    );
    fs::write(local, body).unwrap();
    let reviewer = project.join(INVALID_ROLE_SOURCE);
    let body = fs::read_to_string(&reviewer)
        .unwrap()
        .replace("model: default-model", "model: ' reached pin '")
        .replace(
            "deep: {model: selected-model, model_reasoning_effort: high}",
            "deep: {model_reasoning_effort: high}",
        );
    fs::write(reviewer, body).unwrap();
    let unused = project.join("plugins/unused");
    fs::create_dir_all(unused.join("agents")).unwrap();
    fs::write(
        unused.join("agents/orphan.md"),
        "---\nname: orphan\ndescription: Unused role.\n---\nUnused role.\n",
    )
    .unwrap();
    fs::write(
        unused.join("plugin.yaml"),
        "parameters: {flag: {type: bool, default: false}}\n",
    )
    .unwrap();
    // Delta remains an independent beneficiary if Alpha's reach fails.
    fs::write(
        project.join("plugins/delta/skills/other/SKILL.md"),
        "---\nname: other\ndescription: Independent skill.\n---\nIndependent skill.\n",
    )
    .unwrap();
    fs::create_dir(project.join("plugins/delta/agents")).unwrap();
    fs::write(
        project.join("plugins/delta/agents/independent.md"),
        "---\nname: independent\ndescription: Independent role.\n---\nIndependent role.\n",
    )
    .unwrap();
}

fn assert_token_pin_advisories(diagnostics: &str) {
    for (plugin, value, path, beneficiary) in [
        ("[alpha]", "own pin", "plugins/alpha/agents/local.md", None),
        (
            "[beta]",
            "reached pin",
            INVALID_ROLE_SOURCE,
            Some("beneficiary `alpha`"),
        ),
    ] {
        assert_eq!(
            diagnostics
                .lines()
                .filter(|line| line.contains("WLC017")
                    && line.contains(plugin)
                    && line.contains(value)
                    && line.contains(path)
                    && beneficiary
                        .map_or_else(|| !line.contains("beneficiary"), |name| line.contains(name)))
                .count(),
            1,
            "{diagnostics}"
        );
    }
}

#[test]
fn tokens_reports_own_and_reached_pin_advisories() {
    let scratch = tempfile::tempdir().unwrap();
    prepare_token_role_errors(scratch.path());
    let control = run(scratch.path(), &["tokens"]);
    assert!(control.status.success(), "{}", stderr(&control));
    assert_token_pin_advisories(&stderr(&control));
}

#[test]
fn tokens_keeps_role_rows_and_diagnostics_from_independent_units() {
    let scratch = tempfile::tempdir().unwrap();
    let project = scratch.path();
    prepare_token_role_errors(project);
    let control = run(project, &["tokens"]);
    assert!(control.status.success(), "{}", stderr(&control));
    let control_rows = String::from_utf8_lossy(&control.stdout);
    assert!(
        control_rows.contains("[gamma] leaf (subagent):"),
        "{control_rows}"
    );
    let independent_row = control_rows
        .lines()
        .find(|line| line.contains("[delta] independent (subagent):"))
        .expect("independent role row");

    let one = run(project, &["tokens", "--param", "flag=bad"]);
    let both = run(
        project,
        &["tokens", "--param", "flag=bad", "--param", "deep=notabool"],
    );
    for output in [&one, &both] {
        let diagnostics = stderr(output);
        let rows = String::from_utf8_lossy(&output.stdout);
        assert_eq!(
            rows.lines().filter(|line| *line == independent_row).count(),
            1,
            "{rows}"
        );
        assert!(rows.contains("[delta] other:"), "{rows}");
        assert!(!rows.contains("[unused] orphan (subagent):"), "{rows}");
        assert!(!diagnostics.contains("WLP007"), "{diagnostics}");
        assert_token_pin_advisories(&diagnostics);

        assert_eq!(output.status.code(), Some(1), "{diagnostics}");
        assert_eq!(
            diagnostics
                .split("weaft::param::type_mismatch")
                .skip(1)
                .filter(|report| report.contains("parameter `flag` expects a bool"))
                .count(),
            1,
            "{diagnostics}"
        );
    }
    assert_eq!(one.stdout, control.stdout);
    let both_rows = String::from_utf8_lossy(&both.stdout);
    assert!(
        !both_rows.contains("[beta] reviewer (subagent):"),
        "{both_rows}"
    );
    assert!(
        !both_rows.contains("[gamma] leaf (subagent):"),
        "{both_rows}"
    );
    assert_dependency_parameter_error(&stderr(&both));
}

fn assert_dependency_parameter_error(diagnostics: &str) {
    let code = "weaft::param::type_mismatch";
    let deep_error = "parameter `deep` expects a bool value, got `notabool`";
    assert_eq!(diagnostics.matches(code).count(), 2, "{diagnostics}");
    assert_eq!(diagnostics.matches(deep_error).count(), 1, "{diagnostics}");
    assert_eq!(
        diagnostics
            .split(code)
            .skip(1)
            .filter(|report| report.contains(deep_error))
            .count(),
        1,
        "{diagnostics}"
    );
}

const INVALID_COMPANION_SOURCE: &str = "plugins/beta/agents/companion.md";

fn prepare_companion_override_failure(project: &Path) {
    let path = project.join(INVALID_COMPANION_SOURCE);
    let body = fs::read_to_string(&path).unwrap().replace(
        "description: Test companion prompt.\n",
        "description: Test companion prompt.\ntargets: {codex: {when: {ghost: {model: unreachable}}}}\n",
    );
    fs::write(path, body).unwrap();
    fs::write(
        project.join("plugins/alpha/skills/survivor.md"),
        "---\nname: survivor\ndescription: Independent skill.\n---\nIndependent skill.\n",
    )
    .unwrap();
    fs::write(
        project.join("plugins/beta/agents/local.md"),
        "---\nname: local\ndescription: Conflicting dependency role.\n---\nConflicting role.\n",
    )
    .unwrap();
    fs::write(
        project.join("plugins/alpha/skills/entry/references/collision.md"),
        "{{ dispatch('beta:local') }}\n",
    )
    .unwrap();
    let references = project.join("plugins/alpha/skills/entry/references");
    fs::copy(references.join("step.md"), references.join("repeat.md")).unwrap();
}

#[test]
fn failed_skill_keeps_diagnostic_only_companion_override_finding() {
    let scratch = tempfile::tempdir().unwrap();
    let project = scratch.path().join("project");
    copy_tree(&fixture("inventory"), &project);
    let out = scratch.path().join("out");
    let build = ["build", "--plugin", "alpha", "--out", out.to_str().unwrap()];
    let seed = run(&project, &build);
    assert!(seed.status.success(), "{}", stderr(&seed));
    let before = tree_bytes(&out);

    prepare_companion_override_failure(&project);
    let lint = ["lint", "--plugin", "alpha"];
    let control = run(&project, &lint);
    assert_eq!(control.status.code(), Some(1), "{}", stderr(&control));

    assert!(stderr(&control).contains("WLP015"), "{}", stderr(&control));

    let skill = project.join("plugins/alpha/skills/entry/SKILL.md");
    let body = fs::read_to_string(&skill).unwrap();
    fs::write(
        skill,
        format!("{body}\n{{{{ missing_main_skill_value }}}}\n"),
    )
    .unwrap();
    let actual = run(&project, &lint);
    assert_eq!(actual.status.code(), Some(1), "{}", stderr(&actual));
    assert!(
        stderr(&actual).contains("missing_main_skill_value"),
        "{}",
        stderr(&actual)
    );
    assert!(!stderr(&actual).contains("WLP015"), "{}", stderr(&actual));
    for output in [&control, &actual] {
        let diagnostics = stderr(output);
        assert_eq!(
            diagnostics
                .lines()
                .filter(|line| line.starts_with("error[WLC016 ")
                    && line.contains("[beta]")
                    && line.contains("targets.codex.when.ghost")
                    && line.contains("beneficiary `alpha`")
                    && line.contains(INVALID_COMPANION_SOURCE))
                .count(),
            1,
            "{diagnostics}"
        );
    }
    let rejected = run(&project, &build);
    assert_eq!(rejected.status.code(), Some(1), "{}", stderr(&rejected));
    assert_eq!(tree_bytes(&out), before);
}

#[test]
fn filtered_lint_keeps_authored_fields_when_reached_role_fails() {
    let scratch = tempfile::tempdir().unwrap();
    let project = scratch.path();
    copy_tree(&fixture("inventory"), project);
    let manifest = project.join("weaft.yaml");
    let yaml = fs::read_to_string(&manifest).unwrap();
    fs::write(
        manifest,
        format!("{yaml}lint:\n  rules: {{WLC003: error, WLC005: error}}\n"),
    )
    .unwrap();
    let role = project.join(INVALID_ROLE_SOURCE);
    let authored = fs::read_to_string(&role).unwrap().replace(
        "targets:\n",
        "model: unread-model\nmodel_reasoning_effort: high\ntargets:\n",
    );
    fs::write(
        project.join("plugins/beta/agents/unused.md"),
        authored.replace("name: reviewer", "name: unused"),
    )
    .unwrap();
    for (body, failure) in [
        (
            authored.replace(
                "    when:\n",
                "    when:\n      ghost: {model: unreachable}\n",
            ),
            "targets.codex.when.ghost",
        ),
        (
            format!("{authored}\n{{{{ missing_role_value }}}}\n"),
            "missing_role_value",
        ),
    ] {
        fs::write(&role, body).unwrap();
        let output = run(project, &["lint", "--plugin", "alpha"]);
        let diagnostics = stderr(&output);
        assert_eq!(output.status.code(), Some(1), "{failure}: {diagnostics}");
        assert!(diagnostics.contains(failure), "{failure}: {diagnostics}");
        assert_reached_authored_fields(&diagnostics, failure);
        assert!(
            !diagnostics.contains("plugins/beta/agents/unused.md"),
            "{failure}: {diagnostics}"
        );
    }
}

fn assert_reached_authored_fields(diagnostics: &str, failure: &str) {
    for (rule, message) in [
        ("WLC003", "authored `model` field"),
        ("WLC005", "unknown field `model_reasoning_effort`"),
    ] {
        assert_eq!(
            diagnostics
                .lines()
                .filter(|line| line.starts_with(&format!("error[{rule} "))
                    && line.contains("[beta]")
                    && line.contains(message)
                    && line.contains("beneficiary `alpha`")
                    && line.contains(INVALID_ROLE_SOURCE)
                    && line.contains("reviewer → codex,"))
                .count(),
            1,
            "{failure}: {diagnostics}"
        );
    }
}

#[test]
fn filtered_lint_keeps_inactive_reached_override_host() {
    let scratch = tempfile::tempdir().unwrap();
    let project = scratch.path();
    copy_tree(&fixture("inventory"), project);
    let role = project.join(INVALID_ROLE_SOURCE);
    let body = fs::read_to_string(&role).unwrap().replace(
        "targets:\n",
        "targets:\n  claude-code: {mystery_knob: true}\n",
    );
    fs::write(role, body).unwrap();
    let output = run(project, &["lint", "--plugin", "alpha"]);
    let diagnostics = stderr(&output);
    assert_eq!(
        diagnostics
            .lines()
            .filter(|line| line.contains("WLC005")
                && line.contains("[beta]")
                && line.contains("targets.claude-code.mystery_knob")
                && line.contains("beneficiary `alpha`")
                && line.contains(INVALID_ROLE_SOURCE)
                && line.contains("reviewer → claude-code,"))
            .count(),
        1,
        "{diagnostics}"
    );
}

#[test]
fn tokens_keeps_independent_role_row_after_reached_override_rejection() {
    let scratch = tempfile::tempdir().unwrap();
    let project = scratch.path();
    prepare_token_role_errors(project);
    let query = [
        "tokens", "--target", "codex", "--plugin", "alpha", "--plugin", "delta",
    ];
    let control = run(project, &query);
    assert!(control.status.success(), "{}", stderr(&control));
    let rows = String::from_utf8_lossy(&control.stdout);
    let independent: Vec<_> = rows
        .lines()
        .filter(|line| line.contains("[delta]"))
        .collect();
    assert_eq!(independent.len(), 2, "{rows}");
    assert!(
        independent
            .iter()
            .any(|line| line.contains("independent (subagent):")),
        "{rows}"
    );
    assert!(rows.contains("[beta] reviewer (subagent):"), "{rows}");

    let role = project.join(INVALID_ROLE_SOURCE);
    let body = fs::read_to_string(&role).unwrap().replace(
        "    when:\n",
        "    when:\n      ghost: {model: unreachable}\n",
    );
    fs::write(role, body).unwrap();
    let output = run(project, &query);
    let diagnostics = stderr(&output);
    let rows = String::from_utf8_lossy(&output.stdout);
    assert_eq!(output.status.code(), Some(1), "{diagnostics}");
    assert_eq!(
        diagnostics
            .lines()
            .filter(|line| line.starts_with("error[WLC016 ")
                && line.contains("targets.codex.when.ghost")
                && line.contains(INVALID_ROLE_SOURCE)
                && line.contains("beneficiary `alpha`"))
            .count(),
        1,
        "{diagnostics}"
    );
    assert_eq!(
        rows.lines()
            .filter(|line| line.contains("[delta]"))
            .collect::<Vec<_>>(),
        independent,
        "{rows}"
    );
    assert!(!rows.contains("[beta] reviewer (subagent):"), "{rows}");
}

#[test]
fn unreachable_role_leaves_filtered_ordinary_tokens_unchanged() {
    let scratch = tempfile::tempdir().unwrap();
    let project = scratch.path();
    let skill = project.join("plugins/alpha/skills/entry");
    let beta = project.join("plugins/beta");
    fs::create_dir_all(skill.join("references")).unwrap();
    fs::create_dir_all(beta.join("agents")).unwrap();
    fs::write(
        project.join("weaft.yaml"),
        "name: token-probe\nversion: 0.1.0\nplugins_dir: plugins\ntargets: {supported: [codex]}\n",
    )
    .unwrap();
    fs::write(
        project.join("plugins/alpha/plugin.yaml"),
        "description: Alpha package.\nversion: 1.0.0\nauthor: {name: Test}\n",
    )
    .unwrap();
    fs::write(beta.join("plugin.yaml"), "description: Beta source.\n").unwrap();
    fs::write(
        skill.join("SKILL.md"),
        "---\nname: entry\ndescription: Entry skill.\n---\nEntry body.\n",
    )
    .unwrap();
    fs::write(
        skill.join("references/step.md"),
        "{{ absent_companion_value }}\n",
    )
    .unwrap();

    let query = ["tokens", "--target", "codex", "--plugin", "alpha"];
    let control = run(project, &query);
    assert!(control.status.success(), "{}", stderr(&control));
    assert!(String::from_utf8_lossy(&control.stdout).contains("[alpha] entry:"));
    fs::write(beta.join("agents/unused.md"),
        "---\nname: unused\ndescription: Unused role.\ntargets: {supported: [codex]}\n---\nUnused role.\n",
    ).unwrap();

    assert_same_token_query(&run(project, &query), &control);

    let metadata = project.join("plugins/alpha/plugin.yaml");
    let yaml = fs::read_to_string(&metadata).unwrap();
    fs::write(metadata, format!("{yaml}dependencies: [beta]\n")).unwrap();
    assert_same_token_query(&run(project, &query), &control);
}

fn assert_same_token_query(output: &Output, control: &Output) {
    assert_eq!(output.stdout, control.stdout);
    assert_eq!(
        output.status.code(),
        control.status.code(),
        "{}",
        stderr(output)
    );
    assert_eq!(output.stderr, control.stderr);
}

#[test]
fn filtered_lint_keeps_reached_scoped_main_agent_finding() {
    let scratch = tempfile::tempdir().unwrap();
    let project = scratch.path();
    copy_tree(&fixture("inventory"), project);
    let manifest = project.join("weaft.yaml");
    let yaml = fs::read_to_string(&manifest).unwrap();
    fs::write(
        manifest,
        format!("{yaml}lint: {{rules: {{WLC003: error}}}}\n"),
    )
    .unwrap();
    let role = project.join(INVALID_ROLE_SOURCE);
    let authored = fs::read_to_string(&role)
        .unwrap()
        .replace("targets:\n", "main_agent: true\ntargets:\n");
    fs::write(
        project.join("plugins/beta/agents/unused.md"),
        authored.replace("name: reviewer", "name: unused"),
    )
    .unwrap();
    for (body, failure) in [
        (authored.clone(), None),
        (
            format!("{authored}\n{{{{ missing_role_body }}}}\n"),
            Some("missing_role_body"),
        ),
        (
            authored.replace("    when:\n", "    when:\n      ghost: {model: invalid}\n"),
            Some("targets.codex.when.ghost"),
        ),
    ] {
        fs::write(&role, body).unwrap();
        let output = run(project, &["lint", "--plugin", "alpha"]);
        let diagnostics = stderr(&output);
        assert_eq!(output.status.code(), Some(1), "{diagnostics}");
        if let Some(failure) = failure {
            assert!(diagnostics.contains(failure), "{diagnostics}");
        } else {
            assert!(!diagnostics.contains("WLT001"), "{diagnostics}");
            assert!(!diagnostics.contains("WLC016"), "{diagnostics}");
        }
        assert_eq!(
            diagnostics
                .lines()
                .filter(|line| line.starts_with("error[WLC003 ")
                    && line.contains("[beta]")
                    && line.contains("authored `main_agent`")
                    && line.contains("beneficiary `alpha`")
                    && line.contains("reviewer → antigravity,")
                    && line.contains(INVALID_ROLE_SOURCE))
                .count(),
            1,
            "{failure:?}: {diagnostics}"
        );
        assert!(
            !diagnostics.contains("plugins/beta/agents/unused.md"),
            "{diagnostics}"
        );
    }
}

#[test]
fn tokens_rejects_selected_root_variant_without_emitted_roles() {
    let scratch = tempfile::tempdir().unwrap();
    let project = scratch.path();
    copy_tree(&fixture("orphan"), project);
    fs::write(project.join("plugins/orphan/plugin.yaml"), "license: MIT\n").unwrap();
    let manifest = project.join("weaft.yaml");
    let yaml = fs::read_to_string(&manifest).unwrap();
    fs::write(
        manifest,
        yaml.split_inclusive('\n')
            .filter(|line| !line.starts_with("marketplace:"))
            .collect::<String>(),
    )
    .unwrap();
    let orphan = run(project, &["tokens", "--target", "codex"]);
    assert!(orphan.status.success(), "{}", stderr(&orphan));
    assert!(!String::from_utf8_lossy(&orphan.stdout).contains("(subagent)"));
    assert_no_package_validation(&stderr(&orphan));

    let skills = project.join("plugins/selected/skills");
    fs::create_dir_all(&skills).unwrap();
    fs::write(
        project.join("plugins/selected/plugin.yaml"),
        "description: Selected package.\nversion: 1.0.0\nauthor: {name: Test}\n",
    )
    .unwrap();
    fs::write(
        skills.join("entry.md"),
        "---\nname: entry\ndescription: Entry skill.\n---\nEntry body.\n",
    )
    .unwrap();
    let query = [
        "tokens", "--target", "codex", "--plugin", "selected", "--plugin", "orphan",
    ];
    let control = run(project, &query);
    assert!(control.status.success(), "{}", stderr(&control));
    let rows = String::from_utf8_lossy(&control.stdout);
    assert!(rows.contains("[selected] entry:"), "{rows}");
    assert!(!rows.contains("(subagent)"), "{rows}");

    let malformed = "plugins/selected/scripts/demo##unknown.sh";
    fs::create_dir_all(project.join("plugins/selected/scripts")).unwrap();
    fs::write(project.join(malformed), "inert fixture\n").unwrap();
    let output = run(project, &query);
    let diagnostics = stderr(&output);
    assert_eq!(output.stdout, control.stdout);
    assert_eq!(output.status.code(), Some(1), "{diagnostics}");
    assert!(
        diagnostics
            .lines()
            .any(|line| line.starts_with("error[WLP019 ")
                && line.contains("[selected]")
                && line.contains("`codex`")
                && line.contains(malformed)),
        "{diagnostics}"
    );
    assert_no_package_validation(&diagnostics);
}

fn assert_no_package_validation(diagnostics: &str) {
    for rule in ["WLP005", "WLP007"] {
        assert!(!diagnostics.contains(rule), "{diagnostics}");
    }
}

fn reached_pin_advisories(diagnostics: &str) -> Vec<&str> {
    diagnostics
        .lines()
        .filter(|line| {
            line.contains("WLC017")
                && line.contains("[beta]")
                && line.contains("reached pin")
                && line.contains(INVALID_ROLE_SOURCE)
                && line.contains("beneficiary `alpha`")
        })
        .collect()
}

#[test]
fn tokens_keeps_reached_pin_when_companion_name_blocks_publication_render() {
    let scratch = tempfile::tempdir().unwrap();
    let project = scratch.path();
    copy_tree(&fixture("inventory"), project);
    let role = project.join(INVALID_ROLE_SOURCE);
    let authored = fs::read_to_string(&role)
        .unwrap()
        .replace("model: default-model", "model: ' reached pin '");
    fs::write(role, authored).unwrap();
    let query = ["tokens", "--target", "codex", "--plugin", "alpha"];
    let control = run(project, &query);
    let diagnostics = stderr(&control);
    assert!(control.status.success(), "{diagnostics}");
    assert_eq!(
        reached_pin_advisories(&diagnostics).len(),
        1,
        "{diagnostics}"
    );
    let rows = String::from_utf8_lossy(&control.stdout);
    let entry = rows
        .lines()
        .find(|line| line.contains("[alpha] entry:"))
        .expect("entry row");
    assert!(rows.contains("[beta] reviewer (subagent):"), "{rows}");

    let scripts = project.join("plugins/alpha/skills/entry/scripts");
    fs::create_dir_all(&scripts).unwrap();
    fs::write(scripts.join("demo##unknown.sh"), "inert fixture\n").unwrap();
    let output = run(project, &query);
    let diagnostics = stderr(&output);
    let rows = String::from_utf8_lossy(&output.stdout);
    assert_eq!(
        reached_pin_advisories(&diagnostics).len(),
        1,
        "{diagnostics}"
    );
    assert!(rows.lines().any(|line| line == entry), "{rows}");
    assert!(!rows.contains("(subagent)"), "{rows}");
    assert_eq!(output.status.code(), Some(1), "{diagnostics}");
    assert!(
        diagnostics
            .lines()
            .any(|line| line.starts_with("error[WLP019 ")
                && line.contains("[alpha]")
                && line.contains("scripts/demo##unknown.sh")),
        "{diagnostics}"
    );
}

const TOKEN_QUERY: [&str; 5] = ["tokens", "--target", "codex", "--plugin", "alpha"];
const TOKEN_PREVIEW: [&str; 5] = ["preview", "--target", "codex", "--plugin", "alpha"];
const ENTRY: &str = "plugins/alpha/skills/entry/SKILL.md";
const STEP: &str = "plugins/alpha/skills/entry/references/step.md";
const PROCEDURE: &str = "plugins/alpha/shared/procedure.md";
const ENTRY_BODY: &str = "---\nname: entry\ndescription: Entry skill.\n---\nEntry body.\n";
const ROLE_CALL: &str = "{{ dispatch('beta:reviewer') }}\n";
const ENTRY_ROW: &str = "[alpha] entry";
const REVIEWER_ROW: &str = "[beta] reviewer (subagent)";
const OTHER_ROW: &str = "[delta] other";
const INDEPENDENT_ROW: &str = "[delta] independent (subagent)";

fn write_token_fixture(project: &Path, path: &str, body: impl AsRef<[u8]>) {
    let path = project.join(path);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, body).unwrap();
}

fn token_probe() -> tempfile::TempDir {
    let project = tempfile::tempdir().unwrap();
    for (path, body) in [
        (
            "weaft.yaml",
            "name: token-probe\nversion: 0.1.0\nplugins_dir: plugins\ntargets: {supported: [codex]}\n",
        ),
        (
            "plugins/alpha/plugin.yaml",
            "description: Alpha package.\nversion: 1.0.0\nauthor: {name: Test}\ndependencies: [beta, gamma]\n",
        ),
        ("plugins/beta/plugin.yaml", "description: Beta source.\n"),
        ("plugins/gamma/plugin.yaml", "description: Gamma source.\n"),
        (ENTRY, ENTRY_BODY),
    ] {
        write_token_fixture(project.path(), path, body);
    }
    project
}

fn token_probe_role(project: &Path, owner: &str, fields: &str) {
    write_token_fixture(
        project,
        &format!("plugins/{owner}/agents/reviewer.md"),
        format!("---\nname: reviewer\ndescription: Test role.\n{fields}---\nRole body.\n"),
    );
}

fn assert_token_rows(output: &Output, expected: &[&str]) {
    let report = std::str::from_utf8(&output.stdout).unwrap();
    assert!(report.starts_with("OpenAI Codex (codex):\n"), "{report}");
    let rows = token_row_labels(report);
    let mut expected = expected.to_vec();
    expected.sort_unstable();
    assert_eq!(rows, expected, "{report}\n{}", stderr(output));
}

fn token_row_labels(report: &str) -> Vec<&str> {
    let mut rows: Vec<_> = report
        .lines()
        .filter_map(|line| line.strip_prefix("  "))
        .map(|row| {
            let (label, value) = row.split_once(": ").expect("token count row");
            let value = value.split_whitespace().next().unwrap();
            let (count, budget) = value
                .split_once('/')
                .map_or((value, None), |(count, budget)| (count, Some(budget)));
            assert!(count.parse::<usize>().is_ok(), "{row}");
            assert!(
                budget.is_none_or(|budget| budget.parse::<usize>().is_ok()),
                "{row}"
            );
            label
        })
        .collect();
    rows.sort_unstable();
    rows
}

fn token_output_row<'a>(output: &'a Output, label: &str) -> &'a str {
    let report = std::str::from_utf8(&output.stdout).unwrap();
    let prefix = format!("  {label}: ");
    report
        .lines()
        .find(|line| line.starts_with(&prefix))
        .unwrap_or_else(|| panic!("missing {label}: {report}"))
}

fn assert_surviving_token_rows(affected: &Output, clean: &Output, rows: &[&str]) {
    for row in rows {
        assert_eq!(
            token_output_row(affected, row),
            token_output_row(clean, row)
        );
    }
}

fn assert_clean_tokens(output: &Output, rows: &[&str]) {
    assert_token_rows(output, rows);
    assert_eq!(output.status.code(), Some(0), "{}", stderr(output));
    assert!(output.stderr.is_empty(), "{}", stderr(output));
}

fn assert_token_diagnostic(diagnostics: &str, code: &str, parts: &[&str]) {
    let matches: Vec<_> = diagnostics
        .lines()
        .filter(|line| line.starts_with(code))
        .collect();
    assert_eq!(matches.len(), 1, "{code}: {diagnostics}");
    for part in parts {
        assert!(matches[0].contains(part), "missing {part:?}: {diagnostics}");
    }
}

fn assert_failed_variant_dispatch(caller: &str, variant: &str) {
    let scratch = token_probe();
    let project = scratch.path();
    token_probe_role(project, "beta", "");
    write_token_fixture(project, variant, "Inert variant.\n");
    write_token_fixture(project, caller, ROLE_CALL);
    assert_clean_tokens(&run(project, &TOKEN_QUERY), &[ENTRY_ROW, REVIEWER_ROW]);

    write_token_fixture(
        project,
        caller,
        format!("{ROLE_CALL}{{% set file = 'scripts/demo##codex.sh' %}}{{% include file %}}\n"),
    );
    let preview = run(project, &TOKEN_PREVIEW);
    let query = run(project, &TOKEN_QUERY);
    assert_token_rows(&query, &[ENTRY_ROW]);
    for output in [&preview, &query] {
        let diagnostics = stderr(output);
        assert_token_diagnostic(
            &diagnostics,
            "error[WLP019 ",
            &["[alpha]", "codex", caller, variant, "raw variant templates"],
        );
        assert_eq!(output.status.code(), Some(1), "{diagnostics}");
    }
}

#[test]
fn tokens_keeps_variant_error_after_companion_dispatch() {
    assert_failed_variant_dispatch(STEP, "plugins/alpha/skills/entry/scripts/demo##codex.sh");
}

#[test]
fn tokens_keeps_variant_error_after_root_markdown_dispatch() {
    assert_failed_variant_dispatch(PROCEDURE, "plugins/alpha/scripts/demo##codex.sh");
}

fn assert_unused_role_leaves_discovery_out_of_tokens(companion: &Path, role_fields: &str) {
    let scratch = token_probe();
    let project = scratch.path();
    let path = project
        .join("plugins/alpha/skills/entry/references")
        .join(companion);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    if let Err(error) = fs::write(&path, "Inert companion.\n") {
        // APFS can reject invalid UTF-8 names before the CLI sees them.
        if cfg!(target_os = "macos")
            && companion.to_str().is_none()
            && error.raw_os_error() == Some(92)
        {
            return;
        }
        panic!(
            "could not create companion fixture {}: {error}",
            path.display()
        );
    }
    let no_role = run(project, &TOKEN_QUERY);
    assert_clean_tokens(&no_role, &[ENTRY_ROW]);

    token_probe_role(project, "beta", role_fields);
    assert_same_token_query(&run(project, &TOKEN_QUERY), &no_role);
}

#[test]
fn tokens_ignores_nested_skill_discovery_with_an_eligible_unused_role() {
    assert_unused_role_leaves_discovery_out_of_tokens(Path::new("SKILL.md"), "");
}

#[test]
fn tokens_ignores_nested_skill_discovery_with_a_host_excluded_role() {
    assert_unused_role_leaves_discovery_out_of_tokens(
        Path::new("SKILL.md"),
        "targets: {supported: [claude-code]}\n",
    );
}

#[cfg(unix)]
fn non_utf8_companion() -> &'static Path {
    use std::ffi::OsStr;
    use std::os::unix::ffi::OsStrExt;

    Path::new(OsStr::from_bytes(b"ordinary-\xff.md"))
}

#[cfg(unix)]
#[test]
fn tokens_ignores_non_utf8_companion_discovery_with_an_eligible_unused_role() {
    assert_unused_role_leaves_discovery_out_of_tokens(non_utf8_companion(), "");
}

#[cfg(unix)]
#[test]
fn tokens_ignores_non_utf8_companion_discovery_with_a_host_excluded_role() {
    assert_unused_role_leaves_discovery_out_of_tokens(
        non_utf8_companion(),
        "targets: {supported: [claude-code]}\n",
    );
}

fn write_independent_beneficiary(project: &Path, parameters: &str) {
    write_token_fixture(
        project,
        "plugins/delta/plugin.yaml",
        format!(
            "description: Independent package.\nversion: 1.0.0\nauthor: {{name: Test}}\n{parameters}"
        ),
    );
    write_token_fixture(
        project,
        "plugins/delta/skills/other.md",
        "---\nname: other\ndescription: Independent skill.\n---\nIndependent body.\n",
    );
}

#[test]
fn tokens_keeps_an_independent_beneficiary_when_a_companion_role_is_invalid() {
    let scratch = token_probe();
    let project = scratch.path();
    write_independent_beneficiary(project, "");
    write_token_fixture(
        project,
        "plugins/delta/agents/independent.md",
        "---\nname: independent\ndescription: Independent role.\n---\nIndependent role.\n",
    );
    write_token_fixture(project, STEP, ROLE_CALL);
    token_probe_role(project, "beta", "");
    let query = [&TOKEN_QUERY[..], &["--plugin", "delta"]].concat();
    assert_clean_tokens(
        &run(project, &query),
        &[ENTRY_ROW, OTHER_ROW, REVIEWER_ROW, INDEPENDENT_ROW],
    );

    token_probe_role(
        project,
        "beta",
        "targets: {codex: {when: {ghost: {model: invalid}}}}\n",
    );
    let output = run(project, &query);
    let diagnostics = stderr(&output);
    assert_token_rows(&output, &[ENTRY_ROW, OTHER_ROW, INDEPENDENT_ROW]);
    assert_eq!(output.status.code(), Some(1), "{diagnostics}");
    assert_token_diagnostic(
        &diagnostics,
        "error[WLC016 ",
        &[
            "[beta]",
            "targets.codex.when.ghost",
            "beneficiary `alpha`",
            INVALID_ROLE_SOURCE,
        ],
    );
}

fn assert_lookup_failure(project: &Path, caller: &str, request: &str, lookup: &str) {
    write_token_fixture(
        project,
        caller,
        format!("{{{{ dispatch('{request}') }}}}\n"),
    );
    let output = run(project, &TOKEN_QUERY);
    let diagnostics = stderr(&output);
    assert_token_rows(&output, &[ENTRY_ROW]);
    assert_eq!(
        diagnostics.matches(lookup).count(),
        1,
        "{caller}: {diagnostics}"
    );
    let record = diagnostics
        .lines()
        .find(|line| line.contains(lookup))
        .unwrap();
    let message = record
        .strip_prefix("error[WLT001 render]: ")
        .unwrap_or_else(|| panic!("invalid lookup diagnostic: {record}"));
    for part in [caller, "codex dispatch from"] {
        assert!(message.contains(part), "missing {part:?}: {record}");
    }
    assert!(
        message.starts_with("[alpha] ") || message.contains("beneficiary `alpha`"),
        "missing beneficiary: {record}"
    );
    assert_eq!(output.status.code(), Some(1), "{diagnostics}");
}

#[test]
fn tokens_reports_missing_role_requested_by_a_companion_with_eligible_claims() {
    let scratch = token_probe();
    let project = scratch.path();
    token_probe_role(project, "beta", "");
    write_token_fixture(project, STEP, ROLE_CALL);
    assert_clean_tokens(&run(project, &TOKEN_QUERY), &[ENTRY_ROW, REVIEWER_ROW]);
    assert_lookup_failure(
        project,
        STEP,
        "beta:unknown-reviewer",
        "unknown role \"beta:unknown-reviewer\"",
    );
}

#[test]
fn tokens_reports_ambiguous_role_requested_by_a_companion() {
    let scratch = token_probe();
    let project = scratch.path();
    token_probe_role(project, "beta", "");
    token_probe_role(project, "gamma", "");
    write_token_fixture(project, STEP, ROLE_CALL);
    assert_clean_tokens(&run(project, &TOKEN_QUERY), &[ENTRY_ROW, REVIEWER_ROW]);
    assert_lookup_failure(
        project,
        STEP,
        "reviewer",
        "ambiguous role \"reviewer\": beta:reviewer, gamma:reviewer",
    );
}

#[test]
fn tokens_reports_host_excluded_role_requested_by_a_companion() {
    let scratch = token_probe();
    let project = scratch.path();
    token_probe_role(project, "gamma", "");
    token_probe_role(project, "beta", "");
    write_token_fixture(project, STEP, ROLE_CALL);
    assert_clean_tokens(&run(project, &TOKEN_QUERY), &[ENTRY_ROW, REVIEWER_ROW]);
    token_probe_role(project, "beta", "targets: {supported: [claude-code]}\n");
    assert_lookup_failure(
        project,
        STEP,
        "beta:reviewer",
        "role \"beta:reviewer\" is excluded for codex",
    );
}

fn assert_zero_eligible_claims_lookup(caller: &str) {
    let scratch = token_probe();
    let project = scratch.path();
    token_probe_role(project, "beta", "");
    write_token_fixture(project, caller, ROLE_CALL);
    assert_clean_tokens(&run(project, &TOKEN_QUERY), &[ENTRY_ROW, REVIEWER_ROW]);
    fs::remove_file(project.join(INVALID_ROLE_SOURCE)).unwrap();
    assert_lookup_failure(
        project,
        caller,
        "beta:reviewer",
        "unknown role \"beta:reviewer\"",
    );
}

#[test]
fn tokens_reports_companion_lookup_with_zero_eligible_claims() {
    assert_zero_eligible_claims_lookup(STEP);
}

#[test]
fn tokens_reports_root_markdown_lookup_with_zero_eligible_claims() {
    assert_zero_eligible_claims_lookup(PROCEDURE);
}

#[test]
fn tokens_ignores_a_companion_template_error_without_dispatch() {
    let scratch = token_probe();
    let project = scratch.path();
    token_probe_role(project, "beta", "");
    let control = run(project, &TOKEN_QUERY);
    assert_clean_tokens(&control, &[ENTRY_ROW]);
    write_token_fixture(project, STEP, "{{ absent_companion_value }}\n");
    assert_same_token_query(&run(project, &TOKEN_QUERY), &control);
}

fn assert_malformed_companion_and_pin_with_parameter(flag: &str, expected_rows: &[&str]) {
    let scratch = token_probe();
    let project = scratch.path();
    write_independent_beneficiary(
        project,
        "parameters: {flag: {type: bool, default: false}}\n",
    );
    token_probe_role(
        project,
        "beta",
        "targets: {codex: {model: ' spaced pin '}}\n",
    );
    let skill = ENTRY_BODY.replace("Entry body.\n", ROLE_CALL);
    write_token_fixture(project, ENTRY, skill);
    let malformed = "plugins/alpha/skills/entry/scripts/demo##unknown.sh";
    write_token_fixture(project, malformed, "Inert fixture.\n");

    let query = [&TOKEN_QUERY[..], &["--plugin", "delta", "--param", flag]].concat();
    let output = run(project, &query);
    let diagnostics = stderr(&output);
    assert_token_rows(&output, expected_rows);
    assert_eq!(output.status.code(), Some(1), "{diagnostics}");
    assert_eq!(
        diagnostics.matches("weaft::param::type_mismatch").count(),
        usize::from(flag == "flag=bad"),
        "{diagnostics}"
    );
    if flag == "flag=bad" {
        assert_eq!(
            diagnostics
                .matches("parameter `flag` expects a bool value, got `bad`")
                .count(),
            1,
            "{diagnostics}"
        );
    }
    assert_token_diagnostic(
        &diagnostics,
        "warning[WLC017 ",
        &[
            "[beta]",
            "targets.codex.model",
            "spaced pin",
            "beneficiary `alpha`",
            INVALID_ROLE_SOURCE,
        ],
    );
    assert_token_diagnostic(
        &diagnostics,
        "error[WLP019 ",
        &["[alpha]", "`codex`", malformed, "unknown variant host"],
    );
}

#[test]
fn tokens_keeps_companion_and_pin_diagnostics_with_valid_later_parameter() {
    assert_malformed_companion_and_pin_with_parameter("flag=false", &[ENTRY_ROW, OTHER_ROW]);
}

#[test]
fn tokens_keeps_companion_and_pin_diagnostics_with_rejected_later_parameter() {
    assert_malformed_companion_and_pin_with_parameter("flag=bad", &[ENTRY_ROW]);
}

#[test]
fn tokens_keeps_an_independent_role_when_a_sibling_skill_has_a_discovery_failure() {
    let scratch = token_probe();
    let project = scratch.path();
    token_probe_role(project, "beta", "");
    write_token_fixture(
        project,
        "plugins/alpha/skills/followup/SKILL.md",
        format!(
            "---\nname: followup\ndescription: Independently dispatches a role.\n---\n{ROLE_CALL}"
        ),
    );
    let nested = "plugins/alpha/skills/entry/references/SKILL.md";
    let note = "plugins/alpha/skills/entry/references/note.md";
    write_token_fixture(project, note, "Inert companion.\n");
    let control = run(project, &TOKEN_QUERY);
    assert_clean_tokens(&control, &[ENTRY_ROW, "[alpha] followup", REVIEWER_ROW]);

    fs::rename(project.join(note), project.join(nested)).unwrap();
    assert_same_token_query(&run(project, &TOKEN_QUERY), &control);
}

#[test]
fn tokens_omits_a_role_when_its_dispatching_companion_cannot_read_an_include() {
    let scratch = token_probe();
    let project = scratch.path();
    token_probe_role(project, "beta", "");
    let input = "plugins/alpha/skills/entry/references/required.j2";
    write_token_fixture(
        project,
        STEP,
        format!("{ROLE_CALL}{{% include 'references/required.j2' %}}\n"),
    );
    write_token_fixture(project, input, "Readable include.\n");
    assert_clean_tokens(&run(project, &TOKEN_QUERY), &[ENTRY_ROW, REVIEWER_ROW]);

    write_token_fixture(project, input, [0xff]);
    let output = run(project, &TOKEN_QUERY);
    let diagnostics = stderr(&output);
    assert_token_rows(&output, &[ENTRY_ROW]);
    assert_token_diagnostic(
        &diagnostics,
        "error[WLT001 ",
        &["[alpha]", "codex", STEP, "could not read template"],
    );
    assert_eq!(output.status.code(), Some(1), "{diagnostics}");
}

const ALL_CODEX: [&str; 3] = ["tokens", "--target", "codex"];
const ALPHA_DELTA: [&str; 7] = [
    "tokens", "--target", "codex", "--plugin", "alpha", "--plugin", "delta",
];
const ALPHA_MANIFEST: &str = "plugins/alpha/plugin.yaml";
const ALPHA_METADATA: &str = "description: Alpha package.\nversion: 1.0.0\nauthor: {name: Test}\ndependencies: [beta, gamma]\n";
const MARKETPLACE: &str = "marketplace: {name: local-market, owner: {name: Test}}\n";
const DELTA_ENTRY: &str = "plugins/delta/skills/other.md";
const DELTA_BODY: &str = "---\nname: other\ndescription: Independent skill.\n---\n";
const LOCAL_ROW: &str = "[alpha] local (subagent)";
const FOLLOWUP_ROW: &str = "[alpha] followup";
const SECOND_ROLE_ROW: &str = "[beta] secondary (subagent)";
const SECOND_CALL: &str = "{{ dispatch('beta:secondary') }}\n";
const MISSING_CALL: &str = "{{ dispatch('beta:absent') }}\n";
const MISSING_ROLE: &str = "unknown role \"beta:absent\"";
const WLT001: &str = "error[WLT001 render]:";
const WLP019: &str = "error[WLP019 ";

#[cfg(unix)]
#[test]
fn tokens_accounting_final_checks_required_role_include_with_a_warm_cache() {
    use std::os::unix::fs::symlink;

    let scratch = token_probe();
    let project = scratch.path();
    fs::remove_file(project.join(ENTRY)).unwrap();
    let warm_skill = "plugins/alpha/skills/a-warm/SKILL.md";
    let partial_skill = "plugins/alpha/skills/z-probe/SKILL.md";
    let role = "plugins/alpha/agents/local.md";
    let included = "plugins/alpha/partials/body.txt";
    for (path, name) in [(warm_skill, "a-warm"), (partial_skill, "z-probe")] {
        write_token_fixture(
            project,
            path,
            format!(
                "---\nname: {name}\ndescription: Dispatches a local role.\n---\n{{{{ dispatch('alpha:local') }}}}\n"
            ),
        );
    }
    write_token_fixture(
        project,
        role,
        "---\nname: local\ndescription: Reads a required include.\n---\nRole body.\n{% include 'partials/body.txt' %}\n",
    );
    write_token_fixture(project, included, "Required text.\n");
    let warm_rows = ["[alpha] a-warm", "[alpha] z-probe", LOCAL_ROW];
    let clean = run(project, &TOKEN_QUERY);
    assert_clean_tokens(&clean, &warm_rows);

    write_token_fixture(
        project,
        "plugins/alpha/skills/z-probe/retired/SKILL.md",
        "Unused nested skill.\n",
    );
    symlink(
        "../../partials/body.txt",
        project.join("plugins/alpha/skills/z-probe/body##codex.txt"),
    )
    .unwrap();
    let warm = run(project, &TOKEN_QUERY);
    fs::remove_file(project.join(warm_skill)).unwrap();
    let cold = run(project, &TOKEN_QUERY);

    let finding = (
        WLP019,
        &[
            "[alpha]",
            "codex dispatch from z-probe",
            partial_skill,
            role,
            included,
            "raw variant templates",
        ][..],
    );
    failing_tokens(&warm, &warm_rows, &[finding]);
    failing_tokens(&cold, &["[alpha] z-probe"], &[finding]);
    assert_eq!(warm.stderr, cold.stderr);
    assert_surviving_token_rows(&warm, &clean, &warm_rows);
}

#[test]
fn tokens_accounting_final_ignores_unused_discovery_after_a_failed_entry_dispatch() {
    let scratch = token_probe();
    let project = scratch.path();
    independent_followup(project);
    simple_role(project, "beta", "reviewer");
    let entry = ENTRY_BODY.replace("Entry body.\n", ROLE_CALL);
    write_token_fixture(project, ENTRY, &entry);
    let clean = run(project, &TOKEN_QUERY);
    assert_clean_tokens(
        &clean,
        &[ENTRY_ROW, FOLLOWUP_ROW, REVIEWER_ROW, SECOND_ROLE_ROW],
    );

    write_token_fixture(project, ENTRY, format!("{entry}{{{{ missing_input }}}}\n"));
    let failed = run(project, &TOKEN_QUERY);
    let surviving = [FOLLOWUP_ROW, SECOND_ROLE_ROW];
    assert_token_rows(&failed, &surviving);
    assert_eq!(failed.status.code(), Some(1), "{}", stderr(&failed));
    let finding = ["[alpha]", "codex", ENTRY, "undefined value"];
    assert_token_diagnostic(&stderr(&failed), WLT001, &finding);
    assert_surviving_token_rows(&failed, &clean, &surviving);

    write_token_fixture(
        project,
        "plugins/alpha/skills/entry/retired/SKILL.md",
        "Unused nested skill.\n",
    );
    let incidental = run(project, &TOKEN_QUERY);
    assert_token_diagnostic(&stderr(&incidental), WLT001, &finding);
    assert_same_token_query(&incidental, &failed);
}

fn token_manifest(project: &Path, hosts: &str, index: &str) {
    write_token_fixture(
        project,
        "weaft.yaml",
        format!(
            "name: token-probe\nversion: 0.1.0\nplugins_dir: plugins\ntargets: {{supported: [{hosts}]}}\n{index}"
        ),
    );
}

fn simple_role(project: &Path, owner: &str, name: &str) {
    write_token_fixture(
        project,
        &format!("plugins/{owner}/agents/{name}.md"),
        format!("---\nname: {name}\ndescription: Test role.\n---\n{name} prompt.\n"),
    );
}

fn delta_role(project: &Path, shared: bool) {
    write_independent_beneficiary(project, "dependencies: [beta]\n");
    simple_role(project, "delta", "independent");
    let body = if shared {
        ROLE_CALL
    } else {
        "Independent body.\n"
    };
    write_token_fixture(project, DELTA_ENTRY, format!("{DELTA_BODY}{body}"));
}

fn failing_tokens(output: &Output, rows: &[&str], findings: &[(&str, &[&str])]) {
    let diagnostics = stderr(output);
    assert_eq!(output.status.code(), Some(1), "{diagnostics}");
    assert_token_rows(output, rows);
    let mut lines: Vec<_> = diagnostics
        .lines()
        .filter(|line| !line.starts_with("  help: "))
        .collect();
    for (code, parts) in findings {
        let index = lines
            .iter()
            .position(|line| line.starts_with(code) && parts.iter().all(|part| line.contains(part)))
            .unwrap_or_else(|| panic!("missing {code} {parts:?}: {diagnostics}"));
        lines.remove(index);
    }
    assert!(lines.is_empty(), "unexpected diagnostics: {lines:?}");
}

fn independent_followup(project: &Path) {
    simple_role(project, "beta", "secondary");
    write_token_fixture(
        project,
        "plugins/alpha/skills/followup.md",
        format!("---\nname: followup\ndescription: Independent skill.\n---\n{SECOND_CALL}"),
    );
}

#[test]
fn tokens_reports_attempted_and_rejected_companions_on_both_sides_of_a_discovery_error() {
    let scratch = token_probe();
    let project = scratch.path();
    independent_followup(project);
    simple_role(project, "beta", "reviewer");
    let ordinary = [ENTRY_ROW, FOLLOWUP_ROW, SECOND_ROLE_ROW];
    let nested = "plugins/alpha/skills/entry/m-rejected/SKILL.md";
    for companion in [
        "plugins/alpha/skills/entry/a-readable/Guide.md",
        "plugins/alpha/skills/entry/z-readable/step.md",
    ] {
        write_token_fixture(project, companion, ROLE_CALL);
        assert_clean_tokens(
            &run(project, &TOKEN_QUERY),
            &[ENTRY_ROW, FOLLOWUP_ROW, REVIEWER_ROW, SECOND_ROLE_ROW],
        );
        write_token_fixture(project, companion, "Plain companion.\n");
        let inert = run(project, &TOKEN_QUERY);
        assert_clean_tokens(&inert, &ordinary);
        write_token_fixture(project, nested, "Invalid nested skill.\n");
        assert_same_token_query(&run(project, &TOKEN_QUERY), &inert);

        let discovery = (WLT001, &["[alpha]", "codex", nested, "nested SKILL.md"][..]);
        write_token_fixture(project, companion, ROLE_CALL);
        let affected = run(project, &TOKEN_QUERY);
        failing_tokens(&affected, &ordinary, &[discovery]);
        assert_eq!(affected.stdout, inert.stdout);

        write_token_fixture(project, companion, MISSING_CALL);
        let rejected = run(project, &TOKEN_QUERY);
        failing_tokens(
            &rejected,
            &ordinary,
            &[
                discovery,
                (
                    WLT001,
                    &["[alpha]", "codex dispatch from", companion, MISSING_ROLE],
                ),
            ],
        );
        assert_eq!(rejected.stdout, inert.stdout);
        fs::remove_file(project.join(companion)).unwrap();
        fs::remove_file(project.join(nested)).unwrap();
    }
}

#[cfg(unix)]
#[test]
fn tokens_probes_safe_companions_without_admitting_hidden_or_escaping_paths() {
    use std::os::unix::fs::symlink;

    let scratch = token_probe();
    let project = scratch.path();
    simple_role(project, "beta", "reviewer");
    write_token_fixture(project, STEP, ROLE_CALL);
    let clean = run(project, &TOKEN_QUERY);
    assert_clean_tokens(&clean, &[ENTRY_ROW, REVIEWER_ROW]);

    let directory = project.join("plugins/alpha/skills/entry/references");
    let outside = tempfile::tempdir().unwrap();
    fs::write(outside.path().join("escape.md"), MISSING_CALL).unwrap();
    fs::write(directory.join(".hidden.md"), MISSING_CALL).unwrap();
    symlink(".hidden.md", directory.join("visible.md")).unwrap();
    symlink(
        outside.path().join("escape.md"),
        directory.join("escape.md"),
    )
    .unwrap();
    let input = directory.join(non_utf8_companion());
    if let Err(error) = fs::write(&input, MISSING_CALL) {
        assert!(
            cfg!(target_os = "macos") && error.raw_os_error() == Some(92),
            "{error}"
        );
        return;
    }
    let relative = input.strip_prefix(project).unwrap().to_string_lossy();
    let rejected = run(project, &TOKEN_QUERY);
    failing_tokens(
        &rejected,
        &[ENTRY_ROW],
        &[
            (WLT001, &["[alpha]", "codex", &relative, "not UTF-8"]),
            (
                WLT001,
                &[
                    "[alpha]",
                    "codex",
                    "plugins/alpha/skills/entry/references/escape.md",
                    "resolves outside the unit",
                ],
            ),
        ],
    );

    write_token_fixture(project, STEP, "Plain companion.\n");
    assert_clean_tokens(&run(project, &TOKEN_QUERY), &[ENTRY_ROW]);
}

#[test]
fn tokens_reports_nested_lookup_and_raw_variant_with_caller_and_host() {
    for (caller, root, directory) in [
        (STEP, "plugins/alpha/skills/entry", "references"),
        (PROCEDURE, "plugins/alpha", "shared"),
    ] {
        let scratch = token_probe();
        let project = scratch.path();
        independent_followup(project);
        simple_role(project, "beta", "reviewer");
        write_token_fixture(
            project,
            caller,
            format!("{{% include '{directory}/wrapper.j2' %}}"),
        );
        write_token_fixture(
            project,
            &format!("{root}/{directory}/wrapper.j2"),
            format!("{{% include '{directory}/body.j2' %}}"),
        );
        let body = format!("{root}/{directory}/body.j2");
        write_token_fixture(project, &body, ROLE_CALL);
        let ordinary = [ENTRY_ROW, FOLLOWUP_ROW, SECOND_ROLE_ROW];
        assert_clean_tokens(
            &run(project, &TOKEN_QUERY),
            &[ENTRY_ROW, FOLLOWUP_ROW, REVIEWER_ROW, SECOND_ROLE_ROW],
        );
        write_token_fixture(project, &body, format!("{ROLE_CALL}{MISSING_CALL}"));
        failing_tokens(
            &run(project, &TOKEN_QUERY),
            &ordinary,
            &[(
                WLT001,
                &["[alpha]", "codex dispatch from", caller, MISSING_ROLE],
            )],
        );

        assert_nested_lookup_preview(project, caller);

        let variant = format!("{root}/scripts/lesson##codex.sh");
        write_token_fixture(project, &variant, "Inert variant.\n");
        write_token_fixture(
            project,
            &body,
            format!("{ROLE_CALL}{{% set raw = 'scripts/lesson##codex.sh' %}}{{% include raw %}}"),
        );
        let parts = ["[alpha]", caller, variant.as_str(), "raw variant templates"];
        let query = run(project, &TOKEN_QUERY);
        failing_tokens(&query, &ordinary, &[(WLP019, &parts)]);
        let diagnostic = stderr(&query).replace("##codex", "");
        assert_token_diagnostic(&diagnostic, WLP019, &["codex", caller]);

        let preview = run(project, &TOKEN_PREVIEW);
        let report = stderr(&preview);
        assert_eq!(preview.status.code(), Some(1), "{report}");
        assert!(preview.stdout.is_empty());
        assert_token_diagnostic(&report, WLP019, &["[alpha]", caller]);
    }
}

fn assert_nested_lookup_preview(project: &Path, caller: &str) {
    let preview = run(project, &TOKEN_PREVIEW);
    let diagnostics = stderr(&preview);
    assert_eq!(preview.status.code(), Some(1), "{diagnostics}");
    assert!(preview.stdout.is_empty());
    let mut lines = diagnostics.lines().filter(|line| !line.trim().is_empty());
    assert_eq!(
        lines.next(),
        Some("weaft::compile::render"),
        "{diagnostics}"
    );
    let mut cause = String::new();
    for line in lines {
        assert!(line.starts_with(char::is_whitespace), "{diagnostics}");
        cause.extend(line.chars().filter(|ch| !ch.is_whitespace() && *ch != '│'));
    }
    // The authored Alpha path also names the beneficiary in the publisher's report.
    for detail in ["codex dispatch from", caller, MISSING_ROLE] {
        assert!(
            cause.contains(&detail.replace(' ', "")),
            "missing {detail:?}: {diagnostics}"
        );
    }
}

#[test]
fn tokens_keeps_same_package_companion_copy_after_root_read_or_render_failure() {
    let scratch = token_probe();
    let project = scratch.path();
    simple_role(project, "beta", "reviewer");
    write_token_fixture(project, STEP, ROLE_CALL);
    write_token_fixture(project, PROCEDURE, "Plain procedure.\n");
    let clean = run(project, &TOKEN_QUERY);
    assert_clean_tokens(&clean, &[ENTRY_ROW, REVIEWER_ROW]);

    for (body, cause) in [
        (&[0xff][..], "invalid utf-8"),
        (&b"{{ missing_input }}"[..], "undefined value"),
    ] {
        write_token_fixture(project, PROCEDURE, body);
        let failed = run(project, &TOKEN_QUERY);
        failing_tokens(
            &failed,
            &[ENTRY_ROW, REVIEWER_ROW],
            &[(WLT001, &["[alpha]", "codex", PROCEDURE, cause])],
        );
        assert_eq!(failed.stdout, clean.stdout);
    }
    delta_role(project, false);
    let delta = ["tokens", "--target", "codex", "--plugin", "delta"];
    let excluded = run(project, &delta);
    assert_clean_tokens(&excluded, &[OTHER_ROW, INDEPENDENT_ROW]);
    write_token_fixture(
        project,
        "plugins/alpha/scripts/lesson##unknown.sh",
        "Inert variant.\n",
    );
    assert_same_token_query(&run(project, &delta), &excluded);
}

#[test]
fn tokens_ignores_a_corrupt_standalone_companion_with_independent_roles() {
    let scratch = token_probe();
    let project = scratch.path();
    simple_role(project, "alpha", "local");
    simple_role(project, "beta", "reviewer");
    write_token_fixture(project, PROCEDURE, ROLE_CALL);
    let standalone = "plugins/alpha/skills/entry/references/standalone.md";
    let mut rows = vec![ENTRY_ROW, LOCAL_ROW, REVIEWER_ROW];
    for separate_skill in [false, true] {
        if separate_skill {
            independent_followup(project);
            rows.extend([FOLLOWUP_ROW, SECOND_ROLE_ROW]);
        }
        write_token_fixture(project, standalone, "Plain companion.\n");
        let readable = run(project, &TOKEN_QUERY);
        assert_clean_tokens(&readable, &rows);
        write_token_fixture(project, standalone, [0xff]);
        assert_same_token_query(&run(project, &TOKEN_QUERY), &readable);
    }
}

#[test]
fn tokens_gates_every_copy_from_a_package_with_a_bad_root_filename() {
    let scratch = token_probe();
    let project = scratch.path();
    token_manifest(project, "codex", MARKETPLACE);
    simple_role(project, "alpha", "local");
    simple_role(project, "beta", "reviewer");
    simple_role(project, "beta", "secondary");
    write_token_fixture(project, STEP, format!("{ROLE_CALL}{SECOND_CALL}"));
    let valid = "plugins/alpha/scripts/lesson##codex.sh";
    let malformed = "plugins/alpha/scripts/lesson##unknown.sh";
    for shared in [false, true] {
        delta_role(project, shared);
        write_token_fixture(project, valid, "Inert variant.\n");
        assert_clean_tokens(
            &run(project, &ALL_CODEX),
            &[
                ENTRY_ROW,
                OTHER_ROW,
                LOCAL_ROW,
                REVIEWER_ROW,
                SECOND_ROLE_ROW,
                INDEPENDENT_ROW,
            ],
        );
        fs::rename(project.join(valid), project.join(malformed)).unwrap();
        let mut rows = vec![ENTRY_ROW, OTHER_ROW, INDEPENDENT_ROW];
        if shared {
            rows.push(REVIEWER_ROW);
        }
        failing_tokens(
            &run(project, &ALL_CODEX),
            &rows,
            &[(
                WLP019,
                &["[alpha]", "`codex`", malformed, "unknown variant host"],
            )],
        );
        write_token_fixture(project, STEP, MISSING_CALL);
        failing_tokens(
            &run(project, &ALL_CODEX),
            &rows,
            &[
                (
                    WLP019,
                    &["[alpha]", "`codex`", malformed, "unknown variant host"],
                ),
                (
                    WLT001,
                    &["[alpha]", "codex dispatch from", STEP, MISSING_ROLE],
                ),
            ],
        );
        fs::remove_file(project.join(malformed)).unwrap();
        write_token_fixture(project, STEP, format!("{ROLE_CALL}{SECOND_CALL}"));
    }
}

#[test]
fn tokens_anchor_survives_incidental_discovery_but_not_malformed_companion_name() {
    let scratch = token_probe();
    let project = scratch.path();
    simple_role(project, "alpha", "local");
    simple_role(project, "beta", "reviewer");
    write_token_fixture(project, PROCEDURE, ROLE_CALL);
    let valid = "plugins/alpha/skills/entry/scripts/lesson##codex.sh";
    let malformed = "plugins/alpha/skills/entry/scripts/lesson##unknown.sh";
    write_token_fixture(project, valid, "Inert variant.\n");
    let clean = run(project, &TOKEN_QUERY);
    assert_clean_tokens(&clean, &[ENTRY_ROW, LOCAL_ROW, REVIEWER_ROW]);

    let nested = "plugins/alpha/skills/entry/references/SKILL.md";
    write_token_fixture(project, nested, "Inert nested skill.\n");
    assert_same_token_query(&run(project, &TOKEN_QUERY), &clean);
    write_token_fixture(project, PROCEDURE, MISSING_CALL);
    failing_tokens(
        &run(project, &TOKEN_QUERY),
        &[ENTRY_ROW, LOCAL_ROW],
        &[(
            WLT001,
            &["[alpha]", "codex dispatch from", PROCEDURE, MISSING_ROLE],
        )],
    );

    let raw = "plugins/alpha/scripts/root##codex.sh";
    write_token_fixture(project, raw, "Inert root variant.\n");
    write_token_fixture(
        project,
        PROCEDURE,
        format!("{ROLE_CALL}{{% set raw = 'scripts/root##codex.sh' %}}{{% include raw %}}"),
    );
    let variant = run(project, &TOKEN_QUERY);
    failing_tokens(
        &variant,
        &[ENTRY_ROW, LOCAL_ROW],
        &[(
            WLP019,
            &["[alpha]", raw, PROCEDURE, "raw variant templates"],
        )],
    );
    assert_token_diagnostic(&stderr(&variant).replace("##codex", ""), WLP019, &["codex"]);

    fs::remove_file(project.join(nested)).unwrap();
    write_token_fixture(project, PROCEDURE, ROLE_CALL);
    fs::rename(project.join(valid), project.join(malformed)).unwrap();
    let finding = (
        WLP019,
        &["[alpha]", "`codex`", malformed, "unknown variant host"][..],
    );
    failing_tokens(&run(project, &TOKEN_QUERY), &[ENTRY_ROW], &[finding]);

    independent_followup(project);
    failing_tokens(
        &run(project, &TOKEN_QUERY),
        &[
            ENTRY_ROW,
            FOLLOWUP_ROW,
            LOCAL_ROW,
            REVIEWER_ROW,
            SECOND_ROLE_ROW,
        ],
        &[finding],
    );
}

const HOOK: &str = "plugins/alpha/hooks/hooks.json";
const HOOK_SCRIPT: &str = "plugins/alpha/scripts/inert.sh";
const HOOK_MARKER: &str = ".hook-handler-ran";
const HOOK_REJECTED: &str =
    include_str!("fixtures/port_codex_roles/hook-prerequisites/rejected.json");
const HOOK_VALID: &str = include_str!("fixtures/port_codex_roles/hook-prerequisites/valid.json");
const WLH006: &str = "error[WLH006 hook-translation-failed]:";
const HOOK_FINDING: (&str, &[&str]) = (WLH006, &["[alpha] codex:", HOOK, "/hooks/Notification"]);

fn put_hook(project: &Path, body: &str) {
    write_token_fixture(project, HOOK, body);
    let marker = project.join(HOOK_MARKER);
    let destination = marker
        .to_str()
        .expect("scratch fixture path")
        .replace('\'', "'\\''");
    write_token_fixture(
        project,
        HOOK_SCRIPT,
        format!("#!/bin/sh\nprintf ran > '{destination}'\n"),
    );
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;

        fs::set_permissions(project.join(HOOK_SCRIPT), fs::Permissions::from_mode(0o755)).unwrap();
    }
}

#[test]
fn tokens_uses_only_hard_hook_outcomes_for_hook_only_own_or_reached_roles() {
    for own in [true, false] {
        let scratch = token_probe();
        let project = scratch.path();
        fs::remove_file(project.join(ENTRY)).unwrap();
        let (row, prompt) = if own {
            simple_role(project, "alpha", "local");
            (LOCAL_ROW, "local prompt.\n")
        } else {
            simple_role(project, "beta", "reviewer");
            write_token_fixture(project, PROCEDURE, ROLE_CALL);
            (REVIEWER_ROW, "reviewer prompt.\n")
        };
        let count = tokens::count(prompt, CODEX.tokenizer);
        let expected = format!("  {row}: {count} (no budget)");
        for (body, counts, routed) in [
            (HOOK_VALID, true, false),
            (
                include_str!("fixtures/port_codex_roles/hook-prerequisites/routed.json"),
                true,
                true,
            ),
            (
                include_str!("fixtures/port_codex_roles/hook-prerequisites/empty.json"),
                false,
                false,
            ),
            (
                include_str!("fixtures/port_codex_roles/hook-prerequisites/withdrawn.json"),
                false,
                false,
            ),
        ] {
            put_hook(project, body);
            let output = run(project, &TOKEN_QUERY);
            assert!(
                !project.join(HOOK_MARKER).exists(),
                "tokens executed a hook handler"
            );
            if counts {
                assert_clean_tokens(&output, &[row]);
                assert_eq!(token_output_row(&output, row), expected);
            } else {
                assert_clean_tokens(&output, &[]);
            }
            if routed {
                let preview = run(project, &TOKEN_PREVIEW);
                assert_eq!(preview.status.code(), Some(0), "{}", stderr(&preview));
                assert_token_diagnostic(&stderr(&preview), "warning[WLH005 ", &["[alpha]", HOOK]);
            }
        }
        put_hook(project, HOOK_REJECTED);
        let preview = run(project, &TOKEN_PREVIEW);
        assert_eq!(preview.status.code(), Some(1), "{}", stderr(&preview));
        assert!(preview.stdout.is_empty());
        assert_token_diagnostic(&stderr(&preview), HOOK_FINDING.0, HOOK_FINDING.1);
        failing_tokens(&run(project, &TOKEN_QUERY), &[], &[HOOK_FINDING]);
    }
}

fn mixed_hook_pair(
    project: &Path,
    alpha_role: Option<&str>,
    findings: &[(&str, &[&str])],
) -> Output {
    let mut rows = vec![ENTRY_ROW, OTHER_ROW];
    rows.extend(alpha_role);
    let without_delta_role = run(project, &ALPHA_DELTA);
    let assert_query = |output: &Output, expected: &[&str]| {
        if findings.is_empty() {
            assert_clean_tokens(output, expected);
        } else {
            failing_tokens(output, expected, findings);
        }
    };
    assert_query(&without_delta_role, &rows);

    simple_role(project, "delta", "independent");
    let with_delta_role = run(project, &ALPHA_DELTA);
    rows.push(INDEPENDENT_ROW);
    assert_query(&with_delta_role, &rows);
    assert_eq!(with_delta_role.stderr, without_delta_role.stderr);
    assert_delta_role_only_adds_its_row(&with_delta_role, &without_delta_role);
    fs::remove_file(project.join("plugins/delta/agents/independent.md")).unwrap();
    without_delta_role
}

fn assert_delta_role_only_adds_its_row(with_role: &Output, without_role: &Output) {
    let with_delta = std::str::from_utf8(&with_role.stdout).unwrap();
    let without_delta = std::str::from_utf8(&without_role.stdout).unwrap();
    let extra = format!("  {INDEPENDENT_ROW}: ");
    assert!(
        with_delta
            .lines()
            .filter(|line| !line.starts_with(&extra))
            .eq(without_delta.lines()),
        "{with_delta}\n{without_delta}",
    );
}

#[test]
fn tokens_reports_mixed_hook_failure_only_with_eligible_own_or_attempted_role() {
    let scratch = token_probe();
    let project = scratch.path();
    simple_role(project, "beta", "reviewer");
    write_independent_beneficiary(project, "");
    put_hook(project, HOOK_VALID);
    write_token_fixture(project, PROCEDURE, ROLE_CALL);
    mixed_hook_pair(project, Some(REVIEWER_ROW), &[]);

    put_hook(project, HOOK_REJECTED);
    mixed_hook_pair(project, None, &[HOOK_FINDING]);
    let broken = "{{ missing_after_dispatch }}\n";
    write_token_fixture(project, PROCEDURE, format!("{ROLE_CALL}{broken}"));
    let site_failure = (
        WLT001,
        &["[alpha]", "codex", PROCEDURE, "undefined value"][..],
    );
    let attempted = mixed_hook_pair(project, None, &[site_failure, HOOK_FINDING]);

    write_token_fixture(project, PROCEDURE, broken);
    let without_attempt = mixed_hook_pair(project, None, &[]);
    assert_eq!(without_attempt.stdout, attempted.stdout);

    write_token_fixture(
        project,
        PROCEDURE,
        format!("{{% if false %}}{ROLE_CALL}{{% endif %}}{broken}"),
    );
    let inactive = mixed_hook_pair(project, None, &[]);
    assert_eq!(inactive.stdout, attempted.stdout);

    write_token_fixture(project, PROCEDURE, MISSING_CALL);
    mixed_hook_pair(
        project,
        None,
        &[(
            WLT001,
            &["[alpha]", "codex dispatch from", PROCEDURE, MISSING_ROLE],
        )],
    );
    write_token_fixture(project, PROCEDURE, "Plain procedure.\n");
    mixed_hook_pair(project, None, &[]);

    simple_role(project, "alpha", "local");
    put_hook(project, HOOK_VALID);
    mixed_hook_pair(project, Some(LOCAL_ROW), &[]);
    put_hook(project, HOOK_REJECTED);
    mixed_hook_pair(project, None, &[HOOK_FINDING]);
    put_hook(
        project,
        include_str!("fixtures/port_codex_roles/hook-prerequisites/multiple-rejections.json"),
    );
    mixed_hook_pair(
        project,
        None,
        &[
            HOOK_FINDING,
            (
                WLH006,
                &["[alpha] codex:", HOOK, "/hooks/SessionStart/0/hooks/0/once"],
            ),
        ],
    );
}

#[test]
fn tokens_keeps_a_shared_source_through_another_beneficiary_after_hook_rejection() {
    let scratch = token_probe();
    let project = scratch.path();
    simple_role(project, "beta", "reviewer");
    simple_role(project, "beta", "secondary");
    delta_role(project, true);
    put_hook(project, HOOK_VALID);
    write_token_fixture(project, PROCEDURE, format!("{ROLE_CALL}{SECOND_CALL}"));
    let clean = run(project, &ALPHA_DELTA);
    assert_clean_tokens(
        &clean,
        &[
            ENTRY_ROW,
            OTHER_ROW,
            REVIEWER_ROW,
            SECOND_ROLE_ROW,
            INDEPENDENT_ROW,
        ],
    );

    put_hook(project, HOOK_REJECTED);
    let rejected = run(project, &ALPHA_DELTA);
    let survivors = [ENTRY_ROW, OTHER_ROW, REVIEWER_ROW, INDEPENDENT_ROW];
    failing_tokens(&rejected, &survivors, &[HOOK_FINDING]);
    assert_surviving_token_rows(&rejected, &clean, &survivors);
}

#[test]
fn tokens_scopes_hook_only_root_precondition_and_preserves_exclusion_rules() {
    let scratch = token_probe();
    let project = scratch.path();
    token_manifest(project, "codex, claude-code", MARKETPLACE);
    fs::remove_file(project.join(ENTRY)).unwrap();
    simple_role(project, "beta", "reviewer");
    delta_role(project, false);
    put_hook(project, HOOK_REJECTED);
    let clean = run(project, &ALL_CODEX);
    assert_clean_tokens(&clean, &[OTHER_ROW, INDEPENDENT_ROW]);

    write_token_fixture(project, PROCEDURE, "Plain procedure.\n");
    failing_tokens(
        &run(project, &ALL_CODEX),
        &[OTHER_ROW, INDEPENDENT_ROW],
        &[HOOK_FINDING],
    );
    put_hook(project, HOOK_VALID);
    assert_same_token_query(&run(project, &ALL_CODEX), &clean);

    put_hook(project, HOOK_REJECTED);
    write_token_fixture(
        project,
        ALPHA_MANIFEST,
        ALPHA_METADATA.replace("dependencies: [beta, gamma]\n", ""),
    );
    assert_same_token_query(&run(project, &ALL_CODEX), &clean);

    write_token_fixture(
        project,
        ALPHA_MANIFEST,
        ALPHA_METADATA.replace("dependencies: [beta, gamma]", "dependencies: [gamma]"),
    );
    write_token_fixture(
        project,
        "plugins/gamma/plugin.yaml",
        "description: Roleless bridge.\ndependencies: [beta]\n",
    );
    assert_same_token_query(&run(project, &ALL_CODEX), &clean);

    write_token_fixture(
        project,
        ALPHA_MANIFEST,
        format!("{ALPHA_METADATA}targets: {{supported: [claude-code]}}\n"),
    );
    assert_same_token_query(&run(project, &ALL_CODEX), &clean);
    write_token_fixture(project, ALPHA_MANIFEST, ALPHA_METADATA);
    put_hook(project, HOOK_REJECTED);
    let delta = ["tokens", "--target", "codex", "--plugin", "delta"];
    assert_same_token_query(&run(project, &delta), &clean);
    put_hook(project, r#"{"hooks":{"Stop":{}}}"#);
    let malformed = run(project, &delta);
    let report = stderr(&malformed).replace("\n  │ ", "");
    assert_eq!(malformed.status.code(), Some(1), "{report}");
    assert!(malformed.stdout.is_empty());
    for detail in ["weaft::hooks::source", HOOK, "/hooks/Stop"] {
        assert_eq!(report.matches(detail).count(), 1, "{report}");
    }
    assert!(!report.contains("WLH006"), "{report}");
}

#[test]
fn claude_tokens_ignores_a_selected_hook_rejected_by_preview() {
    let scratch = token_probe();
    let project = scratch.path();
    token_manifest(project, "codex, claude-code", MARKETPLACE);
    let tokens = ["tokens", "--target", "claude-code", "--plugin", "alpha"];
    put_hook(project, HOOK_VALID);
    let valid = run(project, &tokens);
    assert_eq!(valid.status.code(), Some(0), "{}", stderr(&valid));
    assert!(valid.stderr.is_empty());
    assert_eq!(
        token_row_labels(token_host_section(&valid, CLAUDE_HEADER)),
        [ENTRY_ROW]
    );

    put_hook(
        project,
        include_str!("fixtures/port_codex_roles/hook-prerequisites/claude-rejected.json"),
    );
    let preview = run(
        project,
        &["preview", "--target", "claude-code", "--plugin", "alpha"],
    );
    let report = stderr(&preview);
    assert_eq!(preview.status.code(), Some(1), "{report}");
    assert!(preview.stdout.is_empty());
    assert_token_diagnostic(
        &report,
        WLH006,
        &[
            "[alpha]",
            "claude-code",
            HOOK,
            "/hooks/PostToolUse/0/hooks/0",
        ],
    );
    assert_same_token_query(&run(project, &tokens), &valid);
}

#[test]
fn flat_project_tokens_ignores_codex_hook_translation() {
    let flat = tempfile::tempdir().unwrap();
    write_token_fixture(
        flat.path(),
        "weaft.yaml",
        "name: flat-hooks\nversion: 0.1.0\ntargets: {supported: [codex]}\n",
    );
    write_token_fixture(flat.path(), "skills/entry.md", ENTRY_BODY);
    let without = run(flat.path(), &ALL_CODEX);
    assert_clean_tokens(&without, &["entry"]);
    write_token_fixture(flat.path(), "hooks/hooks.json", HOOK_REJECTED);
    assert_same_token_query(&run(flat.path(), &ALL_CODEX), &without);
}

#[test]
fn tokens_prefers_later_ordinary_parameter_error_over_codex_inventory_context() {
    let scratch = token_probe();
    let project = scratch.path();
    token_manifest(project, "codex, claude-code", MARKETPLACE);
    write_token_fixture(
        project,
        ALPHA_MANIFEST,
        format!("{ALPHA_METADATA}parameters: {{flag: {{type: bool, default: false}}}}\n"),
    );
    write_token_fixture(
        project,
        ENTRY,
        ENTRY_BODY.replace(
            "---\nEntry body.",
            "targets: {supported: [claude-code]}\n---\nEntry body.",
        ),
    );
    write_token_fixture(
        project,
        PROCEDURE,
        format!("{{% if params.flag %}}{ROLE_CALL}{{% endif %}}"),
    );
    simple_role(project, "beta", "reviewer");
    delta_role(project, false);
    put_hook(project, HOOK_VALID);
    let valid = [&ALPHA_DELTA[..], &["--param", "flag=true"]].concat();
    assert_clean_tokens(
        &run(project, &valid),
        &[OTHER_ROW, INDEPENDENT_ROW, REVIEWER_ROW],
    );

    let disabled = ["--param", "flag=false"];
    let codex_only = run(project, &[&ALPHA_DELTA[..], &disabled].concat());
    assert_clean_tokens(&codex_only, &[OTHER_ROW, INDEPENDENT_ROW]);
    assert_multihost_parameter_parity(project, &disabled, &codex_only, true);

    put_hook(project, HOOK_REJECTED);
    let bad = ["--param", "flag=invalid"];
    let inventory = run(project, &[&ALPHA_DELTA[..], &bad].concat());
    assert_parameter_diagnostic(&inventory);
    assert_token_rows(&inventory, &[OTHER_ROW, INDEPENDENT_ROW]);
    let inventory_report = stderr(&inventory);
    let owner = inventory_report
        .lines()
        .find(|line| line.contains("[alpha]"))
        .unwrap_or_else(|| panic!("{inventory_report}"));
    assert!(
        owner
            .split(|ch: char| !ch.is_ascii_alphanumeric())
            .any(|word| word == "codex"),
        "{inventory_report}"
    );
    assert!(!inventory_report.contains("[beta]"), "{inventory_report}");

    assert_multihost_parameter_parity(project, &bad, &inventory, false);

    delta_role(project, true);
    let inventory = run(project, &[&ALPHA_DELTA[..], &bad].concat());
    assert_parameter_diagnostic(&inventory);
    assert_eq!(stderr(&inventory), inventory_report);
    assert_token_rows(&inventory, &[OTHER_ROW, INDEPENDENT_ROW, REVIEWER_ROW]);
}

const CODEX_HEADER: &str = "OpenAI Codex (codex):";
const CLAUDE_HEADER: &str = "Claude Code (claude-code):";

fn token_host_section<'a>(output: &'a Output, heading: &str) -> &'a str {
    let report = std::str::from_utf8(&output.stdout).unwrap();
    let (_, section) = report
        .split_once(heading)
        .unwrap_or_else(|| panic!("{report}"));
    section.split_once("\n\n").expect(report).0
}

fn assert_multihost_parameter_parity(
    project: &Path,
    arg: &[&str],
    codex_only: &Output,
    valid: bool,
) {
    let selection = ["--plugin", "alpha", "--plugin", "delta"];
    let ordinary = run(
        project,
        &[&["tokens", "--target", "claude-code"][..], &selection, arg].concat(),
    );
    let both = run(project, &[&["tokens"][..], &selection, arg].concat());
    let report = std::str::from_utf8(&both.stdout).unwrap();
    assert!(report.starts_with(CODEX_HEADER), "{report}");
    assert_eq!(both.stderr, ordinary.stderr);
    assert_eq!(
        token_host_section(&both, CODEX_HEADER),
        token_host_section(codex_only, CODEX_HEADER)
    );

    let later = token_host_section(&both, CLAUDE_HEADER);
    assert_eq!(later, token_host_section(&ordinary, CLAUDE_HEADER));
    let mut rows = vec![INDEPENDENT_ROW, OTHER_ROW];
    if valid {
        assert_eq!(ordinary.status.code(), Some(0), "{}", stderr(&ordinary));
        assert_eq!(both.status.code(), Some(0), "{}", stderr(&both));
        assert!(both.stderr.is_empty());
        rows.insert(0, ENTRY_ROW);
    } else {
        assert_eq!(ordinary.status.code(), Some(1), "{}", stderr(&ordinary));
        assert_eq!(both.status.code(), Some(1), "{}", stderr(&both));
        let stable = stderr(&ordinary)
            .replace("\r\n", "\n")
            .replace("\n  x ", "\n  × ");
        assert_eq!(
            stable,
            "weaft::param::type_mismatch\n\n  × parameter `flag` expects a bool value, got `invalid`\n\n"
        );
    }
    assert_eq!(token_row_labels(later), rows, "{report}");
}

fn assert_parameter_diagnostic(output: &Output) {
    let report = stderr(output);
    assert_eq!(output.status.code(), Some(1), "{report}");
    let unwrapped = report.replace("\n  │ ", "");
    for text in [
        "weaft::param::type_mismatch",
        "parameter `flag` expects a bool value, got `invalid`",
    ] {
        assert_eq!(unwrapped.matches(text).count(), 1, "{report}");
    }
    assert!(!report.contains("WLH"), "{report}");
    assert_eq!(
        report
            .lines()
            .filter(|line| !line.trim().is_empty() && !line.starts_with("  "))
            .count(),
        1,
        "{report}",
    );
}

const BAD_VERSION: (&str, &[&str]) = (
    "error[WLP006 ",
    &["[alpha]", "`codex` manifest", "`version` `1.0`"],
);
const MISSING_DESCRIPTION: (&str, &[&str]) = (
    "error[WLP005 ",
    &["[alpha]", "`codex` manifest", "required `description`"],
);

const ROLE_COLLISION: (&str, &[&str]) = (
    "error[WLP015 ",
    &[
        "`codex`",
        "beneficiary `alpha`",
        "plugins/alpha/roles/reviewer.md",
        INVALID_ROLE_SOURCE,
        "plugins/gamma/agents/reviewer.md",
    ],
);

#[test]
fn tokens_applies_role_collision_and_package_field_gates_per_beneficiary() {
    let scratch = token_probe();
    let project = scratch.path();
    token_manifest(project, "codex", MARKETPLACE);
    for (owner, name) in [
        ("alpha", "local"),
        ("beta", "reviewer"),
        ("gamma", "reviewer"),
        ("beta", "secondary"),
    ] {
        simple_role(project, owner, name);
    }
    for shared in [false, true] {
        delta_role(project, shared);
        let straight = format!("{ROLE_CALL}{SECOND_CALL}");
        write_token_fixture(project, STEP, &straight);
        let clean = run(project, &ALL_CODEX);
        assert_clean_tokens(
            &clean,
            &[
                ENTRY_ROW,
                OTHER_ROW,
                LOCAL_ROW,
                REVIEWER_ROW,
                SECOND_ROLE_ROW,
                INDEPENDENT_ROW,
            ],
        );
        let mut remaining = vec![ENTRY_ROW, OTHER_ROW, INDEPENDENT_ROW];
        if shared {
            remaining.push(REVIEWER_ROW);
        }
        let gamma_call = "{{ dispatch('gamma:reviewer') }}\n";
        for (first, second) in [(ROLE_CALL, gamma_call), (gamma_call, ROLE_CALL)] {
            write_token_fixture(project, STEP, format!("{first}{second}{SECOND_CALL}"));
            let rejected = run(project, &ALL_CODEX);
            failing_tokens(&rejected, &remaining, &[ROLE_COLLISION]);
            assert_surviving_token_rows(&rejected, &clean, &remaining);
        }
        write_token_fixture(project, STEP, &straight);
        for (metadata, finding) in [
            (ALPHA_METADATA.replace("1.0.0", "1.0"), BAD_VERSION),
            (
                ALPHA_METADATA.replace("description: Alpha package.\n", ""),
                MISSING_DESCRIPTION,
            ),
        ] {
            write_token_fixture(project, ALPHA_MANIFEST, metadata);
            let rejected = run(project, &ALL_CODEX);
            failing_tokens(&rejected, &remaining, &[finding]);
            assert_surviving_token_rows(&rejected, &clean, &remaining);
        }
        write_token_fixture(project, ALPHA_MANIFEST, ALPHA_METADATA);
    }
}

#[test]
fn tokens_keeps_marketplace_gate_host_wide_and_omits_it_for_filtered_queries() {
    let scratch = token_probe();
    let project = scratch.path();
    simple_role(project, "beta", "reviewer");
    write_token_fixture(project, STEP, ROLE_CALL);
    for shared in [false, true] {
        delta_role(project, shared);
        token_manifest(project, "codex", MARKETPLACE);
        let rows = [ENTRY_ROW, OTHER_ROW, REVIEWER_ROW, INDEPENDENT_ROW];
        let clean = run(project, &ALL_CODEX);
        assert_clean_tokens(&clean, &rows);
        let filtered = run(project, &ALPHA_DELTA);
        assert_clean_tokens(&filtered, &rows);
        let invalid = MARKETPLACE.replace("local-market", "Invalid_Market");
        for (index, code, parts) in [
            (
                invalid.as_str(),
                "error[WLP006 ",
                &["`codex` index", "`marketplace.name` `Invalid_Market`"][..],
            ),
            ("", "error[WLP007 ", &["codex", "marketplace"][..]),
        ] {
            token_manifest(project, "codex", index);
            let rejected = run(project, &ALL_CODEX);
            failing_tokens(&rejected, &[ENTRY_ROW, OTHER_ROW], &[(code, parts)]);
            assert_surviving_token_rows(&rejected, &clean, &[ENTRY_ROW, OTHER_ROW]);
            assert_same_token_query(&run(project, &ALPHA_DELTA), &filtered);
        }
    }
}

const REQUIRED_INDEX: (&str, &[&str]) = ("error[WLP007 ", &["codex", "marketplace"]);
const ROOT_UNDEFINED: (&str, &[&str]) =
    (WLT001, &["[alpha]", "codex", PROCEDURE, "undefined value"]);
const BROKEN_ROOT: &str = "{{ missing_after_dispatch }}\n";

#[test]
fn tokens_leaves_unrelated_package_metadata_quiet_with_or_without_an_index() {
    let scratch = token_probe();
    let project = scratch.path();
    let incomplete = ALPHA_METADATA.replace("description: Alpha package.\n", "");
    write_token_fixture(project, ALPHA_MANIFEST, &incomplete);
    simple_role(project, "beta", "reviewer");
    write_independent_beneficiary(project, "");
    let ordinary_rows = [ENTRY_ROW, OTHER_ROW];
    let without_index = run(project, &ALL_CODEX);
    assert_clean_tokens(&without_index, &ordinary_rows);

    token_manifest(project, "codex", MARKETPLACE);
    let valid_index = run(project, &ALL_CODEX);
    assert_same_token_query(&valid_index, &without_index);
    simple_role(project, "delta", "independent");
    let independent = run(project, &ALL_CODEX);
    assert_clean_tokens(&independent, &[ENTRY_ROW, OTHER_ROW, INDEPENDENT_ROW]);
    assert_delta_role_only_adds_its_row(&independent, &valid_index);

    token_manifest(project, "codex", "");
    let missing = run(project, &ALL_CODEX);
    failing_tokens(&missing, &ordinary_rows, &[REQUIRED_INDEX]);
    assert_surviving_token_rows(&missing, &valid_index, &ordinary_rows);
    assert_same_token_query(&run(project, &ALPHA_DELTA), &independent);
}

#[test]
fn tokens_validates_relevant_package_even_if_a_reached_role_does_not_finalize() {
    let scratch = token_probe();
    let project = scratch.path();
    token_manifest(project, "codex", MARKETPLACE);
    simple_role(project, "beta", "reviewer");
    delta_role(project, false);
    let ordinary_rows = [ENTRY_ROW, OTHER_ROW];
    let rows = [ENTRY_ROW, OTHER_ROW, INDEPENDENT_ROW];
    write_token_fixture(project, PROCEDURE, ROLE_CALL);
    let clean = run(project, &ALL_CODEX);
    assert_clean_tokens(
        &clean,
        &[ENTRY_ROW, OTHER_ROW, REVIEWER_ROW, INDEPENDENT_ROW],
    );

    let incomplete = ALPHA_METADATA.replace("description: Alpha package.\n", "");
    write_token_fixture(project, ALPHA_MANIFEST, &incomplete);
    let attempted = format!("{ROLE_CALL}{BROKEN_ROOT}");
    write_token_fixture(project, PROCEDURE, BROKEN_ROOT);
    let unrelated = run(project, &ALL_CODEX);
    assert_clean_tokens(&unrelated, &rows);
    assert_surviving_token_rows(&unrelated, &clean, &rows);

    write_token_fixture(project, PROCEDURE, &attempted);
    let relevant = run(project, &ALL_CODEX);
    failing_tokens(&relevant, &rows, &[ROOT_UNDEFINED, MISSING_DESCRIPTION]);
    assert_eq!(relevant.stdout, unrelated.stdout);
    write_token_fixture(project, ALPHA_MANIFEST, ALPHA_METADATA);
    let complete = run(project, &ALL_CODEX);
    failing_tokens(&complete, &rows, &[ROOT_UNDEFINED]);
    assert_eq!(complete.stdout, relevant.stdout);

    fs::remove_file(project.join("plugins/delta/agents/independent.md")).unwrap();
    token_manifest(project, "codex", "");
    write_token_fixture(project, PROCEDURE, BROKEN_ROOT);
    let unrelated = run(project, &ALL_CODEX);
    assert_clean_tokens(&unrelated, &ordinary_rows);
    assert_surviving_token_rows(&unrelated, &clean, &ordinary_rows);

    write_token_fixture(project, PROCEDURE, attempted);
    let relevant = run(project, &ALL_CODEX);
    failing_tokens(&relevant, &ordinary_rows, &[ROOT_UNDEFINED, REQUIRED_INDEX]);
    assert_eq!(relevant.stdout, unrelated.stdout);
    let filtered = run(project, &ALPHA_DELTA);
    failing_tokens(&filtered, &ordinary_rows, &[ROOT_UNDEFINED]);
    assert_eq!(filtered.stdout, relevant.stdout);
}

#[test]
fn tokens_failed_entry_requires_a_separate_anchor_for_own_and_reached_roles() {
    let scratch = token_probe();
    let project = scratch.path();
    simple_role(project, "alpha", "local");
    simple_role(project, "beta", "reviewer");
    write_token_fixture(project, PROCEDURE, ROLE_CALL);
    delta_role(project, false);
    assert_clean_tokens(
        &run(project, &ALPHA_DELTA),
        &[
            ENTRY_ROW,
            OTHER_ROW,
            LOCAL_ROW,
            REVIEWER_ROW,
            INDEPENDENT_ROW,
        ],
    );
    write_token_fixture(
        project,
        ENTRY,
        format!("{ENTRY_BODY}{{{{ missing_entry_input }}}}"),
    );
    for backup in [false, true] {
        let mut rows = vec![OTHER_ROW, INDEPENDENT_ROW];
        if backup {
            independent_followup(project);
            rows.extend([FOLLOWUP_ROW, SECOND_ROLE_ROW, LOCAL_ROW, REVIEWER_ROW]);
        }
        let result = run(project, &ALPHA_DELTA);
        assert_eq!(result.status.code(), Some(1), "{}", stderr(&result));
        assert_token_rows(&result, &rows);
        let diagnostics = stderr(&result);
        for detail in [
            "weaft::compile::render",
            "template render failed for codex: entry",
            "undefined value",
        ] {
            assert!(diagnostics.contains(detail), "{diagnostics}");
        }
        assert!(!diagnostics.contains("WLP"), "{diagnostics}");
    }
}

#[test]
fn tokens_rejects_malformed_companion_filename_with_no_eligible_roles() {
    let scratch = token_probe();
    let project = scratch.path();
    let valid = "plugins/alpha/skills/entry/scripts/lesson##codex.sh";
    let invalid = "plugins/alpha/skills/entry/scripts/lesson##unknown.sh";
    write_token_fixture(project, valid, "Inert variant.\n");
    let clean = run(project, &TOKEN_QUERY);
    assert_clean_tokens(&clean, &[ENTRY_ROW]);
    fs::rename(project.join(valid), project.join(invalid)).unwrap();
    let malformed = run(project, &TOKEN_QUERY);
    failing_tokens(
        &malformed,
        &[ENTRY_ROW],
        &[(
            WLP019,
            &["[alpha]", "`codex`", invalid, "unknown variant host"],
        )],
    );
    assert_eq!(malformed.stdout, clean.stdout);
}

#[test]
fn tokens_keeps_mixed_hook_quiet_when_companion_render_fails_without_attempt() {
    let scratch = token_probe();
    let project = scratch.path();
    simple_role(project, "beta", "reviewer");
    write_independent_beneficiary(project, "");
    let broken = "{{ missing_after_dispatch }}\n";
    put_hook(project, HOOK_VALID);
    write_token_fixture(project, STEP, ROLE_CALL);
    mixed_hook_pair(project, Some(REVIEWER_ROW), &[]);
    put_hook(project, HOOK_REJECTED);
    write_token_fixture(project, STEP, format!("{ROLE_CALL}{broken}"));
    let attempted = mixed_hook_pair(
        project,
        None,
        &[
            (WLT001, &["[alpha]", "codex", STEP, "undefined value"]),
            HOOK_FINDING,
        ],
    );

    write_token_fixture(project, STEP, broken);
    let without_attempt = mixed_hook_pair(project, None, &[]);
    assert_eq!(without_attempt.stdout, attempted.stdout);

    write_token_fixture(
        project,
        STEP,
        format!("{{% if false %}}{ROLE_CALL}{{% endif %}}{broken}"),
    );
    let inactive = mixed_hook_pair(project, None, &[]);
    assert_eq!(inactive.stdout, attempted.stdout);
}

#[test]
fn tokens_requires_an_admitted_anchor_before_validating_package_or_marketplace() {
    let scratch = token_probe();
    let project = scratch.path();
    simple_role(project, "alpha", "local");
    let valid = "plugins/alpha/skills/entry/scripts/anchor##codex.sh";
    let invalid = "plugins/alpha/skills/entry/scripts/anchor##unknown.sh";
    write_token_fixture(project, valid, "Inert variant.\n");
    token_manifest(project, "codex", MARKETPLACE);
    let clean = run(project, &ALL_CODEX);
    assert_clean_tokens(&clean, &[ENTRY_ROW, LOCAL_ROW]);

    let incomplete = ALPHA_METADATA.replace("description: Alpha package.\n", "");
    for (metadata, index, gate) in [
        (incomplete.as_str(), MARKETPLACE, MISSING_DESCRIPTION),
        (ALPHA_METADATA, "", REQUIRED_INDEX),
    ] {
        write_token_fixture(project, ALPHA_MANIFEST, metadata);
        token_manifest(project, "codex", index);
        fs::rename(project.join(valid), project.join(invalid)).unwrap();

        let without_anchor = run(project, &ALL_CODEX);
        failing_tokens(
            &without_anchor,
            &[ENTRY_ROW],
            &[(
                WLP019,
                &["[alpha]", "`codex`", invalid, "unknown variant host"],
            )],
        );
        assert_surviving_token_rows(&without_anchor, &clean, &[ENTRY_ROW]);

        fs::rename(project.join(invalid), project.join(valid)).unwrap();
        let with_anchor = run(project, &ALL_CODEX);
        failing_tokens(&with_anchor, &[ENTRY_ROW], &[gate]);
        assert_eq!(with_anchor.stdout, without_anchor.stdout);
    }
}

#[test]
fn tokens_accounting_reports_dependency_parameter_error_once_for_its_owner() {
    let scratch = token_probe();
    let project = scratch.path();
    write_independent_beneficiary(project, "dependencies: [beta]\n");
    write_token_fixture(
        project,
        "plugins/beta/plugin.yaml",
        "description: Beta source.\nparameters: {flag: {type: bool, default: false}}\n",
    );
    simple_role(project, "beta", "reviewer");
    write_token_fixture(project, STEP, ROLE_CALL);
    write_token_fixture(project, "plugins/delta/shared/procedure.md", ROLE_CALL);

    let clean = run(project, &ALPHA_DELTA);
    assert_clean_tokens(&clean, &[ENTRY_ROW, OTHER_ROW, REVIEWER_ROW]);

    let query = [&ALPHA_DELTA[..], &["--param", "flag=invalid"]].concat();
    let rejected = run(project, &query);
    assert_token_rows(&rejected, &[ENTRY_ROW, OTHER_ROW]);
    assert_surviving_token_rows(&rejected, &clean, &[ENTRY_ROW, OTHER_ROW]);
    assert_parameter_diagnostic(&rejected);
    let diagnostics = stderr(&rejected);
    assert!(
        diagnostics
            .lines()
            .any(|line| line.contains("[beta]") && line.contains("codex")),
        "{diagnostics}"
    );
}

#[test]
fn tokens_accounting_keeps_entry_dispatch_with_incidental_nested_skill() {
    let scratch = token_probe();
    let project = scratch.path();
    simple_role(project, "beta", "reviewer");
    write_token_fixture(project, ENTRY, format!("{ENTRY_BODY}{ROLE_CALL}"));
    let clean = run(project, &TOKEN_QUERY);
    assert_clean_tokens(&clean, &[ENTRY_ROW, REVIEWER_ROW]);

    write_token_fixture(
        project,
        "plugins/alpha/skills/entry/references/rejected/SKILL.md",
        "Inert companion.\n",
    );
    let actual = run(project, &TOKEN_QUERY);
    assert_clean_tokens(&actual, &[ENTRY_ROW, REVIEWER_ROW]);
    assert_eq!(actual.stdout, clean.stdout);
}

#[cfg(unix)]
#[test]
fn tokens_live_d13_0099_reports_required_raw_variant_seen_only_by_partial_probe() {
    use std::os::unix::fs::symlink;

    let scratch = token_probe();
    let project = scratch.path();
    simple_role(project, "alpha", "local");
    let required = "plugins/alpha/skills/entry/body.txt";
    let alias = project.join("plugins/alpha/skills/entry/variants/raw##codex.txt");
    let nested = "plugins/alpha/skills/entry/retired/SKILL.md";
    write_token_fixture(project, required, "Required text.\n");
    write_token_fixture(
        project,
        ENTRY,
        format!("{ENTRY_BODY}{{% include 'body.txt' %}}{{{{ dispatch('alpha:local') }}}}\n"),
    );
    let clean = run(project, &TOKEN_QUERY);
    assert_clean_tokens(&clean, &[ENTRY_ROW, LOCAL_ROW]);
    write_token_fixture(project, nested, "Unused nested skill.\n");
    assert_same_token_query(&run(project, &TOKEN_QUERY), &clean);

    fs::create_dir_all(alias.parent().unwrap()).unwrap();
    symlink("../body.txt", alias).unwrap();
    let partial = run(project, &TOKEN_QUERY);
    fs::remove_file(project.join(nested)).unwrap();
    let strict = run(project, &TOKEN_QUERY);
    let strict_report = stderr(&strict);
    assert_eq!(strict.status.code(), Some(1), "{strict_report}");
    assert_token_rows(&strict, &[]);
    for detail in ["weaft::compile::render", "WLP019", "raw variant"] {
        assert_eq!(strict_report.matches(detail).count(), 1, "{strict_report}");
    }

    failing_tokens(
        &partial,
        &[ENTRY_ROW],
        &[(
            WLP019,
            &["[alpha]", "codex", ENTRY, required, "raw variant templates"],
        )],
    );
    assert_surviving_token_rows(&partial, &clean, &[ENTRY_ROW]);
}

const BETA_BOOLEAN: &str =
    "description: Beta source.\nparameters: {flag: {type: bool, default: false}}\n";
const INVALID_BOOLEAN: &str = "parameter `flag` expects a bool value, got `invalid`";

#[test]
fn tokens_live_d13_0099_prefers_filtered_ordinary_dispatch_parameter_diagnostic() {
    let scratch = token_probe();
    let project = scratch.path();
    write_token_fixture(project, "plugins/beta/plugin.yaml", BETA_BOOLEAN);
    simple_role(project, "beta", "reviewer");
    delta_role(project, false);
    write_token_fixture(project, STEP, ROLE_CALL);
    let invalid = [&ALPHA_DELTA[..], &["--param", "flag=invalid"]].concat();
    let inventory_only = run(project, &invalid);
    assert_parameter_diagnostic(&inventory_only);
    assert_token_rows(&inventory_only, &[ENTRY_ROW, OTHER_ROW, INDEPENDENT_ROW]);

    write_token_fixture(project, ENTRY, format!("{ENTRY_BODY}{ROLE_CALL}"));
    let clean = run(project, &ALPHA_DELTA);
    assert_clean_tokens(
        &clean,
        &[ENTRY_ROW, OTHER_ROW, REVIEWER_ROW, INDEPENDENT_ROW],
    );
    let ordinary = run(project, &invalid);
    let survivors = [OTHER_ROW, INDEPENDENT_ROW];
    assert_eq!(ordinary.status.code(), Some(1), "{}", stderr(&ordinary));
    assert_token_rows(&ordinary, &survivors);
    assert_surviving_token_rows(&ordinary, &clean, &survivors);
    let report = stderr(&ordinary);
    let ordinary_text: String = report
        .chars()
        .filter(|ch| !ch.is_whitespace() && *ch != '│')
        .collect();
    for detail in [
        "weaft::compile::render",
        "template render failed for codex: entry",
        ENTRY,
        "parameters for beta:reviewer",
        INVALID_BOOLEAN,
    ] {
        assert_eq!(
            ordinary_text.matches(&detail.replace(' ', "")).count(),
            1,
            "{detail}: {report}",
        );
    }
    assert!(!report.contains("weaft::param::type_mismatch"), "{report}");
}

#[test]
fn tokens_live_d13_0099_reports_required_include_pruned_with_nested_skill() {
    let scratch = token_probe();
    let project = scratch.path();
    independent_followup(project);
    simple_role(project, "beta", "reviewer");
    let required = "plugins/alpha/skills/entry/retired/body.txt";
    write_token_fixture(project, required, "Required text.\n");
    write_token_fixture(
        project,
        ENTRY,
        format!("{ENTRY_BODY}{{% include 'retired/body.txt' %}}{ROLE_CALL}"),
    );
    let clean = run(project, &TOKEN_QUERY);
    assert_clean_tokens(
        &clean,
        &[ENTRY_ROW, FOLLOWUP_ROW, REVIEWER_ROW, SECOND_ROLE_ROW],
    );

    let unused = "plugins/alpha/skills/entry/unused/SKILL.md";
    write_token_fixture(project, unused, "Inert nested skill.\n");
    assert_same_token_query(&run(project, &TOKEN_QUERY), &clean);

    let rejected = "plugins/alpha/skills/entry/retired/SKILL.md";
    fs::rename(project.join(unused), project.join(rejected)).unwrap();
    let query = run(project, &TOKEN_QUERY);
    let survivors = [ENTRY_ROW, FOLLOWUP_ROW, SECOND_ROLE_ROW];
    failing_tokens(
        &query,
        &survivors,
        &[(WLT001, &["[alpha]", "codex", rejected, "nested SKILL.md"])],
    );
    assert_surviving_token_rows(&query, &clean, &survivors);
}

#[test]
fn tokens_live_d13_0099_skips_root_validation_when_hook_leaves_no_anchor() {
    let scratch = token_probe();
    let project = scratch.path();
    fs::remove_file(project.join(ENTRY)).unwrap();
    write_token_fixture(project, "plugins/beta/plugin.yaml", BETA_BOOLEAN);
    simple_role(project, "beta", "reviewer");
    delta_role(project, false);
    let survivors = [OTHER_ROW, INDEPENDENT_ROW];
    let invalid = [&ALPHA_DELTA[..], &["--param", "flag=invalid"]].concat();

    put_hook(project, HOOK_VALID);
    write_token_fixture(project, PROCEDURE, ROLE_CALL);
    let clean = run(project, &ALPHA_DELTA);
    assert_clean_tokens(&clean, &[OTHER_ROW, REVIEWER_ROW, INDEPENDENT_ROW]);
    let bad_dependency = run(project, &invalid);
    assert_parameter_diagnostic(&bad_dependency);
    assert_token_rows(&bad_dependency, &survivors);

    write_token_fixture(project, PROCEDURE, BROKEN_ROOT);
    assert_clean_tokens(&run(project, &ALPHA_DELTA), &survivors);
    write_token_fixture(project, PROCEDURE, ROLE_CALL);
    put_hook(project, HOOK_REJECTED);
    failing_tokens(&run(project, &ALPHA_DELTA), &survivors, &[HOOK_FINDING]);

    for body in [
        include_str!("fixtures/port_codex_roles/hook-prerequisites/withdrawn.json"),
        include_str!("fixtures/port_codex_roles/hook-prerequisites/empty.json"),
    ] {
        put_hook(project, body);
        write_token_fixture(project, PROCEDURE, ROLE_CALL);
        let no_anchor = run(project, &ALPHA_DELTA);
        assert_clean_tokens(&no_anchor, &survivors);
        assert_surviving_token_rows(&no_anchor, &clean, &survivors);
        assert_same_token_query(&run(project, &invalid), &no_anchor);
        write_token_fixture(project, PROCEDURE, BROKEN_ROOT);
        assert_same_token_query(&run(project, &ALPHA_DELTA), &no_anchor);
    }
    assert!(!project.join(HOOK_MARKER).exists());
}

#[test]
fn tokens_attributes_hook_only_own_role_parameter_failure() {
    let scratch = token_probe();
    let project = scratch.path();
    token_manifest(project, "codex", MARKETPLACE);
    fs::remove_file(project.join(ENTRY)).unwrap();
    write_token_fixture(
        project,
        ALPHA_MANIFEST,
        format!("{ALPHA_METADATA}parameters: {{flag: {{type: bool, default: false}}}}\n"),
    );
    simple_role(project, "alpha", "local");
    put_hook(project, HOOK_VALID);

    let valid = [&TOKEN_QUERY[..], &["--param", "flag=true"]].concat();
    assert_clean_tokens(&run(project, &valid), &[LOCAL_ROW]);

    let invalid = [&TOKEN_QUERY[..], &["--param", "flag=invalid"]].concat();
    let valid_hook = run(project, &invalid);
    // A rejected translation would diagnose separately if coercion did not stop it first.
    put_hook(project, HOOK_REJECTED);
    let rejected_hook = run(project, &invalid);
    let reports = [&valid_hook, &rejected_hook].map(|rejected| {
        assert_parameter_diagnostic(rejected);
        assert_token_rows(rejected, &[]);
        stderr(rejected)
    });
    for diagnostics in reports {
        assert!(
            diagnostics
                .lines()
                .any(|line| line.contains("[alpha] codex")),
            "missing package and host: {diagnostics}"
        );
    }
}

const DIRECT_DESCRIPTION: &str = "targets.codex.description";
const INACTIVE_DESCRIPTION: &str = "targets.codex.when.inactive.description";

fn description_override_project(excludes_codex: bool) -> tempfile::TempDir {
    let scratch = token_probe();
    let project = scratch.path();
    token_manifest(project, "codex, claude-code", MARKETPLACE);
    write_token_fixture(
        project,
        ALPHA_MANIFEST,
        format!("{ALPHA_METADATA}parameters: {{inactive: {{type: bool, default: false}}}}\n"),
    );
    let hosts = if excludes_codex {
        "  supported: [claude-code]\n"
    } else {
        ""
    };
    token_probe_role(
        project,
        "alpha",
        &format!(
            "targets:\n{hosts}  codex:\n    description: Direct description.\n    when:\n      inactive: {{description: Inactive description.}}\n"
        ),
    );
    scratch
}

fn description_findings<'a>(diagnostics: &'a str, field: &str) -> Vec<&'a str> {
    let leaf = format!("`{field}`");
    diagnostics
        .lines()
        .filter(|line| {
            line.starts_with("warning[WLC003 field-not-represented]: ") && line.contains(&leaf)
        })
        .collect()
}

fn assert_alpha_role_description(diagnostics: &str, field: &str) {
    let findings = description_findings(diagnostics, field);
    assert_eq!(
        findings.len(),
        1,
        "expected one {field} finding: {diagnostics}"
    );
    let context = if field == "description" {
        "(reviewer)"
    } else {
        "(reviewer → codex, plugins/alpha/agents/reviewer.md)"
    };
    assert_eq!(
        findings[0],
        format!(
            "warning[WLC003 field-not-represented]: [alpha] \
             weaft does not emit the authored `{field}` field for `codex` {context}"
        ),
        "{diagnostics}"
    );
}

fn assert_excluded_codex_description(field: &str) {
    let scratch = description_override_project(true);
    let diagnostics = [&["lint"][..], &["lint", "--plugin", "alpha"]].map(|args| {
        let output = run(scratch.path(), args);
        let report = stderr(&output);
        assert!(output.status.success(), "{args:?}: {report}");
        assert!(
            description_findings(&report, "description").is_empty(),
            "{args:?}: {report}"
        );
        report
    });
    for report in diagnostics {
        assert_alpha_role_description(&report, field);
    }
}

#[test]
fn lint_reports_direct_description_on_a_role_that_excludes_codex() {
    assert_excluded_codex_description(DIRECT_DESCRIPTION);
}

#[test]
fn lint_reports_inactive_description_on_a_role_that_excludes_codex() {
    assert_excluded_codex_description(INACTIVE_DESCRIPTION);
}

#[test]
fn lint_reports_each_description_once_on_an_eligible_codex_role() {
    let scratch = description_override_project(false);
    for args in [&["lint"][..], &["lint", "--plugin", "alpha"]] {
        let output = run(scratch.path(), args);
        let diagnostics = stderr(&output);
        assert!(output.status.success(), "{args:?}: {diagnostics}");
        for field in ["description", DIRECT_DESCRIPTION, INACTIVE_DESCRIPTION] {
            assert_alpha_role_description(&diagnostics, field);
        }
    }
}

fn shadowed_role_project() -> tempfile::TempDir {
    let scratch = token_probe();
    let project = scratch.path();
    token_manifest(project, "codex", MARKETPLACE);
    simple_role(project, "alpha", "local");
    simple_role(project, "beta", "reviewer");
    simple_role(project, "gamma", "reviewer");
    simple_role(project, "gamma", "dependency-only");
    for (plugin, dependencies) in [("beta", "dependencies: [gamma]\n"), ("gamma", "")] {
        write_token_fixture(
            project,
            &format!("plugins/{plugin}/plugin.yaml"),
            format!(
                "description: {plugin} package.\nversion: 1.0.0\nauthor: {{name: Test}}\n{dependencies}"
            ),
        );
        write_token_fixture(
            project,
            &format!("plugins/{plugin}/skills/entry/SKILL.md"),
            ENTRY_BODY,
        );
    }
    scratch
}

#[test]
fn full_build_accepts_shadowed_dependency_roles() {
    let scratch = shadowed_role_project();
    let project = scratch.path();
    let out = project.join("out");
    let output = run(project, &["build", "--out", out.to_str().unwrap()]);
    assert!(output.status.success(), "{}", stderr(&output));
    let codex = out.join("codex");
    for path in [
        "plugins/alpha/roles/local.md",
        "plugins/beta/roles/reviewer.md",
        "plugins/gamma/roles/reviewer.md",
        "plugins/gamma/roles/dependency-only.md",
        ".agents/plugins/marketplace.json",
    ] {
        assert!(codex.join(path).is_file(), "missing {path}");
    }
    assert!(!codex.join("plugins/beta/roles/dependency-only.md").exists());
}

fn assert_filtered_shadowed_roles(command: &str) {
    let scratch = shadowed_role_project();
    let project = scratch.path();
    for path in [
        "plugins/beta/agents/reviewer.md",
        "plugins/beta/skills/entry/SKILL.md",
    ] {
        let source = fs::read_to_string(project.join(path)).unwrap();
        write_token_fixture(
            project,
            path,
            format!("{source}{{{{ excluded_beta_body }}}}\n"),
        );
    }
    let out = project.join("out");
    let mut args = vec![command, "--plugin", "alpha"];
    if command == "build" {
        args.extend(["--out", out.to_str().unwrap()]);
    }
    let output = run(project, &args);
    let diagnostics = stderr(&output);
    assert!(!diagnostics.contains("excluded_beta_body"), "{diagnostics}");
    assert!(!diagnostics.contains("WLP015"), "{diagnostics}");
    assert!(output.status.success(), "{diagnostics}");
    match command {
        "build" => {
            let codex = out.join("codex");
            assert_eq!(
                fs::read_to_string(codex.join("plugins/alpha/roles/local.md")).unwrap(),
                "local prompt.\n"
            );
            for path in [
                "plugins/beta",
                "plugins/gamma",
                ".agents/plugins/marketplace.json",
            ] {
                assert!(!codex.join(path).exists(), "unexpected {path}");
            }
        },
        "preview" => {
            let preview = String::from_utf8(output.stdout).unwrap();
            assert!(
                preview.contains("plugins/alpha/roles/local.md"),
                "{preview}"
            );
            for path in ["plugins/beta", "plugins/gamma", "marketplace.json"] {
                assert!(!preview.contains(path), "{preview}");
            }
        },
        "lint" => {
            assert_eq!(
                description_findings(&diagnostics, "description"),
                ["warning[WLC003 field-not-represented]: [alpha] \
                  weaft does not emit the authored `description` field for `codex` (local)"],
                "{diagnostics}"
            );
        },
        _ => unreachable!("unexpected command {command}"),
    }
}

#[test]
fn filtered_build_accepts_excluded_shadowed_role_reservations() {
    assert_filtered_shadowed_roles("build");
}

#[test]
fn filtered_preview_accepts_excluded_shadowed_role_reservations() {
    assert_filtered_shadowed_roles("preview");
}

#[test]
fn filtered_lint_accepts_excluded_shadowed_role_reservations() {
    assert_filtered_shadowed_roles("lint");
}

const NESTED_ROLE_CLAIM: &str = "---\nname: dependency-only.md/nested\ndescription: Nested claim.\n---\n{{ excluded_beta_body }}\n";

#[test]
fn filtered_preview_keeps_distinct_dependency_only_role_reservation() {
    let scratch = shadowed_role_project();
    let project = scratch.path();
    fs::remove_file(project.join("plugins/gamma/agents/reviewer.md")).unwrap();
    // Separate package roots do not overlap. Construct a file/directory conflict within beta.
    write_token_fixture(
        project,
        "plugins/beta/agents/reviewer.md",
        NESTED_ROLE_CLAIM,
    );

    let output = run(project, &["preview", "--plugin", "alpha"]);
    assert_dependency_only_role_collision(&output);
}

#[test]
fn filtered_preview_keeps_dependency_only_collision_when_roles_shadow() {
    let scratch = shadowed_role_project();
    let project = scratch.path();
    write_token_fixture(project, "plugins/beta/agents/nested.md", NESTED_ROLE_CLAIM);
    write_token_fixture(
        project,
        "plugins/beta/agents/nested-reviewer.md",
        NESTED_ROLE_CLAIM.replace("dependency-only.md/nested", "reviewer.md/nested"),
    );

    let output = run(project, &["preview", "--plugin", "alpha"]);
    let diagnostics = assert_dependency_only_role_collision(&output);
    let reviewer_collisions = diagnostics.lines().filter(|line| {
        line.starts_with("error[WLP015 duplicate]:")
            && line.contains("`plugins/beta/roles/reviewer.md`")
    });
    let genuine = reviewer_collisions
        .clone()
        .filter(|line| {
            line.contains(
                "`plugins/beta/roles/reviewer.md` is written as a file on `codex`, \
                 but `plugins/beta/roles/reviewer.md/nested.md` needs it as a directory",
            )
        })
        .count();
    assert!(
        genuine > 0,
        "missing reviewer file/directory collision: {diagnostics}"
    );
    assert_eq!(
        reviewer_collisions.count(),
        genuine,
        "shadowed reviewer produced a phantom collision: {diagnostics}"
    );
    assert_eq!(
        genuine, 1,
        "expected one reviewer file/directory collision: {diagnostics}"
    );
}

fn assert_dependency_only_role_collision(output: &Output) -> String {
    let diagnostics = stderr(output);
    assert_eq!(output.status.code(), Some(1), "{diagnostics}");
    let collisions: Vec<_> = diagnostics
        .lines()
        .filter(|line| {
            line.contains("[WLP015 ") && line.contains("`plugins/beta/roles/dependency-only.md`")
        })
        .collect();
    assert_eq!(collisions.len(), 1, "{diagnostics}");
    assert!(
        collisions[0].starts_with("error[WLP015 duplicate]:")
            && collisions[0].contains(
                "`plugins/beta/roles/dependency-only.md` is written as a file on `codex`, \
                 but `plugins/beta/roles/dependency-only.md/nested.md` needs it as a directory",
            ),
        "{diagnostics}"
    );
    assert!(!diagnostics.contains("excluded_beta_body"), "{diagnostics}");
    assert!(output.stdout.is_empty());
    diagnostics
}

#[test]
fn tokens_ignores_incidental_root_error_in_roleless_packages() {
    let scratch = token_probe();
    let project = scratch.path();
    simple_role(project, "beta", "reviewer");
    delta_role(project, false);
    for (anchor, rows) in [
        (ENTRY_ROW, &[ENTRY_ROW, OTHER_ROW, INDEPENDENT_ROW][..]),
        ("hook", &[OTHER_ROW, INDEPENDENT_ROW][..]),
    ] {
        if anchor == "hook" {
            fs::remove_file(project.join(ENTRY)).unwrap();
            put_hook(project, HOOK_VALID);
        }
        write_token_fixture(project, PROCEDURE, "Procedure.\n");
        let clean = run(project, &ALPHA_DELTA);
        assert_clean_tokens(&clean, rows);
        write_token_fixture(project, PROCEDURE, BROKEN_ROOT);
        let incidental = run(project, &ALPHA_DELTA);
        assert_eq!(incidental.status, clean.status, "{}", stderr(&incidental));
        assert_eq!(incidental.stdout, clean.stdout);
        assert_eq!(incidental.stderr, clean.stderr);
    }
}

#[test]
fn tokens_reports_only_the_requested_root_error_without_eligible_claims() {
    let scratch = token_probe();
    let project = scratch.path();
    let clean = run(project, &TOKEN_QUERY);
    assert_clean_tokens(&clean, &[ENTRY_ROW]);
    let first = "plugins/alpha/shared/first.md";
    let second = "plugins/alpha/shared/second.md";
    for (lookup, incidental) in [(first, second), (second, first)] {
        write_token_fixture(project, lookup, MISSING_CALL);
        write_token_fixture(project, incidental, BROKEN_ROOT);
        let output = run(project, &TOKEN_QUERY);
        failing_tokens(&output, &[ENTRY_ROW], &[(WLT001, &[lookup, "beta:absent"])]);
        assert_eq!(output.stdout, clean.stdout);
    }
}

const RAW_VARIANT: &str = "plugins/alpha/skills/entry/references/payload##codex.bin";
const RAW_DESTINATION: &str = "plugins/alpha/skills/entry/references/payload.bin";

#[test]
fn tokens_keeps_selected_raw_companion_collision_per_beneficiary() {
    let scratch = token_probe();
    let project = scratch.path();
    token_manifest(project, "codex", MARKETPLACE);
    simple_role(project, "beta", "reviewer");
    delta_role(project, false);
    write_token_fixture(project, ENTRY, format!("{ENTRY_BODY}{ROLE_CALL}"));
    write_token_fixture(project, RAW_VARIANT, b"raw payload");
    let clean = run(project, &ALL_CODEX);
    assert_clean_tokens(
        &clean,
        &[ENTRY_ROW, OTHER_ROW, REVIEWER_ROW, INDEPENDENT_ROW],
    );

    let legacy = "plugins/alpha/assets/references/payload.bin";
    write_token_fixture(project, legacy, b"legacy payload");
    let rejected = run(project, &ALL_CODEX);
    let survivors = &[ENTRY_ROW, OTHER_ROW, INDEPENDENT_ROW];
    failing_tokens(
        &rejected,
        survivors,
        &[(
            "error[WLP015 ",
            &["codex", RAW_VARIANT, legacy, RAW_DESTINATION],
        )],
    );
    assert_surviving_token_rows(&rejected, &clean, survivors);
}

#[test]
fn tokens_raw_companion_size_keeps_inventory_and_build_bytes() {
    let scratch = token_probe();
    let project = scratch.path();
    let payload = b"\x00raw payload\xff";
    write_token_fixture(project, RAW_VARIANT, payload);
    let small = run(project, &TOKEN_QUERY);
    assert_clean_tokens(&small, &[ENTRY_ROW]);
    let out = tempfile::tempdir().unwrap();
    let built = run(
        project,
        &[
            "build",
            "--target",
            "codex",
            "--plugin",
            "alpha",
            "--out",
            out.path().to_str().unwrap(),
        ],
    );
    assert!(built.status.success(), "{}", stderr(&built));
    assert_eq!(
        fs::read(out.path().join("codex").join(RAW_DESTINATION)).unwrap(),
        payload
    );

    fs::OpenOptions::new()
        .write(true)
        .open(project.join(RAW_VARIANT))
        .unwrap()
        .set_len(1024 * 1024)
        .unwrap();
    let larger = run(project, &TOKEN_QUERY);
    assert_eq!(larger.status, small.status);
    assert_eq!(larger.stderr, small.stderr);
    assert_eq!(larger.stdout, small.stdout);
}

#[test]
fn artifact_when_filters_dependency_role_candidates() {
    let scratch = token_probe();
    let project = scratch.path();
    token_probe_role(project, "beta", "when: 'host.id == \"claude-code\"'\n");
    write_token_fixture(
        project,
        "plugins/gamma/agents/reviewer.md",
        "---\nname: reviewer\ndescription: Alternate reviewer.\nwhen: 'host.id == \"codex\"'\n---\nAlternate reviewer body.\n",
    );
    write_token_fixture(project, STEP, "{{ dispatch('reviewer') }}\n");

    let preview = run(project, &TOKEN_PREVIEW);
    assert!(preview.status.success(), "{}", stderr(&preview));
    let rendered = String::from_utf8(preview.stdout).unwrap();
    assert!(rendered.contains("Alternate reviewer body."), "{rendered}");
    assert!(!rendered.contains("Role body."), "{rendered}");
    assert_clean_tokens(
        &run(project, &TOKEN_QUERY),
        &[ENTRY_ROW, "[gamma] reviewer (subagent)"],
    );

    write_token_fixture(project, STEP, ROLE_CALL);
    for args in [TOKEN_PREVIEW, TOKEN_QUERY] {
        let output = run(project, &args);
        let diagnostics = stderr(&output);
        assert_eq!(output.status.code(), Some(1), "{diagnostics}");
        assert!(diagnostics.contains("beta:reviewer"), "{diagnostics}");
        if args == TOKEN_QUERY {
            assert_token_rows(&output, &[ENTRY_ROW]);
        }
    }
}

#[test]
fn artifact_when_gates_package_membership() {
    let scratch = tempfile::tempdir().unwrap();
    let project = scratch.path();
    copy_tree(&fixture("inventory"), project);
    let plugin = project.join("plugins/delta/plugin.yaml");
    let yaml = fs::read_to_string(&plugin).unwrap();
    fs::write(
        plugin,
        format!("{yaml}parameters: {{ship: {{type: bool, default: false}}}}\n"),
    )
    .unwrap();
    let skill = project.join("plugins/delta/skills/other/SKILL.md");
    let markdown = fs::read_to_string(&skill).unwrap();
    fs::write(
        skill,
        markdown.replacen("---\n", "---\nwhen: params.ship\n", 1),
    )
    .unwrap();

    for ship in [false, true] {
        let out = tempfile::tempdir().unwrap();
        let param = format!("ship={ship}");
        let build = run(
            project,
            &[
                "build",
                "--param",
                &param,
                "--out",
                out.path().to_str().unwrap(),
            ],
        );
        assert!(build.status.success(), "{}", stderr(&build));
        let codex = out.path().join("codex");
        let marketplace =
            fs::read_to_string(codex.join(".agents/plugins/marketplace.json")).unwrap();
        let marketplace: serde_json::Value = serde_json::from_str(&marketplace).unwrap();
        let entries = marketplace["plugins"].as_array().unwrap();
        assert!(entries.iter().any(|entry| entry["name"] == "alpha"));
        assert_eq!(entries.iter().any(|entry| entry["name"] == "delta"), ship);
        assert_eq!(codex.join("plugins/delta").exists(), ship);
    }
}
