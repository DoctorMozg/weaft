use crate::diag::Diagnostic;
use crate::hooks::HookDocument;
use crate::ir::{Artifact, Project};
use crate::test_support::Tree;
use std::path::Path;
use weaft_hosts::kind::ArtifactKind;

const VALID: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../fixtures/structured_hooks/mz-handoff.json"
));
// A handler without `type`: the error pointer is the handler or its missing member.
const INVALID: &str = r#"{"hooks": {"Stop": [{"hooks": [{"command": "x.sh"}]}]}}"#;

fn hooks(artifacts: &[Artifact]) -> Vec<&Artifact> {
    artifacts
        .iter()
        .filter(|a| a.kind == ArtifactKind::Hook)
        .collect()
}

fn same_file(a: &Path, b: &Path) -> bool {
    std::fs::canonicalize(a).unwrap() == std::fs::canonicalize(b).unwrap()
}

fn unrelated_file_warnings<'a>(project: &'a Project, name: &str) -> Vec<&'a Diagnostic> {
    project
        .warnings
        .iter()
        .filter(|w| w.rule().code() == "WLP022" && w.message.contains(name))
        .collect()
}

/// Load must fail with an error naming `offender` and pointing to `hooks/hooks.json`.
fn assert_load_error(tree: &Tree, offender: &str) {
    let err = tree
        .load()
        .expect_err("hook declaration must fail the load");
    let shown = err.to_string();
    assert!(
        shown.contains(offender),
        "`{shown}` does not name {offender}"
    );
    assert!(
        shown.contains("hooks/hooks.json"),
        "`{shown}` does not point to hooks/hooks.json"
    );
}

#[test]
fn flat_hooks_json_yields_one_hook_artifact() {
    let tree = Tree::new("hooks-flat", "");
    tree.prose("skills/a.md").file("hooks/hooks.json", VALID);
    let project = tree.load().unwrap();
    let found = hooks(&project.artifacts);
    assert_eq!(found.len(), 1);
    let hook = found[0];
    assert_eq!(hook.frontmatter.name, "hooks");
    assert_eq!(hook.frontmatter.description, "");
    assert_eq!(hook.body, "");
    assert!(hook.source_path.ends_with("hooks/hooks.json"));
    assert!(same_file(
        &hook.source_path,
        &tree.root().join("hooks/hooks.json")
    ));
    let doc = HookDocument::from_artifact(hook).expect("packed hook document");
    let events: Vec<_> = doc.events.iter().map(|e| e.name.as_str()).collect();
    assert_eq!(events, ["SessionStart", "Stop"]);
    assert!(project.warnings.is_empty(), "{:?}", project.warnings);
}

// Preservation: a project without hooks/ loads no Hook artifact.
#[test]
fn project_without_hooks_dir_has_no_hook_artifact() {
    let tree = Tree::new("hooks-absent", "");
    tree.prose("skills/a.md");
    assert!(hooks(&tree.load().unwrap().artifacts).is_empty());
}

#[test]
fn invalid_hooks_json_fails_the_load() {
    let tree = Tree::new("hooks-invalid", "");
    tree.file("hooks/hooks.json", INVALID);
    let shown = tree.load().unwrap_err().to_string();
    assert!(shown.contains("hooks.json"), "{shown}");
    assert!(shown.contains("/hooks/Stop/0/hooks/0"), "{shown}");
}

#[test]
fn hooks_json_directory_is_an_error() {
    let tree = Tree::new("hooks-json-dir", "");
    tree.dir("hooks/hooks.json/inner");
    let shown = tree.load().unwrap_err().to_string();
    assert!(shown.contains("hooks.json"), "{shown}");
}

#[test]
fn markdown_under_hooks_is_an_error() {
    let tree = Tree::new("hooks-md", "");
    tree.file("hooks/hooks.json", VALID)
        .prose("hooks/ticket-ready.md");
    assert_load_error(&tree, "ticket-ready.md");

    let alone = Tree::new("hooks-md-alone", "");
    alone.prose("hooks/ticket-ready.md");
    assert_load_error(&alone, "ticket-ready.md");
}

#[test]
fn nested_markdown_under_hooks_is_an_error() {
    let tree = Tree::new("hooks-md-nested", "");
    tree.file("hooks/hooks.json", VALID)
        .prose("hooks/sub/stray-hook.md");
    assert_load_error(&tree, "stray-hook.md");
}

#[test]
fn markdown_reclassified_as_hook_is_an_error() {
    let tree = Tree::new("hooks-kind-override", "");
    tree.file(
        "instructions/sneaky.md",
        "---\nname: sneaky\ndescription: A hook in disguise.\nkind: hook\n---\nBody.\n",
    );
    assert_load_error(&tree, "sneaky.md");
}

