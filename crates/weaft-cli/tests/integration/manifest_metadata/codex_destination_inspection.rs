use super::*;

#[cfg(unix)]
fn codex_destination_inspection_reported(diagnostics: &str, path: &str, reason: &str) -> bool {
    let output_path = format!("out/{path}");
    diagnostics.split("\n\n").any(|diagnostic| {
        diagnostic.to_ascii_lowercase().contains(reason)
            && diagnostic.lines().any(|line| {
                let line = line.trim_start();
                let error = line
                    .strip_prefix("× ")
                    .or_else(|| line.strip_prefix("error: "));
                let Some((operation, suffix)) =
                    error.and_then(|message| message.split_once(&output_path))
                else {
                    return false;
                };
                operation.ends_with([' ', '`'])
                    && ["checking ", "listing ", "inspecting ", "dangling "]
                        .iter()
                        .any(|&prefix| operation.starts_with(prefix))
                    && (suffix.trim_end().is_empty() || suffix.starts_with([':', '`']))
            })
    })
}

#[cfg(unix)]
#[derive(Clone, Copy, Debug)]
enum DirectoryBlocker {
    DanglingLink,
    LinkThroughFile,
    LinkToFile,
    File,
}

#[cfg(unix)]
impl DirectoryBlocker {
    fn plant(self, destination: &Path) -> Option<std::path::PathBuf> {
        use std::io::ErrorKind;
        use std::os::unix::fs::symlink;

        const BLOCKER: &[u8] = b"do not overwrite";
        if matches!(self, Self::File) {
            fs::write(destination, BLOCKER).unwrap();
            return None;
        }
        let parent = destination.parent().unwrap();
        let target = match self {
            Self::DanglingLink => "missing-directory",
            Self::LinkThroughFile => "blocker/missing-directory",
            Self::LinkToFile => "blocker",
            Self::File => unreachable!(),
        };
        if !matches!(self, Self::DanglingLink) {
            fs::write(parent.join("blocker"), BLOCKER).unwrap();
        }
        symlink(target, destination).unwrap();
        match self {
            Self::DanglingLink => {
                assert_eq!(
                    fs::metadata(destination).unwrap_err().kind(),
                    ErrorKind::NotFound
                );
            },
            Self::LinkThroughFile => {
                assert_eq!(
                    fs::metadata(destination).unwrap_err().kind(),
                    ErrorKind::NotADirectory
                );
            },
            Self::LinkToFile => assert!(fs::metadata(destination).unwrap().is_file()),
            Self::File => unreachable!(),
        }
        Some(target.into())
    }

    fn check_and_remove(self, destination: &Path, target: Option<std::path::PathBuf>) {
        let intact = match target {
            Some(target) => {
                assert_eq!(fs::read_link(destination).unwrap(), target);
                if matches!(self, DirectoryBlocker::DanglingLink) {
                    !destination.with_file_name(target).exists()
                } else {
                    fs::read(destination.with_file_name("blocker")).unwrap() == b"do not overwrite"
                }
            },
            None => fs::read(destination).unwrap() == b"do not overwrite",
        };
        // Inventory reads file contents. Remove the checked blocker and its sentinel first.
        fs::remove_file(destination).unwrap();
        if matches!(
            self,
            DirectoryBlocker::LinkThroughFile | DirectoryBlocker::LinkToFile
        ) {
            fs::remove_file(destination.with_file_name("blocker")).unwrap();
        }
        assert!(intact, "{} was modified", destination.display());
    }

    fn reason(self) -> &'static str {
        match self {
            Self::DanglingLink => "no such file or directory",
            _ => "not a directory",
        }
    }
}

