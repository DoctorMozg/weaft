use super::*;

#[cfg(unix)]
use crate::support::template_imports::flat_stderr;

fn default_approval_gate(t3: &str) -> String {
    t3.lines()
        .map(|line| {
            if let Some((common, _)) = line.split_once(" **Under T3 Code**") {
                common.to_owned()
            } else {
                line.replace("; through `send_to_user` on T3 Code, see below", "")
            }
        })
        .collect::<Vec<_>>()
        .join("\n")
}

fn assert_legacy_content(actual: &str, expected: &str, context: &str) {
    assert!(
        !actual.contains("{%") && !actual.contains("{{") && !actual.contains("fragments/h.j2"),
        "{context}"
    );
    let actual: Vec<_> = actual.trim().lines().map(str::trim_end).collect();
    let expected: Vec<_> = expected.trim().lines().map(str::trim_end).collect();
    for (i, (actual_line, expected_line)) in actual.iter().zip(&expected).enumerate() {
        assert_eq!(actual_line, expected_line, "{context} line {}", i + 1);
    }
    assert_eq!(
        actual.len(),
        expected.len(),
        "{context}: expected complete content"
    );
}

#[test]
fn ineligible_root_markdown_does_not_resolve_plugin_local_parameters() {
    let project = Collection::new("cursor, codex");
    project.write(
        "plugins/guide/plugin.yaml",
        format!("{META}parameters:\n  ship_guide: {{type: bool, default: true}}\n"),
    );
    project.write(
        "plugins/guide/shared/guide.md",
        "---\nwhen: params.ship_guide\n---\nRendered for {{ host.id }}.\n",
    );
    let invalid = ["--param", "ship_guide=maybe"];
    for host in ["cursor", "codex"] {
        let run = project.cmd("build", host).args(invalid).assert().success();
        let log = stderr(run.get_output());
        assert!(!log.contains("type_mismatch"), "{host}: {log}");
        assert!(
            project
                .0
                .join(format!("out/{host}/plugins/review"))
                .is_dir()
        );
        assert!(!project.0.join(format!("out/{host}/plugins/guide")).exists());
    }

    project.write("plugins/guide/skills/review/SKILL.md", SKILL);
    let run = project.cmd("build", "codex").args(invalid).assert().code(1);
    let log = stderr(run.get_output());
    assert!(
        log.contains("weaft::param::type_mismatch")
            && log.contains("parameter `ship_guide` expects a bool value, got `maybe`"),
        "{log}"
    );
    project
        .cmd("build", "codex")
        .args(["--param", "ship_guide=true"])
        .assert()
        .success();
    assert_eq!(
        project.file("out/codex/plugins/guide/shared/guide.md"),
        b"Rendered for codex.\n"
    );
}

#[test]
#[expect(
    clippy::too_many_lines,
    reason = "checks the same package contract for both parameter values"
)]
fn last_root_companion_changes_presence_without_changing_package_eligibility() {
    let project = Collection::new("claude-code");
    let parameters = format!("{META}parameters:\n  ship_guide: {{type: bool, default: true}}\n");
    let guide = "---\nwhen: params.ship_guide\n---\nRendered for {{ host.id }}.\n";
    project.root_file("plugin.yaml", &parameters);
    project.root_file("shared/guide.md", guide);
    project.write("plugins/empty/plugin.yaml", parameters);
    project.write("plugins/empty/shared/guide.md", guide);
    let package_manifest = "plugins/review/.claude-plugin/plugin.json";
    let marketplace = ".claude-plugin/marketplace.json";
    let emitted = "plugins/review/shared/guide.md";
    for state in [true, false] {
        let out = format!("fresh-{state}");
        let param = format!("ship_guide={state}");
        let command = |flag: &str| {
            let mut command = weaft();
            command.current_dir(&project.0).args([
                "build",
                "--target",
                "claude-code",
                "--out",
                &out,
                "--param",
                &param,
                flag,
            ]);
            command
        };
        command("--sourcemap").assert().success();
        command("--zip").assert().success();
        let zip = read_stored_zip(&project.0.join(format!("{out}/claude-code.zip")));
        let dir = inventory(&project.0.join(format!("{out}/claude-code")));
        let expected = state.then_some(b"Rendered for claude-code.\n".as_slice());
        for files in [dir, zip] {
            assert_eq!(files.get(emitted).and_then(Option::as_deref), expected);
            assert!(files[package_manifest].is_some(), "{files:?}");
            assert!(
                !files.keys().any(|path| path.starts_with("plugins/empty/")),
                "{files:?}"
            );
            let index: Value =
                serde_json::from_slice(files[marketplace].as_ref().unwrap()).unwrap();
            assert_eq!(index["plugins"].as_array().unwrap().len(), 1, "{index}");
            assert_eq!(index["plugins"][0]["name"], "review");
        }
        let preview = project
            .cmd("preview", "claude-code")
            .args(["--param", &param])
            .assert()
            .success();
        let output = stdout(preview.get_output());
        assert!(
            output.contains(package_manifest) && output.contains(marketplace),
            "{output}"
        );
        assert!(!output.contains("plugins/empty"), "{output}");
        if state {
            assert!(output.contains("Rendered for claude-code."), "{output}");
        } else {
            assert!(
                output.lines().any(|line| line.contains(emitted)
                    && line.contains("omitted: when params.ship_guide is false")),
                "{output}"
            );
        }
    }
}