#[test]
fn unrelated_files_under_hooks_warn_and_load_nothing() {
    let tree = Tree::new("hooks-unrelated", "");
    tree.file("hooks/hooks.json", VALID)
        .file("hooks/notes.txt", "n\n")
        .file("hooks/helper-scripts/helper.sh", "#!/bin/sh\n");
    let project = tree.load().unwrap();
    assert_eq!(hooks(&project.artifacts).len(), 1);
    assert!(project.artifacts.iter().all(|a| {
        !a.source_path.ends_with("notes.txt")
            && !a
                .source_path
                .starts_with(tree.root().join("hooks/helper-scripts"))
    }));
    assert_eq!(unrelated_file_warnings(&project, "notes.txt").len(), 1);
    assert!(!unrelated_file_warnings(&project, "helper-scripts").is_empty());
    assert!(project.warnings.iter().all(|w| !w.is_error()));
}

#[test]
fn unrelated_file_without_hooks_json_warns_only() {
    let tree = Tree::new("hooks-unrelated-alone", "");
    tree.file("hooks/readme.txt", "r\n");
    let project = tree.load().unwrap();
    assert!(hooks(&project.artifacts).is_empty());
    assert_eq!(unrelated_file_warnings(&project, "readme.txt").len(), 1);
}

#[test]
fn unknown_event_and_handler_key_reach_project_warnings() {
    let tree = Tree::new("hooks-unknown-advisory", "");
    tree.file(
        "hooks/hooks.json",
        r#"{"hooks": {"MadeUpEvent": [{"hooks": [{"type": "command", "command": "a.sh", "accent": "red"}]}]}}"#,
    );
    let project = tree.load().unwrap();
    assert_eq!(hooks(&project.artifacts).len(), 1);
    let advisories: Vec<_> = project
        .warnings
        .iter()
        .filter(|w| w.rule().code() == "WLC005")
        .collect();
    assert_eq!(advisories.len(), 2, "{:?}", project.warnings);
    assert!(advisories.iter().all(|w| !w.is_error()));
    assert!(advisories.iter().any(|w| w.message.contains("MadeUpEvent")));
    assert!(advisories.iter().any(|w| w.message.contains("accent")));
}

#[cfg(unix)]
mod links {
    use super::*;
    use std::os::unix::fs::symlink;

    #[test]
    fn symlinked_hooks_dir_is_an_error() {
        let tree = Tree::new("hooks-link-dir", "");
        tree.file("real-hooks/hooks.json", VALID);
        symlink(tree.root().join("real-hooks"), tree.root().join("hooks")).unwrap();
        let shown = tree.load().unwrap_err().to_string();
        let linked = tree.root().join("hooks").display().to_string();
        assert!(shown.contains(&linked), "`{shown}` does not name {linked}");
    }

    #[test]
    fn symlinked_hooks_json_is_an_error() {
        let tree = Tree::new("hooks-link-leaf", "");
        tree.file("elsewhere.json", VALID).dir("hooks");
        symlink(
            tree.root().join("elsewhere.json"),
            tree.root().join("hooks/hooks.json"),
        )
        .unwrap();
        let shown = tree.load().unwrap_err().to_string();
        assert!(shown.contains("hooks.json"), "{shown}");
    }

    #[test]
    fn sibling_symlink_inside_hooks_is_an_error() {
        let tree = Tree::new("hooks-link-sibling", "");
        tree.file("hooks/hooks.json", VALID)
            .file("other.txt", "o\n");
        symlink(
            tree.root().join("other.txt"),
            tree.root().join("hooks/linked.txt"),
        )
        .unwrap();
        let shown = tree.load().unwrap_err().to_string();
        assert!(shown.contains("linked.txt"), "{shown}");
    }

    /// A collection whose plugin `alpha` has a skill; `link` runs before loading.
    fn plugin_link_error(tag: &str, link: impl FnOnce(&Path)) -> String {
        let tree = Tree::collection(tag, "");
        tree.prose("plugins/alpha/skills/a.md")
            .prose("plugins/beta/skills/b.md");
        let alpha = tree.root().join("plugins").join("alpha");
        link(&alpha);
        tree.load()
            .expect_err("a linked plugin hook declaration must fail the load")
            .to_string()
    }

    #[test]
    fn plugin_symlinked_hooks_dir_is_an_error() {
        let mut linked = String::new();
        let shown = plugin_link_error("coll-link-dir", |alpha| {
            std::fs::create_dir_all(alpha.join("real-hooks")).unwrap();
            std::fs::write(alpha.join("real-hooks").join("hooks.json"), VALID).unwrap();
            symlink(alpha.join("real-hooks"), alpha.join("hooks")).unwrap();
            linked = alpha.join("hooks").display().to_string();
        });
        assert!(shown.contains(&linked), "`{shown}` does not name {linked}");
    }

