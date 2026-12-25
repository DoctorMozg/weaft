//! The override view an artifact gets on one host, with its direct and conditional leaves.

use super::fixtures::*;
use crate::params;
use crate::pipeline::map::{NoTransforms, map_fields};
use crate::pipeline::overrides::{OverrideView, select_for_diagnostics};
use crate::pipeline::resolve::{Scope, resolve};
use serde_json::{Value as Json, json};
use std::collections::BTreeSet;
use weaft_hosts::capability::CODEX;

#[test]
fn dotted_key_remains_in_the_diagnostic_view_when_a_branch_shape_is_invalid() {
    let fixture = flat_api_fixture(
        "dotted-diagnostic",
        "  codex:\n    'when.fast.model': literal\n    when:\n      fast: {model: 42, description: Fast reviewer.}\n",
    );
    let project = fixture.load();
    let agent = artifact(&project, "reviewer");
    let declared = &project.info.parameters;
    let values = params::resolve(declared, &[("fast".to_owned(), "true".to_owned())]).unwrap();
    let (partial, errors) =
        select_for_diagnostics(agent, "codex", declared, &values, &BTreeSet::new());
    assert_conditional_error(
        &errors,
        "targets.codex.when.fast.model",
        "codex",
        "reviewer",
    );
    let partial = partial.unwrap();
    assert_eq!(get(&partial, "when.fast.model"), Some(json!("literal")));
    assert_eq!(get(&partial, "description"), Some(json!("Fast reviewer.")));
    assert_eq!(get(&partial, "model"), None);
}

#[test]
fn direct_block_is_the_effective_block_with_direct_leaf_paths() {
    let fixture = flat_api_fixture(
        "direct",
        "  codex: {model: gpt-6.2-sol, model_reasoning_effort: low}\n",
    );
    let project = fixture.load();
    let view = view(select_flat(&project, "reviewer", "codex", &[]));

    assert_eq!(
        json(view.effective().unwrap()),
        json!({"model": "gpt-6.2-sol", "model_reasoning_effort": "low"})
    );
    assert_eq!(get(&view, "model"), Some(json!("gpt-6.2-sol")));
    let leaf = view.leaf("model").unwrap();
    assert_eq!(leaf.path, "targets.codex.model");
    assert_eq!(leaf.host, "codex");
    assert_eq!(leaf.key, "model");
    assert_eq!(leaf.param, None);
    assert!(leaf.active);
    assert_eq!(view.leaves().len(), 2);
}

#[test]
fn a_true_when_branch_replaces_the_direct_value_and_drops_the_when_key() {
    let fixture = flat_api_fixture(
        "selected",
        "  codex:\n    model: gpt-6.1-terra\n    when:\n      fast: {model: gpt-6.2-sol}\n",
    );
    let project = fixture.load();
    let view = view(select_flat(
        &project,
        "reviewer",
        "codex",
        &[("fast", "true")],
    ));

    assert_eq!(
        json(view.effective().unwrap()),
        json!({"model": "gpt-6.2-sol"})
    );
    let leaf = view.leaf("model").unwrap();
    assert_eq!(leaf.path, "targets.codex.when.fast.model");
    assert_eq!(leaf.param.as_deref(), Some("fast"));
    assert!(leaf.active);
    assert_eq!(json(&leaf.value), json!("gpt-6.2-sol"));
}

#[test]
fn a_false_when_branch_is_inactive_but_still_listed() {
    let fixture = flat_api_fixture(
        "inactive",
        "  codex:\n    model: gpt-6.1-terra\n    when:\n      fast: {model: gpt-6.2-sol}\n",
    );
    let project = fixture.load();
    for overrides in [&[][..], &[("fast", "false")][..]] {
        let view = view(select_flat(&project, "reviewer", "codex", overrides));
        assert_eq!(get(&view, "model"), Some(json!("gpt-6.1-terra")));
        assert_eq!(view.leaf("model").unwrap().path, "targets.codex.model");
        let inactive = view
            .leaves()
            .iter()
            .find(|leaf| leaf.path == "targets.codex.when.fast.model")
            .expect("inactive leaf is enumerated");
        assert!(!inactive.active);
        assert_eq!(inactive.param.as_deref(), Some("fast"));
        assert_eq!(json(&inactive.value), json!("gpt-6.2-sol"));
    }
}

#[test]
fn a_selected_list_replaces_the_whole_direct_list() {
    let fixture = flat_api_fixture(
        "list",
        "  claude-code:\n    tools: [Read, Grep]\n    when:\n      fast: {tools: [Write]}\n",
    );
    let project = fixture.load();
    let base = view(select_flat(&project, "reviewer", "claude-code", &[]));
    assert_eq!(get(&base, "tools"), Some(json!(["Read", "Grep"])));
    let selected = view(select_flat(
        &project,
        "reviewer",
        "claude-code",
        &[("fast", "true")],
    ));
    assert_eq!(get(&selected, "tools"), Some(json!(["Write"])));
}

