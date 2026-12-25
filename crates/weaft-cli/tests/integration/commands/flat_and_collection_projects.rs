use super::*;

// --- Plugin collection regressions: bare manifest & project-root containment ---

/// Create a minimal plugin collection fixture targeting `claude-code` with one plugin (`alpha`)
/// containing one directory skill (`greeter`) whose body is `skill_body`.
fn collection_fixture(tag: &str, skill_body: &str) -> crate::support::Scratch {
    let root = tmp_dir(tag);
    std::fs::create_dir_all(root.join("plugins/alpha/skills/greeter")).unwrap();
    std::fs::write(
        root.join("weaft.yaml"),
        format!(
            "name: {tag}\nversion: 0.1.0\ndescription: Test collection.\n\
             plugins_dir: plugins\ntargets:\n  supported:\n    - claude-code\n\
             marketplace:\n  name: test-market\n  owner:\n    name: test-owner\n"
        ),
    )
    .unwrap();
    std::fs::write(
        root.join("plugins/alpha/plugin.yaml"),
        "description: Plugin alpha.\nversion: 1.0.0\nauthor:\n  name: test-owner\n",
    )
    .unwrap();
    std::fs::write(
        root.join("plugins/alpha/skills/greeter/SKILL.md"),
        format!("---\nname: greeter\ndescription: a collection skill.\n---\n{skill_body}"),
    )
    .unwrap();
    root
}

/// Assert that no file anywhere under `dir` contains `sentinel` (and handle a missing `dir`
/// cleanly, since a rejected build may emit nothing).
#[cfg(unix)]
fn assert_no_file_contains(dir: &std::path::Path, sentinel: &str) {
    fn walk(dir: &std::path::Path, sentinel: &str) {
        let Ok(entries) = std::fs::read_dir(dir) else {
            return;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                walk(&path, sentinel);
            } else if let Ok(bytes) = std::fs::read(&path) {
                let text = String::from_utf8_lossy(&bytes);
                assert!(
                    !text.contains(sentinel),
                    "emitted file {} must not contain external sentinel {sentinel:?}",
                    path.display(),
                );
            }
        }
    }
    walk(dir, sentinel);
}

#[test]
fn lint_config_bare_allowance_requires_one_declaration() {
    let root = lint_config_drop_fixture("lint-config-duplicate-artifact");
    let source = root.join("plugins/demo/agents/x.md");
    std::fs::copy(source, root.join("plugins/demo/agents/second.md")).unwrap();
    std::fs::remove_dir_all(root.join("plugins/demo/skills")).unwrap();
    add_lint_config(&root, "{allow: {WLC001: [x]}}");

    let stderr = lint_with_config(&root, false, false);
    assert!(
        stderr.contains("error[WLF001") && stderr.contains("subagent:x"),
        "{stderr}"
    );
    assert!(stderr.contains("error[WLX001"), "{stderr}");
    assert_eq!(
        stderr
            .lines()
            .filter(|line| line.starts_with("warning[WLC001 dropped]")
                && line.contains("subagent `x` targets"))
            .count(),
        2,
        "{stderr}"
    );
    std::fs::remove_dir_all(root).unwrap();
}

/// An explicit `--target` compiles a flat project for a known host even when `supported` omits it
/// (`select_targets`). Plugin narrowing must not change this rule for flat projects.
#[test]
fn flat_explicit_target_outside_supported_still_compiles() {
    let root = project_with_one_skill("flat-explicit-target", "claude-code");
    let out = root.with_extension("dist");
    drop(std::fs::remove_dir_all(&out));

    weaft()
        .args(["build", "--target", "cursor", "--manifest-path"])
        .arg(&root)
        .arg("--out")
        .arg(&out)
        .assert()
        .success();
    assert!(
        out.join("cursor/rules/cleaner.mdc").is_file(),
        "cursor rule must be written"
    );

    for sub in ["preview", "tokens"] {
        weaft()
            .args([sub, "--target", "cursor", "--manifest-path"])
            .arg(&root)
            .assert()
            .success()
            .stdout(predicate::str::contains("cleaner"));
    }

    drop(std::fs::remove_dir_all(&root));
    drop(std::fs::remove_dir_all(&out));
}