#[test]
fn plugin_root_link_targets_are_checked_from_rendered_selected_files() {
    let project = Collection::new("claude-code, codex");
    project.root_file(
        "shared/guide.md",
        "Read [the helper](../scripts/{{ 'only.sh' }}).\n",
    );
    project.root_file("scripts/only##codex.sh", "#!/bin/sh\n");
    let run = project.cmd("lint", "codex").assert().success();
    let log = stderr(run.get_output());
    let findings: Vec<_> = log.lines().filter(|line| line.contains("WLX006")).collect();
    assert_eq!(findings.len(), 1, "{log}");
    assert!(
        findings[0].contains("only.sh")
            && findings[0].contains("claude-code")
            && findings[0].contains("plugins/review/shared/guide.md"),
        "{log}"
    );

    project.root_file(
        "shared/guide.md",
        "{% if host.id == 'codex' %}Read [the helper](../scripts/{{ 'only.sh' }}).{% endif %}\n",
    );
    let run = project.cmd("lint", "codex").assert().success();
    let log = stderr(run.get_output());
    assert!(!log.contains("WLX006"), "{log}");
}

#[test]
fn hook_lint_reads_planned_root_script_bytes_permissions_and_source_path() {
    let project = Collection::new("claude-code");
    let manifest = String::from_utf8(project.file("weaft.yaml")).unwrap();
    project.write("weaft.yaml", format!("{manifest}settings:\n  hooks:\n    PreToolUse:\n      - matcher: Bash\n        hooks:\n          - type: command\n            shell: bash\n            command: '\"${{CLAUDE_PROJECT_DIR}}/plugins/review/scripts/run.sh\"'\n          - type: command\n            shell: bash\n            command: '\"${{CLAUDE_PROJECT_DIR}}/plugins/review/shared/no-execute\"'\n          - type: command\n            shell: bash\n            command: '\"${{CLAUDE_PROJECT_DIR}}/plugins/review/bin/run\"'\n"));
    project.root_file("scripts/run.sh", "#!/bin/bash\nexit 0\n");
    project.root_file(
        "scripts/run##claude-code.sh",
        "#!/bin/bash\necho ${CLAUDE_PLUGIN_ROOT}\n",
    );
    project.root_file("shared/no-execute##claude-code", "#!/bin/bash\nexit 0\n");
    project.root_file("bin/run", "#!/bin/bash\nexit 0\n");

    let run = project.cmd("lint", "claude-code").assert().success();
    let log = stderr(run.get_output());
    assert!(
        log.lines().any(|line| line.contains("WLH003")
            && line.contains("scripts/run.sh")
            && line.contains("unquoted hook root")),
        "{log}"
    );
    let paths: Vec<_> = log.lines().filter(|line| line.contains("WLH002")).collect();
    assert_eq!(paths.len(), 1, "{log}");
    assert!(
        paths
            .iter()
            .any(|line| line.contains("shared/no-execute") && line.contains("execute bit")),
        "{log}"
    );
    assert!(
        log.lines()
            .any(|line| line.contains("plugin-entry-skipped") && line.contains("bin")),
        "{log}"
    );
    assert!(log.contains("shared/no-execute##claude-code"), "{log}");
}

