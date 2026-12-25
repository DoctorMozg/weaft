use super::*;
use crate::diag::WeftError;
use crate::test_support::Tree;
use weaft_hosts::kind::ArtifactKind;
use weaft_hosts::rules::WLP009;

const RELATIVE: &str = "must be a relative path inside the project";
const RESERVED: &str = "must not be fragments, assets or a kind folder";
const MISSING: &str = "does not exist or is not a directory";
const KEBAB: &str = "must be kebab-case: lowercase letters and digits joined by single hyphens";
const PREFIX: &str = "must not start with `claude-` or `anthropic-`";

fn plugins_dir_reason(err: WeftError) -> &'static str {
    match err {
        WeftError::PluginsDir { reason, .. } => reason,
        other => panic!("expected a plugins_dir error, got {other:?}"),
    }
}

#[test]
fn discover_two_plugins() {
    let tree = Tree::collection("two", "");
    tree.prose("plugins/beta/agents/b.md")
        .prose("plugins/alpha/skills/a.md");
    let project = tree.load().unwrap();
    let collection = project.collection.as_ref().expect("a collection");
    assert_eq!(collection.plugins_dir, tree.root().join("plugins"));
    let names: Vec<_> = collection.plugins.iter().map(|p| p.name.as_str()).collect();
    assert_eq!(names, ["alpha", "beta"]);

    let alpha = &collection.plugins[0];
    assert_eq!(alpha.dir, tree.root().join("plugins/alpha"));
    assert_eq!(alpha.artifacts.len(), 1);
    assert_eq!(alpha.artifacts[0].kind, ArtifactKind::Skill);
    assert_eq!(alpha.artifacts[0].frontmatter.name, "a");
    assert!(alpha.info.settings.is_none() && alpha.info.ignore.is_empty());
    assert!(alpha.info.plugin.is_none());

    let beta = &collection.plugins[1];
    assert_eq!(beta.artifacts.len(), 1);
    assert_eq!(beta.artifacts[0].kind, ArtifactKind::Subagent);
    assert_eq!(beta.artifacts[0].frontmatter.name, "b");

    assert!(
        project
            .artifacts
            .iter()
            .all(|a| ArtifactKind::from_folder(a.kind.as_str()).is_none())
    );
    assert!(project.warnings.is_empty());
}

#[test]
fn plugins_dir_rejects_invalid_values() {
    let cases: &[(&str, &str)] = &[
        ("plugins_dir:", RELATIVE),
        ("plugins_dir: 3", RELATIVE),
        ("plugins_dir: ''", RELATIVE),
        ("plugins_dir: .", RELATIVE),
        ("plugins_dir: ../x", RELATIVE),
        ("plugins_dir: /abs", RELATIVE),
        ("plugins_dir: a/../plugins", RELATIVE),
        ("plugins_dir: plugins/./x", RELATIVE),
        ("plugins_dir: skills", RESERVED),
        ("plugins_dir: fragments", RESERVED),
        ("plugins_dir: assets/plugins", RESERVED),
        ("plugins_dir: missing", MISSING),
    ];
    for (i, (line, reason)) in cases.iter().enumerate() {
        let tree = Tree::new(&format!("bad-{i}"), &format!("{line}\n"));
        tree.prose("plugins/alpha/skills/a.md");
        let err = tree.load().expect_err(line);
        assert!(
            err.to_string().starts_with("invalid plugins_dir `"),
            "{err}"
        );
        assert_eq!(plugins_dir_reason(err), *reason, "{line}");
    }
}

#[test]
fn plugins_dir_must_be_a_directory() {
    let tree = Tree::new("file", "plugins_dir: plugins\n");
    tree.file("plugins", "not a dir\n");
    assert_eq!(plugins_dir_reason(tree.load().unwrap_err()), MISSING);
}

