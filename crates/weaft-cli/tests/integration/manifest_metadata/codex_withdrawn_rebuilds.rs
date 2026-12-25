use super::*;

#[cfg(unix)]
fn rebuild_with_denied_path(
    project: &Collection,
    directory: &Path,
    restricted: &Path,
    mode: u32,
) -> Output {
    use std::io::ErrorKind;
    use std::os::unix::fs::PermissionsExt;

    struct RestorePermissions<'a>(&'a Path, fs::Permissions);
    impl Drop for RestorePermissions<'_> {
        fn drop(&mut self) {
            fs::set_permissions(self.0, self.1.clone()).unwrap();
        }
    }

    let restore = RestorePermissions(restricted, fs::metadata(restricted).unwrap().permissions());
    fs::set_permissions(restricted, fs::Permissions::from_mode(mode)).unwrap();
    assert!(fs::metadata(project.out("codex")).unwrap().is_dir());
    let error = match mode {
        0 => {
            assert!(fs::symlink_metadata(directory).unwrap().is_symlink());
            fs::metadata(directory).unwrap_err()
        },
        0o111 => {
            assert!(fs::metadata(directory).unwrap().is_dir());
            assert!(
                fs::symlink_metadata(project.out("codex/plugins/helper/plugin.json"))
                    .unwrap()
                    .is_file()
            );
            fs::read_dir(directory).unwrap_err()
        },
        _ => {
            assert!(fs::metadata(directory).unwrap().is_dir());
            fs::symlink_metadata(directory.join("plugin.json")).unwrap_err()
        },
    };
    assert_eq!(
        error.kind(),
        ErrorKind::PermissionDenied,
        "{}",
        directory.display()
    );

    let outcome = project.run("build", &["--sourcemap"]);
    drop(restore);
    outcome
}

#[cfg(unix)]
fn assert_denied_operation(diagnostics: &str, path: &str, mode: u32, operation: &str) {
    let diagnostic_path = if mode == 0o444 {
        format!("{path}/plugin.json")
    } else {
        path.into()
    };
    let context = format!("{operation} out/{diagnostic_path}");
    assert!(
        diagnostics.split("\n\n").any(|block| {
            block
                .lines()
                .any(|line| line.trim_end().ends_with(&context))
                && block.to_ascii_lowercase().contains("permission denied")
        }),
        "{diagnostics}"
    );
    if mode != 0o444 {
        assert!(
            !diagnostics.contains("checking Codex package manifest"),
            "{diagnostics}"
        );
    }
    if mode == 0 {
        assert!(
            !diagnostics.contains("listing retained Codex packages"),
            "{diagnostics}"
        );
        if path == "codex/plugins" {
            assert!(
                !diagnostics.contains("inspecting Codex directory out/codex/plugins/"),
                "{diagnostics}"
            );
        }
    }
    let expected = if mode == 0o111 {
        &["plugins/helper/plugin.json"][..]
    } else {
        &[]
    };
    assert_eq!(
        codex_manifest_conflicts(diagnostics),
        expected,
        "{diagnostics}"
    );
    assert_eq!(
        codex_helper_metadata_warnings(diagnostics),
        1,
        "{diagnostics}"
    );
}

#[cfg(unix)]
fn assert_absent_manifest_rebuild(project: &Collection, directory: &Path) {
    assert_eq!(
        fs::symlink_metadata(directory.join("plugin.json"))
            .unwrap_err()
            .kind(),
        std::io::ErrorKind::NotFound
    );
    assert_successful_codex_rebuild(project);
}

