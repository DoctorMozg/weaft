use super::*;

#[cfg(unix)]
fn assert_excluded_alias_makes_no_claim(alias: &str, target: &str) {
    let scratch = Scratch::new();
    let root = &scratch;
    write(
        &root.join("weaft.yaml"),
        "name: fixture\nversion: 1.0.0\ntargets: {supported: [codex]}\nplugins_dir: plugins\nmarketplace: {name: fixture, owner: {name: Fixture}}\n",
    );
    for plugin in ["selected", "excluded"] {
        write(&root.join(format!("plugins/{plugin}/plugin.yaml")), META);
    }
    write(
        &root.join("plugins/selected/skills/demo/SKILL.md"),
        "---\nname: demo\ndescription: Fixture skill.\n---\n{% include 'fragments/shared.j2' %}\n",
    );
    write(
        &root.join("plugins/excluded/skills/other/SKILL.md"),
        "---\nname: other\ndescription: Excluded skill.\n---\nOther.\n",
    );
    write(
        &root.join("plugins/excluded/partials/shared.j2"),
        "Shared template for {{ host.id }}.\n",
    );
    let alias_path = root.join("plugins/excluded").join(alias);
    std::fs::create_dir_all(alias_path.parent().unwrap()).unwrap();
    std::os::unix::fs::symlink("plugins/excluded/partials", root.join("fragments")).unwrap();
    std::os::unix::fs::symlink(target, &alias_path).unwrap();

    let run = |args: &[&str]| {
        weaft()
            .current_dir(root)
            .args(args)
            .args(["--manifest-path", "weaft.yaml"])
            .output()
            .unwrap()
    };
    let filtered = ["--plugin", "selected"];
    for args in [
        &["build", "--target", "codex", "--out", "out"][..],
        &["preview", "--target", "codex"],
        &["lint"],
    ] {
        let output = run(&[args, &filtered[..]].concat());
        let log = stderr(&output);
        assert!(
            output.status.success() && !log.contains("WLP019"),
            "{alias} {args:?}: {log}"
        );
    }
    let skill =
        std::fs::read_to_string(root.join("out/codex/plugins/selected/skills/demo/SKILL.md"))
            .unwrap();
    assert!(
        skill.contains("Shared template for codex."),
        "{alias}: {skill}"
    );

    let unfiltered = run(&["build", "--target", "codex", "--out", "all"]);
    let log = stderr(&unfiltered);
    assert!(
        unfiltered.status.code() == Some(1) && log.contains("WLP019") && log.contains(alias),
        "{alias}: {log}"
    );
}

#[test]
fn source_bundle_rejects_malformed_families_before_replacing_zip() {
    let project = Collection::new();
    let output = Scratch::new();
    let zip = output.join("source.zip");
    let bundle = || {
        weaft()
            .arg("bundle-source")
            .arg(&project.0)
            .arg("--out")
            .arg(&zip)
            .output()
            .unwrap()
    };
    let initial = bundle();
    assert!(initial.status.success(), "{}", stderr(&initial));
    let original = std::fs::read(&zip).unwrap();
    for path in ["scripts/run##wrong.sh", "skills/review/run##wrong.sh"] {
        project.root_file(path, "Invalid variant.");
        let result = bundle();
        let log = stderr(&result);
        let preserved = std::fs::read(&zip).unwrap() == original;
        assert!(
            result.status.code() == Some(1)
                && log.contains(&format!("plugins/review/{path}"))
                && preserved,
            "{path}: status {}, ZIP preserved: {preserved}\n{log}",
            result.status
        );
        std::fs::remove_file(project.0.join("plugins/review").join(path)).unwrap();
    }
}

#[test]
#[cfg(unix)]
fn nested_directory_alias_cannot_load_admitted_variant() {
    let project = Collection::new();
    project.root_file(
        "partials/library/demo##codex.sh",
        "Variant sees {{ host.id }}",
    );
    project.root_file("shared/guide.md", "{% include 'partials/alias.txt' %}");
    let root = project.0.join("plugins/review");
    std::fs::create_dir(root.join("scripts")).unwrap();
    std::os::unix::fs::symlink("../partials/library", root.join("scripts/library")).unwrap();
    std::os::unix::fs::symlink(
        "../scripts/library/demo##codex.sh",
        root.join("partials/alias.txt"),
    )
    .unwrap();

    let output = project.cmd("build", "codex").output().unwrap();
    let log = stderr(&output);
    assert!(
        output.status.code() == Some(1) && log.contains("WLP019"),
        "{log}"
    );
    assert!(
        !project
            .0
            .join("out/codex/plugins/review/shared/guide.md")
            .exists()
    );
}

