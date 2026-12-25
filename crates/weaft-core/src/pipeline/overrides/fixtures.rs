//! Flat-project fixtures for the override view tests.

use crate::diag::Diagnostic;
use crate::ir::{Artifact, Project, Unit};
use crate::params;
use crate::pipeline::overrides::{OverrideView, select};
use crate::test_support::Tree;
use serde_json::Value as Json;
use std::path::Path;
use weaft_hosts::rules::WLC016;

const FLAT_BOOLS: &str = "parameters:\n  fast: {type: bool, default: false}\n  deep: {type: bool, default: false}\n  quick: {type: bool, default: false}\n  tone: {type: string, default: calm}\n";

pub(super) const SKILL: &str = "skills/review/SKILL.md";

pub(super) struct Fixture(Tree);

impl Fixture {
    pub(super) fn new(tag: &str, manifest: &str) -> Self {
        Self(Tree::new(&format!("overrides-{tag}"), manifest))
    }

    /// A Markdown source named after its file (or its skill directory), whose `fields` follow
    /// `description: <description>`.
    pub(super) fn source(&self, relative: &str, description: &str, fields: &str, body: &str) {
        let path = Path::new(relative);
        let stem = path.file_stem().unwrap().to_str().unwrap();
        let name = if stem == "SKILL" {
            path.parent()
                .unwrap()
                .file_name()
                .unwrap()
                .to_str()
                .unwrap()
        } else {
            stem
        };
        self.0.file(
            relative,
            &format!("---\nname: {name}\ndescription: {description}\n{fields}---\n{body}\n"),
        );
    }

    pub(super) fn agent(&self, name: &str, fields: &str) {
        self.source(
            &format!("agents/{name}.md"),
            "Reviews files.",
            fields,
            "Review files.",
        );
    }

    pub(super) fn load(&self) -> Project {
        self.0.load().unwrap()
    }
}

/// A flat project supporting `hosts` (a comma-separated list) with the [`FLAT_BOOLS`] parameters.
pub(super) fn flat_fixture(tag: &str, hosts: &str) -> Fixture {
    Fixture::new(
        tag,
        &format!("targets: {{supported: [{hosts}]}}\n{FLAT_BOOLS}"),
    )
}

pub(super) fn flat_api_fixture(tag: &str, overrides: &str) -> Fixture {
    let fixture = flat_fixture(tag, "claude-code, codex, cursor");
    fixture.agent("reviewer", &format!("targets:\n{overrides}"));
    fixture
}

pub(super) fn artifact<'a>(project: &'a Project, name: &str) -> &'a Artifact {
    project
        .units()
        .into_iter()
        .flat_map(Unit::artifacts)
        .find(|artifact| artifact.frontmatter.name == name)
        .unwrap_or_else(|| panic!("no artifact named {name}"))
}

/// Select the override view for an artifact of the flat project with `--param` style overrides.
pub(super) fn select_flat(
    project: &Project,
    name: &str,
    host: &str,
    overrides: &[(&str, &str)],
) -> Result<OverrideView, Vec<Diagnostic>> {
    let declared = &project.units()[0].info().parameters;
    let overrides: Vec<(String, String)> = overrides
        .iter()
        .map(|(key, value)| ((*key).to_owned(), (*value).to_owned()))
        .collect();
    let params = params::resolve(declared, &overrides).unwrap();
    select(artifact(project, name), host, declared, &params)
}

pub(super) fn view(result: Result<OverrideView, Vec<Diagnostic>>) -> OverrideView {
    result.unwrap_or_else(|errors| panic!("expected a valid override view, got {errors:?}"))
}

pub(super) fn errors(result: Result<OverrideView, Vec<Diagnostic>>) -> Vec<Diagnostic> {
    match result {
        Ok(_) => panic!("expected conditional-override errors"),
        Err(errors) => errors,
    }
}

pub(super) fn json(value: &impl serde::Serialize) -> Json {
    serde_json::to_value(value).unwrap()
}

pub(super) fn get(view: &OverrideView, key: &str) -> Option<Json> {
    view.get(key).map(json)
}

/// Every error is a WLC016 finding for `host` and `artifact`, and one names `path`.
pub(super) fn assert_conditional_error(
    errors: &[Diagnostic],
    path: &str,
    host: &str,
    artifact: &str,
) {
    assert!(!errors.is_empty(), "expected an error naming {path}");
    for error in errors {
        assert_eq!(error.rule(), &WLC016, "{error:?}");
        assert!(error.is_error(), "{error:?}");
        assert_eq!(error.host.as_deref(), Some(host), "{error:?}");
        assert_eq!(
            error.artifact.as_ref().map(|a| a.name.as_str()),
            Some(artifact),
            "{error:?}"
        );
    }
    assert!(
        errors.iter().any(|error| error.message.contains(path)),
        "no error names `{path}`: {errors:?}"
    );
}
