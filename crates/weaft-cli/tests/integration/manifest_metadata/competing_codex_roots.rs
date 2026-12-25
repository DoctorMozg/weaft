use super::*;

fn assert_competitor_withholds_codex(plant: impl FnOnce(&Path), retained: impl FnOnce(&Path)) {
    let project = Collection::new("codex, claude-code", "");
    project.plugin("review", "", true);
    approved(&project.run("build", &["--sourcemap"]));
    let prior =
        [CODEX_MANIFEST, CODEX_INDEX, CODEX_SOURCEMAP].map(|path| (path, project.bytes(path)));
    let competitor = project.out(CODEX_ROOT_MANIFEST);
    plant(&competitor);
    project.write("plugins/review/plugin.yaml", META.replace("1.0.0", "1.1.0"));
    let result = project.run("build", &["--sourcemap"]);
    let log = log(&result);
    assert!(!result.status.success(), "{log}");
    assert_eq!(
        codex_manifest_conflicts(&log),
        ["plugins/review/plugin.json"],
        "{log}"
    );
    for (path, bytes) in prior {
        assert_eq!(project.bytes(path), bytes, "{path}");
    }
    retained(&competitor);
    assert_eq!(project.json(CLAUDE_MANIFEST)["version"], "1.1.0");
}

fn assert_full_codex_rebuild_after_withdrawal(plant: impl FnOnce(&Path)) {
    let project = withdrawn_codex_package(plant);
    let prior = inventory(&project.out("codex"));
    let prior_sourcemap = project.bytes(CODEX_SOURCEMAP);

    let fresh = weaft()
        .current_dir(&project.0)
        .args([
            "build",
            "--manifest-path",
            "weaft.yaml",
            "--target",
            "codex",
            "--out",
            "fresh",
        ])
        .output()
        .unwrap();
    approved(&fresh);
    let fresh_host = project.0.join("fresh/codex");
    assert!(!fresh_host.join("plugins/review").exists());

    let outcome = project.run("build", &["--sourcemap"]);
    let diagnostics = log(&outcome);
    assert!(!outcome.status.success(), "{diagnostics}");
    assert_eq!(
        codex_manifest_conflicts(&diagnostics),
        ["plugins/review/plugin.json"],
        "{diagnostics}"
    );
    assert_eq!(
        project.json(CLAUDE_HELPER_MANIFEST)["version"],
        "1.1.0",
        "{diagnostics}"
    );
    assert_eq!(inventory(&project.out("codex")), prior);
    assert_eq!(project.bytes(CODEX_SOURCEMAP), prior_sourcemap);
}

#[cfg(unix)]
fn assert_codex_inspection_error(diagnostics: &str, operation_and_path: &str) {
    assert!(
        diagnostics.split("\n\n").any(|diagnostics| {
            diagnostics
                .to_ascii_lowercase()
                .contains("too many levels of symbolic links")
                && diagnostics.lines().any(|line| {
                    !line.contains("[WLP002 ")
                        && line
                            .split_once(operation_and_path)
                            .is_some_and(|(_, suffix)| {
                                suffix.trim_end().is_empty() || suffix.starts_with([':', '`'])
                            })
                })
        }),
        "missing loop error at {operation_and_path}: {diagnostics}"
    );
}

#[test]
fn plugin_filter_keeps_package_warnings_and_omits_index_warnings() {
    let project = drop_fixture();
    for (command, args, hosts) in [
        (
            "build",
            &["--target", "codex", "--plugin", "alpha"][..],
            &["codex"][..],
        ),
        (
            "preview",
            &["--target", "codex", "--plugin", "alpha"][..],
            &["codex"][..],
        ),
        (
            "lint",
            &["--plugin", "alpha"][..],
            &["codex", "cursor", "opencode"][..],
        ),
    ] {
        let result = approved(&project.run(command, args));
        assert_drops(&result, hosts, false, &["alpha"]);
        if command == "preview" {
            assert!(
                !result.contains(".agents/plugins/marketplace.json"),
                "{result}"
            );
        }
    }
    assert!(!project.out(CODEX_INDEX).exists());
    assert!(
        project
            .out("codex/plugins/alpha/.codex-plugin/plugin.json")
            .is_file()
    );
    assert!(!project.out("codex/plugins/zulu").exists());
}

