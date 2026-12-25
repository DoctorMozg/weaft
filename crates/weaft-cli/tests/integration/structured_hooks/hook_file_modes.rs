use super::*;

#[test]
fn codex_manifest_points_at_surviving_hooks_and_claude_relies_on_implicit_placement() {
    let hookless = Collection::new(BOTH, "");
    let skill = "---\nname: review\ndescription: Reviews files.\n---\nReview files.\n";
    hookless.write("plugins/review/plugin.yaml", PLUGIN_INFO);
    hookless.write("plugins/review/skills/review.md", skill);
    succeeded(&hookless.run(&["build", "--out", "out"]), "hookless build");

    let project = packages();
    project.write("plugins/review/plugin.yaml", PLUGIN_INFO);
    project.write("plugins/review/skills/review.md", skill);
    // A package that survives through its skill while its hooks all drop on Codex.
    project.write(
        "plugins/quiet/skills/quiet-review.md",
        skill.replace("review", "quiet-review"),
    );
    succeeded(&project.run(&["build", "--out", "out"]), "build");

    let manifest = |host, plugin| -> Value {
        serde_json::from_slice(&project.read(&manifest_path(host, plugin))).unwrap()
    };
    assert_eq!(manifest("codex", "memo")["hooks"], "./hooks/hooks.json");
    assert_eq!(manifest("codex", "handoff")["hooks"], "./hooks/hooks.json");
    for plugin in ["memo", "handoff", "quiet", "review"] {
        assert!(
            manifest("claude-code", plugin).get("hooks").is_none(),
            "{plugin}"
        );
    }
    assert!(manifest("codex", "quiet").get("hooks").is_none());
    assert!(!project.exists("out/codex/plugins/quiet/hooks"));
    for host in HOSTS {
        assert!(manifest(host, "review").get("hooks").is_none(), "{host}");
        assert_eq!(
            project.read(&manifest_path(host, "review")),
            hookless.read(&manifest_path(host, "review")),
            "{host}: hookless manifest bytes"
        );
    }
}

#[test]
fn hook_files_ship_0644_and_scripts_0755_on_disk_and_in_zip() {
    let project = Collection::new(BOTH, "");
    project.plugin("memo", MEMO, &["memory-inject.sh"]);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let script = project.root().join("plugins/memo/scripts/memory-inject.sh");
        fs::set_permissions(script, fs::Permissions::from_mode(0o644)).unwrap();
    }
    succeeded(&project.run(&["build", "--out", "out"]), "build");
    for host in HOSTS {
        assert_eq!(
            text(&project.read(&format!("out/{host}/{MEMO_HOOKS}"))),
            MEMO_EMITTED
        );
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = |path: &str| {
                fs::metadata(project.root().join(format!("out/{host}/{path}")))
                    .unwrap()
                    .permissions()
                    .mode()
                    & 0o777
            };
            assert_eq!(mode(MEMO_HOOKS), 0o644, "{host}");
            assert_eq!(
                mode("plugins/memo/scripts/memory-inject.sh"),
                0o755,
                "{host}"
            );
        }
        succeeded(
            &project.run(&["build", "--zip", "--target", host, "--out", "zip"]),
            "ZIP",
        );
        let archive = project.root().join(format!("zip/{host}.zip"));
        read_stored_zip(&archive);
        let modes = zip_modes(&project.read(&format!("zip/{host}.zip")));
        assert_eq!(modes[MEMO_HOOKS], 0o100_644, "{host}");
        assert_eq!(
            modes["plugins/memo/scripts/memory-inject.sh"], 0o100_755,
            "{host}"
        );
    }
}

#[test]
fn compiling_an_admitted_declaration_does_not_certify_script_runtime_behavior() {
    // A Claude-only Stop protocol: reads `stop_hook_active` and prints `decision: block`.
    let script = "#!/bin/sh\nactive=$(jq -r .stop_hook_active)\n[ \"$active\" = true ] && exit 0\nprintf '{\"decision\":\"block\",\"reason\":\"write a handoff\"}\\n'\n";
    let project = Collection::new(BOTH, "");
    project.plugin("memo", HANDOFF, &[]);
    project.write("plugins/memo/scripts/handoff-stop.sh", script);
    let built = project.run(&["build", "--out", "out"]);
    succeeded(&built, "build");
    assert!(!stderr(&built).contains("[WLH006 "), "{}", log(&built));
    let codex = text(&project.read(&format!("out/codex/{MEMO_HOOKS}")));
    assert!(
        codex.contains("\"Stop\"") && codex.contains("/scripts/handoff-stop.sh"),
        "{codex}"
    );
    assert_eq!(
        text(&project.read("out/codex/plugins/memo/scripts/handoff-stop.sh")),
        script
    );
    succeeded(&project.run(&["lint"]), "lint");
}