#[cfg(unix)]
fn assert_blocked_codex_destination(path: &str, blocker: DirectoryBlocker, filtered: bool) {
    let project = codex_rebuild_with_metadata_warning(|_| {});
    let destination = project.out(path);
    write(&destination.join("local-notes.txt"), b"retained output\n");
    let saved = project.0.join("retained-codex");
    let prior_saved = inventory(&destination);
    let prior_index = project.bytes(CODEX_INDEX);
    let prior_sourcemap = project.bytes(CODEX_SOURCEMAP);
    fs::rename(&destination, &saved).unwrap();
    let codex = project.out("codex");
    let codex_present = path != "codex";
    let prior_inventory = codex_present.then(|| inventory(&codex));
    let target = blocker.plant(&destination);
    if filtered {
        restrict_helper_to_claude(&project);
    }

    let args: &[&str] = if filtered {
        &["--plugin", "helper"]
    } else {
        &["--sourcemap"]
    };
    let outcome = project.run("build", args);
    let diagnostics = log(&outcome);
    blocker.check_and_remove(&destination, target);
    let index = if codex_present {
        project.bytes(CODEX_INDEX)
    } else {
        fs::read(saved.join(CODEX_INDEX.strip_prefix("codex/").unwrap())).unwrap()
    };
    assert_eq!(outcome.status.code(), Some(1), "{diagnostics}");
    assert_eq!(index, prior_index, "{diagnostics}");
    assert_eq!(
        codex_present.then(|| inventory(&codex)),
        prior_inventory,
        "{diagnostics}"
    );
    assert_eq!(inventory(&saved), prior_saved, "{diagnostics}");
    assert!(
        codex_manifest_conflicts(&diagnostics).is_empty(),
        "{diagnostics}"
    );
    assert_eq!(
        (
            codex_destination_inspection_reported(&diagnostics, path, blocker.reason()),
            codex_helper_metadata_warnings(&diagnostics),
            fs::read(project.out(CODEX_SOURCEMAP)).ok() == Some(prior_sourcemap),
            project.json(CLAUDE_HELPER_MANIFEST)["version"].as_str(),
        ),
        (true, usize::from(!filtered), true, Some("1.1.0")),
        "{path} ({blocker:?}): inspection, WLP023 count, preserved sidecar, Claude version\n{diagnostics}"
    );
}

#[cfg(unix)]
macro_rules! blocked_codex_directory {
    ($test:ident, $path:literal, $blocker:ident) => {
        #[test]
        fn $test() {
            assert_blocked_codex_destination($path, DirectoryBlocker::$blocker, false);
        }
    };
}

fn restrict_helper_to_claude(project: &Collection) {
    project.write(
        "plugins/helper/plugin.yaml",
        format!(
            "{}targets: {{supported: [claude-code]}}\n",
            META.replace("1.0.0", "1.1.0")
        ),
    );
}

fn empty_codex_stage() -> Collection {
    let project = Collection::new("codex, claude-code", "");
    project.plugin("helper", "", true);
    approved(&project.run("build", &["--sourcemap"]));
    fs::rename(project.out("codex"), project.0.join("retained-codex")).unwrap();
    restrict_helper_to_claude(&project);
    project
}

#[cfg(unix)]
mod blocked_codex_directories {
    use super::*;

    blocked_codex_directory!(dangling_host, "codex", DanglingLink);
    blocked_codex_directory!(host_link_through_file, "codex", LinkThroughFile);
    blocked_codex_directory!(dangling_plugins, "codex/plugins", DanglingLink);
    blocked_codex_directory!(plugins_link_through_file, "codex/plugins", LinkThroughFile);
    blocked_codex_directory!(dangling_package, "codex/plugins/helper", DanglingLink);
    blocked_codex_directory!(
        package_link_through_file,
        "codex/plugins/helper",
        LinkThroughFile
    );
    blocked_codex_directory!(package_link_to_file, "codex/plugins/helper", LinkToFile);
    blocked_codex_directory!(package_file, "codex/plugins/helper", File);

    #[test]
    fn filtered_package_link_through_file_without_staged_members() {
        assert_blocked_codex_destination(
            "codex/plugins/helper",
            DirectoryBlocker::LinkThroughFile,
            true,
        );
    }
}