#[test]
fn inactive_antigravity_and_unpackageable_hosts_keep_valid_public_outputs() {
    let project = drop_fixture();
    let result = approved(&project.run("build", &[]));
    for line in result
        .lines()
        .filter(|line| line.contains(DROP_LINE) || line.contains(PLACEMENT_LINE))
    {
        for host in ["antigravity", "agents-md", "pi"] {
            assert!(!line.contains(&format!("`{host}`")), "{line}");
        }
    }
    assert!(!project.out("antigravity/plugin.json").exists());
    assert!(!project.out("antigravity/plugins").exists());
    assert!(!project.out("pi/plugins").exists());

    let flat = Collection(Scratch::new());
    flat.write(
        "weaft.yaml",
        "name: flat-control\nversion: 1.0.0\ntargets: {supported: [antigravity, pi]}\n",
    );
    flat.write("skills/review/SKILL.md", SKILL);
    approved(&flat.run("build", &[]));
    assert!(
        !project
            .out("antigravity/.agents/skills/alpha/SKILL.md")
            .exists()
    );
    assert!(!project.out("pi/.pi/skills/alpha/SKILL.md").exists());
    for path in [
        "antigravity/.agents/skills/review/SKILL.md",
        "pi/.pi/skills/review/SKILL.md",
    ] {
        let emitted = String::from_utf8(flat.bytes(path)).unwrap();
        assert!(emitted.contains("Review files."), "{path}: {emitted}");
    }
}

#[test]
fn legacy_codex_hook_pointer_tracks_the_generated_hook_inventory() {
    let project = Collection::new("claude-code, codex", "");
    for (name, source) in [
        (
            "review",
            include_str!("../../fixtures/port_codex_roles/hook-prerequisites/valid.json"),
        ),
        (
            "withdrawn",
            include_str!("../../fixtures/port_codex_roles/hook-prerequisites/withdrawn.json"),
        ),
    ] {
        project.plugin(name, "", true);
        project.write(&format!("plugins/{name}/hooks/hooks.json"), source);
        project.write(
            &format!("plugins/{name}/scripts/inert.sh"),
            "#!/bin/sh\nexit 0\n",
        );
    }
    project.plugin("hookless", "", true);
    approved(&project.run("build", &[]));
    for name in ["review", "withdrawn", "hookless"] {
        for (host, manifest_dir, emits_hooks) in [
            ("claude-code", ".claude-plugin", name != "hookless"),
            ("codex", ".codex-plugin", name == "review"),
        ] {
            let package = format!("{host}/plugins/{name}");
            let manifest = project.json(&format!("{package}/{manifest_dir}/plugin.json"));
            let output = project.out(&format!("{package}/hooks/hooks.json"));
            assert_eq!(output.is_file(), emits_hooks, "{package}");
            if host == "codex" && emits_hooks {
                assert_eq!(manifest["hooks"], "./hooks/hooks.json");
            } else {
                assert!(manifest.get("hooks").is_none(), "{package}: {manifest}");
            }
        }
    }
}

#[test]
fn competing_codex_root_manifest_withholds_host_and_retains_prior_generation() {
    let competing =
        br#"{"$schema":"https://agent-plugins.org/schemas/v1/plugin.schema.json","name":"review"}"#;
    assert_competitor_withholds_codex(
        |path| fs::write(path, competing).unwrap(),
        |path| assert_eq!(fs::read(path).unwrap(), competing),
    );
}

#[test]
fn competing_codex_root_directory_withholds_host_and_retains_prior_generation() {
    assert_competitor_withholds_codex(
        |path| write(&path.join("keep.txt"), b"intact"),
        |path| assert_eq!(fs::read(path.join("keep.txt")).unwrap(), b"intact"),
    );
}

