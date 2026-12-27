use super::*;

#[test]
fn removed_plugin_with_default_hooks_blocks_complete_builds_with_or_without_a_prior_index() {
    for indexed in [false, true] {
        let project = Collection::new(BOTH, "");
        project.plugin("memo", MEMO, &["memory-inject.sh"]);
        project.write("plugins/recall/plugin.yaml", PLUGIN_INFO);
        add_skill(&project, "recall");
        let mut first = vec!["build", "--out", "out"];
        if !indexed {
            first.extend(["--plugin", "memo"]);
        }
        succeeded(&project.run(&first), "first build");
        let prior = snapshot(&project.root().join("out"));
        assert!(prior.contains_key(&format!("claude-code/{MEMO_HOOKS}")));
        assert!(prior.contains_key(&format!("codex/{MEMO_HOOKS}")));
        assert_eq!(
            prior.contains_key("claude-code/.claude-plugin/marketplace.json"),
            indexed
        );
        assert_eq!(
            prior.contains_key("codex/.agents/plugins/marketplace.json"),
            indexed
        );
        assert!(!prior.contains_key(".weaft/"));
        fs::remove_dir_all(project.root().join("plugins/memo")).unwrap();
        project.write(
            "plugins/recall/plugin.yaml",
            PLUGIN_INFO.replace("1.0.0", "2.0.0"),
        );

        let built = project.run(&["build", "--out", "out"]);
        failed(&built, "rebuild with a retired plugin's default hooks");
        let diagnostics = stderr(&built);
        for host in HOSTS {
            assert!(
                diagnostics.lines().any(|line| {
                    line.starts_with(UNSAFE)
                        && line.contains(&format!("{host}/{MEMO_HOOKS}"))
                        && has_word(line, "stale")
                }),
                "{diagnostics}"
            );
        }
        assert_eq!(snapshot(&project.root().join("out")), prior);

        let built = project.run(&["build", "--plugin", "recall", "--out", "out"]);
        succeeded(&built, "filtered rebuild with an excluded retired plugin");
        for host in HOSTS {
            let retained = format!("{host}/{MEMO_HOOKS}");
            assert_eq!(
                snapshot(&project.root().join("out")).get(&retained),
                prior.get(&retained)
            );
            assert!(text(&project.read(&manifest_path(host, "recall"))).contains("2.0.0"));
        }
    }
}

#[test]
fn retired_custom_hook_registration_is_recovered_without_an_index() {
    let project = Collection::new(BOTH, "");
    project.write("plugins/memo/plugin.yaml", PLUGIN_INFO);
    add_skill(&project, "memo");
    project.write("plugins/recall/plugin.yaml", PLUGIN_INFO);
    add_skill(&project, "recall");
    succeeded(
        &project.run(&["build", "--plugin", "memo", "--out", "out"]),
        "first filtered build",
    );
    let custom = "plugins/memo/settings/session.json";
    for (host, hooks) in [
        ("claude-code", r#"["./settings/session.json"]"#),
        ("codex", r#""./settings/session.json""#),
    ] {
        project.write(
            &manifest_path(host, "memo"),
            format!(r#"{{"name":"memo","hooks":{hooks}}}"#),
        );
        project.write(&format!("out/{host}/{custom}"), MEMO_EMITTED);
    }
    let prior = snapshot(&project.root().join("out"));
    assert!(!prior.keys().any(|path| path.ends_with("marketplace.json")));

    failed(
        &project.run(&["build", "--plugin", "memo", "--out", "out"]),
        "filtered rebuild of a surviving package with a withdrawn native registration",
    );
    assert_eq!(snapshot(&project.root().join("out")), prior);

    fs::remove_dir_all(project.root().join("plugins/memo")).unwrap();
    let built = project.run(&["build", "--out", "out"]);
    failed(&built, "rebuild over retired native registrations");
    let diagnostics = stderr(&built);
    for host in HOSTS {
        let path = format!("{host}/{custom}");
        assert!(
            diagnostics
                .lines()
                .any(|line| line.starts_with(UNSAFE) && line.contains(&path)),
            "{diagnostics}"
        );
    }
    assert_eq!(snapshot(&project.root().join("out")), prior);
}

#[test]
fn marketplace_recovers_a_contained_package_outside_the_default_parent() {
    let project = Collection::new(BOTH, "");
    project.write("plugins/recall/plugin.yaml", PLUGIN_INFO);
    add_skill(&project, "recall");
    for (host, index, source) in [
        (
            "claude-code",
            ".claude-plugin/marketplace.json",
            r#""./retired/memo""#,
        ),
        (
            "codex",
            ".agents/plugins/marketplace.json",
            r#"{"source":"local","path":"./retired/memo"}"#,
        ),
    ] {
        project.write(
            &format!("out/{host}/{index}"),
            format!(r#"{{"plugins":[{{"name":"memo","source":{source}}}]}}"#),
        );
        project.write(
            &format!("out/{host}/retired/memo/hooks/hooks.json"),
            MEMO_EMITTED,
        );
    }
    let prior = snapshot(&project.root().join("out"));
    let built = project.run(&["build", "--out", "out"]);
    failed(&built, "rebuild over a retired marketplace package");
    let diagnostics = stderr(&built);
    for host in HOSTS {
        let path = format!("{host}/retired/memo/hooks/hooks.json");
        assert!(
            diagnostics
                .lines()
                .any(|line| line.starts_with(UNSAFE) && line.contains(&path)),
            "{diagnostics}"
        );
    }
    assert_eq!(snapshot(&project.root().join("out")), prior);
}

#[test]
fn unsafe_retained_registration_withholds_only_its_host() {
    for (manifest, expected) in [
        ("{", "reading retained metadata"),
        (
            r#"{"hooks": "./../other/hooks.json"}"#,
            "contained package-relative path",
        ),
        (r#"{"hooks": 123}"#, "unsupported hooks field"),
    ] {
        let project = Collection::new(BOTH, "");
        project.write("plugins/recall/plugin.yaml", PLUGIN_INFO);
        add_skill(&project, "recall");
        let retained = manifest_path("claude-code", "memo");
        project.write(&retained, manifest);
        let prior = snapshot(&project.root().join("out/claude-code"));

        let built = project.run(&["build", "--out", "out"]);
        failed(&built, "rebuild over an indeterminate registration");
        let diagnostics = stderr(&built);
        assert!(
            diagnostics.lines().any(|line| line.starts_with(UNSAFE)
                && line.contains(retained.strip_prefix("out/").unwrap())
                && line.contains(expected)),
            "{diagnostics}"
        );
        assert_eq!(snapshot(&project.root().join("out/claude-code")), prior);
        assert!(project.exists(&manifest_path("codex", "recall")));
    }
}

#[cfg(unix)]
#[test]
fn retained_hook_manifest_is_never_read_through_a_link() {
    let project = Collection::new(BOTH, "");
    project.write("plugins/recall/plugin.yaml", PLUGIN_INFO);
    add_skill(&project, "recall");
    project.write("outside.json", r#"{"name":"memo"}"#);
    let retained = manifest_path("claude-code", "memo");
    let path = project.root().join(&retained);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::os::unix::fs::symlink(project.root().join("outside.json"), &path).unwrap();
    let prior = snapshot(&project.root().join("out/claude-code"));

    let built = project.run(&["build", "--out", "out"]);
    assert_containment_error(
        &built,
        "claude-code",
        retained.strip_prefix("out/").unwrap(),
        false,
    );
    assert_eq!(snapshot(&project.root().join("out/claude-code")), prior);
    assert_eq!(project.read("outside.json"), br#"{"name":"memo"}"#);
}