#[test]
fn flat_param_error_precedes_target_selection() {
    let root = tmp_dir("flat-param-first");
    std::fs::create_dir_all(&root).unwrap();
    std::fs::write(
        root.join("weaft.yaml"),
        "name: p\nversion: 0.1.0\nparameters:\n  strict:\n    type: bool\n",
    )
    .unwrap();
    for sub in ["build", "preview", "tokens"] {
        let mut cmd = weaft();
        cmd.args([
            sub,
            "--target",
            "nope",
            "--param",
            "strict=maybe",
            "--manifest-path",
        ])
        .arg(&root);
        if sub == "build" {
            cmd.arg("--out").arg(root.join("dist"));
        }
        let assert = cmd.assert().failure();
        let stderr = String::from_utf8_lossy(&assert.get_output().stderr).into_owned();
        assert!(
            stderr.contains("weaft::param::type_mismatch"),
            "{sub}: the bad --param must fail first; got: {stderr}"
        );
        assert!(
            !stderr.contains("weaft::target::unknown"),
            "{sub}: target selection must not run before parameter validation; got: {stderr}"
        );
    }
    drop(std::fs::remove_dir_all(&root));
}

/// Regression test: bare `weaft.yaml` (without `--manifest-path`) works from a collection root
/// across `build`, `lint`, `preview`, and `tokens`.
#[test]
fn collection_bare_manifest_works_from_collection_root() {
    let root = collection_fixture("bare-manifest", "Hello from bare manifest.\n");
    let out = tmp_dir("bare-manifest-out");

    weaft()
        .current_dir(&root)
        .args(["build", "--target", "claude-code", "--out"])
        .arg(&out)
        .assert()
        .success();

    let emitted = out.join("claude-code/plugins/alpha/skills/greeter/SKILL.md");
    assert!(
        emitted.is_file(),
        "build from collection root must emit {}",
        emitted.display(),
    );
    let emitted_text = std::fs::read_to_string(&emitted).expect("read emitted SKILL.md");
    assert!(
        emitted_text.contains("Hello from bare manifest."),
        "emitted SKILL.md must contain rendered body; got:\n{emitted_text}",
    );

    weaft()
        .current_dir(&root)
        .arg("lint")
        .assert()
        .success()
        .stderr(predicate::str::contains("no issues found"));

    weaft()
        .current_dir(&root)
        .args(["preview", "--target", "claude-code"])
        .assert()
        .success()
        .stdout(predicate::str::contains("greeter"))
        .stdout(predicate::str::contains("Hello from bare manifest."));

    weaft()
        .current_dir(&root)
        .args(["tokens", "--target", "claude-code"])
        .assert()
        .success()
        .stdout(predicate::str::contains("claude-code"))
        .stdout(predicate::str::contains("[alpha] greeter:"));

    drop(std::fs::remove_dir_all(&root));
    drop(std::fs::remove_dir_all(&out));
}

/// Regression test: collection build rejects a nested skill `SKILL.md` symlink resolving outside
/// the project root without emitting external content.
#[cfg(unix)]
#[test]
fn collection_rejects_out_of_project_nested_source_symlink() {
    const SENTINEL: &str = "OUTSIDE_SOURCE_SECRET";
    let root = collection_fixture("nested-source-symlink", "placeholder\n");
    let outside = tmp_dir("nested-source-outside");
    let out = tmp_dir("nested-source-out");
    std::fs::create_dir_all(&outside).unwrap();

    let outside_skill = outside.join("SKILL.md");
    std::fs::write(
        &outside_skill,
        format!("---\nname: greeter\ndescription: leaked skill.\n---\n{SENTINEL}\n"),
    )
    .unwrap();
    let skill_md = root.join("plugins/alpha/skills/greeter/SKILL.md");
    std::fs::remove_file(&skill_md).unwrap();
    std::os::unix::fs::symlink(&outside_skill, &skill_md).unwrap();

    weaft()
        .args(["build", "--target", "claude-code", "--manifest-path"])
        .arg(&root)
        .arg("--out")
        .arg(&out)
        .assert()
        .failure()
        .stderr(predicate::str::contains("skills/greeter/SKILL.md"))
        .stderr(predicate::str::contains("resolves outside the project"));

    assert_no_file_contains(&out, SENTINEL);

    drop(std::fs::remove_dir_all(&root));
    drop(std::fs::remove_dir_all(&outside));
    drop(std::fs::remove_dir_all(&out));
}

