use super::*;

#[test]
fn removed_host_only_variant_leaves_stale_files_out_of_fresh_output_and_sidecars() {
    let project = Collection::new("codex");
    let authored = "scripts/only##codex.sh";
    let emitted = "plugins/review/scripts/only.sh";
    project.root_file(authored, b"#!/bin/sh\n");
    project
        .cmd("build", "codex")
        .arg("--sourcemap")
        .assert()
        .success();
    assert_eq!(
        project.file(&format!("out/codex/{emitted}")),
        b"#!/bin/sh\n"
    );
    fs::remove_file(project.0.join("plugins/review").join(authored)).unwrap();
    project
        .cmd("build", "codex")
        .arg("--sourcemap")
        .assert()
        .success();
    assert_eq!(
        project.file(&format!("out/codex/{emitted}")),
        b"#!/bin/sh\n"
    );
    assert!(
        !project.sidecar("codex")["files"]
            .as_array()
            .unwrap()
            .iter()
            .any(|entry| entry["path"] == emitted)
    );
    weaft()
        .current_dir(&project.0)
        .args(["build", "--target", "codex", "--out", "fresh"])
        .assert()
        .success();
    assert!(!project.0.join("fresh/codex").join(emitted).exists());
}

#[test]
fn invalid_variant_and_independent_budgeted_render_error_share_a_lint_report() {
    let project = Collection::new("claude-code");
    project.root_file(
        "skills/review/SKILL.md",
        format!("{SKILL}{{{{ missing_artifact }}}}\n"),
    );
    project.root_file("scripts/x##typo.sh", "Invalid variant.");
    let run = project.cmd("lint", "claude-code").assert().code(1);
    let log = stderr(run.get_output());
    assert!(
        log.lines()
            .any(|line| line.contains("WLT001") && line.contains("missing_artifact")),
        "{log}"
    );
    assert!(
        log.lines()
            .any(|line| has_rule(line, "error", MALFORMED_VARIANT)
                && line.contains("scripts/x##typo.sh")
                && line.contains("claude-code")),
        "{log}"
    );
}

#[test]
fn repeated_multi_host_builds_preserve_root_file_bytes_and_relative_sourcemaps() {
    let project = Collection::new("claude-code, codex");
    project.root_file("scripts/prepare.sh", "#!/bin/sh\n");
    project.root_file("scripts/prepare##codex.sh", "#!/bin/bash\r\n");
    project.root_file("shared/guide.md", "Guide for {{ host.id }}.\n");
    project.root_file("icon.WebP", ICON);
    for name in ["one", "two"] {
        project.root_file(
            &format!("instructions/{name}.md"),
            format!(
                "---\nname: {name}\ndescription: Workspace guidelines.\n---\nInstructions {name}.\n"
            ),
        );
    }
    for out in ["one", "two"] {
        weaft()
            .current_dir(&project.0)
            .args(["build", "--sourcemap", "--out", out])
            .assert()
            .success();
    }
    let first = inventory(&project.0.join("one"));
    assert_eq!(first, inventory(&project.0.join("two")));
    assert_eq!(
        first["claude-code/plugins/review/.claude-plugin/icon.webp"].as_deref(),
        Some(ICON)
    );
    let agents = std::str::from_utf8(first["codex/AGENTS.md"].as_deref().unwrap()).unwrap();
    assert!(
        agents.contains("Instructions one.") && agents.contains("Instructions two."),
        "{agents}"
    );
    let scratch_path = project.0.to_str().unwrap();
    for host in ["claude-code", "codex"] {
        let path = format!(".weaft/{host}.sourcemap.json");
        let map = std::str::from_utf8(first[&path].as_deref().unwrap()).unwrap();
        assert!(!map.contains(scratch_path), "{map}");
        assert!(map.contains("plugins/review/shared/guide.md"), "{map}");
    }
}

#[test]
fn flat_project_root_files_keep_their_preexisting_scope() {
    let project = Scratch::new();
    write(
        &project.join("weaft.yaml"),
        "name: flat-root\nversion: 1.0.0\ntargets: {supported: [claude-code]}\n",
    );
    write(&project.join("skills/review/SKILL.md"), SKILL);
    let compile = |out: &str| {
        crate::support::zip::build(&project, &project.join(out), "claude-code")
            .assert()
            .success();
        inventory(&project.join(out).join("claude-code"))
    };
    let before = compile("before");
    for path in [
        "scripts/x##unknown.sh",
        "shared/invalid.md",
        "README.md",
        "icon.gif",
    ] {
        write(&project.join(path), "{{ invalid_template");
    }
    assert_eq!(before, compile("after"));
}

#[test]
fn templated_readme_uses_the_host_and_tracks_its_source() {
    let project = Collection::new("codex");
    project.root_file("README.md.j2", "Guide for {{ host.id }}.\n");
    project
        .cmd("build", "codex")
        .arg("--sourcemap")
        .assert()
        .success();
    let key = "plugins/review/README.md";
    let expected = b"Guide for codex.\n";
    assert_eq!(project.file(&format!("out/codex/{key}")), expected);
    assert!(
        project
            .sidecar("codex")
            .to_string()
            .contains("README.md.j2")
    );
    assert_eq!(
        project.zip("codex")[key].as_deref(),
        Some(expected.as_slice())
    );
    let preview = project.cmd("preview", "codex").assert().success();
    assert!(stdout(preview.get_output()).contains("Guide for codex."));
}

#[test]
fn templated_readme_rejects_a_literal_sibling() {
    let project = Collection::new("codex");
    project.root_file("README.md", "Literal");
    project.root_file("README.md.j2", "Template");
    let out = project.cmd("build", "codex").assert().failure();
    assert!(stderr(out.get_output()).contains("choose either README.md or README.md.j2"));
}