#[cfg(unix)]
#[test]
fn competing_dangling_codex_root_symlink_withholds_host_and_retains_prior_generation() {
    use std::os::unix::fs::symlink;
    let target = Path::new("missing.json");
    assert_competitor_withholds_codex(
        |path| symlink(target, path).unwrap(),
        |path| assert_eq!(fs::read_link(path).unwrap(), target),
    );
}

#[test]
fn full_codex_rebuild_does_not_leave_withdrawn_competing_file_active() {
    assert_full_codex_rebuild_after_withdrawal(|path| fs::write(path, COMPETING_REVIEW).unwrap());
}

#[test]
fn full_codex_rebuild_checks_withdrawn_competing_directory() {
    assert_full_codex_rebuild_after_withdrawal(|path| write(&path.join("keep.txt"), b"intact"));
}

#[cfg(unix)]
#[test]
fn failed_codex_entry_inspection_preserves_conflicts_warnings_and_other_hosts() {
    use std::os::unix::fs::symlink;

    let project =
        codex_rebuild_with_metadata_warning(|path| fs::write(path, COMPETING_REVIEW).unwrap());
    project.write("out/codex/plugins/zzzz/plugin.json", b"{}\n");
    let prior = inventory(&project.out("codex"));
    let prior_sourcemap = project.bytes(CODEX_SOURCEMAP);
    let entry = project.out("codex/plugins/zzz");
    symlink("zzz", &entry).unwrap();

    let outcome = project.run("build", &["--sourcemap"]);
    let diagnostics = log(&outcome);
    assert!(!outcome.status.success(), "{diagnostics}");
    assert_codex_inspection_error(
        &diagnostics,
        "checking Codex package manifest out/codex/plugins/zzz/plugin.json",
    );
    assert_eq!(fs::read_link(&entry).unwrap(), Path::new("zzz"));
    fs::remove_file(entry).unwrap();
    assert_eq!(inventory(&project.out("codex")), prior, "{diagnostics}");
    assert_eq!(
        project.bytes(CODEX_SOURCEMAP),
        prior_sourcemap,
        "{diagnostics}"
    );
    assert_eq!(
        (
            codex_manifest_conflicts(&diagnostics).as_slice(),
            codex_helper_metadata_warnings(&diagnostics),
            project.json(CLAUDE_HELPER_MANIFEST)["version"].as_str(),
        ),
        (
            &["plugins/review/plugin.json", "plugins/zzzz/plugin.json"][..],
            1,
            Some("1.1.0"),
        ),
        "{diagnostics}"
    );
}

#[cfg(unix)]
#[test]
fn failed_codex_package_listing_preserves_warnings_and_other_hosts() {
    use std::os::unix::fs::symlink;

    let project = codex_rebuild_with_metadata_warning(|_| {});
    let prior = inventory(&project.out("codex"));
    let prior_sourcemap = project.bytes(CODEX_SOURCEMAP);
    let packages = project.out("codex/plugins");
    let saved_packages = project.out("codex/retained-packages");
    fs::rename(&packages, &saved_packages).unwrap();
    symlink("plugins", &packages).unwrap();

    let outcome = project.run("build", &["--sourcemap"]);
    let diagnostics = log(&outcome);
    assert!(!outcome.status.success(), "{diagnostics}");
    assert_codex_inspection_error(
        &diagnostics,
        "listing retained Codex packages in out/codex/plugins",
    );
    assert_eq!(fs::read_link(&packages).unwrap(), Path::new("plugins"));
    fs::remove_file(&packages).unwrap();
    fs::rename(saved_packages, packages).unwrap();
    assert_eq!(inventory(&project.out("codex")), prior, "{diagnostics}");
    assert_eq!(
        project.bytes(CODEX_SOURCEMAP),
        prior_sourcemap,
        "{diagnostics}"
    );
    assert_eq!(
        (
            codex_manifest_conflicts(&diagnostics).as_slice(),
            codex_helper_metadata_warnings(&diagnostics),
            project.json(CLAUDE_HELPER_MANIFEST)["version"].as_str(),
        ),
        (&[][..], 1, Some("1.1.0")),
        "{diagnostics}"
    );
}
