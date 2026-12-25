use super::check;
use crate::companions::SourceDiscovery;
use crate::test_support::Tree;
use weaft_hosts::rules::WLT002;

const PLUGIN: &str = "description: Demo.\nversion: 0.1.0\nauthor: {name: Fixture}\n";

fn unused(tree: &Tree) -> Vec<String> {
    let project = tree.load().expect("fixture loads");
    check(&project, &SourceDiscovery::new(&project))
        .into_iter()
        .filter(|d| d.rule() == &WLT002)
        .map(|d| d.message)
        .collect()
}

fn agent(tree: &Tree, plugin: &str, name: &str, targets: &str) {
    tree.file(
        &format!("plugins/{plugin}/agents/{name}.md"),
        &format!(
            "---\nname: {name}\ndescription: About {name}.\n{targets}---\nNo parameters here.\n"
        ),
    );
}

#[test]
fn a_false_default_selector_counts_and_a_shared_unused_neighbor_is_reported_once() {
    let tree = Tree::collection("conditional-reference", "targets: {supported: [codex]}\n");
    tree.file(
        "plugins/alpha/plugin.yaml",
        &format!(
            "{PLUGIN}parameters:\n  fast: {{type: bool, default: false}}\n  idle: {{type: bool}}\n"
        ),
    );
    tree.file(
        "plugins/beta/plugin.yaml",
        &format!("{PLUGIN}parameters:\n  idle: {{type: bool, default: true}}\n"),
    );
    agent(
        &tree,
        "alpha",
        "reviewer",
        "targets:\n  codex:\n    when:\n      fast: {model: gpt-6.2-sol}\n",
    );
    agent(&tree, "beta", "helper", "");

    assert_eq!(
        unused(&tree),
        ["parameter `idle` is declared but never referenced"]
    );
}

#[test]
fn invalid_selector_lookalikes_are_not_references() {
    let tree = Tree::collection("conditional-lookalike", "targets: {supported: [codex]}\n");
    tree.file(
        "plugins/alpha/plugin.yaml",
        &format!(
            "{PLUGIN}parameters:\n  fast: {{type: bool, default: true}}\n  tone: {{type: string, default: calm}}\n  scalar_branch: {{type: bool, default: true}}\n  listed: {{type: bool, default: true}}\n"
        ),
    );
    tree.file(
        "plugins/beta/plugin.yaml",
        &format!("{PLUGIN}parameters:\n  beta_only: {{type: bool, default: true}}\n"),
    );
    agent(
        &tree,
        "alpha",
        "reviewer",
        "targets:\n  codex:\n    fast: true\n    when:\n      tone: {model: gpt-6.2-sol}\n      beta_only: {model: gpt-6.1-terra}\n",
    );
    agent(
        &tree,
        "alpha",
        "scalar",
        "targets:\n  codex:\n    when:\n      scalar_branch: gpt-6.2-sol\n",
    );
    agent(
        &tree,
        "alpha",
        "listed",
        "targets:\n  codex:\n    when: [listed]\n",
    );
    agent(&tree, "beta", "helper", "");

    assert_eq!(
        unused(&tree),
        [
            "parameter `beta_only` is declared but never referenced",
            "parameter `fast` is declared but never referenced",
            "parameter `listed` is declared but never referenced",
            "parameter `scalar_branch` is declared but never referenced",
            "parameter `tone` is declared but never referenced",
        ]
    );
}

#[test]
fn rejected_branches_and_unregistered_hosts_are_not_references() {
    let tree = Tree::collection("conditional-rejected", "targets: {supported: [codex]}\n");
    tree.file(
        "plugins/alpha/plugin.yaml",
        &format!(
            "{PLUGIN}parameters:\n  shaped: {{type: bool, default: false}}\n  misspelled: {{type: bool, default: false}}\n  kept: {{type: bool, default: false}}\n"
        ),
    );
    agent(
        &tree,
        "alpha",
        "reviewer",
        "targets:\n  codex:\n    when:\n      shaped: {model: [not-a-string]}\n      kept: {model: gpt-6.2-sol}\n  curzor:\n    when:\n      misspelled: {model: gpt-6.2-sol}\n",
    );

    assert_eq!(
        unused(&tree),
        [
            "parameter `misspelled` is declared but never referenced",
            "parameter `shaped` is declared but never referenced",
        ]
    );
}

#[test]
fn selected_markdown_variants_count_in_skill_and_package_sources() {
    let tree = Tree::collection(
        "variant-parameter-references",
        concat!(
            "targets: {supported: [claude-code, codex]}\n",
            "parameters:\n",
            "  companion: {type: bool}\n",
            "  included: {type: bool}\n",
            "  inactive: {type: bool}\n",
            "  reference: {type: bool}\n",
            "  readme: {type: bool}\n",
            "  unrelated: {type: bool}\n",
        ),
    );
    tree.file("plugins/alpha/plugin.yaml", PLUGIN)
        .file(
            "plugins/alpha/skills/example/SKILL.md",
            "---\nname: example\ndescription: Skill.\n---\n{% include 'body.md' %}\n",
        )
        .file("plugins/alpha/skills/example/body.md", "Fallback.\n")
        .file(
            "plugins/alpha/skills/example/body##codex.md",
            "{{ params.included }}\n",
        )
        .file(
            "plugins/alpha/skills/example/guide##codex.md",
            "{{ params.companion }}\n",
        )
        .file(
            "plugins/alpha/skills/example/guide##antigravity.md",
            "{{ params.inactive }}\n",
        )
        .file("plugins/alpha/references/guide.md", "Fallback.\n")
        .file(
            "plugins/alpha/references/guide##codex.md",
            "{{ params.reference }}\n",
        )
        .file("plugins/alpha/README.md.j2", "Fallback.\n")
        .file("plugins/alpha/README.md##codex.j2", "{{ params.readme }}\n")
        .file("fragments/unrelated##codex.j2", "{{ params.unrelated }}\n");

    assert_eq!(
        unused(&tree),
        [
            "parameter `inactive` is declared but never referenced",
            "parameter `unrelated` is declared but never referenced",
        ]
    );
}

#[test]
fn ordinary_fragment_dependencies_count_only_selected_variants() {
    let tree = Tree::new(
        "fragment-variant-parameter-references",
        concat!(
            "targets: {supported: [codex]}\n",
            "parameters:\n",
            "  fallback: {type: bool}\n",
            "  legacy: {type: bool}\n",
            "  selected: {type: bool}\n",
        ),
    );
    tree.file(
        "skills/example.md",
        "---\nname: example\ndescription: Skill.\n---\n{% include 'fragments/wrapper.j2' %}\n",
    )
    .file(
        "fragments/wrapper.j2",
        "{{ params.legacy }} {% include 'fragments/body.j2' %}\n",
    )
    .file("fragments/body.j2", "{{ params.fallback }}\n")
    .file("fragments/body##codex.j2", "{{ params.selected }}\n");

    assert_eq!(
        unused(&tree),
        [
            "parameter `fallback` is declared but never referenced",
            "parameter `legacy` is declared but never referenced",
        ]
    );
}