#[cfg(unix)]
#[test]
fn withdrawn_file_link_allows_rebuild_and_does_not_hide_later_conflicts() {
    for competing in [false, true] {
        let project = codex_rebuild_with_metadata_warning(|_| {});
        let link = project.out("codex/plugins/review");
        fs::remove_dir_all(&link).unwrap();
        let target = project.0.join("retained.txt");
        fs::write(&target, b"retained output").unwrap();
        std::os::unix::fs::symlink(&target, &link).unwrap();
        assert!(fs::metadata(&link).unwrap().is_file());

        if competing {
            assert!(link.file_name().unwrap() < std::ffi::OsStr::new("zzzz"));
            assert!(!project.0.join("plugins/zzzz").exists());
            project.write("out/codex/plugins/zzzz/plugin.json", COMPETING_REVIEW);
            let prior = inventory(&project.out("codex"));
            let sidecar = project.bytes(CODEX_SOURCEMAP);
            let outcome = project.run("build", &["--sourcemap"]);
            let diagnostics = log(&outcome);
            assert_eq!(outcome.status.code(), Some(1), "{diagnostics}");
            assert_eq!(
                codex_manifest_conflicts(&diagnostics),
                ["plugins/zzzz/plugin.json"]
            );
            assert!(
                !diagnostics.contains("out/codex/plugins/review"),
                "{diagnostics}"
            );
            assert_eq!(
                codex_helper_metadata_warnings(&diagnostics),
                1,
                "{diagnostics}"
            );
            assert_eq!(project.json(CLAUDE_HELPER_MANIFEST)["version"], "1.1.0");
            assert_eq!(inventory(&project.out("codex")), prior);
            assert_eq!(project.bytes(CODEX_SOURCEMAP), sidecar);
        } else {
            assert_successful_codex_rebuild(&project);
        }
        assert_eq!(fs::read_link(&link).unwrap(), target);
        assert_eq!(fs::read(&target).unwrap(), b"retained output");
    }
}

#[cfg(unix)]
#[test]
fn denied_codex_directory_reports_the_failed_operation() {
    use std::os::unix::fs::symlink;

    for (path, mode, operation) in [
        ("codex/plugins/helper", 0, "inspecting Codex directory"),
        ("codex/plugins", 0, "inspecting Codex directory"),
        ("codex/plugins", 0o111, "listing retained Codex packages in"),
        (
            "codex/plugins/helper",
            0o444,
            "checking Codex package manifest",
        ),
    ] {
        let project = codex_rebuild_with_metadata_warning(|_| {});
        let directory = project.out(path);
        let private = project.0.join("private");
        let saved = private.join("saved");
        let listing = mode == 0o111;
        if listing {
            project.write("out/codex/plugins/helper/plugin.json", COMPETING_REVIEW);
        }
        let saved_inventory = (mode == 0).then(|| {
            fs::create_dir(&private).unwrap();
            let before = inventory(&directory);
            fs::rename(&directory, &saved).unwrap();
            before
        });
        let prior = inventory(&project.out("codex"));
        let sidecar = project.bytes(CODEX_SOURCEMAP);
        let restricted = if mode == 0 {
            symlink(&saved, &directory).unwrap();
            &private
        } else {
            &directory
        };

        let outcome = rebuild_with_denied_path(&project, &directory, restricted, mode);
        let diagnostics = log(&outcome);
        assert_eq!(outcome.status.code(), Some(1), "{diagnostics}");
        assert_denied_operation(&diagnostics, path, mode, operation);
        assert_eq!(project.json(CLAUDE_HELPER_MANIFEST)["version"], "1.1.0");
        if let Some(before) = saved_inventory {
            assert_eq!(fs::read_link(&directory).unwrap(), saved);
            assert_eq!(inventory(&saved), before);
            fs::remove_file(&directory).unwrap();
        }
        assert_eq!(inventory(&project.out("codex")), prior);
        assert_eq!(project.bytes(CODEX_SOURCEMAP), sidecar);

        if mode == 0 && path == "codex/plugins/helper" {
            symlink(&saved, &directory).unwrap();
            assert!(fs::metadata(&directory).unwrap().is_dir());
            assert_successful_codex_rebuild(&project);
            assert_eq!(fs::read_link(&directory).unwrap(), saved);
        }
        if mode == 0o444 {
            assert_absent_manifest_rebuild(&project, &directory);
        }
    }
}
