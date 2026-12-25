use super::*;

/// Every Codex WLH006 line names the plugin and hook file, and one names `pointer`.
fn assert_codex_rejection(log: &str, pointer: &str, what: &str) {
    let lines = failure_lines(log, "codex");
    assert!(!lines.is_empty(), "{what}\n{log}");
    assert!(
        lines
            .iter()
            .all(|line| line.contains("[memo]") && line.contains(MEMO_HOOKS)),
        "{what}\n{log}"
    );
    assert!(
        lines.iter().any(|line| line.contains(pointer)),
        "{what} names {pointer}\n{log}"
    );
}

#[test]
fn failed_host_keeps_prior_files_index_sidecar_and_zip_and_previews_no_body() {
    let project = Collection::new(BOTH, "");
    project.plugin("memo", CLEAN, FAILING_SCRIPTS);
    succeeded(
        &project.run(&["build", "--out", "out", "--sourcemap"]),
        "clean build",
    );
    succeeded(
        &project.run(&["build", "--zip", "--target", "claude-code", "--out", "out"]),
        "clean ZIP",
    );
    let claude_tree = snapshot(&project.root().join("out/claude-code"));
    assert!(claude_tree.contains_key(".claude-plugin/marketplace.json"));
    let sidecar = project.read("out/.weaft/claude-code.sourcemap.json");
    let archive = project.read("out/claude-code.zip");

    project.plugin("memo", CLAUDE_FAILS, FAILING_SCRIPTS);
    let built = project.run(&["build", "--out", "out", "--sourcemap"]);
    failed(&built, "failing build");
    assert_claude_failure(&stderr(&built));
    assert_eq!(
        snapshot(&project.root().join("out/claude-code")),
        claude_tree
    );
    assert_eq!(
        project.read("out/.weaft/claude-code.sourcemap.json"),
        sidecar
    );
    assert_codex_published(&project, "out");

    let zipped = project.run(&["build", "--zip", "--target", "claude-code", "--out", "out"]);
    failed(&zipped, "failing ZIP");
    assert_claude_failure(&stderr(&zipped));
    assert_eq!(project.read("out/claude-code.zip"), archive);

    // Untargeted preview renders only the first selected host, which here is the failing one.
    for args in [&["preview", "--target", "claude-code"][..], &["preview"]] {
        let preview = project.run(args);
        failed(&preview, &format!("failing {args:?}"));
        assert_claude_failure(&stderr(&preview));
        let body = stdout(&preview);
        assert!(
            !body.contains("# preview:") && !body.contains("# === "),
            "{args:?} prints no body for the failed host\n{body}"
        );
    }
}

#[test]
fn codex_missing_or_unverified_routes_are_host_local_hard_errors() {
    for (case, source, pointer) in CODEX_REJECTIONS {
        let project = Collection::new(BOTH, "");
        project.plugin("memo", source, &["notify.sh"]);
        for (args, what) in [
            (&["lint"][..], "lint"),
            (&["build", "--out", "out"], "build"),
        ] {
            let run = project.run(args);
            failed(&run, &format!("{case}: {what}"));
            let log = stderr(&run);
            // One handler may fail several checks; every line still carries its identity.
            assert_codex_rejection(&log, pointer, &format!("{case}: {what}"));
            assert!(
                failure_lines(&log, "claude-code").is_empty(),
                "{case}\n{log}"
            );
            assert!(notice_lines(&log).is_empty(), "{case}\n{log}");
        }
        // Claude Code reads the same declaration natively and still publishes.
        assert!(
            project.exists(&format!("out/claude-code/{MEMO_HOOKS}")),
            "{case}"
        );
        assert!(
            !project.exists(&format!("out/codex/{MEMO_HOOKS}")),
            "{case}"
        );
    }
}

#[test]
fn codex_hard_error_previews_no_body_and_keeps_the_prior_archive() {
    let project = Collection::new(BOTH, "");
    project.plugin("memo", CLEAN, FAILING_SCRIPTS);
    succeeded(
        &project.run(&["build", "--zip", "--target", "codex", "--out", "zip"]),
        "clean Codex ZIP",
    );
    let archive = project.read("zip/codex.zip");
    assert!(
        zip_member(
            &read_stored_zip(&project.root().join("zip/codex.zip")),
            MEMO_HOOKS
        )
        .is_some_and(|hooks| hooks.contains("apply_patch")),
        "the prior archive carries the translated hook"
    );

    for (case, source, pointer) in CODEX_REJECTIONS {
        project.plugin("memo", source, &["notify.sh"]);
        let preview = project.run(&["preview", "--target", "codex"]);
        failed(&preview, &format!("{case}: Codex preview"));
        assert_codex_rejection(&stderr(&preview), pointer, &format!("{case}: preview"));
        let body = stdout(&preview);
        assert!(
            !body.contains("# preview:") && !body.contains("# === "),
            "{case}: no body for the failed host\n{}",
            log(&preview)
        );
    }

    project.plugin("memo", CODEX_REJECTIONS[0].1, &["notify.sh"]);
    let zipped = project.run(&["build", "--zip", "--target", "codex", "--out", "zip"]);
    failed(&zipped, "Codex ZIP");
    assert!(
        !failure_lines(&stderr(&zipped), "codex").is_empty(),
        "{}",
        log(&zipped)
    );
    assert_eq!(
        project.read("zip/codex.zip"),
        archive,
        "prior archive survives"
    );
}