    #[test]
    fn plugin_hooks_json_linked_outside_the_project_is_an_error() {
        let outside = Tree::new("coll-link-outside-target", "");
        outside.file("leak.json", VALID);
        let shown = plugin_link_error("coll-link-out", |alpha| {
            std::fs::create_dir_all(alpha.join("hooks")).unwrap();
            let target = outside.root().join("leak.json");
            symlink(target, alpha.join("hooks").join("hooks.json")).unwrap();
        });
        assert!(shown.contains("alpha"), "{shown}");
        assert!(shown.contains("hooks.json"), "{shown}");
    }

    #[test]
    fn plugin_hooks_json_linked_inside_the_plugin_is_an_error() {
        let shown = plugin_link_error("coll-link-in", |alpha| {
            std::fs::create_dir_all(alpha.join("hooks")).unwrap();
            std::fs::write(alpha.join("real.json"), VALID).unwrap();
            symlink(
                alpha.join("real.json"),
                alpha.join("hooks").join("hooks.json"),
            )
            .unwrap();
        });
        assert!(shown.contains("alpha"), "{shown}");
        assert!(shown.contains("hooks.json"), "{shown}");
    }

    #[test]
    fn plugin_sibling_symlink_inside_hooks_is_an_error() {
        let shown = plugin_link_error("coll-link-sibling", |alpha| {
            std::fs::create_dir_all(alpha.join("hooks")).unwrap();
            std::fs::write(alpha.join("hooks").join("hooks.json"), VALID).unwrap();
            std::fs::write(alpha.join("other.txt"), "o\n").unwrap();
            symlink(
                alpha.join("other.txt"),
                alpha.join("hooks").join("linked.txt"),
            )
            .unwrap();
        });
        assert!(shown.contains("alpha"), "{shown}");
        assert!(shown.contains("linked.txt"), "{shown}");
    }
}

mod collections {
    use super::*;

    #[test]
    fn invalid_plugin_hooks_fail_the_whole_load() {
        let tree = Tree::collection("hooks-coll-invalid", "");
        tree.prose("plugins/alpha/skills/a.md")
            .file("plugins/alpha/hooks/hooks.json", VALID)
            .prose("plugins/beta/skills/b.md")
            .file("plugins/beta/hooks/hooks.json", INVALID);
        let shown = tree.load().unwrap_err().to_string();
        assert!(shown.contains("beta"), "{shown}");
        assert!(shown.contains("hooks.json"), "{shown}");
    }

    #[test]
    fn plugin_hooks_json_becomes_that_plugins_hook_artifact() {
        let tree = Tree::collection("hooks-coll-valid", "");
        tree.prose("plugins/alpha/skills/a.md")
            .file("plugins/alpha/hooks/hooks.json", VALID)
            .prose("plugins/beta/skills/b.md");
        let project = tree.load().unwrap();
        assert!(
            hooks(&project.artifacts).is_empty(),
            "no project-level hook"
        );
        let plugins = &project.collection.as_ref().unwrap().plugins;
        let alpha = plugins.iter().find(|p| p.name == "alpha").unwrap();
        let beta = plugins.iter().find(|p| p.name == "beta").unwrap();
        let found = hooks(&alpha.artifacts);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].frontmatter.name, "hooks");
        assert!(same_file(
            &found[0].source_path,
            &tree.root().join("plugins/alpha/hooks/hooks.json")
        ));
        assert!(HookDocument::from_artifact(found[0]).is_some());
        assert!(hooks(&beta.artifacts).is_empty());
        assert!(project.warnings.is_empty(), "{:?}", project.warnings);
    }

    #[test]
    fn plugin_markdown_hook_is_an_error() {
        let tree = Tree::collection("hooks-coll-md", "");
        tree.prose("plugins/alpha/skills/a.md")
            .prose("plugins/alpha/hooks/old.md");
        assert_load_error(&tree, "old.md");
    }

    #[test]
    fn plugin_unrelated_file_warning_reaches_project_warnings() {
        let tree = Tree::collection("hooks-coll-unrelated", "");
        tree.prose("plugins/alpha/skills/a.md")
            .file("plugins/alpha/hooks/hooks.json", VALID)
            .file("plugins/alpha/hooks/notes.txt", "n\n");
        let project = tree.load().unwrap();
        assert_eq!(unrelated_file_warnings(&project, "notes.txt").len(), 1);
        let alpha = &project.collection.as_ref().unwrap().plugins[0];
        assert_eq!(hooks(&alpha.artifacts).len(), 1);
    }
}
