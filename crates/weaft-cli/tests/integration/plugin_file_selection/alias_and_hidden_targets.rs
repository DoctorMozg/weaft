use super::*;

#[cfg(unix)]
fn remove_read_permissions(path: &std::path::Path) -> bool {
    use std::os::unix::fs::{MetadataExt, PermissionsExt};

    // The fixture file was just created by this process.
    if path.metadata().unwrap().uid() == 0 {
        return false;
    }
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o000)).unwrap();
    assert_eq!(
        std::fs::read(path).unwrap_err().kind(),
        std::io::ErrorKind::PermissionDenied
    );
    true
}

fn assert_excluded_transitive_include_does_not_reserve(variant: bool) {
    let project = Collection::new();
    write(&project.0.join("plugins/selected/plugin.yaml"), META);
    write(
        &project.0.join("plugins/selected/skills/review/SKILL.md"),
        SKILL,
    );
    project.root_file(
        "skills/review/SKILL.md",
        format!("{SKILL}{{% include 'parts/intro.md' %}}"),
    );
    project.root_file(
        "skills/review/parts/intro.md",
        "{% include 'parts/leaf.txt' %}",
    );
    project.root_file("skills/review/parts/leaf.txt", "Inline text.");
    project.root_file("assets/parts/leaf.txt", "Separate staged asset.");
    if variant {
        project.root_file(
            "skills/review/parts/leaf##claude-code.txt",
            "Invalid family.",
        );
    }

    let output = project
        .cmd("build", "claude-code")
        .args(["--plugin", "selected"])
        .output()
        .unwrap();
    let log = stderr(&output);
    assert!(output.status.success() && !log.contains("WLP019"), "{log}");
    let plugins = project.0.join("out/claude-code/plugins");
    assert!(plugins.join("selected/skills/review/SKILL.md").is_file());
    assert!(!plugins.join("review").exists());
}

#[test]
#[cfg(unix)]
fn collection_artifacts_reject_plugin_variants_and_aliases() {
    let mut unexpected = Vec::new();
    for artifact in ["skills/flat.md", "agents/worker.md"] {
        for include in ["scripts/show##codex.sh", "scripts/show-alias.sh"] {
            let project = Collection::new();
            project.root_file("scripts/show##codex.sh", "Codex-only {{ host.id }}");
            std::os::unix::fs::symlink(
                "show##codex.sh",
                project.0.join("plugins/review/scripts/show-alias.sh"),
            )
            .unwrap();
            project.root_file(
                artifact,
                format!(
                    "---\nname: worker\ndescription: Reviews files.\n---\n{{% include '{include}' %}}"
                ),
            );
            for host in ["claude-code", "codex"] {
                for subcommand in ["build", "preview"] {
                    let output = project.cmd(subcommand, host).output().unwrap();
                    let log = stderr(&output);
                    let stdout = String::from_utf8_lossy(&output.stdout);
                    if output.status.code() != Some(1)
                        || !log.contains("WLP019")
                        || !log.contains("separate include path")
                        || !log.contains("show##codex.sh")
                        || stdout.contains("Codex-only")
                    {
                        unexpected.push(format!(
                            "{artifact} {include} {host} {subcommand}: {log}\n{stdout}"
                        ));
                    }
                }
            }
        }
    }
    assert!(unexpected.is_empty(), "{}", unexpected.join("\n"));
}

#[test]
#[cfg(unix)]
fn aliased_fragment_directory_does_not_register_raw_variants() {
    let project = Collection::new();
    project.root_file("scripts/show##codex.sh", "Codex-only {{ host.id }}");
    project.root_file("scripts/plain.txt", "Ordinary {{ host.id }}");
    project.root_file("shared/guide.md", "{% include 'fragments/plain.txt' %}");
    std::os::unix::fs::symlink("plugins/review/scripts", project.0.join("fragments")).unwrap();

    let output = project.cmd("preview", "claude-code").output().unwrap();
    assert!(output.status.success(), "{}", stderr(&output));
    assert!(String::from_utf8_lossy(&output.stdout).contains("Ordinary claude-code"));

    project.root_file(
        "shared/guide.md",
        "{% include 'fragments/show##codex.sh' %}",
    );
    for subcommand in ["build", "preview"] {
        let output = project.cmd(subcommand, "claude-code").output().unwrap();
        let log = stderr(&output);
        let stdout = String::from_utf8_lossy(&output.stdout);
        assert!(
            output.status.code() == Some(1)
                && log.contains("WLP019")
                && log.contains("separate include path")
                && log.contains("show##codex.sh")
                && !stdout.contains("Codex-only"),
            "{subcommand}: {log}\n{stdout}"
        );
    }
}

