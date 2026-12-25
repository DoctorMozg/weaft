use super::*;

/// The plugins of `packages()` that end up with no handlers on either host.
const DROPPED: [&str; 2] = ["quiet", "empty"];

fn index_path(host: &str) -> String {
    if host == "codex" {
        "out/codex/.agents/plugins/marketplace.json".to_owned()
    } else {
        "out/claude-code/.claude-plugin/marketplace.json".to_owned()
    }
}

#[test]
fn hooks_only_plugins_emit_namespaced_packages() {
    let project = packages();
    succeeded(&project.run(&["build", "--out", "out"]), "build");
    for host in HOSTS {
        assert_eq!(
            text(&project.read(&format!("out/{host}/{MEMO_HOOKS}"))),
            MEMO_EMITTED,
            "{host}"
        );
        let handoff = text(&project.read(&format!("out/{host}/plugins/handoff/hooks/hooks.json")));
        assert!(
            handoff.contains("handoff-stop.sh") && !handoff.contains("memory-inject"),
            "{handoff}"
        );
        assert!(project.exists(&manifest_path(host, "memo")), "{host}");
        let index = text(&project.read(&index_path(host)));
        assert!(
            index.contains("\"memo\"") && index.contains("\"handoff\""),
            "{index}"
        );
    }
}

#[test]
#[expect(
    clippy::too_many_lines,
    reason = "checks every withdrawal surface on one fixture"
)]
fn all_dropped_hooks_emit_no_package_pointer_zip_member_or_sidecar_entry() {
    let quiet = |host| Notice {
        host,
        event: "SessionStart",
        matcher: None,
        pointer: "/hooks/SessionStart/0/hooks/0",
        outcome: Outcome::Withdrawn,
    };
    let project = packages();
    let built = project.run(&["build", "--out", "out", "--sourcemap"]);
    succeeded(&built, "build");
    // Only `quiet` withdraws handlers; authored-empty `empty` draws no route notice.
    assert_plugin_notices(
        &stderr(&built),
        "quiet",
        &[quiet("claude-code"), quiet("codex")],
        &HOSTS,
        "build",
    );
    assert_empty_results(&stderr(&built), &DROPPED, &HOSTS, "build");
    let linted = project.run(&["lint"]);
    succeeded(&linted, "lint");
    assert_plugin_notices(
        &stderr(&linted),
        "quiet",
        &[quiet("claude-code"), quiet("codex")],
        &HOSTS,
        "lint",
    );
    assert!(
        !stderr(&linted).contains(&format!("{NOTICE}[empty]")),
        "{}",
        log(&linted)
    );
    assert_empty_results(&stderr(&linted), &DROPPED, &HOSTS, "lint");
    for host in HOSTS {
        for plugin in ["quiet", "empty"] {
            assert!(
                !project.exists(&format!("out/{host}/plugins/{plugin}")),
                "{host}: {plugin}"
            );
            assert!(
                !text(&project.read(&index_path(host))).contains(&format!("\"{plugin}\"")),
                "{host}: {plugin} index entry"
            );
        }
        let sidecar: Value =
            serde_json::from_slice(&project.read(&format!("out/.weaft/{host}.sourcemap.json")))
                .unwrap();
        let paths: Vec<&str> = sidecar["files"]
            .as_array()
            .unwrap()
            .iter()
            .map(|entry| entry["path"].as_str().unwrap())
            .collect();
        assert!(paths.contains(&MEMO_HOOKS), "{sidecar}");
        assert!(
            paths
                .iter()
                .all(|path| !path.contains("plugins/quiet/") && !path.contains("plugins/empty/")),
            "{sidecar}"
        );

        let zipped = project.run(&["build", "--zip", "--target", host, "--out", "zip"]);
        succeeded(&zipped, "ZIP");
        assert_plugin_notices(
            &stderr(&zipped),
            "quiet",
            &[quiet("claude-code"), quiet("codex")],
            &[host],
            "host ZIP",
        );
        assert!(
            !stderr(&zipped).contains(&format!("{NOTICE}[empty]")),
            "{}",
            log(&zipped)
        );
        assert_empty_results(&stderr(&zipped), &DROPPED, &[host], "host ZIP");
        let archive = read_stored_zip(&project.root().join(format!("zip/{host}.zip")));
        assert!(
            archive
                .keys()
                .all(|name| !name.contains("plugins/quiet/") && !name.contains("plugins/empty/")),
            "{host}: {:?}",
            archive.keys()
        );
        assert_eq!(
            zip_member(&archive, MEMO_HOOKS).as_deref(),
            Some(MEMO_EMITTED),
            "{host}"
        );

        let previewed = project.run(&["preview", "--target", host]);
        succeeded(&previewed, &format!("{host} preview"));
        assert_plugin_notices(
            &stderr(&previewed),
            "quiet",
            &[quiet("claude-code"), quiet("codex")],
            &[host],
            "preview",
        );
        assert!(
            !stderr(&previewed).contains(&format!("{NOTICE}[empty]")),
            "{}",
            log(&previewed)
        );
        assert_empty_results(&stderr(&previewed), &DROPPED, &[host], "preview");
        let preview = stdout(&previewed);
        assert_eq!(
            preview_body(&preview, MEMO_HOOKS),
            Some(MEMO_EMITTED.trim_end_matches('\n')),
            "{host}: the surviving plugin is rendered\n{preview}"
        );
        assert!(
            !preview.contains("plugins/quiet/") && !preview.contains("plugins/empty/"),
            "{preview}"
        );
    }
}
