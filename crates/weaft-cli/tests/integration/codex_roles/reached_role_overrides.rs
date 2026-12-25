use super::*;

use weaft_hosts::capability::CODEX;
use weaft_hosts::tokens;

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

    assert_eq!(tokens::count(&body, CODEX.tokenizer), 219);
    assert_eq!(reviewer, ["  [beta] reviewer (subagent): 219 (no budget)"]);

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
    let expected = [
        ("alpha", "local", 285),
        ("beta", "companion", 5),
        ("beta", "procedure", 4),
        ("beta", "reviewer", 219),
        ("gamma", "leaf", 3),
    ]
    .map(|(owner, name, count)| {
        let shipped = out
            .path()
            .join(format!("codex/plugins/alpha/roles/{name}.md"));
        let body = fs::read_to_string(shipped).unwrap();
        assert_eq!(tokens::count(&body, CODEX.tokenizer), count, "{name}");
        format!("  [{owner}] {name} (subagent): {count} (no budget)")
    });
    assert_eq!(rows, expected);
}

#[test]
fn unfiltered_tokens_omits_orphan_role() {
    let output = run(&fixture("orphan"), &["tokens"]);
    assert!(output.status.success(), "{}", stderr(&output));
    let report = String::from_utf8(output.stdout).unwrap();
    assert!(!report.contains("lone (subagent):"), "{report}");
    assert!(report.starts_with("OpenAI Codex (codex):\n"), "{report}");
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