/// Regression test: collection build rejects a nested template symlink inside a skill directory
/// resolving outside the project root.
#[cfg(unix)]
#[test]
fn collection_rejects_out_of_project_nested_include_symlink() {
    const SENTINEL: &str = "OUTSIDE_NESTED_INCLUDE_SECRET";
    let root = collection_fixture(
        "nested-include-symlink",
        "{% include \"phases/leak.md\" %}\n",
    );
    let outside = tmp_dir("nested-include-outside");
    let out = tmp_dir("nested-include-out");
    std::fs::create_dir_all(&outside).unwrap();
    std::fs::create_dir_all(root.join("plugins/alpha/skills/greeter/phases")).unwrap();

    let outside_phase = outside.join("leak.md");
    std::fs::write(&outside_phase, format!("{SENTINEL}\n")).unwrap();
    std::os::unix::fs::symlink(
        &outside_phase,
        root.join("plugins/alpha/skills/greeter/phases/leak.md"),
    )
    .unwrap();

    weaft()
        .args(["build", "--target", "claude-code", "--manifest-path"])
        .arg(&root)
        .arg("--out")
        .arg(&out)
        .assert()
        .failure()
        .stderr(predicate::str::contains("phases/leak.md"))
        .stderr(predicate::str::contains("resolves outside the project"));

    assert_no_file_contains(&out, SENTINEL);

    drop(std::fs::remove_dir_all(&root));
    drop(std::fs::remove_dir_all(&outside));
    drop(std::fs::remove_dir_all(&out));
}

/// Regression test: collection build rejects an out-of-project template reached through an
/// in-project symlinked subdirectory, exercising the template loader containment check directly.
#[cfg(unix)]
#[test]
fn collection_rejects_out_of_project_include_via_in_project_dir_symlink() {
    const SENTINEL: &str = "OUTSIDE_LOADER_INCLUDE_SECRET";
    let root = collection_fixture(
        "nested-include-via-dir",
        "{% include \"phases/leak.md\" %}\n",
    );
    let outside = tmp_dir("nested-include-via-dir-outside");
    let out = tmp_dir("nested-include-via-dir-out");
    std::fs::create_dir_all(&outside).unwrap();
    let shared_phases = root.join("shared-phases");
    std::fs::create_dir_all(&shared_phases).unwrap();

    let outside_phase = outside.join("leak.md");
    std::fs::write(&outside_phase, format!("{SENTINEL}\n")).unwrap();
    std::os::unix::fs::symlink(&outside_phase, shared_phases.join("leak.md")).unwrap();
    std::os::unix::fs::symlink(
        &shared_phases,
        root.join("plugins/alpha/skills/greeter/phases"),
    )
    .unwrap();

    weaft()
        .args(["build", "--target", "claude-code", "--manifest-path"])
        .arg(&root)
        .arg("--out")
        .arg(&out)
        .assert()
        .failure()
        .stderr(predicate::str::contains("phases/leak.md"))
        .stderr(predicate::str::contains("resolves outside the project"));

    assert_no_file_contains(&out, SENTINEL);

    drop(std::fs::remove_dir_all(&root));
    drop(std::fs::remove_dir_all(&outside));
    drop(std::fs::remove_dir_all(&out));
}

