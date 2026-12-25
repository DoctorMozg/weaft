use super::*;

use std::os::unix::fs::symlink;

/// Paths the clean host (and its sidecar) may change during a withheld build.
const CLEAN_HOST: &[&str] = &["out/codex/", "out/.weaft/codex."];

fn without(mut nodes: BTreeMap<String, Node>, prefixes: &[&str]) -> BTreeMap<String, Node> {
    nodes.retain(|path, _| !prefixes.iter().any(|prefix| path.starts_with(prefix)));
    nodes
}

/// Build with an unsafe destination, then check the host was withheld without side effects.
/// With `--sourcemap`, the withheld host's prior sidecar is part of the compared tree.
fn assert_withheld(project: &Collection, args: &[&str], destination: &str) {
    let sourcemap = args.contains(&"--sourcemap");
    assert_eq!(
        project.exists(CLAUDE_SIDECAR),
        sourcemap,
        "the first build left a sidecar iff it ran with --sourcemap"
    );
    let before = without(snapshot(project.root()), CLEAN_HOST);
    let built = project.run(args);
    failed(&built, "build into an unsafe destination");
    assert_containment_error(&built, "claude-code", destination, false);
    assert_eq!(
        project.exists(CLAUDE_SIDECAR),
        sourcemap,
        "the withheld host keeps its sidecar"
    );
    assert_eq!(
        without(snapshot(project.root()), CLEAN_HOST),
        before,
        "no new or changed files outside the clean host"
    );
    let codex = text(&project.read(&format!("out/codex/{MEMO_HOOKS}")));
    assert!(
        codex.contains("\"timeout\": 25"),
        "later clean host publishes\n{codex}"
    );
    succeeded(
        &project.run(&["preview", "--target", "claude-code"]),
        "preview",
    );
    succeeded(&project.run(&["lint"]), "lint");
    succeeded(
        &project.run(&["build", "--zip", "--target", "claude-code", "--out", "zip"]),
        "ZIP",
    );
}

/// A first clean build, then a source change so the next build has new bytes to publish.
fn published(sourcemap: bool) -> Collection {
    let project = Collection::new(BOTH, "");
    project.plugin("memo", MEMO, &["memory-inject.sh"]);
    let mut args = vec!["build", "--out", "out"];
    if sourcemap {
        args.push("--sourcemap");
    }
    succeeded(&project.run(&args), "first build");
    project.plugin("memo", &retimed(MEMO), &["memory-inject.sh"]);
    project
}

/// Replace an emitted leaf with a link into an unrelated tree.
fn relink(project: &Collection, leaf: &str) {
    let path = project.root().join(leaf);
    let name = path.file_name().unwrap().to_owned();
    project.write(
        &format!("unrelated/{}", name.to_string_lossy()),
        "unrelated bytes\n",
    );
    fs::remove_file(&path).unwrap_or_else(|error| panic!("{leaf} was published: {error}"));
    symlink(project.root().join("unrelated").join(name), &path).unwrap();
}

#[test]
fn linked_package_directory_withholds_the_host_without_side_effects() {
    let project = Collection::new(BOTH, "");
    project.plugin("memo", &retimed(MEMO), &["memory-inject.sh"]);
    project.write("unrelated/keep.txt", "unrelated tree\n");
    fs::create_dir_all(project.root().join("out/claude-code/plugins")).unwrap();
    symlink(
        project.root().join("unrelated"),
        project.root().join("out/claude-code/plugins/memo"),
    )
    .unwrap();
    assert_withheld(
        &project,
        &["build", "--out", "out"],
        "claude-code/plugins/memo",
    );
}

#[test]
fn linked_leaves_withhold_the_host_without_side_effects() {
    for (leaf, sourcemap) in [
        (format!("claude-code/{MEMO_HOOKS}"), true),
        (
            "claude-code/plugins/memo/scripts/memory-inject.sh".to_owned(),
            false,
        ),
        (
            "claude-code/plugins/memo/.claude-plugin/plugin.json".to_owned(),
            false,
        ),
        (
            "claude-code/.claude-plugin/marketplace.json".to_owned(),
            false,
        ),
        (".weaft/claude-code.sourcemap.json".to_owned(), true),
    ] {
        let project = published(sourcemap);
        relink(&project, &format!("out/{leaf}"));
        let mut args = vec!["build", "--out", "out"];
        if sourcemap {
            args.push("--sourcemap");
        }
        assert_withheld(&project, &args, &leaf);
    }
}

#[test]
fn non_regular_hook_destination_withholds_the_host() {
    let project = published(false);
    let leaf = project.root().join(format!("out/claude-code/{MEMO_HOOKS}"));
    fs::remove_file(&leaf).unwrap();
    fs::create_dir(&leaf).unwrap();
    assert_withheld(
        &project,
        &["build", "--out", "out"],
        &format!("claude-code/{MEMO_HOOKS}"),
    );
}

/// A host that carries no hooks keeps the ordinary writer, which follows links (ADR-0027 §5).
#[test]
fn hookless_build_writes_through_a_linked_host_or_package_directory() {
    for (linked, target) in [
        ("out/claude-code", "elsewhere"),
        ("out/claude-code/plugins/recall", "elsewhere/plugins/recall"),
    ] {
        let project = Collection::new(BOTH, "");
        project.write("plugins/recall/plugin.yaml", PLUGIN_INFO);
        add_skill(&project, "recall");
        fs::create_dir_all(project.root().join(target)).unwrap();
        fs::create_dir_all(project.root().join(linked).parent().unwrap()).unwrap();
        symlink(project.root().join(target), project.root().join(linked)).unwrap();

        let built = project.run(&["build", "--out", "out"]);
        succeeded(&built, &format!("hookless build through linked {linked}"));
        assert!(!stderr(&built).contains("[WLH008 "), "{}", log(&built));
        assert!(
            project.exists("elsewhere/plugins/recall/skills/recall/SKILL.md"),
            "{linked}: the skill is written through the link\n{}",
            log(&built)
        );
    }
}

#[test]
fn linked_hook_leaf_into_an_excluded_sibling_package_withholds_the_host() {
    let project = Collection::new(BOTH, "");
    project.plugin("memo", MEMO, &["memory-inject.sh"]);
    project.plugin("handoff", HANDOFF, &["handoff-stop.sh"]);
    succeeded(&project.run(&["build", "--out", "out"]), "first build");
    project.plugin("memo", &retimed(MEMO), &["memory-inject.sh"]);
    let leaf = project.root().join(format!("out/claude-code/{MEMO_HOOKS}"));
    fs::remove_file(&leaf).unwrap();
    symlink("../../handoff/hooks/hooks.json", &leaf).unwrap();
    assert_withheld(
        &project,
        &["build", "--plugin", "memo", "--out", "out"],
        &format!("claude-code/{MEMO_HOOKS}"),
    );
}
