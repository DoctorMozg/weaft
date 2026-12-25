//! Filtered lint runs check a plugin's merged `when` selectors against the siblings' declarations.

use super::run;
use crate::diag::Severity;
use crate::ir::Project;
use crate::test_support::Tree;
use std::path::{Path, PathBuf};
use weaft_hosts::rules::WLC016;

const OTHER: &str = "description: Other.\nversion: 0.1.0\nauthor: {name: Fixture}\n";

const MERGED_GUIDE: &str = "plugins/other/instructions/guide.md";

const MERGED_CONFLICT: &str = "plugins/other/instructions/conflict.md";

const INVALID_FAST: &str = "`targets.codex.when.fast`: parameter `fast` is not a Boolean";

const DEFAULT_CONFLICT: &str = "`targets.codex.when.broad.description` and `targets.codex.when.shallow.description` set `description` because `broad` and `shallow` are true";

fn source(tree: &Tree, relative: &str, fields: &str, body: &str) {
    let name = Path::new(relative).file_stem().unwrap().to_str().unwrap();
    tree.file(
        relative,
        &format!("---\nname: {name}\ndescription: Guides files.\n{fields}---\n{body}\n"),
    );
}

fn merged_selector_project(tag: &str, other_targets: &str) -> (Tree, Project) {
    let tree = Tree::new(
        tag,
        "plugins_dir: plugins\ntargets: {supported: [codex, claude-code]}\nmarketplace: {name: fixture-market, owner: {name: Fixture}}\n",
    );
    tree.file(
        "plugins/demo/plugin.yaml",
        "description: Demo.\nversion: 0.1.0\nauthor: {name: Fixture}\nparameters:\n  fast: {type: bool, default: true}\n  shallow: {type: bool, default: true}\n  deep: {type: bool, default: true}\n  broad: {type: bool, default: false}\n",
    );
    tree.file(
        "plugins/other/plugin.yaml",
        &format!("{OTHER}{other_targets}parameters:\n  fast: {{type: string, default: calm}}\n  shallow: {{type: bool, default: true}}\n  deep: {{type: bool, default: false}}\n  broad: {{type: bool, default: true}}\n"),
    );
    let block = "  codex:\n    when:\n      fast: {description: Fast.}\n";
    source(&tree, MERGED_GUIDE, &format!("targets:\n{block}"), "Guide.");
    source(
        &tree,
        "plugins/other/instructions/private.md",
        &format!("targets:\n  supported: [claude-code]\n{block}"),
        "Private guide.",
    );
    // These writers conflict under demo's defaults. The sibling only activates shallow.
    source(
        &tree,
        "plugins/other/instructions/defaults.md",
        "targets:\n  codex:\n    when:\n      shallow: {description: Shallow.}\n      deep: {description: Deep.}\n",
        "Defaults guide.",
    );
    source(
        &tree,
        MERGED_CONFLICT,
        "targets:\n  codex:\n    when:\n      broad: {description: Broad.}\n      shallow: {description: Shallow.}\n",
        "Conflicting defaults guide.",
    );
    let project = tree.load().unwrap();
    (tree, project)
}

#[test]
fn filtered_core_lint_checks_merged_selectors_with_the_siblings_declarations() {
    let (_tree, project) = merged_selector_project("fx3-core-merged-selector", "");
    let selected = run(&project, false, &|plugin| {
        plugin.is_none() || plugin == Some("demo")
    });
    let errors: Vec<_> = selected
        .iter()
        .filter(|finding| finding.rule() == &WLC016)
        .collect();
    assert_eq!(errors.len(), 2, "{selected:?}");
    for (name, source, message) in [
        ("guide", MERGED_GUIDE, INVALID_FAST),
        ("conflict", MERGED_CONFLICT, DEFAULT_CONFLICT),
    ] {
        let error = errors
            .iter()
            .find(|error| error.artifact.as_ref().unwrap().name == name)
            .unwrap_or_else(|| panic!("missing {name}: {errors:?}"));
        assert_eq!(error.plugin.as_deref(), Some("other"), "{error:?}");
        assert_eq!(error.host.as_deref(), Some("codex"), "{error:?}");
        assert_eq!(error.severity, Severity::Error, "{error:?}");
        assert_eq!(
            error.location.as_deref(),
            Path::new(source).components().collect::<PathBuf>().to_str(),
            "{error:?}"
        );
        assert!(error.message.contains(message), "{error:?}");
    }
}

#[test]
fn filtered_core_lint_omits_selectors_when_plugin_excludes_merge_host() {
    let (_tree, project) = merged_selector_project(
        "fx3-selector-plugin-excludes-merge",
        "targets: {supported: [claude-code]}\n",
    );
    let selected = run(&project, false, &|plugin| {
        plugin.is_none() || plugin == Some("demo")
    });
    assert!(
        selected.iter().all(|finding| finding.rule() != &WLC016),
        "{selected:?}"
    );
}