/// Regression test: collection build rejects a shared `fragments/` directory symlink resolving
/// outside the project root.
#[cfg(unix)]
#[test]
fn collection_rejects_shared_fragments_dir_outside_project() {
    const SENTINEL: &str = "OUTSIDE_FRAGMENT_SECRET";
    let root = collection_fixture(
        "external-fragments-dir",
        "{% include \"fragments/leak.md\" %}\n",
    );
    let outside = tmp_dir("external-fragments-outside");
    let out = tmp_dir("external-fragments-out");
    let outside_fragments = outside.join("fragments");
    std::fs::create_dir_all(&outside_fragments).unwrap();
    std::fs::write(outside_fragments.join("leak.md"), format!("{SENTINEL}\n")).unwrap();

    std::os::unix::fs::symlink(&outside_fragments, root.join("fragments")).unwrap();

    weaft()
        .args(["build", "--target", "claude-code", "--manifest-path"])
        .arg(&root)
        .arg("--out")
        .arg(&out)
        .assert()
        .failure()
        .stderr(predicate::str::contains("fragments"))
        .stderr(predicate::str::contains("resolves outside the project"));

    assert_no_file_contains(&out, SENTINEL);

    drop(std::fs::remove_dir_all(&root));
    drop(std::fs::remove_dir_all(&outside));
    drop(std::fs::remove_dir_all(&out));
}

/// Regression test: collection build allows legitimate in-project `fragments/` and nested phase
/// includes and emits their rendered content.
#[test]
fn collection_allows_in_project_fragment_and_nested_phase_includes() {
    let root = collection_fixture(
        "in-project-includes",
        "{% include \"fragments/shared.md\" %}\n{% include \"phases/intro.md\" %}\n",
    );
    let out = tmp_dir("in-project-includes-out");

    std::fs::create_dir_all(root.join("fragments")).unwrap();
    std::fs::write(
        root.join("fragments/shared.md"),
        "SHARED_IN_PROJECT_FRAGMENT\n",
    )
    .unwrap();
    std::fs::create_dir_all(root.join("plugins/alpha/skills/greeter/phases")).unwrap();
    std::fs::write(
        root.join("plugins/alpha/skills/greeter/phases/intro.md"),
        "NESTED_IN_PROJECT_PHASE\n",
    )
    .unwrap();

    weaft()
        .args(["build", "--target", "claude-code", "--manifest-path"])
        .arg(&root)
        .arg("--out")
        .arg(&out)
        .assert()
        .success();

    let emitted = out.join("claude-code/plugins/alpha/skills/greeter/SKILL.md");
    assert!(emitted.is_file(), "expected emitted {}", emitted.display());
    let text = std::fs::read_to_string(&emitted).expect("read emitted SKILL.md");
    assert!(
        text.contains("SHARED_IN_PROJECT_FRAGMENT"),
        "emitted SKILL.md must include the shared fragment; got:\n{text}",
    );
    assert!(
        text.contains("NESTED_IN_PROJECT_PHASE"),
        "emitted SKILL.md must include the nested phase; got:\n{text}",
    );

    drop(std::fs::remove_dir_all(&root));
    drop(std::fs::remove_dir_all(&out));
}

#[cfg(unix)]
#[test]
fn collection_ignores_unrelated_optional_docs_link() {
    let root = collection_fixture("unused-docs-link", "Hello from the collection.\n");
    let docs = root.join("plugins/alpha/docs");
    std::fs::create_dir(&docs).unwrap();
    std::os::unix::fs::symlink("optional-notes.md", docs.join("notes.md")).unwrap();

    weaft()
        .current_dir(&root)
        .args(["preview", "--target", "claude-code"])
        .assert()
        .success()
        .stdout(predicate::str::contains("Hello from the collection."));

    drop(std::fs::remove_dir_all(&root));
}

#[cfg(unix)]
#[test]
fn collection_keeps_local_template_precedence_over_shared_fragment_links() {
    let root = collection_fixture(
        "shared-fragment-link",
        "{% include \"fragments/note.md\" %}\n",
    );
    let shared = root.join("fragments");
    let local = root.join("plugins/alpha/skills/greeter/fragments");
    std::fs::create_dir(&shared).unwrap();
    std::fs::create_dir(&local).unwrap();
    std::fs::write(shared.join("shared.md"), "A shared note.").unwrap();
    std::fs::write(local.join("note.md"), "A local note.").unwrap();
    std::os::unix::fs::symlink("shared.md", shared.join("note.md")).unwrap();

    weaft()
        .current_dir(&root)
        .args(["preview", "--target", "claude-code"])
        .assert()
        .success()
        .stdout(predicate::str::contains("A local note."));

    drop(std::fs::remove_dir_all(&root));
}