#[test]
fn hook_lint_reads_rendered_root_markdown_bytes_and_planned_execute_bits() {
    let project = Collection::new("claude-code");
    let manifest = String::from_utf8(project.file("weaft.yaml")).unwrap();
    let hooks = r#"settings:
  hooks:
    PreToolUse:
      - matcher: Bash
        hooks:
          - type: command
            shell: bash
            command: '"${CLAUDE_PROJECT_DIR}/plugins/review/shared/guide.md"'
          - type: command
            shell: bash
            command: '"${CLAUDE_PROJECT_DIR}/plugins/review/shared/scripts/guide.md"'
"#;
    project.write("weaft.yaml", format!("{manifest}{hooks}"));
    // Only rendering makes the shebang recognizable by the hook linter.
    let script = "#!/bin/{{ 'bash' if host.id == 'claude-code' else 'false' }}\necho ${CLAUDE_PLUGIN_ROOT}\n";
    project.root_file("shared/guide.md", script);
    project.root_file("shared/scripts/guide.md", script);

    let run = project.cmd("lint", "claude-code").assert().success();
    let log = stderr(run.get_output());
    let executable = "plugins/review/shared/scripts/guide.md";
    for path in ["plugins/review/shared/guide.md", executable] {
        assert!(
            log.lines().any(|line| line.starts_with("warning[WLH003 ")
                && line.contains(&format!("`{path}` line 2 expands an unquoted hook root"))),
            "{path}: {log}"
        );
    }
    assert!(
        log.lines().any(|line| line.starts_with("warning[WLH002 ")
            && line.contains(
                "direct hook script `plugins/review/shared/guide.md` has no Unix execute bit"
            )),
        "{log}"
    );
    assert!(
        !log.lines()
            .any(|line| line.starts_with("warning[WLH002 ") && line.contains(executable)),
        "{log}"
    );
}

#[test]
#[expect(
    clippy::too_many_lines,
    reason = "compares four documents across the two host and parameter dimensions"
)]
fn pinned_port_root_markdown_keeps_legacy_workflow_content_per_host_and_parameter() {
    const HOST: &str = "mz-base/shared/host-t3.md";
    const GATE: &str = "mz-gov/shared/approval-gate.md";
    const REPORT: &str = "mz-dev-git/references/branch_review_report.md";
    const WAVE: &str = "mz-dev-git/references/branch_review_wave_b.md";
    let fixtures =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/port_plugin_files");
    let project = Collection::new("claude-code, codex");
    let manifest = String::from_utf8(project.file("weaft.yaml")).unwrap();
    project.write(
        "weaft.yaml",
        format!("{manifest}parameters:\n  t3: {{type: bool, default: false}}\n"),
    );
    for plugin in ["mz-base", "mz-gov", "mz-dev-git"] {
        project.plugin(plugin, true);
    }
    for path in [HOST, GATE, REPORT, WAVE] {
        project.write(
            &format!("plugins/{path}"),
            fs::read(fixtures.join("authored").join(path)).unwrap(),
        );
    }
    project.write(
        "fragments/h.j2",
        fs::read(fixtures.join("authored/fragments/h.j2")).unwrap(),
    );

    for host in ["claude-code", "codex"] {
        let host_expectations = fixtures.join("expected").join(host);
        let gate = fs::read_to_string(host_expectations.join("approval-gate.md")).unwrap();
        let host_notes = fs::read_to_string(host_expectations.join("host-t3.md")).unwrap();
        let report = fs::read_to_string(fixtures.join("expected/branch_review_report.md")).unwrap();
        let mut wave =
            fs::read_to_string(fixtures.join("expected/branch_review_wave_b.md")).unwrap();
        if host == "codex" {
            wave = wave
                .replace("${CLAUDE_PLUGIN_ROOT}", "${PLUGIN_ROOT}")
                .replace("model **opus**", "model **gpt-6.2-sol**");
        }
        for enabled in [false, true] {
            let out = format!("parity-{host}-{enabled}");
            let mut command = weaft();
            command
                .current_dir(&project.0)
                .args(["build", "--target", host, "--out", &out]);
            if enabled {
                command.args(["--param", "t3=true"]);
            }
            command.assert().success();
            let package = project.0.join(out).join(host).join("plugins");
            let expected_gate = if enabled {
                gate.clone()
            } else {
                default_approval_gate(&gate)
            };
            for (path, expected) in [(GATE, &expected_gate), (REPORT, &report), (WAVE, &wave)] {
                let actual = fs::read_to_string(package.join(path))
                    .unwrap_or_else(|error| panic!("{host}/{enabled}/{path}: {error}"));
                assert_legacy_content(&actual, expected, &format!("{host}/{enabled}/{path}"));
            }
            if enabled {
                let actual = fs::read_to_string(package.join(HOST)).unwrap();
                assert_legacy_content(&actual, &host_notes, host);
            } else {
                assert!(
                    !package.join(HOST).exists(),
                    "{host}: {HOST} must be physically absent"
                );
            }
        }
    }
}