#[test]
fn disjoint_true_branches_both_apply() {
    let fixture = flat_api_fixture(
        "disjoint",
        "  codex:\n    when:\n      deep: {model: gpt-6.2-astra}\n      quick: {model_reasoning_effort: low}\n",
    );
    let project = fixture.load();
    let view = view(select_flat(
        &project,
        "reviewer",
        "codex",
        &[("deep", "true"), ("quick", "true")],
    ));
    assert_eq!(
        json(view.effective().unwrap()),
        json!({"model": "gpt-6.2-astra", "model_reasoning_effort": "low"})
    );
    assert_eq!(
        view.leaf("model_reasoning_effort").unwrap().path,
        "targets.codex.when.quick.model_reasoning_effort"
    );
}

#[test]
fn two_true_branches_writing_one_key_name_both_params_and_the_key() {
    let fixture = flat_api_fixture(
        "duplicate",
        "  codex:\n    when:\n      deep: {description: Deep review.}\n      quick: {description: Quick review.}\n",
    );
    let project = fixture.load();
    for single in ["deep", "quick"] {
        view(select_flat(
            &project,
            "reviewer",
            "codex",
            &[(single, "true")],
        ));
    }
    let errors = errors(select_flat(
        &project,
        "reviewer",
        "codex",
        &[("deep", "true"), ("quick", "true")],
    ));
    assert_conditional_error(&errors, "description", "codex", "reviewer");
    assert!(
        errors.iter().any(|error| error.message.contains("deep")
            && error.message.contains("quick")
            && error.message.contains("description")),
        "{errors:?}"
    );
}

#[test]
fn an_authored_null_leaf_differs_from_an_absent_key() {
    let fixture = flat_api_fixture(
        "null",
        "  codex:\n    note: null\n    when:\n      fast: {other: null}\n",
    );
    let project = fixture.load();
    let view = view(select_flat(
        &project,
        "reviewer",
        "codex",
        &[("fast", "true")],
    ));
    assert_eq!(get(&view, "note"), Some(Json::Null));
    assert_eq!(get(&view, "other"), Some(Json::Null));
    assert_eq!(get(&view, "missing"), None);
    assert!(view.leaf("missing").is_none());
    assert_eq!(view.leaf("note").unwrap().path, "targets.codex.note");
}

#[test]
fn leaves_enumerate_every_direct_and_conditional_path() {
    let fixture = flat_api_fixture(
        "paths",
        "  codex:\n    model: gpt-6.1-terra\n    description: Codex reviewer.\n    when:\n      fast: {model: gpt-6.2-sol, model_reasoning_effort: low}\n      deep: {description: Deep reviewer.}\n",
    );
    let project = fixture.load();
    let view = view(select_flat(
        &project,
        "reviewer",
        "codex",
        &[("deep", "true")],
    ));
    let paths: BTreeSet<&str> = view
        .leaves()
        .iter()
        .map(|leaf| leaf.path.as_str())
        .collect();
    let expected = BTreeSet::from([
        "targets.codex.model",
        "targets.codex.description",
        "targets.codex.when.fast.model",
        "targets.codex.when.fast.model_reasoning_effort",
        "targets.codex.when.deep.description",
    ]);
    assert_eq!(paths, expected);
    assert_eq!(view.leaves().len(), expected.len());
    for leaf in view.leaves() {
        match leaf.param.as_deref() {
            Some("fast") => assert!(!leaf.active, "{}", leaf.path),
            Some("deep") => assert!(leaf.active, "{}", leaf.path),
            Some(other) => panic!("unexpected param {other}"),
            None => assert!(leaf.path.starts_with("targets.codex.")),
        }
    }
    assert!(view.leaf("model").unwrap().active);
    assert_eq!(
        view.leaf("description").unwrap().path,
        "targets.codex.when.deep.description"
    );
    assert!(view.leaves().iter().all(|leaf| leaf.host == "codex"));
}

#[test]
fn an_artifact_without_a_host_block_has_an_empty_view() {
    let fixture = flat_api_fixture("absent", "  codex: {model: gpt-6.2-sol}\n");
    let project = fixture.load();
    let view = view(select_flat(&project, "reviewer", "cursor", &[]));
    assert!(view.effective().is_none());
    assert!(view.leaves().is_empty());
    assert_eq!(get(&view, "model"), None);
    assert!(OverrideView::empty().effective().is_none());
    assert!(OverrideView::empty().leaves().is_empty());
}

#[test]
fn map_fields_reads_the_selected_view() {
    let fixture = flat_api_fixture(
        "map",
        "  codex:\n    when:\n      fast: {model: gpt-6.2-sol}\n",
    );
    let project = fixture.load();
    let artifact = artifact(&project, "reviewer");
    let resolved = resolve(artifact, &CODEX, Scope::Project);
    let mapped = |overrides: &[(&str, &str)]| -> Vec<(String, Json)> {
        let view = view(select_flat(&project, "reviewer", "codex", overrides));
        map_fields(&resolved, artifact, &view, &NoTransforms)
            .into_iter()
            .map(|(key, value)| (key, json(&value)))
            .collect()
    };
    assert!(mapped(&[("fast", "true")]).contains(&("model".to_owned(), json!("gpt-6.2-sol"))));
    let base = mapped(&[]);
    assert!(base.iter().any(|(key, _)| key == "description"), "{base:?}");
    assert!(base.iter().all(|(key, _)| key != "model"), "{base:?}");
}