#[test]
#[cfg(unix)]
fn flat_skill_can_include_an_alias_to_an_ordinary_marked_file() {
    let (project, skill) = skill_fixture(false);
    let dir = project.0.join(skill);
    write(
        &dir.join("SKILL.md"),
        format!("{SKILL}{{% include 'snippet.txt' %}}"),
    );
    write(
        &project.0.join("scripts/example##codex.txt"),
        "Literal fragment.",
    );
    std::os::unix::fs::symlink("../../scripts/example##codex.txt", dir.join("snippet.txt"))
        .unwrap();

    for subcommand in ["preview", "build"] {
        let output = project.cmd(subcommand, "claude-code").output().unwrap();
        assert!(output.status.success(), "{subcommand}: {}", stderr(&output));
        let body = if subcommand == "preview" {
            String::from_utf8(output.stdout).unwrap()
        } else {
            std::fs::read_to_string(project.0.join("out/claude-code/skills/review/SKILL.md"))
                .unwrap()
        };
        assert!(body.contains("Literal fragment."), "{body}");
    }
}

#[test]
#[cfg(unix)]
fn unreadable_unselected_skill_variant_does_not_block_fallback() {
    let (project, skill) = skill_fixture(false);
    let dir = project.0.join(skill);
    write(&dir.join("SKILL.md"), SKILL);
    write(&dir.join("scripts/show.sh"), "Readable fallback.");
    let variant = dir.join("scripts/show##codex.sh");
    write(&variant, "Codex only.");
    if !remove_read_permissions(&variant) {
        return;
    }

    let mut unexpected = Vec::new();
    for subcommand in ["preview", "build"] {
        let output = project.cmd(subcommand, "claude-code").output().unwrap();
        if !output.status.success() {
            unexpected.push(format!("{subcommand}: {}", stderr(&output)));
        } else if subcommand == "preview" {
            assert!(String::from_utf8_lossy(&output.stdout).contains("Readable fallback."));
        } else {
            let output_path = project
                .0
                .join("out/claude-code/skills/review/scripts/show.sh");
            assert_eq!(
                std::fs::read_to_string(output_path).unwrap(),
                "Readable fallback."
            );
        }
    }
    assert!(unexpected.is_empty(), "{}", unexpected.join("\n"));
}

#[test]
#[cfg(unix)]
fn excluded_plugin_reserves_unreadable_skill_variant_by_path() {
    let project = Collection::new();
    write(&project.0.join("plugins/selected/plugin.yaml"), META);
    write(
        &project.0.join("plugins/selected/skills/review/SKILL.md"),
        SKILL.replace("Review files.", "Selected skill body."),
    );
    let relative = "skills/review/other##claude-code.bin";
    project.root_file(relative, "Excluded bytes.");
    let variant = project.0.join("plugins/review").join(relative);
    if !remove_read_permissions(&variant) {
        return;
    }

    let output = project
        .cmd("preview", "claude-code")
        .args(["--plugin", "selected"])
        .output()
        .unwrap();
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        output.status.success()
            && stdout.contains("Selected skill body.")
            && !stdout.contains("Excluded bytes."),
        "{}\n{stdout}",
        stderr(&output)
    );
}

#[test]
#[cfg(unix)]
fn standalone_markdown_cannot_render_alias_to_raw_variant() {
    let mut unexpected = Vec::new();
    for prefix in ["", "skills/review/"] {
        let project = Collection::new();
        project.root_file(&format!("{prefix}scripts/run.sh"), "Fallback.");
        project.root_file(
            &format!("{prefix}scripts/run##codex.sh"),
            "Codex-only {{ host.id }}",
        );
        let guide = project
            .0
            .join(format!("plugins/review/{prefix}shared/guide.md"));
        std::fs::create_dir_all(guide.parent().unwrap()).unwrap();
        std::os::unix::fs::symlink("../scripts/run##codex.sh", guide).unwrap();

        for host in ["claude-code", "codex"] {
            let output = project.cmd("preview", host).output().unwrap();
            let log = stderr(&output);
            let stdout = String::from_utf8_lossy(&output.stdout);
            if output.status.code() != Some(1)
                || !log.contains("WLP019")
                || stdout.contains("Codex-only")
            {
                unexpected.push(format!("{prefix:?} {host}: {log}\n{stdout}"));
            }
        }
    }
    assert!(unexpected.is_empty(), "{}", unexpected.join("\n"));
}