#[cfg(unix)]
#[test]
fn plugins_dir_symlinks_stay_inside_the_project() {
    let outside = Tree::new("outside-target", "");
    outside.prose("alpha/skills/a.md");
    let tree = Tree::new("outside", "plugins_dir: link\n");
    std::os::unix::fs::symlink(outside.root(), tree.root().join("link")).unwrap();
    assert_eq!(
        plugins_dir_reason(tree.load().unwrap_err()),
        "resolves outside the project"
    );

    let tree = Tree::new("self", "plugins_dir: link\n");
    tree.prose("alpha/skills/a.md");
    std::os::unix::fs::symlink(".", tree.root().join("link")).unwrap();
    assert_eq!(
        plugins_dir_reason(tree.load().unwrap_err()),
        "resolves to the project root"
    );
}

#[test]
fn plugins_dir_empty_is_error() {
    let tree = Tree::collection("empty", "");
    tree.dir("plugins");
    assert_eq!(
        plugins_dir_reason(tree.load().unwrap_err()),
        "contains no plugin"
    );

    let tree = Tree::collection("notes", "");
    tree.file("plugins/notes/readme.md", "notes\n");
    assert_eq!(
        plugins_dir_reason(tree.load().unwrap_err()),
        "contains no plugin"
    );
}

#[test]
fn plugin_names_must_be_kebab() {
    for bad in ["My_Plugin", "a--b", "-x", "x-", "my.tools", "my_tools", ""] {
        assert!(!is_kebab_name(bad), "{bad}");
        let err = validate_plugin_name(bad).unwrap_err();
        assert!(
            matches!(&err, WeftError::PluginName { name, reason } if name == bad && *reason == KEBAB),
            "{bad}: {err:?}"
        );
    }
    for bad in ["claude-tools", "anthropic-x"] {
        assert!(is_kebab_name(bad));
        let err = validate_plugin_name(bad).unwrap_err();
        assert!(
            matches!(&err, WeftError::PluginName { reason, .. } if *reason == PREFIX),
            "{bad}: {err:?}"
        );
    }
    for good in ["claudex", "a1-b2", "0", "claude"] {
        assert!(validate_plugin_name(good).is_ok(), "{good}");
    }

    let tree = Tree::collection("badname", "");
    tree.prose("plugins/My_Plugin/skills/a.md");
    let err = tree.load().unwrap_err();
    assert!(
        err.to_string().contains("invalid plugin name `My_Plugin`"),
        "{err}"
    );
}

#[test]
fn folded_names_never_both_load() {
    let tree = Tree::collection("folded", "");
    tree.prose("plugins/my-tools/skills/a.md")
        .prose("plugins/my_tools/skills/b.md");
    let err = tree.load().unwrap_err();
    assert!(
        matches!(&err, WeftError::PluginName { name, .. } if name == "my_tools"),
        "{err:?}"
    );
}

#[cfg(unix)]
#[test]
fn symlinked_plugin_dir_is_skipped_with_warning() {
    let tree = Tree::collection("symlinked-plugin", "");
    tree.prose("plugins/alpha/skills/a.md")
        .prose("elsewhere/beta/skills/b.md");
    std::os::unix::fs::symlink(
        tree.root().join("elsewhere/beta"),
        tree.root().join("plugins/beta"),
    )
    .unwrap();
    let project = tree.load().unwrap();
    let names: Vec<_> = project
        .collection
        .as_ref()
        .unwrap()
        .plugins
        .iter()
        .map(|p| p.name.as_str())
        .collect();
    assert_eq!(names, ["alpha"]);
    assert_eq!(project.warnings.len(), 1, "got: {:?}", project.warnings);
    let warning = &project.warnings[0];
    assert_eq!(warning.rule(), &WLP009);
    assert_eq!(
        warning.message,
        "`plugins/beta` is a symlink; symlinked plugin directories are not followed; skipped"
    );
}