#[test]
fn filtered_codex_package_without_staged_members_stays_absent() {
    let project = codex_rebuild_with_metadata_warning(|_| {});
    let destination = project.out("codex/plugins/helper");
    let saved = project.0.join("retained-codex");
    let prior_saved = inventory(&destination);
    fs::rename(&destination, &saved).unwrap();
    let prior = inventory(&project.out("codex"));
    assert!(project.out(CODEX_SOURCEMAP).is_file());
    restrict_helper_to_claude(&project);

    approved(&project.run("build", &["--plugin", "helper"]));
    assert_eq!(project.json(CLAUDE_HELPER_MANIFEST)["version"], "1.1.0");
    assert!(!destination.exists());
    assert_eq!(inventory(&project.out("codex")), prior);
    assert_eq!(inventory(&saved), prior_saved);
    assert_eq!(
        fs::symlink_metadata(project.out(CODEX_SOURCEMAP))
            .unwrap_err()
            .kind(),
        std::io::ErrorKind::NotFound,
    );
}

#[cfg(unix)]
#[test]
fn dangling_codex_host_with_empty_stage_preserves_sidecar_and_other_host() {
    let project = empty_codex_stage();
    let host = project.out("codex");
    let blocker = DirectoryBlocker::DanglingLink;
    let target = blocker.plant(&host).unwrap();
    let saved = project.0.join("retained-codex");
    let prior_saved = inventory(&saved);
    assert!(
        saved
            .join(CODEX_INDEX.strip_prefix("codex/").unwrap())
            .is_file()
    );
    let prior_sourcemap = project.bytes(CODEX_SOURCEMAP);
    let outcome = project.run("build", &["--sourcemap"]);
    let diagnostics = log(&outcome);
    assert_eq!(outcome.status.code(), Some(1), "{diagnostics}");
    assert_eq!(fs::read_link(&host).unwrap(), target);
    assert!(!host.with_file_name(target).exists());
    assert_eq!(inventory(&saved), prior_saved, "{diagnostics}");
    assert_eq!(
        (
            codex_destination_inspection_reported(&diagnostics, "codex", blocker.reason()),
            fs::read(project.out(CODEX_SOURCEMAP)).ok(),
            project.json(CLAUDE_HELPER_MANIFEST)["version"].as_str(),
        ),
        (true, Some(prior_sourcemap), Some("1.1.0")),
        "{diagnostics}"
    );
}

#[test]
fn absent_codex_host_is_created_with_empty_stage() {
    let project = empty_codex_stage();
    approved(&project.run("build", &["--sourcemap"]));
    assert!(project.out("codex").is_dir());
    assert!(!project.out("codex/plugins").exists());
    assert_eq!(project.json(CLAUDE_HELPER_MANIFEST)["version"], "1.1.0");
}

#[cfg(unix)]
#[test]
fn hookless_codex_rebuild_uses_resolved_package_directory_link() {
    use std::os::unix::fs::symlink;

    let project = codex_rebuild_with_metadata_warning(|_| {});
    let package = project.out("codex/plugins/helper");
    let saved = project.0.join("retained-codex");
    fs::rename(&package, &saved).unwrap();
    symlink(&saved, &package).unwrap();
    assert!(fs::metadata(&package).unwrap().is_dir());

    assert_successful_codex_rebuild(&project);
    assert_eq!(fs::read_link(&package).unwrap(), saved);
    let manifest: Value =
        serde_json::from_slice(&fs::read(saved.join(".codex-plugin/plugin.json")).unwrap())
            .unwrap();
    assert_eq!(manifest["version"], "1.1.0");
}

#[test]
fn absent_codex_package_directories_allow_both_hosts_to_rebuild() {
    for path in ["codex", "codex/plugins", "codex/plugins/helper"] {
        let project = codex_rebuild_with_metadata_warning(|_| {});
        let destination = project.out(path);
        fs::rename(&destination, project.0.join("retained-codex")).unwrap();
        assert_eq!(
            fs::symlink_metadata(&destination).unwrap_err().kind(),
            std::io::ErrorKind::NotFound,
            "{path}"
        );

        assert_successful_codex_rebuild(&project);
        assert!(destination.is_dir(), "{path}");
    }
}

#[test]
fn ordinary_retained_codex_packages_allow_both_hosts_to_rebuild() {
    let project = codex_rebuild_with_metadata_warning(|_| {});
    project.write("out/codex/plugins/local-notes.txt", b"retained output\n");
    let retained = project.out("codex/plugins/review");
    let prior_retained = inventory(&retained);

    assert_successful_codex_rebuild(&project);
    assert_eq!(inventory(&retained), prior_retained);
    assert_eq!(
        project.bytes("codex/plugins/local-notes.txt"),
        b"retained output\n"
    );
}