#[cfg(unix)]
#[test]
fn root_files_dereference_only_contained_symlinks_in_shipping_and_template_loading() {
    use std::os::unix::fs::symlink;

    let project = Collection::new("claude-code");
    let review = project.0.join("plugins/review");
    project.root_file("partials/local.md", "Local notes for {{ host.id }}.\n");
    project.root_file("shared/guide.md", "{% include 'partials/alias.md' %}\n");
    project.root_file("shared/raw.txt", b"Raw notes.\r\n");
    symlink("local.md", review.join("partials/alias.md")).unwrap();
    symlink("raw.txt", review.join("shared/alias.txt")).unwrap();
    project.cmd("build", "claude-code").assert().success();
    let output = project.0.join("out/claude-code/plugins/review/shared");
    assert!(
        fs::symlink_metadata(output.join("alias.txt"))
            .unwrap()
            .file_type()
            .is_file()
    );
    assert_eq!(
        fs::read(output.join("alias.txt")).unwrap(),
        b"Raw notes.\r\n"
    );
    let guide = fs::read_to_string(output.join("guide.md")).unwrap();
    assert!(guide.contains("Local notes for claude-code."), "{guide}");

    project.plugin("sibling", true);
    project.write(
        "plugins/sibling/private/foreign.j2",
        "{% set secret = 'foreign' %}\n",
    );
    fs::create_dir(review.join("private")).unwrap();
    symlink(
        "../../sibling/private/foreign.j2",
        review.join("private/alias.j2"),
    )
    .unwrap();
    project.root_file(
        "shared/guide.md",
        "{% import 'private/alias.j2' as foreign %}{{ foreign.secret }}\n",
    );
    let run = project.cmd("build", "claude-code").assert().code(1);
    let log = flat_stderr(run.get_output());
    assert!(
        log.contains(
            "claude-code: render error in `plugins/review/shared/guide.md` \
             template render failed for claude-code: plugins/review/shared/guide.md \
             invalid operation: template `private/alias.j2` resolves outside the plugin \
             to `sibling/private/foreign.j2`"
        ),
        "{log}"
    );
}

#[cfg(unix)]
#[test]
fn root_file_walk_rejects_sibling_links_external_links_and_directory_cycles() {
    use std::os::unix::fs::symlink;

    for (link, source, reason) in [
        (
            "shared/sibling.txt",
            "../../sibling/shared/foreign.txt",
            "resolves outside the unit",
        ),
        (
            "shared/external.txt",
            "../../../outside.txt",
            "resolves outside the unit",
        ),
        ("shared/cycle", ".", "companion directory cycle"),
    ] {
        let project = Collection::new("claude-code");
        project.plugin("sibling", true);
        project.write("plugins/sibling/shared/foreign.txt", "Outside owner.");
        project.write("plugins/review/shared/local.txt", "Inside owner.");
        let outside = Scratch::new();
        let target = outside.join("outside.txt");
        write(&target, "Outside project.");
        let source = if source == "../../../outside.txt" {
            target.as_path()
        } else {
            std::path::Path::new(source)
        };
        symlink(source, project.0.join("plugins/review").join(link)).unwrap();
        let run = project
            .cmd("build", "claude-code")
            .timeout(std::time::Duration::from_secs(15))
            .assert()
            .code(1);
        let log = flat_stderr(run.get_output());
        assert!(
            log.contains(&format!(
                "plugin `review`: cannot read ./plugins/review/{link}: {reason}"
            )),
            "{link}: {log}"
        );
        assert!(!project.0.join("out/claude-code").exists());
    }
}