#[test]
fn assets_only_dir_is_skipped_with_warning() {
    let tree = Tree::collection("assets-only", "");
    tree.file("plugins/x/assets/n.txt", "n\n")
        .prose("plugins/alpha/skills/a.md")
        .file("plugins/stray.md", "ignored\n");
    let project = tree.load().unwrap();
    let names: Vec<_> = project
        .collection
        .as_ref()
        .unwrap()
        .plugins
        .iter()
        .map(|p| p.name.as_str())
        .collect();
    assert_eq!(names, ["alpha"]);
    assert_eq!(project.warnings.len(), 1);
    let warning = &project.warnings[0];
    assert_eq!(warning.rule(), &WLP009);
    assert!(!warning.is_error());
    assert_eq!(
        warning.message,
        "`plugins/x` is not a plugin (no kind folder or plugin.yaml); skipped"
    );
    assert!(warning.plugin.is_none());

    let tree = Tree::collection("assets-alone", "");
    tree.file("plugins/x/assets/n.txt", "n\n");
    assert_eq!(
        plugins_dir_reason(tree.load().unwrap_err()),
        "contains no plugin"
    );
}

#[test]
fn plugin_yaml_only_plugin_has_no_artifacts() {
    let tree = Tree::collection("yaml-only", "");
    tree.file(
        "plugins/empty/plugin.yaml",
        "\u{feff}description: Nothing yet.\n",
    );
    let project = tree.load().unwrap();
    let plugins = &project.collection.as_ref().unwrap().plugins;
    assert_eq!(plugins.len(), 1);
    assert_eq!(plugins[0].name, "empty");
    assert!(plugins[0].artifacts.is_empty());
    assert_eq!(
        plugins[0].manifest.description.as_deref(),
        Some("Nothing yet.")
    );

    let tree = Tree::collection("yaml-blank", "");
    tree.file("plugins/blank/plugin.yaml", "");
    let project = tree.load().unwrap();
    assert!(
        project.collection.unwrap().plugins[0]
            .manifest
            .description
            .is_none()
    );
}

#[test]
fn root_sources_rejected() {
    for folder in [
        "skills",
        "assets",
        "agents",
        "instructions",
        "commands",
        "hooks",
    ] {
        let tree = Tree::collection(&format!("root-{folder}"), "");
        tree.prose("plugins/alpha/skills/a.md").dir(folder);
        let err = tree.load().unwrap_err();
        assert!(
            matches!(&err, WeftError::RootSources { folder: f } if f == folder),
            "{folder}: {err:?}"
        );
        assert!(
            err.to_string()
                .contains(&format!("`{folder}/` at the project root"))
        );
    }
    let tree = Tree::collection("root-fragments", "");
    tree.prose("plugins/alpha/skills/a.md").dir("fragments");
    assert!(tree.load().is_ok());
}

#[test]
fn plugin_yaml_unknown_key_has_span() {
    let tree = Tree::collection("unknown-key", "");
    tree.file(
        "plugins/alpha/plugin.yaml",
        "description: d\nsettings: {}\n",
    );
    let err = tree.load().unwrap_err();
    assert_eq!(err.to_string(), "invalid plugin.yaml for plugin `alpha`");
    match err {
        WeftError::PluginManifest { plugin, label, .. } => {
            assert_eq!(plugin, "alpha");
            assert!(label.contains("settings"), "{label}");
        },
        other => panic!("expected a manifest error, got {other:?}"),
    }
}

#[test]
fn collection_marketplace_is_typed() {
    let tree = Tree::collection("market", "marketplace: {name: m, owner: {name: o}}\n");
    tree.prose("plugins/alpha/skills/a.md");
    let project = tree.load().unwrap();
    let market = project
        .collection
        .unwrap()
        .marketplace
        .expect("typed marketplace");
    assert_eq!(
        (market.name.as_str(), market.owner.name.as_str()),
        ("m", "o")
    );

    let tree = Tree::collection("market-absent", "");
    tree.prose("plugins/alpha/skills/a.md");
    assert!(
        tree.load()
            .unwrap()
            .collection
            .unwrap()
            .marketplace
            .is_none()
    );

    let tree = Tree::collection("market-bad", "marketplace: 7\n");
    tree.prose("plugins/alpha/skills/a.md");
    let err = tree.load().unwrap_err();
    assert!(matches!(err, WeftError::Marketplace { .. }), "{err:?}");
    let code = miette::Diagnostic::code(&err).unwrap().to_string();
    assert_eq!(code, "weaft::plugin::marketplace");
}