#[cfg(unix)]
#[test]
fn filtered_codex_build_and_zip_ignore_unrelated_unusable_retained_sibling() {
    let project = codex_rebuild_with_metadata_warning(|_| {});
    let sibling = project.out("codex/plugins/unrelated");
    let target = DirectoryBlocker::LinkThroughFile.plant(&sibling).unwrap();

    approved(&project.run("build", &["--target", "codex", "--plugin", "helper"]));
    approved(&project.run("build", &["--target", "codex", "--zip"]));

    assert_eq!(project.json(CODEX_HELPER_MANIFEST)["version"], "1.1.0");
    assert_eq!(fs::read_link(&sibling).unwrap(), target);
    assert_eq!(
        fs::read(sibling.with_file_name("blocker")).unwrap(),
        b"do not overwrite"
    );
    let zip = read_stored_zip(&project.out("codex.zip"));
    assert!(!zip.keys().any(|path| path.starts_with("plugins/unrelated")));
}

#[test]
fn filtered_build_preserves_withdrawn_output_and_zip_uses_fresh_members() {
    let project = withdrawn_codex_package(|path| fs::write(path, COMPETING_REVIEW).unwrap());
    let withdrawn = project.out("codex/plugins/review");
    let prior = inventory(&withdrawn);
    approved(&project.run("build", &["--target", "codex", "--plugin", "helper"]));
    assert_eq!(inventory(&withdrawn), prior);
    assert_eq!(
        project.json("codex/plugins/helper/.codex-plugin/plugin.json")["version"],
        "1.1.0"
    );

    approved(&project.run("build", &["--target", "codex", "--zip"]));
    assert_eq!(inventory(&withdrawn), prior);
    let zip = read_stored_zip(&project.out("codex.zip"));
    assert!(!zip.keys().any(|path| path.starts_with("plugins/review")));
    assert_eq!(
        zip["plugins/helper/.codex-plugin/plugin.json"]
            .as_deref()
            .unwrap(),
        project.bytes("codex/plugins/helper/.codex-plugin/plugin.json")
    );
}

#[test]
fn dependency_loss_rule_can_be_suppressed_or_promoted_in_lint() {
    let project = Collection::new("codex", "");
    project.plugin("review", "dependencies: [helper]\n", true);
    project.plugin("helper", "", true);
    let default = approved(&project.run("lint", &["--strict"]));
    assert_eq!(
        default
            .lines()
            .filter(|line| line.starts_with("warning")
                && line.contains(DROP_LINE)
                && line.contains("codex")
                && line.contains("review")
                && line.contains("dependencies"))
            .count(),
        1,
        "{default}"
    );

    let source = fs::read_to_string(project.0.join("weaft.yaml")).unwrap();
    project.write(
        "weaft.yaml",
        format!("{source}lint: {{rules: {{WLP023: off}}}}\n"),
    );
    let suppressed = approved(&project.run("lint", &[]));
    assert!(!suppressed.contains(DROP_LINE), "{suppressed}");

    project.write(
        "weaft.yaml",
        format!("{source}lint: {{rules: {{WLP023: error}}}}\n"),
    );
    let promoted = project.run("lint", &[]);
    let diagnostics = log(&promoted);
    assert!(!promoted.status.success(), "{diagnostics}");
    assert_eq!(
        diagnostics
            .lines()
            .filter(|line| line.starts_with("error") && line.contains(DROP_LINE))
            .count(),
        1,
        "{diagnostics}"
    );
}

#[test]
fn withdrawn_regular_file_allows_both_hosts_to_rebuild() {
    let project = codex_rebuild_with_metadata_warning(|_| {});
    let withdrawn = project.out("codex/plugins/review");
    fs::remove_dir_all(&withdrawn).unwrap();
    fs::write(&withdrawn, b"retained output").unwrap();

    assert_successful_codex_rebuild(&project);
    assert_eq!(fs::read(&withdrawn).unwrap(), b"retained output");
}