#[test]
#[cfg(unix)]
fn template_alias_cannot_load_variant_from_symlinked_class_directory() {
    let project = Collection::new();
    project.root_file("tools/run.sh", "Fallback.");
    project.root_file("tools/run##codex.sh", "Codex-only {{ host.id }}");
    project.root_file("shared/guide.md", "{% include 'partials/runner.j2' %}");
    let root = project.0.join("plugins/review");
    std::fs::create_dir(root.join("partials")).unwrap();
    std::os::unix::fs::symlink("tools", root.join("scripts")).unwrap();
    std::os::unix::fs::symlink("../tools/run##codex.sh", root.join("partials/runner.j2")).unwrap();

    let output = project.cmd("preview", "claude-code").output().unwrap();
    let log = stderr(&output);
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        output.status.code() == Some(1) && log.contains("WLP019") && !stdout.contains("Codex-only"),
        "{log}\n{stdout}"
    );
}

#[test]
fn flat_skill_can_include_marked_file_outside_directory_skill() {
    let project = Collection::new();
    project.root_file(
        "skills/flat.md",
        SKILL.replace("name: review", "name: flat")
            + "{% include 'skills/helpers/snippet##codex.txt' %}{% include 'skills/helpers/parts/leaf##codex.txt' %}",
    );
    project.root_file("skills/helpers/snippet##codex.txt", "Ordinary snippet.");
    project.root_file("skills/helpers/parts/leaf##codex.txt", "Ordinary leaf.");
    let output = project.cmd("build", "claude-code").output().unwrap();
    assert!(output.status.success(), "{}", stderr(&output));
    let body = std::fs::read_to_string(
        project
            .0
            .join("out/claude-code/plugins/review/skills/flat/SKILL.md"),
    )
    .unwrap();
    assert!(body.contains("Ordinary snippet.Ordinary leaf."), "{body}");
}

#[test]
fn directory_skill_owner_can_have_marker_in_its_name() {
    let (project, _) = skill_fixture(false);
    let owner = project.0.join("skills/review##notes");
    write(
        &owner.join("SKILL.md"),
        format!("{SKILL}{{% include 'parts/intro.md' %}}"),
    );
    write(&owner.join("parts/intro.md"), "Ordinary intro.");
    let output = project.cmd("build", "claude-code").output().unwrap();
    assert!(output.status.success(), "{}", stderr(&output));
    let body =
        std::fs::read_to_string(project.0.join("out/claude-code/skills/review/SKILL.md")).unwrap();
    assert!(body.contains("Ordinary intro."), "{body}");
}

#[test]
fn excluded_transitive_include_does_not_reserve_ordinary_file() {
    assert_excluded_transitive_include_does_not_reserve(false);
}

#[test]
fn excluded_transitive_include_does_not_reserve_variant_family() {
    assert_excluded_transitive_include_does_not_reserve(true);
}

#[test]
#[cfg(unix)]
fn plugin_root_singletons_skip_hidden_targets() {
    let project = Collection::new();
    project.root_file(".private/note.md", "Hidden guide.");
    project.root_file(".private/image.png", "Hidden icon.");
    let root = project.0.join("plugins/review");
    std::os::unix::fs::symlink(".private/note.md", root.join("README.md")).unwrap();
    std::os::unix::fs::symlink(".private/image.png", root.join("icon.png")).unwrap();

    let output = project.cmd("build", "claude-code").output().unwrap();
    assert!(output.status.success(), "{}", stderr(&output));
    let installed = project.0.join("out/claude-code/plugins/review");
    assert!(installed.join("skills/review/SKILL.md").is_file());
    assert!(!installed.join("README.md").exists());
    assert!(!installed.join(".claude-plugin/icon.png").exists());
}

#[test]
#[cfg(unix)]
fn hidden_icon_target_does_not_participate_in_icon_validation() {
    let project = Collection::new();
    project.root_file(".private/image.png", "Hidden icon.");
    project.root_file("icon.svg", "<svg/>");
    let root = project.0.join("plugins/review");
    std::os::unix::fs::symlink(".private/image.png", root.join("icon.png")).unwrap();

    let output = project.cmd("build", "claude-code").output().unwrap();
    assert!(output.status.success(), "{}", stderr(&output));
    std::fs::rename(root.join("icon.png"), root.join("icon.unsupported")).unwrap();
    let output = project.cmd("build", "claude-code").output().unwrap();
    assert!(output.status.success(), "{}", stderr(&output));
    let icon = project
        .0
        .join("out/claude-code/plugins/review/.claude-plugin/icon.svg");
    assert_eq!(std::fs::read_to_string(icon).unwrap(), "<svg/>");
}