#[test]
fn collection_never_synthesizes_plugin_singleton() {
    let tree = Tree::collection("identity", "plugin:\n  name: x\n");
    tree.prose("plugins/alpha/skills/a.md");
    let project = tree.load().unwrap();
    let plugins = &project.collection.as_ref().unwrap().plugins;
    assert!(
        project
            .artifacts
            .iter()
            .chain(plugins.iter().flat_map(|p| &p.artifacts))
            .all(|a| a.kind != ArtifactKind::Plugin)
    );
}

#[test]
fn plugin_markdown_cannot_declare_manifest_kinds() {
    let settings = "---\nname: s\ndescription: S.\nkind: settings\n---\nBody.\n";
    let tree = Tree::collection("manifest-kind", "");
    tree.file("plugins/alpha/instructions/s.md", settings);
    let err = tree.load().unwrap_err();
    assert_eq!(
        err.to_string(),
        "plugin `alpha`: `instructions/s.md` declares `kind: settings`, which only weaft.yaml can declare"
    );
    let code = miette::Diagnostic::code(&err).unwrap().to_string();
    assert_eq!(code, "weaft::plugin::config");

    let flat = Tree::new("manifest-kind-flat", "");
    flat.file("instructions/s.md", settings);
    let project = flat.load().unwrap();
    assert!(
        project
            .artifacts
            .iter()
            .any(|a| a.kind == ArtifactKind::Settings && a.frontmatter.name == "s")
    );
}

#[test]
fn shadowed_flat_skill_retained_in_collections() {
    let tree = Tree::collection("shadowed", "");
    tree.prose("plugins/alpha/skills/x.md")
        .prose("plugins/alpha/skills/x/SKILL.md")
        .prose("plugins/alpha/skills/y.md");
    let project = tree.load().unwrap();
    let alpha = &project.collection.as_ref().unwrap().plugins[0];
    let skills: Vec<_> = alpha
        .artifacts
        .iter()
        .filter(|a| a.kind == ArtifactKind::Skill)
        .map(|a| {
            a.source_path
                .strip_prefix(&alpha.dir)
                .unwrap()
                .to_path_buf()
        })
        .collect();
    assert_eq!(
        skills,
        [PathBuf::from("skills/x/SKILL.md"), "skills/y.md".into()]
    );
    assert_eq!(alpha.shadowed_skills, [PathBuf::from("skills/x.md")]);

    let flat = Tree::new("shadowed-flat", "");
    flat.prose("skills/x.md").prose("skills/x/SKILL.md");
    let project = flat.load().unwrap();
    let skills: Vec<_> = project
        .artifacts
        .iter()
        .map(|a| {
            a.source_path
                .strip_prefix(flat.root())
                .unwrap()
                .to_path_buf()
        })
        .collect();
    assert_eq!(skills, [PathBuf::from("skills/x/SKILL.md")]);
}

#[cfg(unix)]
#[test]
fn plugin_internal_symlink_escaping_root_is_rejected() {
    use std::os::unix::fs::symlink;
    let outside = std::env::temp_dir().join(format!("weaft-discover-ext-{}", std::process::id()));
    drop(std::fs::remove_dir_all(&outside));
    std::fs::create_dir_all(&outside).unwrap();
    std::fs::write(outside.join("leak.txt"), "secret").unwrap();

    let tree = Tree::collection("inner-symlink", "");
    tree.prose("plugins/alpha/skills/a.md");
    symlink(&outside, tree.root().join("plugins/alpha/assets")).unwrap();
    let err = tree.load().unwrap_err();
    assert!(
        matches!(err, WeftError::PluginConfig { ref plugin, ref message }
            if plugin == "alpha" && message.contains("resolves outside the project")),
        "expected PluginConfig error; got: {err:?}"
    );
    drop(std::fs::remove_dir_all(&outside));
}
