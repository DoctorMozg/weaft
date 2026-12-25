use super::*;

fn hook_packages_with_independent_reviewers() -> Collection {
    let project = Collection::new(BOTH, "");
    project.plugin("memo", MEMO, &["memory-inject.sh"]);
    project.plugin("handoff", HANDOFF, &["handoff-stop.sh"]);
    for plugin in ["memo", "handoff"] {
        add_skill(&project, plugin);
        project.write(
            &format!("plugins/{plugin}/agents/reviewer.md"),
            format!(
                "---\nname: reviewer\ndescription: Reviews hooks.\n---\nReview {plugin} hooks.\n"
            ),
        );
    }
    let clean = project.run(&["build", "--out", "out-clean"]);
    succeeded(&clean, "build with roles in independent packages");
    for plugin in ["memo", "handoff"] {
        assert_eq!(
            text(&project.read(&format!(
                "out-clean/codex/plugins/{plugin}/roles/reviewer.md"
            ))),
            format!("Review {plugin} hooks.\n"),
        );
    }
    project
}

const ADAPTED: &str = r#"{"hooks":{"SessionStart":[{"matcher":"startup|clear|compact","hooks":[
    {"type":"command","command":"\"${CLAUDE_PLUGIN_ROOT}\"/scripts/start.sh","targets":{"codex":{"adapt":true}}}
]}]}}"#;

#[test]
fn stale_tree_outside_the_resolved_out_is_not_inspected() {
    let project = Collection::new(BOTH, "");
    project.plugin("memo", MEMO, &["memory-inject.sh"]);
    add_skill(&project, "memo");
    succeeded(
        &project.run(&["build"]),
        "first build into the default dist/",
    );
    let dist = snapshot(&project.root().join("dist"));
    assert!(
        dist.contains_key(&format!("claude-code/{MEMO_HOOKS}")),
        "the default build left the hook that would be stale: {:?}",
        dist.keys().collect::<Vec<_>>()
    );

    project.write(MEMO_HOOKS, ROUTED_MEMO);
    let built = project.run(&["build", "--out", "out2"]);
    succeeded(&built, "build into a fresh --out");
    assert!(!stderr(&built).contains("WLH008"), "{}", log(&built));
    assert_eq!(snapshot(&project.root().join("dist")), dist);
    assert!(!project.exists(&format!("out2/claude-code/{MEMO_HOOKS}")));
    let codex = text(&project.read(&format!("out2/codex/{MEMO_HOOKS}")));
    assert!(codex.contains("\"timeout\": 25"), "{codex}");
}

#[test]
fn direct_unlinked_republication_replaces_hook_bytes() {
    let project = Collection::new(BOTH, "");
    project.plugin("memo", MEMO, &["memory-inject.sh"]);
    succeeded(&project.run(&["build", "--out", "out"]), "first build");
    project.plugin("memo", &retimed(MEMO), &["memory-inject.sh"]);
    succeeded(&project.run(&["build", "--out", "out"]), "republication");
    for host in HOSTS {
        assert_eq!(
            text(&project.read(&format!("out/{host}/{MEMO_HOOKS}"))),
            retimed(MEMO_EMITTED),
            "{host}"
        );
    }
}

/// Independent role paths coexist until both sources are dispatched into the same package.
#[test]
fn collision_between_hook_bearing_packages_fails_the_host_filtered_and_unfiltered() {
    let project = hook_packages_with_independent_reviewers();
    project.write(
        "plugins/memo/plugin.yaml",
        format!("{PLUGIN_INFO}dependencies: [handoff@fixture-market]\n"),
    );
    project.write(
        "plugins/memo/skills/recall.md",
        "---\nname: recall\ndescription: Recalls notes.\n---\n{% if host.id == 'codex' %}{{ dispatch('reviewer') }}\n{{ dispatch('handoff@fixture-market:reviewer') }}{% endif %}\n",
    );
    let clash = |out: &Output, what: &str| {
        assert_eq!(out.status.code(), Some(1), "{what}\n{}", log(out));
        let diagnostics = stderr(out);
        let clashes: Vec<_> = diagnostics
            .lines()
            .filter(|line| line.starts_with("error[WLP015 "))
            .collect();
        assert_eq!(clashes.len(), 1, "{what}\n{}", log(out));
        for path in [
            "plugins/memo/roles/reviewer.md",
            "plugins/memo/agents/reviewer.md",
            "plugins/handoff/agents/reviewer.md",
        ] {
            assert!(clashes[0].contains(path), "{path}: {what}\n{}", log(out));
        }
    };
    for (out, filter) in [
        ("out-unfiltered", &[][..]),
        ("out-memo", &["--plugin", "memo"]),
    ] {
        let mut args = vec!["build", "--out", out];
        args.extend_from_slice(filter);
        let built = project.run(&args);
        clash(&built, &format!("build {filter:?}"));
        assert!(
            !project.exists(&format!("{out}/codex")),
            "codex withheld {filter:?}"
        );
        assert_eq!(
            text(&project.read(&format!("{out}/claude-code/{MEMO_HOOKS}"))),
            MEMO_EMITTED,
            "claude-code publishes the hook-bearing package {filter:?}"
        );

        let mut args = vec!["preview", "--target", "codex"];
        args.extend_from_slice(filter);
        let preview = project.run(&args);
        clash(&preview, &format!("preview {filter:?}"));
        assert!(preview.stdout.is_empty(), "{}", log(&preview));
        let mut args = vec!["preview", "--target", "claude-code"];
        args.extend_from_slice(filter);
        let preview = project.run(&args);
        succeeded(&preview, &format!("claude-code preview {filter:?}"));
        assert_eq!(
            preview_body(&stdout(&preview), MEMO_HOOKS),
            Some(MEMO_EMITTED.trim_end_matches('\n'))
        );
    }
}

#[test]
fn adapted_commands_ship_only_with_the_target_plugin() {
    let project = Collection::new(BOTH, "");
    project.plugin("memo", ADAPTED, &["start.sh"]);
    succeeded(&project.run(&["build", "--out", "out"]), "adapted package");
    let adapter = "plugins/memo/scripts/weaft-adapter.py";
    assert!(!project.exists(&format!("out/claude-code/{adapter}")));
    let installed = project.read(&format!("out/codex/{adapter}"));
    let hooks = text(&project.read(&format!("out/codex/{MEMO_HOOKS}")));
    assert!(hooks.contains("scripts/weaft-adapter.py"));
    succeeded(
        &project.run(&["build", "--zip", "--target", "codex", "--out", "zip"]),
        "ZIP",
    );
    let members = read_stored_zip(&project.root().join("zip/codex.zip"));
    assert_eq!(members[adapter].as_ref(), Some(&installed));
    assert_eq!(
        zip_modes(&project.read("zip/codex.zip"))[adapter],
        0o100_755
    );
}

#[test]
fn adapter_requires_handler_and_reserved_path() {
    for scripts in [&[][..], &["start.sh", "weaft-adapter.py"][..]] {
        let project = Collection::new("codex", "");
        project.plugin("memo", ADAPTED, scripts);
        let result = project.run(&["build", "--out", "out"]);
        assert_eq!(result.status.code(), Some(1), "{}", stderr(&result));
        assert!(
            stderr(&result).contains(if scripts.is_empty() {
                "memo: missing codex hook script scripts/start.sh"
            } else {
                "memo: scripts/weaft-adapter.py is reserved for adapted hooks"
            }),
            "{}",
            stderr(&result)
        );
        assert!(!project.exists(&format!("out/codex/{MEMO_HOOKS}")));
    }
}