#[test]
#[cfg(unix)]
fn hidden_class_directory_does_not_claim_compile_only_alias() {
    let project = Collection::new();
    project.root_file(
        ".private/run##codex.sh",
        "Ordinary template sees {{ host.id }}.",
    );
    project.root_file("shared/guide.md", "{% include 'partials/alias.txt' %}");
    let root = project.0.join("plugins/review");
    std::fs::create_dir(root.join("partials")).unwrap();
    std::os::unix::fs::symlink(".private", root.join("scripts")).unwrap();
    std::os::unix::fs::symlink("../.private/run##codex.sh", root.join("partials/alias.txt"))
        .unwrap();

    let output = project.cmd("build", "codex").output().unwrap();
    assert!(output.status.success(), "{}", stderr(&output));
    let installed = project.0.join("out/codex/plugins/review");
    let guide = std::fs::read_to_string(installed.join("shared/guide.md")).unwrap();
    assert!(guide.contains("Ordinary template sees codex."), "{guide}");
    assert!(!installed.join("scripts/run.sh").exists());
}

#[test]
#[cfg(unix)]
fn excluded_malformed_alias_does_not_claim_a_selected_fragment() {
    let scratch = Scratch::new();
    let root = &scratch;
    write(
        &root.join("weaft.yaml"),
        "name: fixture\nversion: 1.0.0\ntargets: {supported: [codex]}\nplugins_dir: plugins\nmarketplace: {name: fixture, owner: {name: Fixture}}\n",
    );
    for plugin in ["selected", "excluded"] {
        write(&root.join(format!("plugins/{plugin}/plugin.yaml")), META);
    }
    write(
        &root.join("plugins/selected/skills/demo/SKILL.md"),
        "---\nname: demo\ndescription: Fixture skill.\n---\n{% include 'fragments/shared.j2' %}\n",
    );
    write(
        &root.join("plugins/excluded/partials/shared.j2"),
        "Shared template for {{ host.id }}.\n",
    );
    std::fs::create_dir_all(root.join("plugins/excluded/scripts")).unwrap();
    std::os::unix::fs::symlink("plugins/excluded/partials", root.join("fragments")).unwrap();
    std::os::unix::fs::symlink(
        "../partials/shared.j2",
        root.join("plugins/excluded/scripts/unused##typo.sh"),
    )
    .unwrap();

    let run = |args: &[&str]| {
        weaft()
            .current_dir(root)
            .args(args)
            .args(["--manifest-path", "weaft.yaml"])
            .output()
            .unwrap()
    };
    let filtered = ["--plugin", "selected"];
    for args in [
        &["build", "--target", "codex", "--out", "out"][..],
        &["preview", "--target", "codex"],
        &["lint"],
    ] {
        let output = run(&[args, &filtered[..]].concat());
        let log = stderr(&output);
        assert!(
            output.status.success() && !log.contains("WLP019"),
            "{args:?}: {log}"
        );
    }
    let skill =
        std::fs::read_to_string(root.join("out/codex/plugins/selected/skills/demo/SKILL.md"))
            .unwrap();
    assert!(skill.contains("Shared template for codex."), "{skill}");

    let unfiltered = run(&["build", "--target", "codex", "--out", "all"]);
    let log = stderr(&unfiltered);
    assert!(
        unfiltered.status.code() == Some(1)
            && log.contains("WLP019")
            && log.contains("scripts/unused##typo.sh"),
        "{log}"
    );
}

#[test]
#[cfg(unix)]
fn excluded_invalid_markdown_variant_alias_does_not_claim_a_selected_fragment() {
    assert_excluded_alias_makes_no_claim("shared/unused##codx.md", "../partials/shared.j2");
    assert_excluded_alias_makes_no_claim(
        "skills/other/extra/SKILL##codex.md",
        "../../../partials/shared.j2",
    );
}

#[test]
fn root_family_error_survives_a_root_markdown_render_error() {
    let project = Collection::new();
    let zip_out = Scratch::new();
    let zip = || {
        weaft()
            .current_dir(&project.0)
            .args(["build", "--zip", "--target", "codex", "--manifest-path"])
            .arg("weaft.yaml")
            .arg("--out")
            .arg(&zip_out)
            .output()
            .unwrap()
    };
    let initial = zip();
    assert!(initial.status.success(), "{}", stderr(&initial));
    let archive = zip_out.join("codex.zip");
    let original = std::fs::read(&archive).unwrap();

    project.root_file("scripts/run##typo.sh", "echo fixture\n");
    project.root_file("shared/guide.md", "{{ missing_value }}\n");
    for (name, output) in [
        ("build", project.cmd("build", "codex").output().unwrap()),
        ("preview", project.cmd("preview", "codex").output().unwrap()),
        ("zip", zip()),
        ("lint", project.cmd("lint", "").output().unwrap()),
    ] {
        let log = stderr(&output);
        let stdout = String::from_utf8_lossy(&output.stdout);
        assert!(
            output.status.code() == Some(1)
                && log.contains("WLP019")
                && log.contains("plugins/review/scripts/run##typo.sh")
                && !stdout.contains("# ==="),
            "{name}: {log}\n{stdout}"
        );
    }
    assert!(!project.0.join("out/codex").exists());
    assert_eq!(std::fs::read(&archive).unwrap(), original);
}
