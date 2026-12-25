//! Effective host override views, conditional `when.<param>` values and selected model fields
//! (ADR-0030, ADR-0031) through the public compiler API and commands.

#![allow(clippy::unwrap_used)]

use assert_cmd::Command;
use serde_json::{Value as Json, json};
use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};
use weaft_core::Diagnostic;
use weaft_core::ir::{Artifact, Project, Unit};
use weaft_core::pipeline::map::{NoTransforms, map_fields};
use weaft_core::pipeline::overrides::{OverrideView, select};
use weaft_core::pipeline::resolve::{Scope, resolve};
use weaft_hosts::kind::ArtifactKind;
use weaft_hosts::model_aliases::{MappedValue, ValueTable, lookup, tables};
use weaft_hosts::rules::{self, WLC016, WLC017};
use weaft_targets::target_by_id;

const AGENT: &str = "agents/reviewer.md";
const SKILL: &str = "skills/review/SKILL.md";
const CODEX_AGENT: &str = "codex/.codex/agents/reviewer.toml";
const CLAUDE_AGENT: &str = "claude-code/agents/reviewer.md";
const ANTIGRAVITY_AGENT: &str = "antigravity/.agents/agents/reviewer.md";

struct Fixture(PathBuf);

impl Fixture {
    fn new(tag: &str, manifest: &str) -> Self {
        let root =
            std::env::temp_dir().join(format!("weaft-agent-fields-{tag}-{}", std::process::id()));
        drop(fs::remove_dir_all(&root));
        fs::create_dir_all(&root).unwrap();
        let fixture = Self(root);
        fixture.write(
            "weaft.yaml",
            format!("name: fixture\nversion: 0.1.0\n{manifest}"),
        );
        fixture
    }

    fn write(&self, relative: &str, contents: impl AsRef<[u8]>) {
        let path = self.0.join(relative);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, contents).unwrap();
    }

    /// A Markdown source named after its file (or its skill directory), whose `fields` follow
    /// `description: <description>`.
    fn source(&self, relative: &str, description: &str, fields: &str, body: &str) {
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
        self.write(
            relative,
            format!("---\nname: {name}\ndescription: {description}\n{fields}---\n{body}\n"),
        );
    }

    fn agent(&self, name: &str, fields: &str) {
        self.source(
            &format!("agents/{name}.md"),
            "Reviews files.",
            fields,
            "Review files.",
        );
    }

    fn cmd(&self, subcommand: &str) -> Command {
        let mut command = Command::cargo_bin("weaft").unwrap();
        command.current_dir(&self.0).env("NO_COLOR", "1").args([
            subcommand,
            "--manifest-path",
            "weaft.yaml",
        ]);
        command
    }

    fn build(&self, out: &str) -> Command {
        let mut command = self.cmd("build");
        command.args(["--out", out]);
        command
    }

    fn mapped_build(&self, out: &str) -> Command {
        let mut command = self.build(out);
        command.arg("--sourcemap");
        command
    }

    fn codex_zip(&self) -> Command {
        let mut command = self.build("out");
        command.args(["--target", "codex", "--zip"]);
        command
    }

    fn read(&self, relative: &str) -> String {
        let path = self.0.join(relative);
        fs::read_to_string(&path)
            .unwrap_or_else(|error| panic!("reading {}: {error}", path.display()))
    }

    fn bytes(&self, relative: &str) -> Vec<u8> {
        fs::read(self.0.join(relative)).unwrap()
    }

    fn load(&self) -> Project {
        weaft_core::parse::load_project(&self.0).unwrap()
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        drop(fs::remove_dir_all(&self.0));
    }
}

struct Run {
    success: bool,
    code: Option<i32>,
    stdout: String,
    stderr: String,
}

fn run(mut command: Command) -> Run {
    let output = command.output().unwrap();
    Run {
        success: output.status.success(),
        code: output.status.code(),
        stdout: String::from_utf8_lossy(&output.stdout).into_owned(),
        stderr: String::from_utf8_lossy(&output.stderr).into_owned(),
    }
}

fn lines_with<'a>(text: &'a str, needle: &str) -> Vec<&'a str> {
    text.lines().filter(|line| line.contains(needle)).collect()
}

/// A Markdown frontmatter value on one line.
fn field<'a>(contents: &'a str, key: &str) -> Option<&'a str> {
    let header = contents
        .strip_prefix("---\n")
        .and_then(|rest| rest.split_once("\n---\n"))
        .unwrap_or_else(|| panic!("expected Markdown frontmatter:\n{contents}"))
        .0;
    header.lines().find_map(|line| {
        let (name, value) = line.split_once(": ")?;
        (name == key).then_some(value)
    })
}

/// A top-level TOML string value written as `key = "value"`; any other form is a failure.
fn toml_value<'a>(contents: &'a str, key: &str) -> Option<&'a str> {
    let prefix = format!("{key} = ");
    let raw = contents
        .lines()
        .find_map(|line| line.strip_prefix(prefix.as_str()))?;
    let value = raw
        .strip_prefix('"')
        .and_then(|value| value.strip_suffix('"'))
        .unwrap_or_else(|| panic!("`{key}` is not a basic TOML string: {raw}"));
    Some(value)
}

fn artifact<'a>(project: &'a Project, name: &str) -> &'a Artifact {
    project
        .units()
        .into_iter()
        .flat_map(Unit::artifacts)
        .find(|artifact| artifact.frontmatter.name == name)
        .unwrap_or_else(|| panic!("no artifact named {name}"))
}

/// Select the override view for an artifact of the flat project with `--param` style overrides.
fn select_flat(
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
    let params = weaft_core::params::resolve(declared, &overrides).unwrap();
    select(artifact(project, name), host, declared, &params)
}

fn view(result: Result<OverrideView, Vec<Diagnostic>>) -> OverrideView {
    result.unwrap_or_else(|errors| panic!("expected a valid override view, got {errors:?}"))
}

fn errors(result: Result<OverrideView, Vec<Diagnostic>>) -> Vec<Diagnostic> {
    match result {
        Ok(_) => panic!("expected conditional-override errors"),
        Err(errors) => errors,
    }
}

fn json(value: &impl serde::Serialize) -> Json {
    serde_json::to_value(value).unwrap()
}

fn get(view: &OverrideView, key: &str) -> Option<Json> {
    view.get(key).map(json)
}

/// Every error is a WLC016 finding for `host` and `artifact`, and one names `path`.
fn assert_conditional_error(errors: &[Diagnostic], path: &str, host: &str, artifact: &str) {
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

fn outcome(value: MappedValue) -> String {
    match value {
        MappedValue::Absent => "absent".to_owned(),
        MappedValue::Mapped(value) => format!("mapped:{value}"),
        MappedValue::Rejected { value } => format!("rejected:{value}"),
    }
}

fn subagent_lookup(host: &str, field: &str, value: Option<&str>) -> String {
    outcome(lookup(host, ArtifactKind::Subagent, field, value))
}

/// The dated value tables for a subagent field on one host.
fn subagent_tables(host: &str, field: &str) -> Vec<&'static ValueTable> {
    tables()
        .iter()
        .filter(|table| {
            table.host == host && table.kind == ArtifactKind::Subagent && table.field == field
        })
        .collect()
}

/// `YYYY-MM-DD` with a month of 01-12 and a day of 01-31.
fn is_iso_date(text: &str) -> bool {
    let digits = |part: &str, len: usize| {
        part.len() == len && part.bytes().all(|byte| byte.is_ascii_digit())
    };
    let parts: Vec<&str> = text.split('-').collect();
    let [year, month, day] = parts.as_slice() else {
        return false;
    };
    digits(year, 4)
        && digits(month, 2)
        && digits(day, 2)
        && (1..=12).contains(&month.parse::<u32>().unwrap())
        && (1..=31).contains(&day.parse::<u32>().unwrap())
}

/// A value table names where its data came from and when it was checked.
fn assert_dated(table: &ValueTable) {
    let label = format!("{} {}", table.host, table.field);
    assert!(!table.source.trim().is_empty(), "{label}: empty source");
    assert!(
        is_iso_date(table.checked_on),
        "{label}: checked_on {:?} is not YYYY-MM-DD",
        table.checked_on
    );
}

const FLAT_BOOLS: &str = "parameters:\n  fast: {type: bool, default: false}\n  deep: {type: bool, default: false}\n  quick: {type: bool, default: false}\n  tone: {type: string, default: calm}\n";

/// A flat project supporting `hosts` (a comma-separated list) with the [`FLAT_BOOLS`] parameters.
fn flat_fixture(tag: &str, hosts: &str) -> Fixture {
    Fixture::new(
        tag,
        &format!("targets: {{supported: [{hosts}]}}\n{FLAT_BOOLS}"),
    )
}

fn flat_api_fixture(tag: &str, overrides: &str) -> Fixture {
    let fixture = flat_fixture(tag, "claude-code, codex, cursor");
    fixture.agent("reviewer", &format!("targets:\n{overrides}"));
    fixture
}

mod effective_view {
    use super::*;

    #[test]
    fn dotted_key_remains_in_the_diagnostic_view_when_a_branch_shape_is_invalid() {
        let fixture = flat_api_fixture(
            "dotted-diagnostic",
            "  codex:\n    'when.fast.model': literal\n    when:\n      fast: {model: 42, description: Fast reviewer.}\n",
        );
        let project = fixture.load();
        let agent = artifact(&project, "reviewer");
        let declared = &project.info.parameters;
        let values =
            weaft_core::params::resolve(declared, &[("fast".to_owned(), "true".to_owned())])
                .unwrap();
        let (partial, errors) = weaft_core::pipeline::overrides::select_for_diagnostics(
            agent,
            "codex",
            declared,
            &values,
            &BTreeSet::new(),
        );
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
    fn a_true_branch_wins_over_a_direct_value_authored_after_it() {
        let fixture = flat_api_fixture(
            "when-first",
            "  codex:\n    when:\n      deep: {model: gpt-6.2-astra}\n    model: gpt-6.2-sol\n  claude-code:\n    when:\n      deep: {tools: [Write]}\n    tools: [Read, Grep]\n",
        );
        let project = fixture.load();
        for (host, key, selected, direct) in [
            (
                "codex",
                "model",
                json!("gpt-6.2-astra"),
                json!("gpt-6.2-sol"),
            ),
            (
                "claude-code",
                "tools",
                json!(["Write"]),
                json!(["Read", "Grep"]),
            ),
        ] {
            let deep = view(select_flat(&project, "reviewer", host, &[("deep", "true")]));
            assert_eq!(get(&deep, key), Some(selected.clone()), "{host}");
            let leaf = deep.leaf(key).unwrap();
            assert_eq!(leaf.path, format!("targets.{host}.when.deep.{key}"));
            assert_eq!(json(&leaf.value), selected, "{host}");
            for overrides in [&[][..], &[("deep", "false")][..]] {
                let base = view(select_flat(&project, "reviewer", host, overrides));
                assert_eq!(get(&base, key), Some(direct.clone()), "{host}");
                assert_eq!(
                    base.leaf(key).unwrap().path,
                    format!("targets.{host}.{key}")
                );
            }
        }
        let mut build = fixture.build("dist");
        build.args(["--param", "deep=true"]);
        let run = run(build);
        assert!(run.success, "{}", run.stderr);
        let codex = fixture.read(&format!("dist/{CODEX_AGENT}"));
        assert_eq!(toml_value(&codex, "model"), Some("gpt-6.2-astra"));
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
    fn a_declared_boolean_without_a_default_is_inactive_until_set() {
        let fixture = Fixture::new(
            "defaultless",
            "targets: {supported: [codex]}\nparameters:\n  bare: {type: bool}\n",
        );
        fixture.agent(
            "reviewer",
            "targets:\n  codex:\n    when:\n      bare: {model: gpt-6.2-sol}\n",
        );
        let project = fixture.load();
        let unset = view(select_flat(&project, "reviewer", "codex", &[]));
        assert_eq!(get(&unset, "model"), None);
        assert!(view_leaf_inactive(&unset, "targets.codex.when.bare.model"));
        let set = view(select_flat(
            &project,
            "reviewer",
            "codex",
            &[("bare", "true")],
        ));
        assert_eq!(get(&set, "model"), Some(json!("gpt-6.2-sol")));

        fixture.build("unset").assert().success();
        let agent = fixture.read(&format!("unset/{CODEX_AGENT}"));
        assert_eq!(toml_value(&agent, "model"), None, "{agent}");
        fixture
            .build("set")
            .args(["--param", "bare=true"])
            .assert()
            .success();
        let agent = fixture.read(&format!("set/{CODEX_AGENT}"));
        assert_eq!(toml_value(&agent, "model"), Some("gpt-6.2-sol"), "{agent}");
    }

    fn view_leaf_inactive(view: &OverrideView, path: &str) -> bool {
        view.leaves()
            .iter()
            .find(|leaf| leaf.path == path)
            .is_some_and(|leaf| !leaf.active)
    }

    #[test]
    fn map_fields_reads_the_selected_view() {
        let fixture = flat_api_fixture(
            "map",
            "  codex:\n    when:\n      fast: {model: gpt-6.2-sol}\n",
        );
        let project = fixture.load();
        let artifact = artifact(&project, "reviewer");
        let target = target_by_id("codex").unwrap();
        let resolved = resolve(artifact, target.capabilities(), Scope::Project);
        let mapped = |overrides: &[(&str, &str)]| -> Vec<(String, Json)> {
            let view = view(select_flat(&project, "reviewer", "codex", overrides));
            map_fields(&resolved, artifact, &view, &NoTransforms)
                .into_iter()
                .map(|(key, value)| (key, json(&value)))
                .collect()
        };
        assert!(mapped(&[("fast", "true")]).contains(&("model".to_owned(), json!("gpt-6.2-sol"))));
        assert!(mapped(&[]).iter().all(|(key, _)| key != "model"));
    }

    #[test]
    fn templates_see_raw_metadata_while_frontmatter_uses_overrides() {
        let fixture = Fixture::new(
            "raw-template",
            "targets: {supported: [claude-code, codex, antigravity]}\n",
        );
        fixture.source(
            AGENT,
            "Base agent.",
            "targets:\n  claude-code: {tools: [Read, Grep]}\n  codex: {description: Codex agent.}\n  antigravity: {description: Antigravity agent.}\n",
            "RAW[{{ agent.description }}|{{ agent.tools | join(\",\") }}]",
        );
        fixture.source(
            SKILL,
            "Base skill.",
            "targets:\n  codex: {description: Codex skill.}\n",
            "RAW[{{ skill.description }}]",
        );

        // Preview prints one host, so each host is previewed on its own.
        for (host, overridden) in [
            ("claude-code", &["tools:\n- Read\n- Grep\n"][..]),
            (
                "codex",
                &[
                    "description = \"Codex agent.\"",
                    "description: Codex skill.",
                ],
            ),
            ("antigravity", &["description: Antigravity agent."]),
        ] {
            let mut command = fixture.cmd("preview");
            command.args(["--target", host]);
            let preview = run(command);
            assert!(preview.success, "{host}: {}", preview.stderr);
            let out = &preview.stdout;
            assert_eq!(out.matches("RAW[Base agent.|]").count(), 1, "{host}: {out}");
            assert_eq!(out.matches("RAW[Base skill.]").count(), 1, "{host}: {out}");
            for leaked in ["RAW[Codex", "RAW[Antigravity", "|Read"] {
                assert!(!out.contains(leaked), "{host}: {out}");
            }
            for frontmatter in overridden {
                assert!(out.contains(frontmatter), "{host}: {frontmatter}\n{out}");
            }
        }
    }
}

mod conditional_validation {
    use super::*;

    fn rejected(tag: &str, host: &str, overrides: &str, path: &str) {
        let fixture = flat_api_fixture(tag, overrides);
        let project = fixture.load();
        let errors = errors(select_flat(&project, "reviewer", host, &[]));
        assert_conditional_error(&errors, path, host, "reviewer");
    }

    #[test]
    fn null_and_non_mapping_when_blocks_are_rejected() {
        rejected(
            "when-null",
            "codex",
            "  codex: {when: null}\n",
            "targets.codex.when",
        );
        rejected(
            "when-list",
            "codex",
            "  codex: {when: [fast]}\n",
            "targets.codex.when",
        );
        rejected(
            "when-scalar-branch",
            "codex",
            "  codex: {when: {fast: gpt-6.2-sol}}\n",
            "targets.codex.when.fast",
        );
    }

    #[test]
    fn nested_when_is_rejected() {
        rejected(
            "nested",
            "codex",
            "  codex:\n    when:\n      fast:\n        when:\n          deep: {model: gpt-6.2-sol}\n",
            "targets.codex.when.fast.when",
        );
    }

    #[test]
    fn undeclared_and_non_boolean_names_are_rejected() {
        rejected(
            "undeclared",
            "codex",
            "  codex: {when: {ghost: {model: gpt-6.2-sol}}}\n",
            "targets.codex.when.ghost",
        );
        rejected(
            "non-boolean",
            "codex",
            "  codex: {when: {tone: {model: gpt-6.2-sol}}}\n",
            "targets.codex.when.tone",
        );
    }

    #[test]
    fn an_ad_hoc_param_does_not_declare_a_when_name() {
        let fixture =
            flat_api_fixture("ad-hoc", "  codex: {when: {ghost: {model: gpt-6.2-sol}}}\n");
        let project = fixture.load();
        let errors = errors(select_flat(
            &project,
            "reviewer",
            "codex",
            &[("ghost", "true")],
        ));
        assert_conditional_error(&errors, "targets.codex.when.ghost", "codex", "reviewer");

        let build = run({
            let mut command = fixture.build("dist");
            command.args(["--target", "codex", "--param", "ghost=true"]);
            command
        });
        assert!(!build.success, "{}", build.stderr);
        assert!(
            lines_with(&build.stderr, "WLC016")
                .iter()
                .any(|line| line.contains("targets.codex.when.ghost") && line.contains("reviewer")),
            "{}",
            build.stderr
        );
        assert!(!fixture.0.join("dist").join(CODEX_AGENT).exists());
    }

    #[test]
    fn duplicate_active_writers_fail_build_and_lint() {
        let block = "targets:\n  codex:\n    when:\n      deep: {description: Deep review.}\n      quick: {description: Quick review.}\n";
        let names_both = |stderr: &str| {
            let findings = lines_with(stderr, "WLC016");
            assert_eq!(findings.len(), 1, "{stderr}");
            for part in ["deep", "quick", "description", "reviewer", "codex"] {
                assert!(findings[0].contains(part), "{part}: {stderr}");
            }
        };

        let fixture = flat_fixture("duplicate-build", "codex");
        fixture.agent("reviewer", block);
        fixture
            .build("single")
            .args(["--param", "deep=true"])
            .assert()
            .success();
        let build = run({
            let mut command = fixture.build("both");
            command.args(["--param", "deep=true", "--param", "quick=true"]);
            command
        });
        assert!(!build.success, "{}", build.stderr);
        names_both(&build.stderr);
        assert!(!fixture.0.join("both").join(CODEX_AGENT).exists());

        let defaults = Fixture::new(
            "duplicate-lint",
            "targets: {supported: [codex]}\nparameters:\n  deep: {type: bool, default: true}\n  quick: {type: bool, default: true}\n",
        );
        defaults.agent("reviewer", block);
        let lint = run(defaults.cmd("lint"));
        assert!(!lint.success, "{}", lint.stderr);
        names_both(&lint.stderr);
    }

    #[test]
    fn inactive_malformed_cursor_always_apply_is_rejected() {
        let fixture = flat_fixture("cursor-always", "cursor");
        fixture.source(
            SKILL,
            "Reviews.",
            "targets:\n  cursor:\n    when:\n      fast: {always_apply: \"yes\"}\n",
            "Review.",
        );
        let project = fixture.load();
        let errors = errors(select_flat(&project, "review", "cursor", &[]));
        assert_conditional_error(
            &errors,
            "targets.cursor.when.fast.always_apply",
            "cursor",
            "review",
        );
    }

    #[test]
    fn conditional_cursor_globs_are_rejected_even_when_inactive() {
        for (tag, globs) in [
            ("globs-string", "\"src/**/*.rs\""),
            ("globs-list", "[\"src/**/*.rs\", \"tests/**\"]"),
        ] {
            let fixture = flat_fixture(tag, "cursor");
            fixture.source(
                SKILL,
                "Reviews.",
                &format!("targets:\n  cursor:\n    when:\n      fast: {{globs: {globs}}}\n"),
                "Review.",
            );
            let project = fixture.load();
            for overrides in [&[][..], &[("fast", "true")][..]] {
                let errors = errors(select_flat(&project, "review", "cursor", overrides));
                assert_conditional_error(
                    &errors,
                    "targets.cursor.when.fast.globs",
                    "cursor",
                    "review",
                );
            }

            let lint = run(fixture.cmd("lint"));
            assert!(!lint.success, "{}", lint.stderr);
            let mentions = lines_with(&lint.stderr, "targets.cursor.when.fast.globs");
            assert_eq!(mentions.len(), 1, "{}", lint.stderr);
            assert!(mentions[0].contains("WLC016"), "{}", lint.stderr);
        }
    }

    #[test]
    fn malformed_claude_subagent_tools_are_rejected_even_when_inactive() {
        for (tag, tools) in [
            ("tools-empty", "[]"),
            ("tools-mixed", "[Read, 3]"),
            ("tools-blank-item", "[Read, \"\"]"),
            ("tools-scalar", "Read"),
            ("tools-null", "null"),
        ] {
            rejected(
                tag,
                "claude-code",
                &format!("  claude-code:\n    when:\n      fast: {{tools: {tools}}}\n"),
                "targets.claude-code.when.fast.tools",
            );
        }
        rejected(
            "tools-direct-empty",
            "claude-code",
            "  claude-code: {tools: []}\n",
            "targets.claude-code.tools",
        );
    }

    /// ADR-0031 D3: the conditional Claude metadata rows take their receiving type even in an
    /// inactive branch.
    #[test]
    fn claude_metadata_conditions_need_their_receiving_type_even_when_inactive() {
        let fixture = flat_fixture("claude-metadata-types", "claude-code");
        fixture.agent(
            "reviewer",
            "targets:\n  claude-code:\n    when:\n      fast: {max_turns: \"8\", color: [yellow], omit_claude_md: \"true\", memory: true, isolation: null}\n      deep: {max_turns: 1.5}\n",
        );
        fixture.source(
            SKILL,
            "Reviews.",
            "targets:\n  claude-code:\n    when:\n      fast: {argument_hint: [path], disable_model_invocation: \"true\", user_invocable: 0}\n",
            "Review.",
        );
        let project = fixture.load();
        let agent_errors = errors(select_flat(&project, "reviewer", "claude-code", &[]));
        assert_eq!(agent_errors.len(), 6, "{agent_errors:?}");
        for leaf in [
            "fast.max_turns",
            "deep.max_turns",
            "fast.color",
            "fast.omit_claude_md",
            "fast.memory",
            "fast.isolation",
        ] {
            let path = format!("targets.claude-code.when.{leaf}");
            assert_conditional_error(&agent_errors, &path, "claude-code", "reviewer");
        }

        let skill_errors = errors(select_flat(&project, "review", "claude-code", &[]));
        assert_eq!(skill_errors.len(), 3, "{skill_errors:?}");
        let lint = run(fixture.cmd("lint"));
        assert!(!lint.success, "{}", lint.stderr);
        for key in [
            "argument_hint",
            "disable_model_invocation",
            "user_invocable",
        ] {
            let path = format!("targets.claude-code.when.fast.{key}");
            assert_conditional_error(&skill_errors, &path, "claude-code", "review");
            field_lint_support::assert_one_finding(
                &lint.stderr,
                "error[WLC016 ",
                &path,
                Some(&field_lint_support::context("review", "claude-code", SKILL)),
            );
        }
    }

    /// Typed conditional Claude metadata, `false` included, selects in either branch state, and
    /// direct values keep their unchecked compatibility.
    #[test]
    fn typed_claude_metadata_conditions_select_and_direct_values_stay_unchecked() {
        let fixture = flat_fixture("claude-metadata-admitted", "claude-code");
        fixture.agent(
            "reviewer",
            "targets:\n  claude-code:\n    max_turns: \"8\"\n    when:\n      fast: {max_turns: 3, color: red, omit_claude_md: false, memory: project, isolation: worktree}\n      deep: {omit_claude_md: true, max_turns: -1}\n",
        );
        fixture.source(
            SKILL,
            "Reviews.",
            "targets:\n  claude-code:\n    user_invocable: \"no\"\n    when:\n      fast: {argument_hint: \"\", disable_model_invocation: false, user_invocable: false}\n",
            "Review.",
        );
        let project = fixture.load();
        let select = |name, params| view(select_flat(&project, name, "claude-code", params));
        let base_agent = select("reviewer", &[]);
        let base_skill = select("review", &[]);
        let fast = [("fast", "true")];
        let fast_agent = select("reviewer", &fast);
        let fast_skill = select("review", &fast);
        assert_eq!(get(&base_agent, "max_turns"), Some(json!("8")));
        assert_eq!(get(&base_skill, "user_invocable"), Some(json!("no")));
        assert_eq!(get(&fast_agent, "omit_claude_md"), Some(json!(false)));
        assert_eq!(get(&fast_agent, "max_turns"), Some(json!(3)));
        assert_eq!(get(&fast_skill, "user_invocable"), Some(json!(false)));
        assert_eq!(
            get(&fast_skill, "disable_model_invocation"),
            Some(json!(false))
        );
    }

    #[test]
    fn blank_override_descriptions_are_rejected() {
        rejected(
            "blank-conditional",
            "codex",
            "  codex:\n    when:\n      fast: {description: \"   \"}\n",
            "targets.codex.when.fast.description",
        );
        rejected(
            "blank-direct",
            "codex",
            "  codex: {description: \"\"}\n",
            "targets.codex.description",
        );
    }

    #[test]
    fn claude_skill_allowed_tools_accepts_string_and_list_forms() {
        let fixture = flat_fixture("allowed-tools", "claude-code");
        for (allowed, valid) in [
            ("\"Read, Grep\"", true),
            ("[Read, Grep]", true),
            ("3", false),
        ] {
            fixture.source(
                SKILL,
                "Reviews.",
                &format!(
                    "targets:\n  claude-code:\n    when:\n      fast: {{allowed_tools: {allowed}}}\n"
                ),
                "Review.",
            );
            let project = fixture.load();
            let result = select_flat(&project, "review", "claude-code", &[]);
            if valid {
                view(result);
            } else {
                assert_conditional_error(
                    &errors(result),
                    "targets.claude-code.when.fast.allowed_tools",
                    "claude-code",
                    "review",
                );
            }
        }
    }

    #[test]
    fn a_valid_conditional_always_apply_selects_the_cursor_value() {
        let fixture = flat_fixture("cursor-valid", "cursor");
        fixture.source(
            SKILL,
            "Reviews.",
            "targets:\n  cursor:\n    always_apply: false\n    when:\n      fast: {always_apply: true}\n",
            "Review.",
        );
        fixture.build("base").assert().success();
        let base = fixture.read("base/cursor/rules/review.mdc");
        assert_eq!(field(&base, "alwaysApply"), Some("false"), "{base}");
        fixture
            .build("fast")
            .args(["--param", "fast=true"])
            .assert()
            .success();
        let fast = fixture.read("fast/cursor/rules/review.mdc");
        assert_eq!(field(&fast, "alwaysApply"), Some("true"), "{fast}");
    }

    /// Bytes emitted for direct `targets.cursor.globs` before conditional selection existed.
    #[test]
    fn direct_cursor_globs_keep_their_emitted_bytes() {
        let fixture = Fixture::new("cursor-direct", "targets: {supported: [cursor]}\n");
        for (globs, expected) in [
            (
                "\"src/**/*.rs\"",
                "---\ndescription: Reviews.\nglobs: src/**/*.rs\nalwaysApply: false\n---\n\nReview.\n",
            ),
            (
                "[\"src/**/*.rs\", \"tests/**\"]",
                "---\ndescription: Reviews.\nglobs:\n- src/**/*.rs\n- tests/**\nalwaysApply: false\n---\n\nReview.\n",
            ),
        ] {
            fixture.source(
                SKILL,
                "Reviews.",
                &format!("targets:\n  cursor: {{globs: {globs}, always_apply: false}}\n"),
                "Review.",
            );
            fixture.build("dist").assert().success();
            assert_eq!(fixture.read("dist/cursor/rules/review.mdc"), expected);
            let lint = run(fixture.cmd("lint"));
            assert!(lint.success, "{}", lint.stderr);
            assert!(!lint.stderr.contains("WLC016"), "{}", lint.stderr);
        }
    }
}

#[test]
fn fr4_inline_reader_preserves_flat_opencode_skill_validation() {
    let fixture = flat_fixture("fr4-flat-reader", "opencode");
    fixture.source(
        SKILL,
        "Reviews.",
        "targets:\n  opencode:\n    allowed-tools: Read\n    when:\n      fast: {model: false, allowed_tools: 42}\n",
        "Review.",
    );
    let lint = run(fixture.cmd("lint"));
    assert!(!lint.success, "{}", lint.stderr);
    for key in ["model", "allowed_tools"] {
        assert!(
            lint.stderr.lines().any(|line| {
                line.contains("WLC016")
                    && line.contains(&format!("targets.opencode.when.fast.{key}"))
            }),
            "{}",
            lint.stderr
        );
    }
    assert!(
        lint.stderr
            .contains("reads `allowed_tools` and emits it as `allowed-tools`"),
        "{}",
        lint.stderr
    );
}

mod claude_skill_fields {
    use super::*;

    fn skill_fixture(tag: &str, overrides: &str) -> Fixture {
        let fixture = flat_fixture(tag, "claude-code");
        fixture.source(
            SKILL,
            "Reviews.",
            &format!("targets:\n  claude-code:\n{overrides}"),
            "Review.",
        );
        fixture
    }

    #[test]
    fn conditional_allowed_tools_and_model_replace_the_direct_values() {
        let fixture = skill_fixture(
            "skill-fields",
            "    allowed_tools: \"Read, Grep\"\n    model: sonnet\n    when:\n      fast: {allowed_tools: [Bash], model: opus}\n",
        );
        fixture.build("base").assert().success();
        fixture
            .build("fast")
            .args(["--param", "fast=true"])
            .assert()
            .success();
        assert_eq!(
            fixture.read("base/claude-code/skills/review/SKILL.md"),
            "---\nname: review\ndescription: Reviews.\nallowed-tools: Read, Grep\nmodel: sonnet\n---\n\nReview.\n"
        );
        assert_eq!(
            fixture.read("fast/claude-code/skills/review/SKILL.md"),
            "---\nname: review\ndescription: Reviews.\nallowed-tools:\n- Bash\nmodel: opus\n---\n\nReview.\n"
        );
    }

    #[test]
    fn a_selected_allowed_tools_list_replaces_the_direct_list() {
        let fixture = skill_fixture(
            "skill-list",
            "    allowed_tools: [Read, Grep]\n    when:\n      fast: {allowed_tools: [Bash]}\n",
        );
        fixture
            .build("fast")
            .args(["--param", "fast=true"])
            .assert()
            .success();
        assert_eq!(
            fixture.read("fast/claude-code/skills/review/SKILL.md"),
            "---\nname: review\ndescription: Reviews.\nallowed-tools:\n- Bash\n---\n\nReview.\n"
        );
    }

    #[test]
    fn a_conditional_skill_model_must_be_a_nonempty_string() {
        let path = "targets.claude-code.when.fast.model";
        for (tag, model) in [
            ("skill-model-empty", "\"\""),
            ("skill-model-number", "3"),
            ("skill-model-list", "[opus]"),
            ("skill-model-null", "null"),
        ] {
            let fixture =
                skill_fixture(tag, &format!("    when:\n      fast: {{model: {model}}}\n"));
            let project = fixture.load();
            for overrides in [&[][..], &[("fast", "true")][..]] {
                let errors = errors(select_flat(&project, "review", "claude-code", overrides));
                assert_conditional_error(&errors, path, "claude-code", "review");
            }
            for fast in ["false", "true"] {
                let build = run({
                    let mut command = fixture.build(fast);
                    command.args(["--param", &format!("fast={fast}")]);
                    command
                });
                assert!(!build.success, "{model} fast={fast}: {}", build.stderr);
                let findings = lines_with(&build.stderr, "WLC016");
                assert_eq!(findings.len(), 1, "{model} fast={fast}: {}", build.stderr);
                assert!(findings[0].contains(path), "{}", build.stderr);
                assert!(
                    !fixture
                        .0
                        .join(fast)
                        .join("claude-code/skills/review/SKILL.md")
                        .exists()
                );
            }
        }
    }

    #[test]
    fn a_conditional_string_skill_model_is_accepted() {
        let fixture = skill_fixture(
            "skill-model-string",
            "    when:\n      fast: {model: claude-opus-4-1}\n",
        );
        let project = fixture.load();
        let selected = view(select_flat(
            &project,
            "review",
            "claude-code",
            &[("fast", "true")],
        ));
        assert_eq!(get(&selected, "model"), Some(json!("claude-opus-4-1")));
        fixture
            .build("fast")
            .args(["--param", "fast=true"])
            .assert()
            .success();
        let emitted = fixture.read("fast/claude-code/skills/review/SKILL.md");
        assert_eq!(
            field(&emitted, "model"),
            Some("claude-opus-4-1"),
            "{emitted}"
        );
    }
}

mod override_reads {
    use super::*;

    fn description_fixture(tag: &str) -> Fixture {
        let fixture = Fixture::new(
            tag,
            "targets: {supported: [claude-code, codex, antigravity]}\nparameters:\n  fast: {type: bool, default: false}\n",
        );
        fixture.source(
            SKILL,
            "Base skill.",
            "targets:\n  claude-code: {description: Claude skill.}\n  codex: {description: Codex skill.}\n  antigravity: {description: Antigravity skill.}\n",
            "Review.",
        );
        fixture.source(
            AGENT,
            "Base agent.",
            "targets:\n  claude-code: {tools: [Read, Grep]}\n  codex: {description: Codex agent.}\n  antigravity: {description: Antigravity agent.}\n",
            "Review files.",
        );
        fixture.source(
            "agents/switch.md",
            "Base switch.",
            "targets:\n  codex:\n    when:\n      fast: {description: Fast codex switch.}\n  antigravity:\n    when:\n      fast: {description: Fast antigravity switch.}\n",
            "Switch.",
        );
        fixture.source("agents/plain.md", "Base plain.", "", "Plain.");
        fixture
    }

    #[test]
    fn codex_and_antigravity_descriptions_read_the_override_first() {
        let fixture = description_fixture("descriptions");
        fixture.build("dist").assert().success();

        let codex_skill = fixture.read("dist/codex/.agents/skills/review/SKILL.md");
        assert_eq!(field(&codex_skill, "description"), Some("Codex skill."));
        let antigravity_skill = fixture.read("dist/antigravity/.agents/skills/review/SKILL.md");
        assert_eq!(
            field(&antigravity_skill, "description"),
            Some("Antigravity skill.")
        );
        let codex_agent = fixture.read(&format!("dist/{CODEX_AGENT}"));
        assert_eq!(
            toml_value(&codex_agent, "description"),
            Some("Codex agent.")
        );
        let antigravity_agent = fixture.read(&format!("dist/{ANTIGRAVITY_AGENT}"));
        assert_eq!(
            field(&antigravity_agent, "description"),
            Some("Antigravity agent.")
        );
    }

    #[test]
    fn hosts_without_an_override_first_row_keep_the_base_description() {
        let fixture = description_fixture("description-base");
        fixture.build("dist").assert().success();
        let claude_skill = fixture.read("dist/claude-code/skills/review/SKILL.md");
        assert_eq!(field(&claude_skill, "description"), Some("Base skill."));
        let claude_agent = fixture.read(&format!("dist/{CLAUDE_AGENT}"));
        assert_eq!(field(&claude_agent, "description"), Some("Base agent."));
        let codex_plain = fixture.read("dist/codex/.codex/agents/plain.toml");
        assert_eq!(toml_value(&codex_plain, "description"), Some("Base plain."));
        let antigravity_plain = fixture.read("dist/antigravity/.agents/agents/plain.md");
        assert_eq!(
            field(&antigravity_plain, "description"),
            Some("Base plain.")
        );
    }

    #[test]
    fn conditional_descriptions_follow_the_selected_parameter() {
        let fixture = description_fixture("description-when");
        fixture.build("base").assert().success();
        fixture
            .build("fast")
            .args(["--param", "fast=true"])
            .assert()
            .success();
        for (out, codex, antigravity) in [
            ("base", "Base switch.", "Base switch."),
            ("fast", "Fast codex switch.", "Fast antigravity switch."),
        ] {
            let codex_agent = fixture.read(&format!("{out}/codex/.codex/agents/switch.toml"));
            assert_eq!(toml_value(&codex_agent, "description"), Some(codex));
            let antigravity_agent =
                fixture.read(&format!("{out}/antigravity/.agents/agents/switch.md"));
            assert_eq!(field(&antigravity_agent, "description"), Some(antigravity));
        }
    }

    #[test]
    fn claude_subagent_tools_read_the_override_first() {
        let fixture = Fixture::new(
            "claude-tools",
            "targets: {supported: [claude-code]}\nparameters:\n  t3: {type: bool, default: false}\n",
        );
        fixture.agent(
            "reviewer",
            "tools: [Read]\ntargets:\n  claude-code:\n    tools: [Read, Grep]\n    when:\n      t3: {tools: [Read, Grep, Bash]}\n",
        );
        fixture.agent("plain", "tools: [Read]\n");
        fixture.agent("open", "");
        fixture.build("base").assert().success();
        fixture
            .build("t3")
            .args(["--param", "t3=true"])
            .assert()
            .success();

        let base = fixture.read("base/claude-code/agents/reviewer.md");
        assert!(base.contains("tools:\n- Read\n- Grep\n---"), "{base}");
        let t3 = fixture.read("t3/claude-code/agents/reviewer.md");
        assert!(t3.contains("tools:\n- Read\n- Grep\n- Bash\n---"), "{t3}");
        let plain = fixture.read("base/claude-code/agents/plain.md");
        assert!(plain.contains("tools:\n- Read\n---"), "{plain}");
        let open = fixture.read("base/claude-code/agents/open.md");
        assert!(!open.contains("tools:"), "{open}");
    }
}

mod source_model {
    use super::*;

    const HOSTS: &str = "targets: {supported: [codex, claude-code]}\n";

    #[test]
    fn string_null_and_quoted_models_load() {
        let fixture = Fixture::new("model-strings", "targets: {supported: [claude-code]}\n");
        for (model, expected) in [
            ("model: opus\n", Some("opus")),
            ("model: null\n", None),
            ("model: \"true\"\n", Some("true")),
            ("model: '1'\n", Some("1")),
            ("model: \"\"\n", Some("")),
            ("", None),
        ] {
            fixture.agent("reviewer", model);
            let project = fixture.load();
            // Null and absent both mean no model; quoted scalars stay strings.
            let loaded = artifact(&project, "reviewer")
                .frontmatter
                .fields
                .get("model")
                .map(json)
                .filter(|value| !value.is_null());
            assert_eq!(loaded, expected.map(|text| json!(text)), "{model}");
            let build = run(fixture.build("dist"));
            assert!(build.success, "{model}: {}", build.stderr);
        }
        fixture.agent("reviewer", "model: \"true\"\n");
        fixture.build("quoted").assert().success();
        let agent = fixture.read("quoted/claude-code/agents/reviewer.md");
        assert!(
            matches!(field(&agent, "model"), Some("'true'" | "\"true\"")),
            "{agent}"
        );
    }

    #[test]
    fn non_string_models_fail_to_load_at_the_model_value() {
        let fixture = Fixture::new("model-types-api", HOSTS);
        for value in ["true", "1", "1.5", "[opus]", "{tier: opus}"] {
            fixture.agent(
                "reviewer",
                &format!("model: {value}\ntargets:\n  codex: {{model: gpt-6.2-sol}}\n"),
            );
            match weaft_core::parse::load_project(&fixture.0) {
                Err(weaft_core::WeftError::Frontmatter {
                    path, src, span, ..
                }) => {
                    assert!(path.ends_with(AGENT), "{value}: {}", path.display());
                    let line_start = src[..span.offset()].rfind('\n').map_or(0, |at| at + 1);
                    assert!(
                        src[line_start..].starts_with("model:"),
                        "{value}: span points at {:?}",
                        &src[line_start..]
                    );
                },
                Err(other) => panic!("{value}: expected a frontmatter error, got {other:?}"),
                Ok(_) => panic!("{value}: a non-string model must not load"),
            }
        }
    }

    #[test]
    fn non_string_models_fail_in_every_command_despite_a_native_override() {
        let fixture = Fixture::new("model-types-cli", HOSTS);
        for value in ["true", "1", "1.5", "[opus]", "{tier: opus}"] {
            fixture.agent(
                "reviewer",
                &format!("model: {value}\ntargets:\n  codex: {{model: gpt-6.2-sol}}\n"),
            );
            for command in ["build", "preview", "lint", "tokens"] {
                let result = run(fixture.cmd(command));
                assert_eq!(result.code, Some(1), "{command} {value}: {}", result.stderr);
                // The error path comes from a `PathBuf`, so Windows prints backslashes.
                let stderr = result.stderr.replace('\\', "/");
                assert!(
                    stderr.contains(AGENT) && stderr.contains("model"),
                    "{command} {value}: {stderr}"
                );
            }
            assert!(!fixture.0.join("dist").exists());
        }
    }

    #[test]
    fn a_non_string_model_in_an_excluded_plugin_still_fails_to_load() {
        let fixture = Fixture::new(
            "model-excluded",
            "plugins_dir: plugins\ntargets: {supported: [codex, claude-code]}\nmarketplace: {name: fixture-market, owner: {name: Fixture}}\n",
        );
        let manifest = "description: Demo.\nversion: 0.1.0\nauthor: {name: Fixture}\n";
        fixture.write("plugins/demo/plugin.yaml", manifest);
        fixture.write("plugins/other/plugin.yaml", manifest);
        fixture.source(
            "plugins/demo/agents/reviewer.md",
            "Reviews files.",
            "",
            "Review files.",
        );
        fixture.source(
            "plugins/other/agents/helper.md",
            "Helps.",
            "model: true\ntargets:\n  codex: {model: gpt-6.2-sol}\n",
            "Help.",
        );
        for command in ["build", "preview", "lint", "tokens"] {
            let result = run({
                let mut command = fixture.cmd(command);
                command.args(["--plugin", "demo"]);
                command
            });
            assert_eq!(result.code, Some(1), "{command}: {}", result.stderr);
            assert!(
                result.stderr.contains("helper.md") && result.stderr.contains("model"),
                "{command}: {}",
                result.stderr
            );
        }
        assert!(!fixture.0.join("dist").exists());
    }
}

mod antigravity_model {
    use super::*;

    const MANIFEST: &str =
        "targets: {supported: [antigravity]}\nparameters:\n  fast: {type: bool, default: false}\n";

    fn emitted(fixture: &Fixture, out: &str, name: &str) -> String {
        fixture.read(&format!("{out}/antigravity/.agents/agents/{name}.md"))
    }

    #[test]
    fn canonical_aliases_map_to_antigravity_models() {
        let fixture = Fixture::new("antigravity-aliases", MANIFEST);
        let cases = [
            ("opus-role", "model: opus\n", Some("pro")),
            ("fable-role", "model: fable\n", Some("pro")),
            ("sonnet-role", "model: sonnet\n", Some("inherit")),
            ("haiku-role", "model: haiku\n", Some("flash")),
            ("inherit-role", "model: inherit\n", Some("inherit")),
            ("absent-role", "", None),
            ("null-role", "model: null\n", None),
        ];
        for (name, model, _) in cases {
            fixture.agent(name, model);
        }
        let build = run(fixture.build("dist"));
        assert!(build.success, "{}", build.stderr);
        assert!(!build.stderr.contains("WLC017"), "{}", build.stderr);
        for (name, _, expected) in cases {
            let agent = emitted(&fixture, "dist", name);
            assert_eq!(field(&agent, "model"), expected, "{name}: {agent}");
        }
        let lint = run(fixture.cmd("lint"));
        assert!(!lint.stderr.contains("WLC017"), "{}", lint.stderr);
        assert!(
            !lint
                .stderr
                .contains("weaft does not emit the authored `model` field for `antigravity`"),
            "{}",
            lint.stderr
        );
    }

    #[test]
    fn the_alias_table_is_case_sensitive_and_closed() {
        for (value, expected) in [
            (None, "absent"),
            (Some("Opus"), "rejected:Opus"),
            (Some(""), "rejected:"),
            (Some("claude-opus-4-1"), "rejected:claude-opus-4-1"),
        ] {
            assert_eq!(
                subagent_lookup("antigravity", "model", value),
                expected,
                "{value:?}"
            );
        }
    }

    #[test]
    fn the_alias_table_is_dated_and_lists_the_canonical_mappings() {
        let found = subagent_tables("antigravity", "model");
        assert!(!found.is_empty(), "no Antigravity subagent model table");
        for table in &found {
            assert_dated(table);
        }
        let entries: BTreeSet<(&str, &str)> = found
            .iter()
            .flat_map(|table| table.entries.iter().copied())
            .collect();
        for pair in [
            ("opus", "pro"),
            ("fable", "pro"),
            ("sonnet", "inherit"),
            ("haiku", "flash"),
            ("inherit", "inherit"),
        ] {
            assert!(entries.contains(&pair), "{pair:?}: {entries:?}");
        }
    }

    #[test]
    fn an_explicit_native_override_wins_over_the_alias() {
        let fixture = Fixture::new("antigravity-native", MANIFEST);
        fixture.agent(
            "reviewer",
            "model: opus\ntargets:\n  antigravity: {model: flash}\n",
        );
        fixture.agent(
            "switch",
            "model: haiku\ntargets:\n  antigravity:\n    when:\n      fast: {model: pro}\n",
        );
        fixture.agent(
            "inheriting",
            "model: opus\ntargets:\n  antigravity: {model: inherit}\n",
        );
        fixture.build("base").assert().success();
        fixture
            .build("fast")
            .args(["--param", "fast=true"])
            .assert()
            .success();
        assert_eq!(
            field(&emitted(&fixture, "base", "reviewer"), "model"),
            Some("flash")
        );
        assert_eq!(
            field(&emitted(&fixture, "base", "switch"), "model"),
            Some("flash")
        );
        assert_eq!(
            field(&emitted(&fixture, "fast", "switch"), "model"),
            Some("pro")
        );
        assert_eq!(
            field(&emitted(&fixture, "base", "inheriting"), "model"),
            Some("inherit")
        );
    }

    #[test]
    fn an_invalid_native_override_omits_the_field_without_the_alias_fallback() {
        let fixture = Fixture::new("antigravity-invalid-native", MANIFEST);
        fixture.agent(
            "reviewer",
            "model: opus\ntargets:\n  antigravity: {model: gemini}\n",
        );
        let build = run(fixture.build("dist"));
        assert!(build.success, "{}", build.stderr);
        let agent = emitted(&fixture, "dist", "reviewer");
        assert_eq!(field(&agent, "model"), None, "{agent}");
        assert!(agent.contains("Review files."), "{agent}");
        for output in [&build.stderr, &run(fixture.cmd("lint")).stderr] {
            let findings = lines_with(output, "WLC017");
            assert_eq!(findings.len(), 1, "{output}");
            assert!(findings[0].starts_with("warning["), "{output}");
            for part in [
                "targets.antigravity.model",
                "`gemini`",
                "reviewer",
                "antigravity",
            ] {
                assert!(findings[0].contains(part), "{part}: {output}");
            }
            for fallback in ["`opus`", "`pro`"] {
                assert!(!findings[0].contains(fallback), "{fallback}: {output}");
            }
            let message = "warning[WLC017 model-value-unmapped]: `targets.antigravity.model` \
                           rejected value `gemini`: `antigravity` omits the `model` field (";
            assert!(findings[0].starts_with(message), "{output}");
        }
    }

    #[test]
    fn an_invalid_canonical_model_is_reported_and_omitted() {
        let fixture = Fixture::new("antigravity-invalid-alias", MANIFEST);
        fixture.agent("wrong-case", "model: Opus\n");
        fixture.agent("vendor-id", "model: claude-opus-4-1\n");
        let build = run(fixture.build("dist"));
        assert!(build.success, "{}", build.stderr);
        let findings = lines_with(&build.stderr, "WLC017");
        assert_eq!(findings.len(), 2, "{}", build.stderr);
        for (name, value) in [("wrong-case", "`Opus`"), ("vendor-id", "`claude-opus-4-1`")] {
            assert!(
                findings
                    .iter()
                    .any(|line| line.contains(name) && line.contains(value)),
                "{name}: {}",
                build.stderr
            );
            assert_eq!(field(&emitted(&fixture, "dist", name), "model"), None);
        }
    }

    #[test]
    fn a_valid_native_override_shadows_an_invalid_alias() {
        let fixture = Fixture::new("antigravity-shadow", MANIFEST);
        fixture.agent(
            "reviewer",
            "model: Opus\ntargets:\n  antigravity: {model: flash}\n",
        );
        let build = run(fixture.build("dist"));
        assert!(build.success, "{}", build.stderr);
        assert_eq!(
            field(&emitted(&fixture, "dist", "reviewer"), "model"),
            Some("flash")
        );
        assert!(!build.stderr.contains("WLC017"), "{}", build.stderr);
        let lint = run(fixture.cmd("lint"));
        assert!(!lint.stderr.contains("WLC017"), "{}", lint.stderr);
    }

    /// Rewrite the reviewer with one `targets.antigravity` block and load the project.
    fn guarded_project(fixture: &Fixture, overrides: &str) -> Project {
        fixture.agent(
            "reviewer",
            &format!("targets:\n  antigravity: {overrides}\n"),
        );
        fixture.load()
    }

    #[test]
    fn the_restriction_guard_admits_description_and_model_metadata() {
        let fixture = Fixture::new("antigravity-guard", MANIFEST);
        let target = target_by_id("antigravity").unwrap();
        for accepted in [
            "{description: Antigravity reviewer., model: flash}",
            "{when: {fast: {description: Fast reviewer., model: pro}}}",
        ] {
            let project = guarded_project(&fixture, accepted);
            let view = view(select_flat(&project, "reviewer", "antigravity", &[]));
            assert!(
                target
                    .validate_artifact(artifact(&project, "reviewer"), &view)
                    .is_ok(),
                "{accepted}"
            );
            fixture.build("dist").assert().success();
        }
    }

    #[test]
    fn the_restriction_guard_keeps_other_keys_closed_next_to_metadata() {
        let fixture = Fixture::new("antigravity-guard-closed", MANIFEST);
        let target = target_by_id("antigravity").unwrap();
        // Accepted metadata next to a closed key does not open the block.
        for rejected in [
            "{permissions: {read: deny}}",
            "{color: red}",
            "{when: {fast: {permissions: {read: deny}}}}",
            "{when: {fast: {color: red}}}",
            "{description: Antigravity reviewer., color: red}",
            "{model: flash, permissions: {read: deny}}",
            "{when: {fast: {description: Fast reviewer., permissions: {read: deny}}}}",
            "{description: Antigravity reviewer., when: {fast: {model: pro, color: red}}}",
        ] {
            let project = guarded_project(&fixture, rejected);
            match select_flat(&project, "reviewer", "antigravity", &[]) {
                Ok(view) => assert!(
                    target
                        .validate_artifact(artifact(&project, "reviewer"), &view)
                        .is_err(),
                    "{rejected}"
                ),
                Err(errors) => {
                    assert_conditional_error(
                        &errors,
                        "targets.antigravity",
                        "antigravity",
                        "reviewer",
                    );
                },
            }
            for command in ["build", "preview", "lint"] {
                let result = run(fixture.cmd(command));
                assert!(!result.success, "{command} {rejected}: {}", result.stderr);
                assert!(
                    result.stderr.contains("antigravity") && result.stderr.contains("reviewer"),
                    "{command} {rejected}: {}",
                    result.stderr
                );
            }
        }
    }
}

mod pi_overrides {
    use super::*;

    #[test]
    fn pi_rejects_authored_overrides_in_inactive_branches() {
        let fixture = Fixture::new(
            "pi-inactive",
            "targets: {supported: [pi], pi: {subagents: pi-subagents-0.90.0}}\nparameters:\n  fast: {type: bool, default: false}\n",
        );
        fixture.agent("reviewer", "targets:\n  pi: {}\n");
        fixture.build("dist").assert().success();
        fixture.agent(
            "reviewer",
            "targets:\n  pi:\n    when:\n      fast: {model: flash}\n",
        );
        let build = run(fixture.build("rejected"));
        assert!(!build.success, "{}", build.stderr);
        assert!(
            build.stderr.contains("pi") && build.stderr.contains("reviewer"),
            "{}",
            build.stderr
        );
        assert!(
            !fixture
                .0
                .join("rejected/pi/.pi/agents/reviewer.md")
                .exists()
        );
    }
}

mod codex_model {
    use super::*;

    const MANIFEST: &str =
        "targets: {supported: [codex]}\nparameters:\n  fast: {type: bool, default: false}\n";

    fn emitted(fixture: &Fixture, out: &str, name: &str) -> String {
        fixture.read(&format!("{out}/codex/.codex/agents/{name}.toml"))
    }

    fn codex_fixture(tag: &str) -> Fixture {
        let fixture = Fixture::new(tag, MANIFEST);
        fixture.agent("model-only", "targets:\n  codex: {model: gpt-6.2-sol}\n");
        fixture.agent(
            "effort-only",
            "targets:\n  codex: {model_reasoning_effort: xhigh}\n",
        );
        fixture.agent(
            "paired",
            "targets:\n  codex: {model: gpt-6.2-astra, model_reasoning_effort: xhigh}\n",
        );
        fixture.agent("alias-only", "model: opus\n");
        fixture.agent(
            "fast-pin",
            "targets:\n  codex:\n    when:\n      fast: {model: gpt-6.1-terra, model_reasoning_effort: low}\n",
        );
        fixture
    }

    #[test]
    fn model_and_effort_are_independent_override_only_fields() {
        let fixture = codex_fixture("codex-independent");
        let build = run(fixture.build("dist"));
        assert!(build.success, "{}", build.stderr);
        assert!(!build.stderr.contains("WLC017"), "{}", build.stderr);
        let lint = run(fixture.cmd("lint"));
        assert!(lint.success, "{}", lint.stderr);
        assert!(!lint.stderr.contains("WLC017"), "{}", lint.stderr);
        for (name, model, effort) in [
            ("model-only", Some("gpt-6.2-sol"), None),
            ("effort-only", None, Some("xhigh")),
            ("paired", Some("gpt-6.2-astra"), Some("xhigh")),
            ("alias-only", None, None),
            ("fast-pin", None, None),
        ] {
            let agent = emitted(&fixture, "dist", name);
            assert_eq!(toml_value(&agent, "model"), model, "{name}: {agent}");
            assert_eq!(
                toml_value(&agent, "model_reasoning_effort"),
                effort,
                "{name}: {agent}"
            );
        }

        fixture
            .build("fast")
            .args(["--param", "fast=true"])
            .assert()
            .success();
        let fast = emitted(&fixture, "fast", "fast-pin");
        assert_eq!(toml_value(&fast, "model"), Some("gpt-6.1-terra"), "{fast}");
        assert_eq!(
            toml_value(&fast, "model_reasoning_effort"),
            Some("low"),
            "{fast}"
        );
    }

    #[test]
    fn a_top_level_model_stays_unrepresented_on_codex() {
        let fixture = codex_fixture("codex-top-level");
        let lint = run(fixture.cmd("lint"));
        assert!(
            lines_with(&lint.stderr, "WLC003").iter().any(|line| line
                .contains("weaft does not emit the authored `model` field for `codex`")
                && line.contains("alias-only")),
            "{}",
            lint.stderr
        );
        for represented in [
            "`targets.codex.model`",
            "`targets.codex.model_reasoning_effort`",
        ] {
            assert!(
                !lint.stderr.contains(represented),
                "{represented}: {}",
                lint.stderr
            );
        }
        assert!(!lint.stderr.contains("WLC017"), "{}", lint.stderr);
    }

    #[test]
    fn a_bare_top_level_codex_effort_warns_by_default() {
        let fixture = Fixture::new("codex-bare-effort", "targets: {supported: [codex]}\n");
        fixture.agent("reviewer", "model_reasoning_effort: high\n");

        let lint = run(fixture.cmd("lint"));
        assert!(lint.success, "{}", lint.stderr);
        let findings = lines_with(&lint.stderr, "warning[WLC005 ");
        assert_eq!(findings.len(), 1, "{}", lint.stderr);
        assert!(
            findings[0].contains("unknown field `model_reasoning_effort`")
                && findings[0].contains("reviewer"),
            "{}",
            lint.stderr
        );
    }

    #[test]
    fn top_level_codex_effort_keeps_wlc005_independent_of_override_values() {
        let fixture = Fixture::new(
            "codex-top-level-effort-rule",
            "targets: {supported: [codex]}\nlint: {rules: {WLC003: off, WLC005: error}}\n",
        );
        fixture.agent(
            "reviewer",
            "targets: {codex: {model_reasoning_effort: low}}\n",
        );
        let clean = run(fixture.cmd("lint"));
        assert!(
            clean.success && !clean.stderr.contains("WLC017"),
            "{}",
            clean.stderr
        );

        for (native_value, emitted_effort) in [("low", Some("low")), ("ultra", None)] {
            fixture.agent(
                "reviewer",
                &format!("model_reasoning_effort: high\ntargets: {{codex: {{model_reasoning_effort: {native_value}}}}}\n"),
            );
            let build = run(fixture.build("dist"));
            assert!(build.success, "{}", build.stderr);
            let agent = emitted(&fixture, "dist", "reviewer");
            assert_eq!(
                toml_value(&agent, "model_reasoning_effort"),
                emitted_effort,
                "{agent}"
            );

            let lint = run(fixture.cmd("lint"));
            assert!(!lint.stderr.contains("WLC003"), "{}", lint.stderr);
            let effort = lines_with(&lint.stderr, "warning[WLC017 ");
            if emitted_effort.is_some() {
                assert!(effort.is_empty(), "{}", lint.stderr);
            } else {
                assert_eq!(effort.len(), 1, "{}", lint.stderr);
                assert!(
                    effort[0]
                        .contains("`targets.codex.model_reasoning_effort` rejected value `ultra`"),
                    "{}",
                    lint.stderr
                );
            }
            assert_eq!(lint.code, Some(1), "{native_value}: {}", lint.stderr);
            let unknown = lines_with(&lint.stderr, "error[WLC005 ");
            assert_eq!(unknown.len(), 1, "{}", lint.stderr);
            assert!(
                unknown[0].contains("unknown field `model_reasoning_effort`")
                    && unknown[0].contains("reviewer"),
                "{}",
                lint.stderr
            );
        }
    }

    #[test]
    fn a_malformed_model_retains_the_independent_held_effort_warning() {
        assert_malformed_model_retains_held_effort(
            "targets.codex.model_reasoning_effort",
            |model| {
                format!(
                    "targets:\n  codex:\n    model_reasoning_effort: held\n    when:\n      fast: {{model: {model}}}\n"
                )
            },
        );
    }

    #[test]
    fn a_malformed_model_retains_the_held_effort_in_the_same_active_branch() {
        assert_malformed_model_retains_held_effort(
            "targets.codex.when.fast.model_reasoning_effort",
            |model| {
                format!(
                    "targets:\n  codex:\n    model_reasoning_effort: low\n    when:\n      fast: {{model: {model}, model_reasoning_effort: held}}\n"
                )
            },
        );
    }

    fn assert_malformed_model_retains_held_effort(
        effort_path: &str,
        fields: impl Fn(&str) -> String,
    ) {
        let fixture = Fixture::new(
            &format!("codex-independent-effort-{effort_path}"),
            "targets: {supported: [codex]}\nparameters:\n  fast: {type: bool, default: true}\n",
        );
        fixture.agent("reviewer", &fields("gpt-6.2-sol"));
        let initial = run(fixture.build("dist"));
        assert!(initial.success, "{}", initial.stderr);
        let agent = emitted(&fixture, "dist", "reviewer");
        assert_eq!(
            toml_value(&agent, "model_reasoning_effort"),
            None,
            "{agent}"
        );
        let effort = lines_with(&initial.stderr, "warning[WLC017 ");
        assert_eq!(effort.len(), 1, "{}", initial.stderr);
        assert!(
            effort[0].contains(&format!("`{effort_path}` rejected value `held`"))
                && effort[0].rsplit_once(" (").is_some_and(|(_, attribution)| {
                    attribution.replace('\\', "/") == "reviewer → codex, agents/reviewer.md)"
                }),
            "{}",
            initial.stderr
        );
        let agent_path = format!("dist/{CODEX_AGENT}");
        let before = fixture.bytes(&agent_path);

        fixture.agent("reviewer", &fields("true"));
        for command in [fixture.build("dist"), fixture.cmd("lint")] {
            let result = run(command);
            let findings = lines_with(&result.stderr, "error[WLC016 ");
            assert_eq!(result.code, Some(1), "{}", result.stderr);
            assert_eq!(findings.len(), 1, "{}", result.stderr);
            assert!(
                findings[0].contains("`targets.codex.when.fast.model` must be a string")
                    && findings[0]
                        .rsplit_once(" (")
                        .is_some_and(|(_, attribution)| {
                            attribution.replace('\\', "/")
                                == "reviewer → codex, agents/reviewer.md)"
                        }),
                "{}",
                result.stderr
            );
            assert_eq!(
                lines_with(&result.stderr, "warning[WLC017 "),
                effort,
                "{}",
                result.stderr
            );
        }
        assert_eq!(fixture.bytes(&agent_path), before);
    }

    #[test]
    fn a_malformed_or_ambiguous_effort_winner_has_no_value_warning() {
        let fixture = Fixture::new(
            "codex-uncertain-effort-winner",
            "targets: {supported: [codex]}\nparameters:\n  fast: {type: bool, default: true}\n  deep: {type: bool, default: true}\n",
        );
        for branches in [
            "      fast: {model_reasoning_effort: 42}\n",
            "      fast: {model_reasoning_effort: held}\n      deep: {model_reasoning_effort: ultra}\n",
        ] {
            fixture.agent(
                "reviewer",
                &format!(
                    "targets:\n  codex:\n    model_reasoning_effort: held\n    when:\n{branches}"
                ),
            );
            for command in [fixture.build("dist"), fixture.cmd("lint")] {
                let result = run(command);
                assert_eq!(result.code, Some(1), "{}", result.stderr);
                let errors = lines_with(&result.stderr, "error[WLC016 ");
                assert_eq!(errors.len(), 1, "{}", result.stderr);
                assert!(
                    errors[0].contains("model_reasoning_effort"),
                    "{}",
                    result.stderr
                );
                assert!(!result.stderr.contains("WLC017"), "{}", result.stderr);
            }
            assert!(!fixture.0.join("dist").join(CODEX_AGENT).exists());
        }
    }

    #[test]
    fn invalid_native_values_are_reported_once_and_omitted() {
        let fixture = Fixture::new("codex-invalid", MANIFEST);
        fixture.agent(
            "spaced-model",
            "targets:\n  codex: {model: \" gpt-x \", model_reasoning_effort: low}\n",
        );
        fixture.agent(
            "empty-model",
            "targets:\n  codex: {model: \"\", model_reasoning_effort: medium}\n",
        );
        fixture.agent(
            "held-effort",
            "targets:\n  codex: {model: gpt-6.2-sol, model_reasoning_effort: ultra}\n",
        );
        let build = run(fixture.build("dist"));
        assert!(build.success, "{}", build.stderr);
        for output in [&build.stderr, &run(fixture.cmd("lint")).stderr] {
            let findings = lines_with(output, "WLC017");
            assert_eq!(findings.len(), 3, "{output}");
            // The rejected value is rendered between backticks, so whitespace and emptiness show.
            for (name, path, value) in [
                ("spaced-model", "targets.codex.model", "` gpt-x `"),
                ("empty-model", "targets.codex.model", "``"),
                (
                    "held-effort",
                    "targets.codex.model_reasoning_effort",
                    "`ultra`",
                ),
            ] {
                assert!(
                    findings.iter().any(|line| line.contains(name)
                        && line.contains(path)
                        && line.contains(value)
                        && line.contains("codex")),
                    "{name}: {output}"
                );
            }
            // Only the effort row names the pinned release; model slugs keep their text.
            let release = "`ultra` is outside weaft's accepted Codex effort vocabulary for \
                           openai/codex rust-v0.177.4";
            let named: Vec<&&str> = findings
                .iter()
                .filter(|l| l.contains("vocabulary"))
                .collect();
            assert!(
                named.len() == 1 && named[0].contains("held-effort") && named[0].contains(release),
                "{output}"
            );
        }
        for (name, model, effort) in [
            ("spaced-model", None, Some("low")),
            ("empty-model", None, Some("medium")),
            ("held-effort", Some("gpt-6.2-sol"), None),
        ] {
            let agent = emitted(&fixture, "dist", name);
            assert_eq!(toml_value(&agent, "model"), model, "{name}: {agent}");
            assert_eq!(
                toml_value(&agent, "model_reasoning_effort"),
                effort,
                "{name}: {agent}"
            );
            assert!(agent.contains("Review files."), "{agent}");
        }
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn held_effort_warning_identifies_a_non_utf8_source() {
        use std::ffi::OsStr;
        use std::os::unix::ffi::OsStrExt;

        let fixture = Fixture::new("non-utf8-held-effort", MANIFEST);
        fixture.agent(
            "held-effort",
            "targets:\n  codex: {model_reasoning_effort: ultra}\n",
        );
        let source = fixture.0.join("agents/held-effort.md");
        let native_name = OsStr::from_bytes(b"reviewer\xfe.md");
        fs::rename(&source, source.with_file_name(native_name)).unwrap();
        let lookalike = "agents/reviewer\u{fffd}.md";
        fixture.write(
            lookalike,
            "---\nname: clean\ndescription: Reviews.\n---\nReview.\n",
        );

        for command in [fixture.build("dist"), fixture.cmd("lint")] {
            let result = run(command);
            assert!(result.success, "{}", result.stderr);
            let findings = lines_with(&result.stderr, "WLC017");
            assert_eq!(findings.len(), 1, "{}", result.stderr);
            assert!(
                findings[0].contains(r#""agents/reviewer\xFE.md""#)
                    && !findings[0].contains(lookalike),
                "{}",
                result.stderr
            );
        }
        let role = emitted(&fixture, "dist", "held-effort");
        assert!(!role.contains("model_reasoning_effort"), "{role}");
    }

    #[test]
    fn catalog_shared_efforts_are_admitted_and_others_are_held() {
        for (effort, expected) in [
            ("low", "mapped:low"),
            ("medium", "mapped:medium"),
            ("high", "mapped:high"),
            ("xhigh", "mapped:xhigh"),
            ("max", "rejected:max"),
            ("ultra", "rejected:ultra"),
            ("persistent", "rejected:persistent"),
            ("Low", "rejected:Low"),
            ("", "rejected:"),
            (" low ", "rejected: low "),
        ] {
            assert_eq!(
                subagent_lookup("codex", "model_reasoning_effort", Some(effort)),
                expected
            );
        }
        assert_eq!(
            subagent_lookup("codex", "model_reasoning_effort", None),
            "absent"
        );
        for (model, expected) in [
            ("gpt-6.2-sol", "mapped:gpt-6.2-sol"),
            ("provider/custom-model", "mapped:provider/custom-model"),
            (" gpt-x ", "rejected: gpt-x "),
            ("gpt-6.2-sol\t", "rejected:gpt-6.2-sol\t"),
            ("gpt-6.2-sol\n", "rejected:gpt-6.2-sol\n"),
            ("", "rejected:"),
        ] {
            assert_eq!(
                subagent_lookup("codex", "model", Some(model)),
                expected,
                "{model:?}"
            );
        }
    }

    fn fixture_json(name: &str) -> Json {
        let path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests/fixtures/port_agent_fields")
            .join(name);
        serde_json::from_str(&fs::read_to_string(path).unwrap()).unwrap()
    }

    /// The upstream catalog evidence `scripts/codex-effort-catalog.sh` writes (ADR-0039).
    fn catalogs() -> Json {
        fixture_json("codex-effort-catalogs.json")
    }

    fn codex_effort_table() -> &'static ValueTable {
        let found = subagent_tables("codex", "model_reasoning_effort");
        assert_eq!(found.len(), 1, "expected one Codex effort table");
        found[0]
    }

    #[test]
    fn the_catalog_fixture_records_the_floor_to_pin_range() {
        let evidence = catalogs();
        assert_eq!(evidence["floor"], "rust-v0.173.0");
        assert_eq!(evidence["pin"], "rust-v0.177.4");
        let tags = evidence["tags"].as_array().unwrap();
        assert_eq!(tags.first().unwrap()["tag"], "rust-v0.173.0");
        let pin = tags.last().unwrap();
        assert_eq!(pin["tag"], "rust-v0.177.4");
        assert_eq!(
            pin["tag_object"],
            "14cc20e95e9a22439fdd9a5ae1a52a6b3269263e"
        );
        assert_eq!(pin["commit"], "50c90d2e9294930c2a5ee77eb106498f1e2a096e");
        assert_eq!(
            pin["catalog_blob"],
            "4a770ec93bc3850a64b7335cd47bcae47e129a5e"
        );
        let catalogs = evidence["catalogs"].as_object().unwrap();
        let blobs: BTreeSet<&str> = tags
            .iter()
            .map(|tag| tag["catalog_blob"].as_str().unwrap())
            .collect();
        assert_eq!(blobs, catalogs.keys().map(String::as_str).collect());
        let pinned = &catalogs["4a770ec93bc3850a64b7335cd47bcae47e129a5e"];
        assert_eq!(
            pinned["sha256"],
            "46a084eb29fd60c0c70794695f30cf0a427f02622e5c5888001bd010de64d8cb"
        );
        assert_eq!(pinned["models"].as_object().unwrap().len(), 15);
        for tag in tags {
            // No tagged schema closes the vocabulary; the catalogs are the evidence.
            let schema = &tag["schema_reasoning_effort"];
            assert_eq!(schema["type"], "string", "{tag}");
            assert!(schema.get("enum").is_none(), "{tag}");
        }
    }

    /// The table is exactly the intersection of every model's efforts across every catalog.
    #[test]
    fn the_codex_effort_table_is_the_catalog_intersection() {
        let evidence = catalogs();
        let mut lists = evidence["catalogs"]
            .as_object()
            .unwrap()
            .values()
            .flat_map(|catalog| catalog["models"].as_object().unwrap().values())
            .map(|efforts| {
                efforts
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|effort| effort.as_str().unwrap())
                    .collect::<BTreeSet<&str>>()
            });
        let first = lists.next().expect("at least one catalog model");
        let shared = lists.fold(first, |shared, efforts| &shared & &efforts);

        let table = codex_effort_table();
        assert_dated(table);
        assert!(
            table.source.contains("rust-v0.177.4") && table.source.contains("46a084eb"),
            "{}",
            table.source
        );
        let admitted: Vec<&str> = table.entries.iter().map(|&(from, _)| from).collect();
        let distinct: BTreeSet<&str> = admitted.iter().copied().collect();
        assert_eq!(admitted.len(), distinct.len(), "{admitted:?}");
        assert_eq!(distinct, shared);
        assert_eq!(shared, BTreeSet::from(["high", "low", "medium", "xhigh"]));
        for &(from, to) in table.entries {
            assert_eq!(from, to);
        }
    }

    #[test]
    fn the_pinned_port_inventory_uses_only_admitted_efforts() {
        let inventory = fixture_json("port-effort-inventory.json");
        assert_eq!(inventory["repo"], "mozg-pipelines-weaft");
        assert_eq!(
            inventory["commit"],
            "4c2c86b27a7968af8ea7fef66eab043b53bd6fc9"
        );
        let counts = inventory["model_reasoning_effort"].as_object().unwrap();
        let mut total = 0;
        for (effort, count) in counts {
            assert_eq!(
                subagent_lookup("codex", "model_reasoning_effort", Some(effort.as_str())),
                format!("mapped:{effort}")
            );
            total += count.as_u64().unwrap();
        }
        assert_eq!(total, 107, "{counts:?}");
    }

    #[test]
    fn a_rejected_conditional_value_is_reported_once_with_its_leaf_path() {
        let fixture = Fixture::new(
            "codex-conditional-invalid",
            "targets: {supported: [codex]}\nparameters:\n  fast: {type: bool, default: true}\n",
        );
        fixture.agent(
            "reviewer",
            "targets:\n  codex:\n    model: gpt-6.2-sol\n    model_reasoning_effort: low\n    when:\n      fast: {model: \" gpt-x \"}\n",
        );
        let build = run(fixture.build("dist"));
        assert!(build.success, "{}", build.stderr);
        let lint = run(fixture.cmd("lint"));
        for output in [&build.stderr, &lint.stderr] {
            let findings = lines_with(output, "WLC017");
            assert_eq!(findings.len(), 1, "{output}");
            let finding = findings[0];
            for part in ["targets.codex.when.fast.model", "` gpt-x `", "reviewer"] {
                assert!(finding.contains(part), "{part}: {output}");
            }
            assert!(!finding.contains("targets.codex.model"), "{output}");
        }
        let agent = emitted(&fixture, "dist", "reviewer");
        assert_eq!(toml_value(&agent, "model"), None, "{agent}");
        assert_eq!(
            toml_value(&agent, "model_reasoning_effort"),
            Some("low"),
            "{agent}"
        );

        let off = run({
            let mut command = fixture.build("off");
            command.args(["--param", "fast=false"]);
            command
        });
        assert!(off.success, "{}", off.stderr);
        assert!(!off.stderr.contains("WLC017"), "{}", off.stderr);
        let direct = emitted(&fixture, "off", "reviewer");
        assert_eq!(
            toml_value(&direct, "model"),
            Some("gpt-6.2-sol"),
            "{direct}"
        );
    }

    fn assert_attributed_control_warnings(output: &str) {
        let output = output.replace("plugins\\demo\\agents\\", "plugins/demo/agents/");
        let findings = lines_with(&output, "WLC017");
        assert_eq!(findings.len(), 3, "{output}");
        for (name, path, value, occurrences) in [
            ("tabbed", "targets.codex.model", r"`gpt-6.2-sol\t`", 1),
            ("wrapped", "targets.codex.model", r"`gpt-6.2-sol\n`", 1),
            (
                "effort",
                r"targets.codex.when.fast\n\u{2028}selector.model_reasoning_effort",
                r"`low\nextra\r\u{2029}`",
                2,
            ),
        ] {
            let context = format!("({name} → codex, plugins/demo/agents/{name}.md)");
            let attributed: Vec<_> = findings
                .iter()
                .filter(|line| line.ends_with(&context))
                .collect();
            assert_eq!(attributed.len(), 1, "{context}: {output}");
            let line = attributed[0];
            assert!(
                line.starts_with("warning[WLC017 ")
                    && line.contains("[demo]")
                    && line.contains(path),
                "{line}"
            );
            assert_eq!(line.matches(value).count(), occurrences, "{line}");
            assert!(!line.chars().any(char::is_control), "{line:?}");
        }
        assert!(!output.contains("low\nextra"), "{output}");
        assert!(!output.contains(['\u{2028}', '\u{2029}']), "{output}");
    }

    #[test]
    fn codex_models_with_a_trailing_tab_or_newline_are_rejected() {
        let fixture = Fixture::new(
            "codex-trailing-whitespace",
            "plugins_dir: plugins\ntargets: {supported: [codex]}\nmarketplace: {name: fixture-market, owner: {name: Fixture}}\n",
        );
        let parameters = "parameters:\n  \"fast\\n\\u2028selector\": {type: bool, default: true}\n";
        fixture.write(
            "plugins/demo/plugin.yaml",
            format!("version: 1.0.0\ndescription: Reviews files.\nauthor: {{name: Fixture}}\n{parameters}"),
        );
        let native = Fixture::new(
            "codex-trailing-whitespace-native",
            &format!("targets: {{supported: [codex]}}\n{parameters}"),
        );
        for (name, fields) in [
            (
                "tabbed",
                "targets:\n  codex: {model: \"gpt-6.2-sol\\t\", model_reasoning_effort: low}\n",
            ),
            (
                "wrapped",
                "targets:\n  codex: {model: \"gpt-6.2-sol\\n\", model_reasoning_effort: low}\n",
            ),
            (
                "effort",
                "targets:\n  codex:\n    when:\n      \"fast\\n\\u2028selector\": {model_reasoning_effort: \"low\\nextra\\r\\u2029\"}\n",
            ),
        ] {
            fixture.source(
                &format!("plugins/demo/agents/{name}.md"),
                "Reviews files.",
                fields,
                "Review files.",
            );
            native.agent(name, fields);
        }
        let build = run(fixture.build("dist"));
        assert!(build.success, "{}", build.stderr);
        let lint = run(fixture.cmd("lint"));
        assert!(lint.success, "{}", lint.stderr);
        assert_attributed_control_warnings(&build.stderr);
        assert_attributed_control_warnings(&lint.stderr);
        native.build("dist").assert().success();
        for name in ["tabbed", "wrapped"] {
            let agent = emitted(&native, "dist", name);
            assert_eq!(toml_value(&agent, "model"), None, "{name}: {agent}");
            assert_eq!(
                toml_value(&agent, "model_reasoning_effort"),
                Some("low"),
                "{name}: {agent}"
            );
        }
        let effort = emitted(&native, "dist", "effort");
        assert_eq!(toml_value(&effort, "model_reasoning_effort"), None);
    }
}

mod commands {
    use super::*;

    const INVALID: &str = "targets:\n  codex:\n    when:\n      ghost: {model: gpt-6.2-sol}\n";

    fn reviewer(fixture: &Fixture, root: &str, overrides: &str, body: &str) {
        fixture.source(
            &format!("{root}agents/reviewer.md"),
            "Reviews files.",
            overrides,
            body,
        );
    }

    /// Exactly one WLC016 line, naming the ghost selector, the reviewer and Codex.
    fn assert_reports_ghost(stderr: &str, plugin: Option<&str>) {
        let findings = lines_with(stderr, "WLC016");
        assert_eq!(findings.len(), 1, "{stderr}");
        let line = findings[0];
        assert!(
            line.starts_with("error[")
                && line.contains("targets.codex.when.ghost")
                && line.contains("reviewer")
                && line.contains("codex")
                && plugin.is_none_or(|plugin| line.contains(&format!("[{plugin}]"))),
            "{stderr}"
        );
    }

    #[test]
    fn a_flat_build_withholds_the_failing_host_and_builds_the_later_clean_host() {
        let fixture = Fixture::new(
            "flat-build",
            "targets: {supported: [codex, claude-code]}\nparameters:\n  fast: {type: bool, default: true}\n",
        );
        reviewer(
            &fixture,
            "",
            "targets:\n  codex:\n    when:\n      fast: {model: gpt-6.2-sol}\n",
            "First body.",
        );
        fixture.build("dist").assert().success();
        let codex_before = fixture.bytes(&format!("dist/{CODEX_AGENT}"));
        assert_eq!(
            toml_value(&String::from_utf8_lossy(&codex_before), "model"),
            Some("gpt-6.2-sol")
        );

        reviewer(&fixture, "", INVALID, "Second body.");
        let build = run(fixture.build("dist"));
        assert!(!build.success, "{}", build.stderr);
        assert_reports_ghost(&build.stderr, None);
        assert_eq!(fixture.bytes(&format!("dist/{CODEX_AGENT}")), codex_before);
        assert!(
            fixture
                .read(&format!("dist/{CLAUDE_AGENT}"))
                .contains("Second body."),
            "the later clean host must still build"
        );
    }

    #[test]
    fn a_collection_build_attributes_the_plugin_and_keeps_prior_output() {
        let fixture = Fixture::new(
            "collection-build",
            "plugins_dir: plugins\ntargets: {supported: [codex, claude-code]}\nmarketplace: {name: fixture-market, owner: {name: Fixture}}\nparameters:\n  inherited: {type: bool, default: true}\n",
        );
        fixture.write(
            "plugins/demo/plugin.yaml",
            "description: Demo.\nversion: 0.1.0\nauthor: {name: Fixture}\nparameters:\n  local: {type: bool, default: true}\n",
        );
        reviewer(
            &fixture,
            "plugins/demo/",
            "targets:\n  codex:\n    when:\n      local: {model: gpt-6.2-sol}\n",
            "First body.",
        );
        fixture.source(
            "plugins/demo/agents/helper.md",
            "Helps.",
            "targets:\n  codex:\n    when:\n      inherited: {model: gpt-6.1-terra}\n",
            "Help.",
        );
        for name in ["reviewer", "helper"] {
            fixture.source(
                &format!("plugins/demo/skills/call-{name}.md"),
                "Dispatches the role.",
                "",
                &format!("{{{{ dispatch('{name}') }}}}"),
            );
        }
        fixture.build("dist").assert().success();
        let role = "dist/codex/plugins/demo/roles/reviewer.md";
        let dispatch = "dist/codex/plugins/demo/skills/call-reviewer/SKILL.md";
        let role_before = fixture.bytes(role);
        let dispatch_before = fixture.bytes(dispatch);
        assert_eq!(role_before, b"First body.\n");
        assert_eq!(
            fixture.read("dist/codex/plugins/demo/roles/helper.md"),
            "Help.\n"
        );
        for (name, model) in [("reviewer", "gpt-6.2-sol"), ("helper", "gpt-6.1-terra")] {
            let skill = fixture.read(&format!(
                "dist/codex/plugins/demo/skills/call-{name}/SKILL.md"
            ));
            assert!(skill.contains(&format!("roles/{name}.md")), "{skill}");
            let pin = format!("\"model\": \"{model}\"");
            assert!(skill.contains(&pin), "{skill}");
        }

        reviewer(&fixture, "plugins/demo/", INVALID, "Second body.");
        let build = run(fixture.build("dist"));
        assert!(!build.success, "{}", build.stderr);
        assert_reports_ghost(&build.stderr, Some("demo"));
        assert_eq!(fixture.bytes(role), role_before);
        assert_eq!(fixture.bytes(dispatch), dispatch_before);
        assert!(
            fixture
                .read("dist/claude-code/plugins/demo/agents/reviewer.md")
                .contains("Second body."),
            "the later clean host must still build"
        );
    }

    #[test]
    fn a_host_zip_failure_keeps_the_existing_archive() {
        let fixture = Fixture::new("zip", "targets: {supported: [codex]}\n");
        reviewer(&fixture, "", "", "First body.");
        assert!(run(fixture.codex_zip()).success);
        let before = fixture.bytes("out/codex.zip");

        reviewer(&fixture, "", INVALID, "Second body.");
        let failed = run(fixture.codex_zip());
        assert_eq!(failed.code, Some(1), "{}", failed.stderr);
        assert_reports_ghost(&failed.stderr, None);
        assert_eq!(fixture.bytes("out/codex.zip"), before);
    }

    /// A WLC016 `bad` agent, a WLC017 `m-padded` agent and a `broken` agent whose body fails to
    /// render on Codex only. The names choose the source order.
    fn mixed_failures(fixture: &Fixture, bad: &str, broken: &str) {
        let withheld = "targets:\n  codex:\n    when: false\n";
        fixture.source(&format!("agents/{bad}.md"), "Bad.", withheld, "Bad body.");
        let padded = "targets:\n  codex:\n    model: \" gpt-6.2-sol \"\n";
        fixture.source("agents/m-padded.md", "Padded.", padded, "Padded body.");
        let body = "{% if host.id == \"codex\" %}{{ missing_value }}{% endif %}Broken body.";
        fixture.source(&format!("agents/{broken}.md"), "Broken.", "", body);
    }

    fn assert_mixed(stderr: &str, bad: &str, broken: &str) {
        let invalid = lines_with(stderr, "WLC016");
        assert_eq!(invalid.len(), 1, "{stderr}");
        assert!(invalid[0].contains(bad), "{stderr}");
        let unmapped = lines_with(stderr, "WLC017");
        assert_eq!(unmapped.len(), 1, "{stderr}");
        assert!(unmapped[0].contains("m-padded"), "{stderr}");
        let render = format!("template render failed for codex: {broken}");
        assert!(stderr.contains(&render), "{stderr}");
    }

    #[test]
    fn override_findings_survive_an_independent_render_error_in_either_order() {
        for (bad, broken) in [("a-bad", "z-broken"), ("z-bad", "a-broken")] {
            let fixture = Fixture::new(
                &format!("mixed-{bad}"),
                "targets: {supported: [codex, claude-code]}\n",
            );
            reviewer(&fixture, "", "", "First body.");
            fixture.build("dist").assert().success();
            let codex_before = fixture.bytes(&format!("dist/{CODEX_AGENT}"));

            reviewer(&fixture, "", "", "Second body.");
            mixed_failures(&fixture, bad, broken);
            let build = run(fixture.build("dist"));
            assert!(!build.success, "{}", build.stderr);
            assert_mixed(&build.stderr, bad, broken);
            assert_eq!(fixture.bytes(&format!("dist/{CODEX_AGENT}")), codex_before);
            assert!(
                fixture
                    .read(&format!("dist/{CLAUDE_AGENT}"))
                    .contains("Second body."),
                "the later clean host must still build"
            );

            let zip = run(fixture.codex_zip());
            assert_eq!(zip.code, Some(1), "{}", zip.stderr);
            assert_mixed(&zip.stderr, bad, broken);
            assert!(!fixture.0.join("out/codex.zip").exists());

            let mut preview = fixture.cmd("preview");
            preview.args(["--target", "codex"]);
            let preview = run(preview);
            assert!(!preview.success, "{}", preview.stderr);
            assert_mixed(&preview.stderr, bad, broken);
            assert!(
                !preview.stdout.contains("Padded body."),
                "{}",
                preview.stdout
            );
        }
    }

    #[test]
    fn a_render_error_without_a_withheld_host_stays_fatal_and_keeps_its_findings() {
        let fixture = Fixture::new(
            "mixed-fatal",
            "targets: {supported: [codex, claude-code]}\n",
        );
        let padded = "targets:\n  codex:\n    model: \" gpt-6.2-sol \"\n";
        fixture.source("agents/m-padded.md", "Padded.", padded, "Padded body.");
        let body = "{% if host.id == \"codex\" %}{{ missing_value }}{% endif %}Broken body.";
        fixture.source("agents/a-broken.md", "Broken.", "", body);
        let build = run(fixture.build("dist"));
        assert!(!build.success, "{}", build.stderr);
        assert_eq!(
            lines_with(&build.stderr, "WLC017").len(),
            1,
            "{}",
            build.stderr
        );
        assert!(
            build
                .stderr
                .contains("template render failed for codex: a-broken"),
            "{}",
            build.stderr
        );
        assert!(
            !fixture.0.join("dist/claude-code").exists(),
            "a render error without a withheld host still stops the build"
        );
    }

    /// Two rejected mapped values with an agent between them that fails to render on Codex.
    fn rejected_around_a_failure(fixture: &Fixture, padded: &str, held: &str) {
        let model = "targets:\n  codex:\n    model: \" gpt-6.2-sol \"\n";
        let path = format!("agents/{padded}.md");
        fixture.source(&path, "Padded.", model, "Padded body.");
        let effort = "targets:\n  codex: {model_reasoning_effort: ultra}\n";
        let path = format!("agents/{held}.md");
        fixture.source(&path, "Held.", effort, "Held body.");
        let body = "{% if host.id == \"codex\" %}{{ missing_value }}{% endif %}Broken body.";
        fixture.source("agents/m-broken.md", "Broken.", "", body);
    }

    fn assert_rejected_around(command: &str, stderr: &str, padded: &str, held: &str) {
        let unmapped = lines_with(stderr, "WLC017");
        assert_eq!(unmapped.len(), 2, "{command}: {stderr}");
        for (name, path, value) in [
            (padded, "`targets.codex.model` ", "` gpt-6.2-sol `"),
            (held, "`targets.codex.model_reasoning_effort` ", "`ultra`"),
        ] {
            assert!(
                unmapped
                    .iter()
                    .any(|line| line.contains(name) && line.contains(path) && line.contains(value)),
                "{command} {name}: {stderr}"
            );
        }
        let render = if command == "lint" {
            lines_with(stderr, "WLT001")
                .iter()
                .any(|line| line.contains("m-broken"))
        } else {
            stderr.contains("template render failed for codex: m-broken")
        };
        assert!(render, "{command}: {stderr}");
    }

    /// ADR-0030 confirmation 3: an unrelated render failure between two rejected values.
    #[test]
    fn two_rejected_values_survive_a_render_error_between_them_in_either_order() {
        for (padded, held) in [("a-padded", "z-held"), ("z-padded", "a-held")] {
            let fixture = Fixture::new(
                &format!("between-{padded}"),
                "targets: {supported: [codex]}\n",
            );
            reviewer(&fixture, "", "", "First body.");
            fixture.build("dist").assert().success();
            assert!(run(fixture.codex_zip()).success);
            let codex_before = fixture.bytes(&format!("dist/{CODEX_AGENT}"));
            let zip_before = fixture.bytes("out/codex.zip");

            rejected_around_a_failure(&fixture, padded, held);
            let build = run(fixture.build("dist"));
            assert!(!build.success, "{}", build.stderr);
            assert_rejected_around("build", &build.stderr, padded, held);
            assert_eq!(fixture.bytes(&format!("dist/{CODEX_AGENT}")), codex_before);

            let failed = run(fixture.codex_zip());
            assert_eq!(failed.code, Some(1), "{}", failed.stderr);
            assert_rejected_around("zip", &failed.stderr, padded, held);
            assert_eq!(fixture.bytes("out/codex.zip"), zip_before);

            let preview = run(fixture.cmd("preview"));
            assert!(!preview.success, "{}", preview.stderr);
            assert_rejected_around("preview", &preview.stderr, padded, held);
            assert!(!preview.stdout.contains("body."), "{}", preview.stdout);

            let lint = run(fixture.cmd("lint"));
            assert!(!lint.success, "{}", lint.stderr);
            assert_rejected_around("lint", &lint.stderr, padded, held);
        }
    }

    #[test]
    fn preview_prints_no_body_for_an_invalid_artifact() {
        let fixture = Fixture::new("preview", "targets: {supported: [codex]}\n");
        reviewer(&fixture, "", INVALID, "UNIQUE-REVIEWER-BODY");
        let preview = run(fixture.cmd("preview"));
        assert!(!preview.success, "{}", preview.stderr);
        assert_reports_ghost(&preview.stderr, None);
        assert!(
            !preview.stdout.contains("UNIQUE-REVIEWER-BODY"),
            "{}",
            preview.stdout
        );
    }

    #[test]
    fn lint_reports_the_conditional_override_error() {
        let fixture = Fixture::new("lint", "targets: {supported: [codex]}\n");
        reviewer(&fixture, "", INVALID, "Review files.");
        let lint = run(fixture.cmd("lint"));
        assert!(!lint.success, "{}", lint.stderr);
        assert_reports_ghost(&lint.stderr, None);
    }

    #[test]
    fn tokens_skips_the_invalid_artifact_reports_later_ones_and_fails() {
        let fixture = Fixture::new("tokens", "targets: {supported: [codex]}\n");
        fixture.source(
            "agents/alpha.md",
            "Reviews files.",
            "targets:\n  codex:\n    when:\n      ghost: {model: gpt-6.2-sol}\n",
            "Alpha body.",
        );
        fixture.source("agents/zeta.md", "Helps.", "", "Zeta body.");
        let tokens = run(fixture.cmd("tokens"));
        // `main` maps every command error to `ExitCode::FAILURE`.
        assert_eq!(tokens.code, Some(1), "{}", tokens.stderr);
        assert!(
            lines_with(&tokens.stderr, "WLC016")
                .iter()
                .any(|line| line.contains("targets.codex.when.ghost") && line.contains("alpha")),
            "{}",
            tokens.stderr
        );
        assert!(
            tokens.stdout.contains("zeta (subagent)"),
            "{}",
            tokens.stdout
        );
        assert!(!tokens.stdout.contains("alpha"), "{}", tokens.stdout);
    }

    #[test]
    fn tokens_reports_a_host_validation_error_and_counts_later_artifacts() {
        let fixture = Fixture::new(
            "tokens-pi",
            "targets: {supported: [pi], pi: {subagents: pi-subagents-0.90.0}}\nparameters:\n  fast: {type: bool, default: false}\n",
        );
        fixture.source(
            "agents/a-bad.md",
            "Reviews files.",
            "targets:\n  pi:\n    when:\n      fast: {model: flash}\n",
            "Bad body.",
        );
        fixture.source("agents/z-valid.md", "Helps.", "", "Valid body.");
        let tokens = run(fixture.cmd("tokens"));
        assert_eq!(tokens.code, Some(1), "{}", tokens.stderr);
        let rejected = lines_with(&tokens.stderr, "a-bad");
        assert_eq!(rejected.len(), 1, "{}", tokens.stderr);
        assert!(
            rejected[0].starts_with("error[WLC003") && rejected[0].contains("pi"),
            "{}",
            tokens.stderr
        );
        assert!(
            tokens.stdout.contains("z-valid (subagent)"),
            "{}",
            tokens.stdout
        );
        assert!(!tokens.stdout.contains("a-bad"), "{}", tokens.stdout);
    }

    #[test]
    fn strict_lint_counts_a_selector_only_boolean_as_referenced() {
        let manifest = |extra: &str| {
            format!(
                "targets: {{supported: [codex]}}\nlint: {{rules: {{WLT002: error}}}}\nparameters:\n  fast: {{type: bool, default: false}}\n{extra}"
            )
        };
        let fixture = Fixture::new("strict-selector", &manifest(""));
        reviewer(
            &fixture,
            "",
            "targets:\n  codex:\n    when:\n      fast: {model: gpt-6.2-sol}\n",
            "Review files.",
        );
        let lint = run({
            let mut command = fixture.cmd("lint");
            command.arg("--strict");
            command
        });
        assert!(lint.success, "{}", lint.stderr);
        assert!(!lint.stderr.contains("WLT002"), "{}", lint.stderr);

        fixture.write(
            "weaft.yaml",
            format!(
                "name: fixture\nversion: 0.1.0\n{}",
                manifest("  idle: {type: bool, default: false}\n")
            ),
        );
        let control = run({
            let mut command = fixture.cmd("lint");
            command.arg("--strict");
            command
        });
        assert!(!control.success, "{}", control.stderr);
        let unused = lines_with(&control.stderr, "WLT002");
        assert_eq!(unused.len(), 1, "{}", control.stderr);
        assert!(
            unused[0].starts_with("error[") && unused[0].contains("`idle`"),
            "{}",
            control.stderr
        );
    }
}

mod selected_scope {
    use super::*;

    const COLLECTION: &str = "plugins_dir: plugins\ntargets: {supported: [codex, claude-code]}\nmarketplace: {name: fixture-market, owner: {name: Fixture}}\n";
    const PLUGIN: &str = "description: Demo.\nversion: 0.1.0\nauthor: {name: Fixture}\n";
    const GHOST: &str = "targets:\n  codex:\n    when:\n      ghost: {description: Ghost.}\n";

    fn filtered(fixture: &Fixture, command: &str, plugin: &str) -> Run {
        let mut command = if command == "build" {
            fixture.build("dist")
        } else {
            fixture.cmd(command)
        };
        command.args(["--plugin", plugin]);
        run(command)
    }

    #[test]
    fn an_invalid_condition_in_an_excluded_plugin_leaves_the_selected_plugin_alone() {
        let fixture = Fixture::new("excluded-sibling", COLLECTION);
        fixture.write("plugins/demo/plugin.yaml", PLUGIN);
        fixture.write("plugins/other/plugin.yaml", PLUGIN);
        fixture.source(
            "plugins/demo/agents/reviewer.md",
            "Reviews files.",
            "",
            "Review.",
        );
        fixture.source("plugins/other/agents/helper.md", "Helps.", GHOST, "Help.");

        for command in ["build", "preview", "lint"] {
            let selected = filtered(&fixture, command, "demo");
            assert!(selected.success, "{command}: {}", selected.stderr);
            assert!(
                !selected.stderr.contains("WLC016"),
                "{command}: {}",
                selected.stderr
            );

            let invalid = filtered(&fixture, command, "other");
            assert!(!invalid.success, "{command}: {}", invalid.stderr);
            let findings = lines_with(&invalid.stderr, "WLC016");
            assert_eq!(findings.len(), 1, "{command}: {}", invalid.stderr);
            assert!(
                findings[0].contains("[other]")
                    && findings[0].contains("targets.codex.when.ghost")
                    && findings[0].contains("helper"),
                "{command}: {}",
                invalid.stderr
            );
        }
    }

    #[test]
    fn an_invalid_block_for_a_host_outside_the_build_does_not_fail() {
        let fixture = Fixture::new(
            "unbuilt-host",
            "targets: {supported: [codex, claude-code]}\nparameters:\n  fast: {type: bool, default: false}\n",
        );
        fixture.agent(
            "reviewer",
            "targets:\n  claude-code:\n    when:\n      ghost: {tools: [Read]}\n",
        );
        let codex = run({
            let mut command = fixture.build("codex-only");
            command.args(["--target", "codex"]);
            command
        });
        assert!(codex.success, "{}", codex.stderr);
        assert!(!codex.stderr.contains("WLC016"), "{}", codex.stderr);
        assert!(fixture.0.join("codex-only").join(CODEX_AGENT).exists());

        let claude = run({
            let mut command = fixture.build("claude-only");
            command.args(["--target", "claude-code"]);
            command
        });
        assert!(!claude.success, "{}", claude.stderr);
        assert!(
            lines_with(&claude.stderr, "WLC016")
                .iter()
                .any(|line| line.contains("targets.claude-code.when.ghost")),
            "{}",
            claude.stderr
        );
    }

    /// Plugin `demo` carries a plain role; plugin `other` merged instructions with a WLC016 block.
    fn excluded_contributor_fixture(tag: &str) -> Fixture {
        let fixture = Fixture::new(tag, COLLECTION);
        fixture.write("plugins/demo/plugin.yaml", PLUGIN);
        fixture.write("plugins/other/plugin.yaml", PLUGIN);
        fixture.source(
            "plugins/demo/agents/reviewer.md",
            "Reviews files.",
            "",
            "Review.",
        );
        fixture.source(
            "plugins/other/instructions/guide.md",
            "Guides.",
            GHOST,
            "MERGED-GUIDE",
        );
        fixture
    }

    /// `should_render` still renders merged instructions of an excluded plugin into `AGENTS.md`.
    #[test]
    fn an_invalid_merged_contributor_from_an_excluded_plugin_withholds_its_host() {
        let fixture = excluded_contributor_fixture("excluded-merged");

        let build = filtered(&fixture, "build", "demo");
        assert!(!build.success, "{}", build.stderr);
        let findings = lines_with(&build.stderr, "WLC016");
        assert_eq!(findings.len(), 1, "{}", build.stderr);
        assert!(
            findings[0].contains("[other]")
                && findings[0].contains("targets.codex.when.ghost")
                && findings[0]
                    .replace('\\', "/")
                    .contains("plugins/other/instructions/guide.md"),
            "{}",
            build.stderr
        );
        assert!(!fixture.0.join("dist/codex").exists());
        assert!(
            fixture
                .read("dist/claude-code/CLAUDE.md")
                .contains("MERGED-GUIDE"),
            "the later clean host still merges the excluded contributor"
        );

        let lint = filtered(&fixture, "lint", "demo");
        assert!(!lint.success, "{}", lint.stderr);
        assert!(
            lines_with(&lint.stderr, "WLC016")
                .iter()
                .any(|line| line.contains("[other]")
                    && line
                        .replace('\\', "/")
                        .contains("plugins/other/instructions/guide.md")),
            "{}",
            lint.stderr
        );
    }

    #[test]
    fn same_named_override_errors_identify_each_source_file() {
        let fixture = Fixture::new("same-named-instructions", "targets: {supported: [codex]}\n");
        let sources = ["instructions/left.md", "instructions/right.md"];
        for source in sources {
            fixture.write(
                source,
                format!("---\nname: guide\ndescription: Guides.\n{GHOST}---\nGuide.\n"),
            );
        }

        for command in [
            fixture.build("dist"),
            fixture.cmd("preview"),
            fixture.cmd("lint"),
        ] {
            let result = run(command);
            assert!(!result.success, "{}", result.stderr);
            let findings = lines_with(&result.stderr, "WLC016");
            assert_eq!(findings.len(), sources.len(), "{}", result.stderr);
            for source in sources {
                assert!(
                    findings
                        .iter()
                        .any(|line| line.replace('\\', "/").contains(source)),
                    "missing {source} in {}",
                    result.stderr,
                );
            }
        }
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn override_error_identifies_a_non_utf8_merged_source() {
        use std::ffi::OsStr;
        use std::os::unix::ffi::OsStrExt;

        let fixture = excluded_contributor_fixture("non-utf8-merged");
        let guide = "plugins/other/instructions/guide.md";
        let native_name = OsStr::from_bytes(b"guide\xfe.md");
        fs::rename(
            fixture.0.join(guide),
            fixture.0.join(guide).with_file_name(native_name),
        )
        .unwrap();
        let lookalike = "plugins/other/instructions/guide\u{fffd}.md";
        fixture.source(lookalike, "Guides.", "", "CLEAN-GUIDE");

        for command in ["build", "lint"] {
            let result = filtered(&fixture, command, "demo");
            assert!(!result.success, "{command}: {}", result.stderr);
            let findings = lines_with(&result.stderr, "WLC016");
            assert_eq!(findings.len(), 1, "{command}: {}", result.stderr);
            assert!(
                findings[0].contains(r#""plugins/other/instructions/guide\xFE.md""#)
                    && !findings[0].contains(lookalike),
                "{command}: {}",
                result.stderr
            );
        }
    }

    /// Every render registers the project fragments, so a non-UTF-8 one stops lint's dry run.
    #[test]
    fn lint_keeps_an_excluded_contributor_error_beside_a_fatal_dry_run_read() {
        let fixture = excluded_contributor_fixture("excluded-merged-read");
        fixture.write("fragments/broken.md", b"\xff\xfe\n");
        let broken_fragment = Path::new("fragments").join("broken.md");

        for plugin in [Some("demo"), None] {
            let lint = match plugin {
                Some(plugin) => filtered(&fixture, "lint", plugin),
                None => run(fixture.cmd("lint")),
            };
            assert!(!lint.success, "{plugin:?}: {}", lint.stderr);
            let failed = lines_with(&lint.stderr, "WLT001");
            assert!(
                !failed.is_empty()
                    && failed
                        .iter()
                        .all(|line| line.contains(broken_fragment.to_str().unwrap())),
                "{plugin:?}: {}",
                lint.stderr
            );
            // One finding: the core lint copy and the dry-run copy collapse when unfiltered.
            let invalid = lines_with(&lint.stderr, "WLC016");
            assert_eq!(invalid.len(), 1, "{plugin:?}: {}", lint.stderr);
            assert!(
                invalid[0].starts_with("error[")
                    && invalid[0].contains("[other]")
                    && invalid[0].contains("targets.codex.when.ghost")
                    && invalid[0].contains("guide → codex"),
                "{plugin:?}: {}",
                lint.stderr
            );
            if plugin.is_some() {
                assert_eq!(lines_with(&lint.stderr, "[other]"), invalid);
            }
        }
    }

    const VALID_VARIANT: &str = "plugins/a/scripts/run##codex.sh";
    const MALFORMED_VARIANT: &str = "plugins/a/scripts/run##cdoex.sh";
    const FAST_PARAM: &str = "parameters:\n  fast: {type: bool, default: false}\n";
    const WHEN_FAST: &str =
        "targets:\n  codex:\n    when:\n      fast: {model_reasoning_effort: ultra}\n";
    const HELD_EFFORT: &str = "targets:\n  codex: {model_reasoning_effort: ultra}\n";
    const FAST_ERROR: &str = "parameter `fast` expects a bool value, got `maybe`";
    const B_REVIEWER_ROLE: &str = "dist/codex/plugins/b/roles/reviewer.md";

    /// Plugin `a` carries a root variant file; plugin `b` a Codex role with a held effort.
    fn root_variant_fixture(tag: &str) -> Fixture {
        let fixture = Fixture::new(
            tag,
            "plugins_dir: plugins\ntargets: {supported: [codex]}\nmarketplace: {name: fixture-market, owner: {name: Fixture}}\n",
        );
        fixture.write("plugins/a/plugin.yaml", PLUGIN);
        fixture.write("plugins/b/plugin.yaml", PLUGIN);
        fixture.write(VALID_VARIANT, "echo run\n");
        fixture.source(
            "plugins/b/agents/reviewer.md",
            "Reviews files.",
            HELD_EFFORT,
            "REVIEW-BODY",
        );
        fixture
    }

    fn published_root_variant_fixture(tag: &str) -> Fixture {
        let fixture = root_variant_fixture(tag);
        fixture.source(
            "plugins/b/skills/review.md",
            "Reviews files.",
            "",
            "Review.",
        );
        fixture
    }

    fn add_fast_checker(fixture: &Fixture, plugin: &str, name: &str) {
        fixture.write(
            &format!("plugins/{plugin}/plugin.yaml"),
            format!("{PLUGIN}{FAST_PARAM}"),
        );
        fixture.source(
            &format!("plugins/{plugin}/agents/{name}.md"),
            "Checks.",
            WHEN_FAST,
            "CHECK-BODY",
        );
    }

    pub(super) fn codex_commands(
        fixture: &Fixture,
        build: Command,
    ) -> [(&'static str, Command); 3] {
        [
            ("build", build),
            ("zip", fixture.codex_zip()),
            ("preview", fixture.cmd("preview")),
        ]
    }

    fn codex_runs(
        fixture: &Fixture,
        build: Command,
        param: &str,
    ) -> impl Iterator<Item = (&'static str, Run)> {
        codex_commands(fixture, build)
            .into_iter()
            .map(move |(command, mut invocation)| {
                invocation.args(["--param", param]);
                (command, run(invocation))
            })
    }

    pub(super) fn assert_fast_error(command: &str, stderr: &str) {
        assert_eq!(
            lines_with(stderr, FAST_ERROR).len(),
            1,
            "{command}: {stderr}"
        );
    }

    fn assert_fast_failure(command: &str, failed: &Run) {
        assert_eq!(failed.code, Some(1), "{command}: {}", failed.stderr);
        assert_fast_error(command, &failed.stderr);
        assert!(failed.stdout.is_empty(), "{command}: {}", failed.stdout);
        assert!(
            !failed.stderr.contains("template render failed"),
            "{command}: {}",
            failed.stderr
        );
    }

    /// One WLP019 for `a`'s malformed variant beside `b`'s unchanged `held` WLC017 line.
    fn assert_variant_and_effort(command: &str, stderr: &str, held: &str) {
        let variant = lines_with(stderr, "WLP019");
        assert_eq!(variant.len(), 1, "{command}: {stderr}");
        assert!(
            variant[0].starts_with("error[")
                && variant[0].contains("[a] `codex`")
                && variant[0].contains(MALFORMED_VARIANT),
            "{command}: {stderr}"
        );
        assert_eq!(lines_with(stderr, "WLC017"), [held], "{command}");
    }

    /// A malformed root variant in plugin `a` must not hide plugin `b`'s held effort.
    #[test]
    fn a_malformed_root_variant_keeps_another_plugins_rejected_effort() {
        let fixture = published_root_variant_fixture("root-variant");
        let rename = |from: &str, to: &str| fs::rename(fixture.0.join(from), fixture.0.join(to));

        let held = held_effort_control(&fixture, fixture.build("dist"));
        let agent_before = fixture.bytes(B_REVIEWER_ROLE);
        assert_eq!(agent_before, b"REVIEW-BODY\n");
        let zip_before = fixture.bytes("out/codex.zip");

        rename(VALID_VARIANT, MALFORMED_VARIANT).unwrap();
        let assert_both = |command: &str, stderr: &str| {
            assert_variant_and_effort(command, stderr, &held);
        };
        let build = run(fixture.build("dist"));
        assert!(!build.success, "{}", build.stderr);
        assert_both("build", &build.stderr);
        assert_eq!(fixture.bytes(B_REVIEWER_ROLE), agent_before);

        let failed = run(fixture.codex_zip());
        assert_eq!(failed.code, Some(1), "{}", failed.stderr);
        assert_both("zip", &failed.stderr);
        assert_eq!(fixture.bytes("out/codex.zip"), zip_before);

        let preview = run(fixture.cmd("preview"));
        assert!(!preview.success, "{}", preview.stderr);
        assert_both("preview", &preview.stderr);
        assert!(
            !preview.stdout.contains("REVIEW-BODY"),
            "{}",
            preview.stdout
        );

        let lint = run(fixture.cmd("lint"));
        assert!(!lint.success, "{}", lint.stderr);
        assert_both("lint", &lint.stderr);

        rename(MALFORMED_VARIANT, VALID_VARIANT).unwrap();
        let fixed = run(fixture.build("dist"));
        assert!(fixed.success, "{}", fixed.stderr);
        assert!(!fixed.stderr.contains("WLP019"), "{}", fixed.stderr);
        assert_eq!(lines_with(&fixed.stderr, "WLC017"), [held.as_str()]);
    }

    /// A clean build's one held-effort line for `b`, after which the Codex ZIP also exists.
    fn held_effort_control(fixture: &Fixture, build: Command) -> String {
        let control = run(build);
        assert!(control.success, "{}", control.stderr);
        assert!(!control.stderr.contains("WLP019"), "{}", control.stderr);
        assert!(run(fixture.codex_zip()).success);
        held_effort_line(&control.stderr).to_owned()
    }

    fn held_effort_line(stderr: &str) -> &str {
        let held = effort_line(
            stderr,
            "model_reasoning_effort",
            "plugins/b/agents/reviewer.md",
        );
        assert!(held.contains("[b]"), "{stderr}");
        held
    }

    fn effort_line<'a>(stderr: &'a str, field: &str, source: &str) -> &'a str {
        let held = lines_with(stderr, "WLC017");
        assert_eq!(held.len(), 1, "{stderr}");
        assert!(
            held[0].contains(&format!("`targets.codex.{field}` rejected value `ultra`"))
                && held[0]
                    .replace('\\', "/")
                    .contains(&format!("reviewer → codex, {source}")),
            "{stderr}"
        );
        held[0]
    }

    fn shape_line<'a>(stderr: &'a str, field: &str, host: &str) -> &'a str {
        let shape = lines_with(stderr, "WLC016");
        assert_eq!(shape.len(), 1, "{stderr}");
        assert!(
            shape[0].contains(&format!("`targets.{host}.{field}`"))
                && shape[0].contains(&format!("reviewer → {host}")),
            "{stderr}"
        );
        shape[0]
    }

    fn assert_nested_condition_rejected(command: &str, failed: &Run) {
        assert_eq!(failed.code, Some(1), "{command}: {}", failed.stderr);
        let shape = shape_line(&failed.stderr, "when.fast.when", "codex");
        assert!(
            shape.starts_with("error[")
                && shape.contains("branches cannot nest")
                && shape.replace('\\', "/").contains(AGENT),
            "{command}: {}",
            failed.stderr
        );
        assert!(!failed.stdout.contains("NESTED-BODY"), "{command}");
        assert!(!failed.stdout.contains("reviewer (subagent)"), "{command}");
    }

    fn write_nested_condition(fixture: &Fixture, payload: &str) {
        fixture.source(
            AGENT,
            "Reviews files.",
            &format!(
                "targets:\n  codex:\n    model_reasoning_effort: ultra\n    when: {{fast: {{when: {{fast: {{{payload}}}}}}}}}\n"
            ),
            "NESTED-BODY",
        );
    }

    #[test]
    fn an_inactive_nested_condition_keeps_the_direct_held_effort() {
        let fixture = Fixture::new(
            "inactive-nested-effort",
            &format!("targets: {{supported: [codex]}}\n{FAST_PARAM}"),
        );
        let commands = || {
            codex_commands(&fixture, fixture.build("dist"))
                .into_iter()
                .chain([
                    ("lint", fixture.cmd("lint")),
                    ("tokens", fixture.cmd("tokens")),
                ])
        };
        fixture.agent(
            "reviewer",
            "targets:\n  codex:\n    model_reasoning_effort: ultra\n    when: {fast: {description: Other.}}\n",
        );
        let expected_warnings: Vec<_> = commands()
            .map(|(command, invocation)| {
                let control = run(invocation);
                assert!(control.success, "{command}: {}", control.stderr);
                assert!(
                    !control.stderr.contains("WLC016"),
                    "{command}: {}",
                    control.stderr
                );
                let stderr = control.stderr.replace('\\', "/");
                let warning = effort_line(&stderr, "model_reasoning_effort", AGENT);
                assert!(warning.starts_with("warning["), "{command}: {warning}");
                (command, vec![warning.to_owned()])
            })
            .collect();
        let agent_path = format!("dist/{CODEX_AGENT}");
        let agent_before = fixture.bytes(&agent_path);
        let zip_before = fixture.bytes("out/codex.zip");

        let payloads = ["description: Other.", "model_reasoning_effort: low"];
        let warnings_by_payload = payloads.map(|payload| {
            write_nested_condition(&fixture, payload);
            let warnings: Vec<_> = commands()
                .map(|(command, invocation)| {
                    let failed = run(invocation);
                    assert_nested_condition_rejected(command, &failed);
                    let warnings: Vec<_> = lines_with(&failed.stderr, "WLC017")
                        .into_iter()
                        .map(|line| line.replace('\\', "/"))
                        .collect();
                    (command, warnings)
                })
                .collect();
            assert_eq!(fixture.bytes(&agent_path), agent_before, "{payload}");
            assert_eq!(fixture.bytes("out/codex.zip"), zip_before, "{payload}");
            (payload, warnings)
        });
        assert_eq!(
            warnings_by_payload,
            payloads.map(|payload| (payload, expected_warnings.clone()))
        );
    }

    #[test]
    fn a_nested_condition_with_a_possible_effort_writer_suppresses_the_held_effort() {
        for (tag, default, param) in [
            ("active-nested-effort", true, None),
            ("unresolved-nested-effort", false, Some("fast=maybe")),
        ] {
            let fixture = Fixture::new(
                tag,
                &format!(
                    "targets: {{supported: [codex]}}\nparameters:\n  fast: {{type: bool, default: {default}}}\n"
                ),
            );
            write_nested_condition(&fixture, "model_reasoning_effort: low");
            let commands = codex_commands(&fixture, fixture.build("dist"))
                .into_iter()
                .chain([("tokens", fixture.cmd("tokens"))])
                .chain(param.is_none().then(|| ("lint", fixture.cmd("lint"))));
            for (command, mut invocation) in commands {
                if let Some(param) = param {
                    invocation.args(["--param", param]);
                }
                let failed = run(invocation);
                assert_nested_condition_rejected(command, &failed);
                if param.is_some() {
                    assert_fast_error(command, &failed.stderr);
                }
                assert!(
                    !failed.stderr.contains("WLC017"),
                    "{command}: {}",
                    failed.stderr
                );
            }
            assert!(!fixture.0.join("dist/codex").exists());
            assert!(!fixture.0.join("out/codex.zip").exists());
        }
    }

    /// ADR-0030 D6: `a`'s malformed root variant must not hide `c`'s parameter error. The lookup
    /// that needs the unresolved value is skipped; `b`'s independent held effort stays.
    #[test]
    fn a_malformed_root_variant_keeps_another_plugins_parameter_error() {
        let fixture = published_root_variant_fixture("root-variant-param");
        add_fast_checker(&fixture, "c", "checker");
        let held = held_effort_control(&fixture, fixture.mapped_build("dist"));
        let agent_before = fixture.bytes(B_REVIEWER_ROLE);
        let map_before = fixture.bytes("dist/.weaft/codex.sourcemap.json");
        let zip_before = fixture.bytes("out/codex.zip");

        fs::rename(
            fixture.0.join(VALID_VARIANT),
            fixture.0.join(MALFORMED_VARIANT),
        )
        .unwrap();
        for (command, failed) in codex_runs(&fixture, fixture.mapped_build("dist"), "fast=maybe") {
            assert_eq!(failed.code, Some(1), "{command}: {}", failed.stderr);
            assert_variant_and_effort(command, &failed.stderr, &held);
            assert_fast_error(command, &failed.stderr);
            assert!(
                !failed.stdout.contains("-BODY"),
                "{command}: {}",
                failed.stdout
            );
        }
        assert_eq!(fixture.bytes(B_REVIEWER_ROLE), agent_before);
        assert_eq!(
            fixture.bytes("dist/.weaft/codex.sourcemap.json"),
            map_before
        );
        assert_eq!(fixture.bytes("out/codex.zip"), zip_before);
    }

    /// ADR-0012 item 11 keeps the collection-wide WLP015 stop, even with `a` filtered out, and
    /// ADR-0039 D7 still reports `b`'s held effort once beside it.
    #[test]
    fn a_duplicate_in_one_plugin_keeps_another_plugins_rejected_effort() {
        let fixture = published_root_variant_fixture("duplicate-effort");
        add_fast_checker(&fixture, "c", "checker");
        let held = held_effort_control(&fixture, fixture.build("dist"));
        let agent_before = fixture.bytes(B_REVIEWER_ROLE);
        let zip_before = fixture.bytes("out/codex.zip");

        let check_duplicate = |command: &str, run: &Run| {
            assert_eq!(run.code, Some(1), "{command}: {}", run.stderr);
            let duplicate = lines_with(&run.stderr, "WLP015");
            assert_eq!(duplicate.len(), 1, "{command}: {}", run.stderr);
            assert!(
                duplicate[0].contains("plugin `a` declares skill `duplicate` twice"),
                "{command}: {}",
                run.stderr
            );
            assert_eq!(
                lines_with(&run.stderr, "WLC017"),
                [held.as_str()],
                "{command}"
            );
            assert!(run.stdout.is_empty(), "{command}: {}", run.stdout);
        };
        for (command, control) in codex_runs(&fixture, fixture.build("dist"), "fast=maybe") {
            assert_eq!(control.code, Some(1), "{command}: {}", control.stderr);
            assert_fast_error(command, &control.stderr);
            assert_eq!(lines_with(&control.stderr, "WLC017"), [held.as_str()]);
        }
        add_duplicate(&fixture);
        for (command, failed) in codex_runs(&fixture, fixture.build("dist"), "fast=maybe") {
            check_duplicate(command, &failed);
            assert_fast_error(command, &failed.stderr);
        }
        for command in ["build", "preview"] {
            check_duplicate(command, &filtered(&fixture, command, "b"));
        }
        assert_eq!(fixture.bytes(B_REVIEWER_ROLE), agent_before);
        assert_eq!(fixture.bytes("out/codex.zip"), zip_before);
    }

    fn add_duplicate(fixture: &Fixture) {
        for path in ["skills/duplicate.md", "skills/duplicate/SKILL.md"] {
            fixture.source(&format!("plugins/a/{path}"), "Example.", "", "Example.");
        }
    }

    #[test]
    fn a_duplicate_with_repeated_targets_reports_the_held_effort_once() {
        let fixture = root_variant_fixture("duplicate-repeated-host");
        let manifest = fixture
            .read("weaft.yaml")
            .replace("[codex]", "[codex, codex]");
        fixture.write("weaft.yaml", manifest);
        add_duplicate(&fixture);
        let mut explicit = fixture.build("dist");
        explicit.args(["--target", "codex"]);
        let explicit = run(explicit);
        let implicit = run(fixture.build("dist"));
        for failed in [&explicit, &implicit] {
            assert_eq!(failed.code, Some(1), "{}", failed.stderr);
            assert_eq!(
                lines_with(&failed.stderr, "WLP015").len(),
                1,
                "{}",
                failed.stderr
            );
            assert_eq!(
                lines_with(&failed.stderr, "WLC017").len(),
                1,
                "{}",
                failed.stderr
            );
        }
        assert_eq!(implicit.stderr, explicit.stderr);
    }

    #[test]
    fn an_earlier_fatal_render_keeps_another_plugins_parameter_error() {
        let fixture = published_root_variant_fixture("fatal-render-param");
        fixture.source("plugins/a/skills/check.md", "Checks files.", "", "Check.");
        add_fast_checker(&fixture, "c", "checker");
        let held = held_effort_control(&fixture, fixture.build("dist"));
        let agent_before = fixture.bytes(B_REVIEWER_ROLE);
        let zip_before = fixture.bytes("out/codex.zip");

        fixture.source("plugins/a/agents/first.md", "First.", "", "{{ missing }}");
        for (command, failed) in codex_runs(&fixture, fixture.build("dist"), "fast=maybe") {
            assert_eq!(failed.code, Some(1), "{command}: {}", failed.stderr);
            let render = "template render failed for codex: first";
            assert_eq!(
                lines_with(&failed.stderr, render).len(),
                1,
                "{command}: {}",
                failed.stderr
            );
            assert_eq!(
                lines_with(&failed.stderr, "WLC017"),
                [held.as_str()],
                "{command}"
            );
            assert_fast_error(command, &failed.stderr);
            assert!(failed.stdout.is_empty(), "{command}: {}", failed.stdout);
        }
        assert_eq!(fixture.bytes(B_REVIEWER_ROLE), agent_before);
        assert_eq!(fixture.bytes("out/codex.zip"), zip_before);
    }

    #[test]
    fn an_invalid_boolean_keeps_only_condition_free_effort_in_the_same_plugin() {
        for checker in ["a-checker", "z-checker"] {
            let fixture = root_variant_fixture(checker);
            add_fast_checker(&fixture, "b", checker);
            let controls = codex_runs(&fixture, fixture.build("dist"), "fast=false");
            let rejected = codex_runs(&fixture, fixture.build("dist"), "fast=maybe");
            for ((command, control), (_, failed)) in controls.zip(rejected) {
                assert!(control.success, "{command}: {}", control.stderr);
                let held = held_effort_line(&control.stderr);
                assert_eq!(failed.code, Some(1), "{command}: {}", failed.stderr);
                assert_fast_error(command, &failed.stderr);
                assert_eq!(
                    lines_with(&failed.stderr, "WLC017"),
                    [held],
                    "{command}: {}",
                    failed.stderr
                );
                assert!(failed.stdout.is_empty(), "{command}: {}", failed.stdout);
            }
        }
    }

    #[test]
    fn an_invalid_boolean_keeps_effort_from_a_known_selector() {
        let fixture = root_variant_fixture("known-effort-selector");
        fixture.write(
            "plugins/b/plugin.yaml",
            format!("{PLUGIN}{FAST_PARAM}  effort: {{type: bool, default: true}}\n"),
        );
        fixture.source(
            "plugins/b/agents/reviewer.md",
            "Reviews files.",
            "targets:\n  codex:\n    model_reasoning_effort: low\n    when:\n      effort: {model_reasoning_effort: ultra}\n",
            "REVIEW-BODY",
        );
        for (command, failed) in codex_runs(&fixture, fixture.build("dist"), "fast=maybe") {
            assert_fast_failure(command, &failed);
            let held = effort_line(
                &failed.stderr,
                "when.effort.model_reasoning_effort",
                "plugins/b/agents/reviewer.md",
            );
            assert!(held.contains("[b]"), "{command}: {}", failed.stderr);
        }
        for (command, control) in codex_runs(&fixture, fixture.build("dist"), "effort=false") {
            assert!(control.success, "{command}: {}", control.stderr);
            assert!(
                !control.stderr.contains("WLC017"),
                "{command}: {}",
                control.stderr
            );
        }
    }

    #[test]
    fn an_unresolved_selector_blocks_only_fields_it_can_replace() {
        let fixture = root_variant_fixture("unresolved-effort-selector");
        fixture.write("plugins/b/plugin.yaml", format!("{PLUGIN}{FAST_PARAM}"));
        for (branch, warns) in [
            ("model_reasoning_effort: low", false),
            ("model: gpt-6.2-sol", true),
        ] {
            fixture.source(
                "plugins/b/agents/reviewer.md",
                "Reviews files.",
                &format!("targets:\n  codex:\n    model_reasoning_effort: ultra\n    when:\n      fast: {{{branch}}}\n"),
                "REVIEW-BODY",
            );
            for (command, failed) in codex_runs(&fixture, fixture.build("dist"), "fast=maybe") {
                assert_fast_failure(command, &failed);
                if warns {
                    held_effort_line(&failed.stderr);
                } else {
                    assert!(
                        !failed.stderr.contains("WLC017"),
                        "{command}: {}",
                        failed.stderr
                    );
                }
            }
        }
        for (command, control) in codex_runs(&fixture, fixture.build("dist"), "fast=false") {
            assert!(control.success, "{command}: {}", control.stderr);
            held_effort_line(&control.stderr);
        }
    }

    #[test]
    fn an_invalid_boolean_keeps_shape_errors_and_the_later_clean_host() {
        let fixture = Fixture::new("param-and-shape", COLLECTION);
        let bad_agent = "plugins/bad/agents/reviewer.md";
        let clean_agent = "plugins/clean/agents/reviewer.md";
        fixture.write(
            "plugins/bad/plugin.yaml",
            format!("{PLUGIN}targets: {{supported: [codex]}}\n{FAST_PARAM}  inactive: {{type: bool, default: false}}\n"),
        );
        fixture.write(
            "plugins/clean/plugin.yaml",
            format!("{PLUGIN}targets: {{supported: [claude-code]}}\n"),
        );
        fixture.source(bad_agent, "Reviews files.", "", "BEFORE");
        let skill = "plugins/bad/skills/review.md";
        fixture.source(skill, "Reviews files.", "", "Review.");
        fixture.mapped_build("dist").assert().success();
        assert!(run(fixture.codex_zip()).success);
        let agent_path = "dist/codex/plugins/bad/roles/reviewer.md";
        let map_path = "dist/.weaft/codex.sourcemap.json";
        let agent_before = fixture.bytes(agent_path);
        assert_eq!(agent_before, b"BEFORE\n");
        let map_before = fixture.bytes(map_path);
        let zip_before = fixture.bytes("out/codex.zip");
        for (block, leaf) in [
            ("model: [gpt-6.2-sol]", "model"),
            (
                "when: {inactive: {model: [gpt-6.2-sol]}}",
                "when.inactive.model",
            ),
            ("when: {ghost: {model: gpt-6.2-sol}}", "when.ghost"),
            ("when: {inactive: []}", "when.inactive"),
        ] {
            let clean_body = format!("Clean body for {leaf}.");
            fixture.source(clean_agent, "Reviews files.", "", &clean_body);
            fixture.source(
                bad_agent,
                "Reviews files.",
                &format!("targets:\n  codex:\n    {block}\n"),
                "FAILED-AFTER {{ missing }}",
            );
            for (command, failed) in
                codex_runs(&fixture, fixture.mapped_build("dist"), "fast=maybe")
            {
                assert_fast_failure(command, &failed);
                assert!(
                    shape_line(&failed.stderr, leaf, "codex").contains("[bad]"),
                    "{command}: {}",
                    failed.stderr
                );
            }
            assert_eq!(fixture.bytes(agent_path), agent_before);
            assert_eq!(fixture.bytes(map_path), map_before);
            assert_eq!(fixture.bytes("out/codex.zip"), zip_before);
            assert!(
                fixture
                    .read(&format!("dist/claude-code/{clean_agent}"))
                    .contains(&clean_body)
            );
        }
    }

    #[test]
    fn directory_io_failure_keeps_rejected_effort() {
        let flat = Fixture::new("output-file-flat", "targets: {supported: [codex]}\n");
        flat.agent("reviewer", HELD_EFFORT);
        let collection = root_variant_fixture("output-file-collection");
        for (fixture, error, source) in [
            (&flat, "creating blocked", AGENT),
            (
                &collection,
                "inspecting output destination blocked: expected a directory",
                "plugins/b/agents/reviewer.md",
            ),
        ] {
            fixture.write("blocked", "Prior file.");
            let failed = run(fixture.build("blocked"));
            assert_eq!(failed.code, Some(1), "{}", failed.stderr);
            assert!(failed.stderr.contains(error), "{}", failed.stderr);
            effort_line(&failed.stderr, "model_reasoning_effort", source);
            assert_eq!(fixture.read("blocked"), "Prior file.");
        }
    }

    #[cfg(unix)]
    #[test]
    fn zip_keeps_shape_and_portable_member_errors() {
        let fixture = Fixture::new(
            "zip-shape-inventory",
            "targets: {supported: [claude-code]}\n",
        );
        fixture.source(SKILL, "Reviews files.", "", "Review.");
        let zip = || {
            let mut zip = fixture.build("out");
            zip.args(["--target", "claude-code", "--zip"]);
            run(zip)
        };
        assert!(zip().success);
        let archive = "out/claude-code.zip";
        let before = fixture.bytes(archive);
        fixture.write("assets/CON.bin", "Not portable.");
        let control = zip();
        assert_eq!(control.code, Some(1), "{}", control.stderr);
        assert!(
            control
                .stderr
                .contains("invalid archive path component \"CON.bin\""),
            "{}",
            control.stderr
        );

        fixture.agent(
            "reviewer",
            "targets:\n  claude-code:\n    when: {ghost: {tools: [Read]}}\n",
        );
        let failed = zip();
        assert_eq!(failed.code, Some(1), "{}", failed.stderr);
        shape_line(&failed.stderr, "when.ghost", "claude-code");
        assert!(
            failed.stderr.contains(control.stderr.trim()),
            "{}",
            failed.stderr
        );
        assert_eq!(fixture.bytes(archive), before);
    }

    #[test]
    fn flat_invalid_params_keep_effort_without_publishing() {
        let fixture = Fixture::new(
            "flat-param-effort",
            &format!("targets: {{supported: [codex]}}\n{FAST_PARAM}"),
        );
        fixture.agent("reviewer", HELD_EFFORT);
        for (command, control) in codex_runs(&fixture, fixture.mapped_build("dist"), "fast=false") {
            assert!(control.success, "{command}: {}", control.stderr);
            effort_line(&control.stderr, "model_reasoning_effort", AGENT);
        }
        let paths = [
            format!("dist/{CODEX_AGENT}"),
            "dist/.weaft/codex.sourcemap.json".into(),
            "out/codex.zip".into(),
        ];
        let before = paths.each_ref().map(|path| fixture.bytes(path));
        fixture.source(
            AGENT,
            "Reviews files.",
            HELD_EFFORT,
            "CHANGED {{ missing }}",
        );
        fixture.write(
            "weaft.yaml",
            format!("name: fixture\nversion: 0.1.0\ntargets: {{supported: [codex, codex]}}\n{FAST_PARAM}"),
        );
        for (command, failed) in codex_runs(&fixture, fixture.mapped_build("dist"), "fast=maybe") {
            assert_fast_failure(command, &failed);
            effort_line(&failed.stderr, "model_reasoning_effort", AGENT);
        }
        fs::remove_file(fixture.0.join(AGENT)).unwrap();
        for (command, failed) in codex_runs(&fixture, fixture.mapped_build("dist"), "fast=maybe") {
            assert_fast_failure(command, &failed);
            assert_eq!(
                failed
                    .stderr
                    .lines()
                    .filter(|line| !line.is_empty())
                    .count(),
                2,
                "{command}: {}",
                failed.stderr
            );
        }
        assert_eq!(paths.each_ref().map(|path| fixture.bytes(path)), before);
    }

    #[test]
    fn a_plugin_redeclaring_a_root_parameter_selects_its_own_default() {
        let fixture = Fixture::new(
            "plugin-redeclared",
            &format!("{COLLECTION}parameters:\n  fast: {{type: bool, default: false}}\n"),
        );
        fixture.write(
            "plugins/demo/plugin.yaml",
            format!("{PLUGIN}parameters:\n  fast: {{type: bool, default: true}}\n"),
        );
        fixture.write("plugins/other/plugin.yaml", PLUGIN);
        let pinned = "targets:\n  codex:\n    when:\n      fast: {model: gpt-6.2-sol}\n";
        fixture.source(
            "plugins/demo/agents/reviewer.md",
            "Reviews files.",
            pinned,
            "Review.",
        );
        fixture.source("plugins/other/agents/helper.md", "Helps.", pinned, "Help.");
        for (plugin, name) in [("demo", "reviewer"), ("other", "helper")] {
            fixture.source(
                &format!("plugins/{plugin}/skills/review.md"),
                "Dispatches the role.",
                "",
                &format!("{{{{ dispatch('{name}') }}}}"),
            );
        }
        fixture.build("dist").assert().success();
        let redeclared = fixture.read("dist/codex/plugins/demo/skills/review/SKILL.md");
        assert!(redeclared.contains("roles/reviewer.md"), "{redeclared}");
        assert_eq!(
            redeclared.matches(r#""model": "gpt-6.2-sol""#).count(),
            2,
            "{redeclared}"
        );
        let inherited = fixture.read("dist/codex/plugins/other/skills/review/SKILL.md");
        assert!(inherited.contains("roles/helper.md"), "{inherited}");
        assert!(!inherited.contains(r#""model":"#), "{inherited}");
    }
}

mod model_passthrough {
    use super::*;

    /// Bytes emitted for a top-level subagent model before host model mapping existed.
    #[test]
    fn claude_cursor_and_opencode_pass_the_canonical_model_through() {
        let fixture = Fixture::new(
            "passthrough",
            "targets: {supported: [claude-code, cursor, opencode]}\n",
        );
        fixture.agent("reviewer", "model: opus\n");
        fixture.agent("vendor", "model: claude-opus-4-1\n");
        let build = run(fixture.build("dist"));
        assert!(build.success, "{}", build.stderr);
        assert!(!build.stderr.contains("WLC017"), "{}", build.stderr);
        for (name, model) in [("reviewer", "opus"), ("vendor", "claude-opus-4-1")] {
            let named = format!(
                "---\nname: {name}\ndescription: Reviews files.\nmodel: {model}\n---\n\nReview files.\n"
            );
            assert_eq!(
                fixture.read(&format!("dist/claude-code/agents/{name}.md")),
                named
            );
            assert_eq!(
                fixture.read(&format!("dist/cursor/agents/{name}.md")),
                named
            );
            assert_eq!(
                fixture.read(&format!("dist/opencode/.opencode/agent/{name}.md")),
                format!(
                    "---\ndescription: Reviews files.\nmode: subagent\nmodel: {model}\n---\n\nReview files.\n"
                )
            );
        }
    }
}

mod registry {
    use super::*;

    #[test]
    fn conditional_override_and_mapped_value_rules_are_registered_and_documented() {
        for (code, name, rule) in [
            ("WLC016", "conditional-override", &WLC016),
            ("WLC017", "model-value-unmapped", &WLC017),
        ] {
            let found = rules::by_code(code).unwrap_or_else(|| panic!("{code} is registered"));
            assert_eq!(found, rule);
            assert_eq!(found.name(), name);
            assert_eq!(found.category(), rules::Category::Capability);
            assert_eq!(found.owner(), rules::Owner::Weaft);
            assert!(found.is_live());
            let doc = Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../../docs/src/rules")
                .join(format!("{}.md", code.to_lowercase()));
            let text = fs::read_to_string(&doc)
                .unwrap_or_else(|error| panic!("reading {}: {error}", doc.display()));
            assert!(text.contains(name), "{code} doc lacks its name");
        }
        let conditional = fs::read_to_string(
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/src/rules/wlc016.md"),
        )
        .unwrap();
        assert!(
            conditional.contains("targets.<host>.when.<param>.<field>"),
            "wlc016.md must show the full authored path form"
        );
    }
}

/// Shared readers for emitted frontmatter types and per-path lint lines.
mod field_lint_support {
    use super::*;

    /// Emitted Markdown frontmatter parsed as YAML by the public loader, keyed by field.
    /// `name` and `description` are structural and stay out of the map.
    pub(super) fn typed_frontmatter(tag: &str, contents: &str) -> Json {
        let probe = Fixture::new(&format!("{tag}-typed"), "");
        probe.write("skills/probe/SKILL.md", contents);
        json(&probe.load().artifacts[0].frontmatter.fields)
    }

    /// Top-level frontmatter keys in emitted order.
    pub(super) fn header_keys(contents: &str) -> Vec<&str> {
        let header = contents
            .strip_prefix("---\n")
            .and_then(|rest| rest.split_once("\n---\n"))
            .unwrap_or_else(|| panic!("expected Markdown frontmatter:\n{contents}"))
            .0;
        header
            .lines()
            .filter(|line| !line.starts_with([' ', '-']))
            .filter_map(|line| line.split_once(':').map(|(key, _)| key))
            .collect()
    }

    fn is_finding(line: &str) -> bool {
        line.starts_with("warning[") || line.starts_with("error[")
    }

    /// Finding lines of one rule, without their help lines.
    pub(super) fn findings<'a>(stderr: &'a str, rule: &str) -> Vec<&'a str> {
        let tag = format!("[{rule} ");
        stderr
            .lines()
            .filter(|line| is_finding(line) && line.contains(&tag))
            .collect()
    }

    /// `line` names `path` itself, not a longer path that starts with it.
    pub(super) fn names_path(line: &str, path: &str) -> bool {
        line.match_indices(path).any(|(at, _)| {
            line[at + path.len()..]
                .chars()
                .next()
                .is_none_or(|next| !(next.is_alphanumeric() || matches!(next, '.' | '_' | '-')))
        })
    }

    /// Finding lines of any rule that name `path`.
    pub(super) fn naming<'a>(stderr: &'a str, path: &str) -> Vec<&'a str> {
        stderr
            .lines()
            .filter(|line| is_finding(line) && names_path(line, path))
            .collect()
    }

    /// The help printed under the first finding that names `path`.
    pub(super) fn help_for(stderr: &str, path: &str) -> String {
        let lines: Vec<&str> = stderr.lines().collect();
        let at = lines
            .iter()
            .position(|line| is_finding(line) && names_path(line, path))
            .unwrap_or_else(|| panic!("no finding names {path}: {stderr}"));
        lines[at + 1..]
            .iter()
            .take_while(|line| line.starts_with("  "))
            .map(|line| line.trim())
            .collect::<Vec<_>>()
            .join(" ")
    }

    /// The attribution suffix of a finding with an artifact, host and project source.
    pub(super) fn context(artifact: &str, host: &str, source: &str) -> String {
        let source = Path::new(source).components().collect::<PathBuf>();
        format!("({artifact} → {host}, {})", source.display())
    }

    /// Exactly one finding of any rule names `path`; it starts with `prefix` (for example
    /// `warning[WLC003 `) and, when given, carries the attribution `context`.
    pub(super) fn assert_one_finding(
        stderr: &str,
        prefix: &str,
        path: &str,
        context: Option<&str>,
    ) {
        let lines = naming(stderr, path);
        assert_eq!(lines.len(), 1, "{path}: {stderr}");
        assert!(
            lines[0].starts_with(prefix)
                && context.is_none_or(|context| lines[0].contains(context)),
            "{path}: expected {prefix}: {stderr}"
        );
    }

    /// A collection project with one plugin `demo`; `plugin_fields` extend its `plugin.yaml`.
    pub(super) fn plugin_fixture(tag: &str, targets: &str, plugin_fields: &str) -> Fixture {
        let fixture = Fixture::new(
            tag,
            &format!(
                "plugins_dir: plugins\ntargets: {{supported: [{targets}]}}\nmarketplace: {{name: fixture-market, owner: {{name: Fixture}}}}\n"
            ),
        );
        fixture.write(
            "plugins/demo/plugin.yaml",
            format!(
                "description: Demo.\nversion: 0.1.0\nauthor: {{name: Fixture}}\n{plugin_fields}"
            ),
        );
        fixture
    }

    /// Renames `relative` to a non-UTF-8 file name and adds a clean source at its lossy lookalike.
    /// Returns the quoted lossless display a finding must use instead of the lookalike.
    #[cfg(target_os = "linux")]
    pub(super) fn non_utf8_source(fixture: &Fixture, relative: &str) -> String {
        use std::ffi::OsStr;
        use std::os::unix::ffi::OsStrExt;

        let source = fixture.0.join(relative);
        let stem = source.file_stem().unwrap().to_str().unwrap().to_owned();
        let native = [stem.as_bytes(), b"\xfe.md"].concat();
        fs::rename(&source, source.with_file_name(OsStr::from_bytes(&native))).unwrap();
        let dir = Path::new(relative).parent().unwrap().to_str().unwrap();
        let lookalike = format!("{dir}/{stem}\u{fffd}.md");
        fixture.write(
            &lookalike,
            "---\nname: clean\ndescription: Reviews.\n---\nReview.\n",
        );
        format!("\"{dir}/{stem}\\xFE.md\"")
    }
}

mod claude_native_fields {
    use super::field_lint_support::{assert_one_finding, findings, header_keys, typed_frontmatter};
    use super::*;

    const MANIFEST: &str = "targets: {supported: [claude-code, codex, opencode]}\nparameters:\n  t3: {type: bool, default: false}\n";
    const CLAUDE_SKILL: &str = "claude-code/skills/review/SKILL.md";

    fn typed(fixture: &Fixture, tag: &str, relative: &str) -> Json {
        typed_frontmatter(tag, &fixture.read(relative))
    }

    fn build_base_and_t3(fixture: &Fixture) {
        fixture.build("base").assert().success();
        fixture
            .build("t3")
            .args(["--param", "t3=true"])
            .assert()
            .success();
    }

    #[test]
    fn claude_skill_fields_emit_hyphenated_with_their_authored_types() {
        let fixture = Fixture::new("claude-skill-rows", MANIFEST);
        fixture.source(
            SKILL,
            "Reviews.",
            "targets:\n  claude-code:\n    argument_hint: \"[path]\"\n    disable_model_invocation: true\n    user_invocable: false\n",
            "Review.",
        );
        fixture.build("dist").assert().success();
        let raw = fixture.read(&format!("dist/{CLAUDE_SKILL}"));
        assert_eq!(
            header_keys(&raw),
            [
                "name",
                "description",
                "argument-hint",
                "disable-model-invocation",
                "user-invocable"
            ],
            "{raw}"
        );
        let skill = typed(
            &fixture,
            "claude-skill-rows",
            &format!("dist/{CLAUDE_SKILL}"),
        );
        assert_eq!(skill["argument-hint"], json!("[path]"), "{skill}");
        assert_eq!(skill["disable-model-invocation"], json!(true), "{skill}");
        assert_eq!(skill["user-invocable"], json!(false), "{skill}");
    }

    #[test]
    fn a_conditional_claude_skill_hint_emits_only_when_its_param_is_true() {
        let fixture = Fixture::new("claude-skill-when", MANIFEST);
        fixture.source(
            SKILL,
            "Reviews.",
            "targets:\n  claude-code:\n    when:\n      t3: {argument_hint: \"[t3 path]\", user_invocable: false}\n",
            "Review.",
        );
        build_base_and_t3(&fixture);
        let base = typed(
            &fixture,
            "claude-skill-when",
            &format!("base/{CLAUDE_SKILL}"),
        );
        for key in ["argument-hint", "user-invocable", "argument_hint", "when"] {
            assert!(base.get(key).is_none(), "{key}: {base}");
        }
        let t3 = typed(&fixture, "claude-skill-when", &format!("t3/{CLAUDE_SKILL}"));
        assert_eq!(t3["argument-hint"], json!("[t3 path]"), "{t3}");
        assert_eq!(t3["user-invocable"], json!(false), "{t3}");
    }

    #[test]
    fn claude_subagent_fields_follow_the_existing_rows_with_native_casing_and_types() {
        let fixture = Fixture::new("claude-agent-rows", MANIFEST);
        fixture.agent(
            "reviewer",
            "tools: [Read]\nmodel: sonnet\nreadonly: true\nis_background: true\ntargets:\n  claude-code:\n    max_turns: 8\n    color: yellow\n    omit_claude_md: false\n    memory: project\n    isolation: worktree\n    when:\n      t3: {max_turns: 20, omit_claude_md: true}\n",
        );
        build_base_and_t3(&fixture);
        let raw = fixture.read(&format!("base/{CLAUDE_AGENT}"));
        assert_eq!(
            header_keys(&raw),
            [
                "name",
                "description",
                "tools",
                "model",
                "disallowedTools",
                "background",
                "maxTurns",
                "color",
                "omitClaudeMd",
                "memory",
                "isolation"
            ],
            "{raw}"
        );
        let base = typed(
            &fixture,
            "claude-agent-rows",
            &format!("base/{CLAUDE_AGENT}"),
        );
        for (key, value) in [
            ("maxTurns", json!(8)),
            ("color", json!("yellow")),
            ("omitClaudeMd", json!(false)),
            ("memory", json!("project")),
            ("isolation", json!("worktree")),
        ] {
            assert_eq!(base[key], value, "{key}: {base}");
        }
        let t3 = typed(&fixture, "claude-agent-rows", &format!("t3/{CLAUDE_AGENT}"));
        assert_eq!(t3["maxTurns"], json!(20), "{t3}");
        assert_eq!(t3["omitClaudeMd"], json!(true), "{t3}");
    }

    #[test]
    fn claude_effort_prefers_the_override_keeps_the_canonical_value_and_has_no_default() {
        let fixture = Fixture::new("claude-effort", MANIFEST);
        fixture.agent(
            "both",
            "effort: high\ntargets:\n  claude-code: {effort: low}\n",
        );
        fixture.agent("canonical", "effort: high\n");
        fixture.agent("neither", "");
        fixture.agent(
            "switch",
            "effort: medium\ntargets:\n  claude-code:\n    when:\n      t3: {effort: max}\n",
        );
        build_base_and_t3(&fixture);
        for (out, name, expected) in [
            ("base", "both", Some("low")),
            ("base", "canonical", Some("high")),
            ("base", "neither", None),
            ("base", "switch", Some("medium")),
            ("t3", "switch", Some("max")),
        ] {
            let agent = fixture.read(&format!("{out}/claude-code/agents/{name}.md"));
            assert_eq!(field(&agent, "effort"), expected, "{out} {name}: {agent}");
        }
    }

    #[test]
    fn claude_only_keys_in_codex_and_opencode_blocks_are_not_emitted_and_are_reported() {
        let fixture = Fixture::new("claude-keys-elsewhere", MANIFEST);
        fixture.source(
            SKILL,
            "Reviews.",
            "targets:\n  claude-code: {argument_hint: \"[path]\"}\n  codex: {argument_hint: \"[path]\", user_invocable: false}\n  opencode: {argument_hint: \"[path]\"}\n",
            "Review.",
        );
        fixture.agent(
            "reviewer",
            "targets:\n  claude-code: {max_turns: 8}\n  codex: {max_turns: 8, color: red}\n  opencode:\n    when:\n      t3: {max_turns: 8}\n",
        );
        build_base_and_t3(&fixture);
        let claude = typed(
            &fixture,
            "claude-keys-elsewhere",
            &format!("base/{CLAUDE_SKILL}"),
        );
        assert_eq!(claude["argument-hint"], json!("[path]"), "{claude}");
        let agent = typed(
            &fixture,
            "claude-keys-elsewhere",
            &format!("base/{CLAUDE_AGENT}"),
        );
        assert_eq!(agent["maxTurns"], json!(8), "{agent}");
        for out in ["base", "t3"] {
            for relative in [
                "codex/.agents/skills/review/SKILL.md",
                "opencode/.opencode/skills/review/SKILL.md",
                "codex/.codex/agents/reviewer.toml",
                "opencode/.opencode/agent/reviewer.md",
            ] {
                let emitted = fixture.read(&format!("{out}/{relative}"));
                for absent in ["argument", "invocable", "turns", "Turns", "color"] {
                    assert!(!emitted.contains(absent), "{out}/{relative}: {emitted}");
                }
            }
        }
        assert_claude_keys_reported_elsewhere(&run(fixture.cmd("lint")).stderr);
    }

    /// Each Claude-only key under a Codex or `OpenCode` block is one WLC003; Claude reads its own.
    fn assert_claude_keys_reported_elsewhere(stderr: &str) {
        for path in [
            "targets.codex.argument_hint",
            "targets.codex.user_invocable",
            "targets.opencode.argument_hint",
            "targets.codex.max_turns",
            "targets.codex.color",
            "targets.opencode.when.t3.max_turns",
        ] {
            assert_one_finding(stderr, "warning[WLC003 ", path, None);
        }
        assert!(
            findings(stderr, "WLC003")
                .iter()
                .chain(&findings(stderr, "WLC005"))
                .all(|line| !line.contains("targets.claude-code.")),
            "{stderr}"
        );
    }

    #[test]
    fn native_cased_and_unmapped_claude_keys_are_not_emitted() {
        let fixture = Fixture::new("claude-native-keys", MANIFEST);
        fixture.source(
            SKILL,
            "Reviews.",
            "targets:\n  claude-code: {argument-hint: \"[x]\", user-invocable: false}\n",
            "Review.",
        );
        fixture.agent(
            "reviewer",
            "targets:\n  claude-code: {maxTurns: 8, omitClaudeMd: true, t3_tools: [Read]}\n",
        );
        fixture.build("dist").assert().success();
        let skill = fixture.read(&format!("dist/{CLAUDE_SKILL}"));
        assert_eq!(header_keys(&skill), ["name", "description"], "{skill}");
        let agent = fixture.read(&format!("dist/{CLAUDE_AGENT}"));
        assert_eq!(header_keys(&agent), ["name", "description"], "{agent}");
    }

    #[test]
    fn existing_claude_passthrough_rows_keep_their_output() {
        let fixture = Fixture::new("claude-passthrough", MANIFEST);
        fixture.source(
            SKILL,
            "Reviews.",
            "targets:\n  claude-code: {allowed_tools: [Read, Grep], model: sonnet}\n",
            "Review.",
        );
        fixture.agent(
            "reviewer",
            "tools: [Read]\nmodel: sonnet\nreadonly: true\nis_background: true\n",
        );
        fixture.build("dist").assert().success();
        let raw_skill = fixture.read(&format!("dist/{CLAUDE_SKILL}"));
        assert_eq!(
            header_keys(&raw_skill),
            ["name", "description", "allowed-tools", "model"],
            "{raw_skill}"
        );
        let skill = typed_frontmatter("claude-passthrough-skill", &raw_skill);
        assert_eq!(skill["allowed-tools"], json!(["Read", "Grep"]), "{skill}");
        assert_eq!(skill["model"], json!("sonnet"), "{skill}");
        let raw_agent = fixture.read(&format!("dist/{CLAUDE_AGENT}"));
        assert_eq!(
            header_keys(&raw_agent),
            [
                "name",
                "description",
                "tools",
                "model",
                "disallowedTools",
                "background"
            ],
            "{raw_agent}"
        );
        let agent = typed_frontmatter("claude-passthrough-agent", &raw_agent);
        assert_eq!(agent["tools"], json!(["Read"]), "{agent}");
        assert_eq!(agent["model"], json!("sonnet"), "{agent}");
        assert_eq!(
            agent["disallowedTools"],
            json!(["Write", "Edit", "NotebookEdit"]),
            "{agent}"
        );
        assert_eq!(agent["background"], json!(true), "{agent}");
    }
}

mod unread_overrides {
    use super::field_lint_support::{
        assert_one_finding, context, findings, help_for, naming, plugin_fixture,
    };
    use super::*;

    const MANIFEST: &str = "targets: {supported: [claude-code, codex]}\nparameters:\n  fast: {type: bool, default: false}\n  live: {type: bool, default: true}\n";

    fn reviewer_context(host: &str) -> String {
        context("reviewer", host, AGENT)
    }

    #[test]
    fn unread_keys_are_reported_at_direct_active_and_inactive_positions() {
        let fixture = Fixture::new("unread-positions", MANIFEST);
        fixture.agent(
            "reviewer",
            "targets:\n  claude-code:\n    t3_tools: [Read]\n    when:\n      fast: {colr: red}\n      live: {t3_tools: [Grep]}\n  codex:\n    max_turns: 3\n    when:\n      fast: {memory: project}\n      live: {color: blue}\n",
        );
        let lint = run(fixture.cmd("lint"));
        assert!(lint.success, "{}", lint.stderr);
        for (rule, path, host) in [
            ("WLC005", "targets.claude-code.t3_tools", "claude-code"),
            (
                "WLC005",
                "targets.claude-code.when.fast.colr",
                "claude-code",
            ),
            (
                "WLC005",
                "targets.claude-code.when.live.t3_tools",
                "claude-code",
            ),
            ("WLC003", "targets.codex.max_turns", "codex"),
            ("WLC003", "targets.codex.when.fast.memory", "codex"),
            ("WLC003", "targets.codex.when.live.color", "codex"),
        ] {
            assert_one_finding(
                &lint.stderr,
                &format!("warning[{rule} "),
                path,
                Some(&reviewer_context(host)),
            );
        }
        for reserved in [
            "targets.claude-code.when",
            "targets.claude-code.when.fast",
            "targets.codex.when",
            "targets.codex.when.live",
        ] {
            assert!(
                naming(&lint.stderr, reserved).is_empty(),
                "{reserved}: {}",
                lint.stderr
            );
        }
    }

    #[test]
    fn invalid_typed_value_keeps_independent_unread_override_findings() {
        let fixture = Fixture::new("unread-invalid-value", MANIFEST);
        let context = reviewer_context("claude-code");
        let invalid_path = "targets.claude-code.when.fast.omit_claude_md";
        let mut advisories = Vec::new();
        for (value, exit) in [("false", 0), (r#""false""#, 1)] {
            fixture.agent(
                "reviewer",
                &format!(
                    "targets:\n  claude-code:\n    maxTurns: 8\n    main_agent: false\n    when:\n      fast: {{omit_claude_md: {value}, typo: null}}\n"
                ),
            );
            let lint = run(fixture.cmd("lint"));
            assert_eq!(lint.code, Some(exit), "{}", lint.stderr);
            if exit == 1 {
                assert_one_finding(&lint.stderr, "error[WLC016 ", invalid_path, Some(&context));
            } else {
                assert!(
                    naming(&lint.stderr, invalid_path).is_empty(),
                    "{}",
                    lint.stderr
                );
            }
            for (prefix, path) in [
                ("warning[WLC005 ", "targets.claude-code.maxTurns"),
                ("warning[WLC003 ", "targets.claude-code.main_agent"),
                ("warning[WLC005 ", "targets.claude-code.when.fast.typo"),
            ] {
                assert_one_finding(&lint.stderr, prefix, path, Some(&context));
            }
            advisories.push(
                ["WLC003", "WLC005"]
                    .into_iter()
                    .flat_map(|rule| findings(&lint.stderr, rule))
                    .filter(|line| line.contains("targets.claude-code."))
                    .map(str::to_owned)
                    .collect::<Vec<_>>(),
            );
        }
        assert_eq!(advisories[0], advisories[1]);
    }

    #[test]
    fn malformed_when_keeps_direct_unread_siblings() {
        let fixture = Fixture::new("unread-invalid-structure", MANIFEST);
        fixture.agent(
            "reviewer",
            "targets:\n  claude-code: {typo: false, when: null}\n",
        );
        let lint = run(fixture.cmd("lint"));
        assert_eq!(lint.code, Some(1), "{}", lint.stderr);
        assert_one_finding(
            &lint.stderr,
            "error[WLC016 ",
            "targets.claude-code.when",
            Some(&reviewer_context("claude-code")),
        );
        assert_one_finding(
            &lint.stderr,
            "warning[WLC005 ",
            "targets.claude-code.typo",
            Some(&reviewer_context("claude-code")),
        );
    }

    const MALFORMED_SIBLINGS: &str = "  claude-code:
    maxTurns: 8
    main_agent: false
    1: false
    when:
      fast: {omit_claude_md: 'false', inactive_typo: null}
      live: {true: false, numeric_typo: no}
      nested: {when: {}, nested_typo: no}
      bad: false
      text: {text_typo: no}
      missing: {missing_typo: no}
      true: {selector_typo: no}
  codex: false
";

    #[test]
    fn rejected_branches_keep_independent_direct_and_inactive_unread_leaves() {
        let fixture = Fixture::new(
            "unread-sibling-branches",
            &format!(
                "{}  nested: {{type: bool, default: false}}\n  bad: {{type: bool, default: false}}\n  text: {{type: string, default: value}}\n",
                MANIFEST.replace("claude-code, codex", "claude-code, codex, cursor")
            ),
        );
        for (host, exit) in [("claude-code", 1), ("codex", 1), ("cursor", 0)] {
            fixture.agent(
                "reviewer",
                &format!("targets:\n  supported: [{host}]\n{MALFORMED_SIBLINGS}"),
            );
            let lint = run(fixture.cmd("lint"));
            assert_eq!(lint.code, Some(exit), "{}", lint.stderr);
            for (rule, path) in [
                ("WLC005", "targets.claude-code.maxTurns"),
                ("WLC003", "targets.claude-code.main_agent"),
                ("WLC005", "targets.claude-code.when.fast.inactive_typo"),
            ] {
                assert_one_finding(
                    &lint.stderr,
                    &format!("warning[{rule} "),
                    path,
                    Some(&reviewer_context("claude-code")),
                );
            }
            assert!(help_for(&lint.stderr, "targets.claude-code.maxTurns").contains("max_turns"));
            for key in [
                "numeric_typo",
                "nested_typo",
                "text_typo",
                "missing_typo",
                "selector_typo",
            ] {
                assert!(!lint.stderr.contains(key), "{}", lint.stderr);
            }
            let errors = findings(&lint.stderr, "WLC016");
            assert_eq!(
                errors.len(),
                match host {
                    "claude-code" => 8,
                    "codex" => 1,
                    _ => 0,
                },
                "{errors:?}"
            );
            assert!(
                errors
                    .iter()
                    .all(|line| line.contains(&reviewer_context(host))),
                "{errors:?}"
            );
        }
    }

    #[test]
    fn kinds_without_known_fields_report_authored_overrides() {
        let fixture = Fixture::new(
            "unread-fieldless-kinds",
            "targets: {supported: [antigravity, claude-code]}\nparameters:\n  fast: {type: bool, default: false}\n",
        );
        let sources = [
            ("antigravity", "guidance", "instructions/guidance.md"),
            ("claude-code", "action", "commands/action.md"),
        ];
        for (host, _, source) in sources {
            fixture.source(
                source,
                "Fixture.",
                &format!(
                    "top_typo: true\ntargets:\n  supported: [{host}]\n  {host}:\n    direct_typo: false\n    when:\n      fast: {{inactive_typo: null}}\n"
                ),
                "Fixture.",
            );
        }
        let lint = run(fixture.cmd("lint"));
        assert!(lint.success, "{}", lint.stderr);
        assert!(
            findings(&lint.stderr, "WLC001")
                .iter()
                .any(|line| line.contains("action") && line.contains("claude-code")),
            "{}",
            lint.stderr
        );
        assert!(
            naming(&lint.stderr, "top_typo").is_empty(),
            "{}",
            lint.stderr
        );
        assert_eq!(findings(&lint.stderr, "WLC005").len(), 4, "{}", lint.stderr);
        for (host, name, source) in sources {
            let attribution = context(name, host, source);
            for leaf in ["direct_typo", "when.fast.inactive_typo"] {
                assert_one_finding(
                    &lint.stderr,
                    "warning[WLC005 ",
                    &format!("targets.{host}.{leaf}"),
                    Some(&attribution),
                );
            }
        }
    }

    #[test]
    fn false_null_and_empty_override_values_are_reported() {
        let fixture = Fixture::new("unread-inert", MANIFEST);
        fixture.agent(
            "reviewer",
            "targets:\n  codex:\n    omit_claude_md: false\n    memory: null\n    color: \"\"\n    when:\n      fast: {memory: null, isolation: []}\n  claude-code: {t3_tools: []}\n",
        );
        fixture.source(
            SKILL,
            "Reviews.",
            "targets:\n  codex: {user_invocable: false}\n",
            "Review.",
        );
        let lint = run(fixture.cmd("lint"));
        assert!(lint.success, "{}", lint.stderr);
        for (rule, path, host) in [
            ("WLC003", "targets.codex.omit_claude_md", "codex"),
            ("WLC003", "targets.codex.memory", "codex"),
            ("WLC003", "targets.codex.color", "codex"),
            ("WLC003", "targets.codex.when.fast.memory", "codex"),
            ("WLC003", "targets.codex.when.fast.isolation", "codex"),
            ("WLC005", "targets.claude-code.t3_tools", "claude-code"),
        ] {
            assert_one_finding(
                &lint.stderr,
                &format!("warning[{rule} "),
                path,
                Some(&reviewer_context(host)),
            );
        }
        assert_one_finding(
            &lint.stderr,
            "warning[WLC003 ",
            "targets.codex.user_invocable",
            Some(&context("review", "codex", SKILL)),
        );
    }

    #[test]
    fn read_and_intentionally_omitted_override_keys_stay_silent() {
        let fixture = Fixture::new("unread-silent", MANIFEST);
        fixture.agent(
            "reviewer",
            "targets:\n  claude-code:\n    max_turns: 8\n    tools: [Read]\n    when:\n      fast: {color: red, effort: low}\n  codex:\n    model: gpt-6.2-sol\n    is_background: true\n    when:\n      live: {model_reasoning_effort: low}\n",
        );
        let lint = run(fixture.cmd("lint"));
        assert!(lint.success, "{}", lint.stderr);
        for rule in ["WLC003", "WLC005"] {
            assert!(
                findings(&lint.stderr, rule)
                    .iter()
                    .all(|line| !line.contains("targets.")),
                "{rule}: {}",
                lint.stderr
            );
        }
    }

    #[test]
    fn a_block_for_a_host_outside_the_project_is_checked_against_that_host() {
        let fixture = Fixture::new(
            "unread-unselected",
            "targets: {supported: [claude-code]}\nparameters:\n  fast: {type: bool, default: false}\n",
        );
        fixture.agent(
            "reviewer",
            "targets:\n  codex:\n    max_turns: 3\n    t3_tools: [Read]\n    model: gpt-6.2-sol\n    when:\n      fast: {color: red}\n",
        );
        let lint = run(fixture.cmd("lint"));
        assert!(lint.success, "{}", lint.stderr);
        for (rule, path) in [
            ("WLC003", "targets.codex.max_turns"),
            ("WLC005", "targets.codex.t3_tools"),
            ("WLC003", "targets.codex.when.fast.color"),
        ] {
            assert_one_finding(
                &lint.stderr,
                &format!("warning[{rule} "),
                path,
                Some(&reviewer_context("codex")),
            );
        }
        assert!(
            naming(&lint.stderr, "targets.codex.model").is_empty(),
            "{}",
            lint.stderr
        );
    }

    #[test]
    fn a_dropped_placement_reads_no_override_key() {
        let fixture = Fixture::new("unread-drop", "targets: {supported: [agents-md, codex]}\n");
        fixture.agent(
            "reviewer",
            "targets:\n  agents-md: {model: gpt-6.2-sol, description: Other., t3_tools: [Read]}\n  codex: {model: gpt-6.2-sol, description: Other.}\n",
        );
        let lint = run(fixture.cmd("lint"));
        assert!(lint.success, "{}", lint.stderr);
        for (rule, path) in [
            ("WLC003", "targets.agents-md.model"),
            ("WLC003", "targets.agents-md.description"),
            ("WLC005", "targets.agents-md.t3_tools"),
        ] {
            assert_one_finding(
                &lint.stderr,
                &format!("warning[{rule} "),
                path,
                Some(&reviewer_context("agents-md")),
            );
        }
        for read in ["targets.codex.model", "targets.codex.description"] {
            assert!(
                naming(&lint.stderr, read).is_empty(),
                "{read}: {}",
                lint.stderr
            );
        }
        assert!(
            findings(&lint.stderr, "WLC001")
                .iter()
                .any(|line| line.contains("reviewer") && line.contains("agents-md")),
            "{}",
            lint.stderr
        );
    }

    #[test]
    fn native_cased_claude_keys_are_unknown_with_migration_help() {
        let fixture = Fixture::new("unread-native", MANIFEST);
        fixture.agent(
            "reviewer",
            "targets:\n  claude-code:\n    maxTurns: 8\n    omitClaudeMd: true\n    when:\n      fast: {colr: red}\n",
        );
        fixture.source(
            SKILL,
            "Reviews.",
            "targets:\n  claude-code: {argument-hint: \"[x]\", user-invocable: false}\n",
            "Review.",
        );
        let lint = run(fixture.cmd("lint"));
        assert!(lint.success, "{}", lint.stderr);
        for (artifact, source, key, canonical) in [
            ("reviewer", AGENT, "maxTurns", "max_turns"),
            ("reviewer", AGENT, "omitClaudeMd", "omit_claude_md"),
            ("review", SKILL, "argument-hint", "argument_hint"),
            ("review", SKILL, "user-invocable", "user_invocable"),
        ] {
            let path = format!("targets.claude-code.{key}");
            assert_one_finding(
                &lint.stderr,
                "warning[WLC005 ",
                &path,
                Some(&context(artifact, "claude-code", source)),
            );
            let migration = format!("`claude-code` reads `{canonical}` and emits it as `{key}`");
            let help = help_for(&lint.stderr, &path);
            assert!(help.contains(&migration), "{path}: {help}");
        }
        let typo = help_for(&lint.stderr, "targets.claude-code.when.fast.colr");
        assert!(typo.contains("`color`"), "{typo}");
    }

    #[test]
    fn top_level_allowed_tools_keeps_its_prior_finding() {
        let fixture = Fixture::new(
            "unread-top-level-allowed",
            "targets: {supported: [claude-code]}\n",
        );
        fixture.source(SKILL, "Reviews.", "allowed_tools: [Read]\n", "Review.");
        let lint = run(fixture.cmd("lint"));
        assert!(lint.success, "{}", lint.stderr);
        let lines = findings(&lint.stderr, "WLC003");
        assert_eq!(lines.len(), 1, "{}", lint.stderr);
        assert!(
            lines[0].starts_with(
                "warning[WLC003 field-not-represented]: weaft does not emit the authored \
                 `allowed_tools` field for `claude-code` (review"
            ),
            "{}",
            lint.stderr
        );
        assert!(
            findings(&lint.stderr, "WLC005").is_empty(),
            "{}",
            lint.stderr
        );
    }

    #[test]
    fn top_level_claude_only_keys_stay_unknown_fields() {
        let fixture = Fixture::new(
            "unread-top-level-unknown",
            "targets: {supported: [claude-code]}\n",
        );
        fixture.source(
            SKILL,
            "Reviews.",
            "argument_hint: \"[x]\"\nuser_invocable: false\n",
            "Review.",
        );
        fixture.agent("reviewer", "max_turns: 3\nomit_claude_md: false\n");
        let lint = run(fixture.cmd("lint"));
        assert!(lint.success, "{}", lint.stderr);
        let unknown = findings(&lint.stderr, "WLC005");
        for key in [
            "argument_hint",
            "user_invocable",
            "max_turns",
            "omit_claude_md",
        ] {
            let field = format!("unknown field `{key}`");
            assert_eq!(
                unknown.iter().filter(|line| line.contains(&field)).count(),
                1,
                "{key}: {}",
                lint.stderr
            );
            assert!(
                findings(&lint.stderr, "WLC003")
                    .iter()
                    .all(|line| !line.contains(&format!("`{key}`"))),
                "{key}: {}",
                lint.stderr
            );
        }
    }

    #[test]
    fn a_top_level_effort_is_known_and_unrepresented_off_claude() {
        let fixture = Fixture::new(
            "unread-top-level-effort",
            "targets: {supported: [claude-code, codex]}\n",
        );
        fixture.agent("reviewer", "effort: high\n");
        let lint = run(fixture.cmd("lint"));
        assert!(lint.success, "{}", lint.stderr);
        let effort: Vec<&str> = findings(&lint.stderr, "WLC003")
            .into_iter()
            .filter(|line| line.contains("`effort`"))
            .collect();
        assert_eq!(effort.len(), 1, "{}", lint.stderr);
        assert!(effort[0].contains("`codex`"), "{}", lint.stderr);
        assert!(
            !lint.stderr.contains("unknown field `effort`"),
            "{}",
            lint.stderr
        );
    }

    #[test]
    fn rule_levels_and_allowances_apply_to_each_override_rule_separately() {
        let known = "targets.codex.max_turns";
        let unknown = "targets.claude-code.t3_tools";
        for (tag, lint_config, success, kept, gone) in [
            (
                "levels-known-error",
                "lint: {rules: {WLC003: error, WLC005: off}}\n",
                false,
                ("error[WLC003 ", known),
                unknown,
            ),
            (
                "levels-unknown-error",
                "lint: {rules: {WLC003: off, WLC005: error}}\n",
                false,
                ("error[WLC005 ", unknown),
                known,
            ),
            (
                "allow-unknown",
                "lint: {allow: {WLC005: [reviewer]}}\n",
                true,
                ("warning[WLC003 ", known),
                unknown,
            ),
            (
                "allow-known",
                "lint: {allow: {WLC003: [reviewer]}}\n",
                true,
                ("warning[WLC005 ", unknown),
                known,
            ),
        ] {
            let fixture = Fixture::new(
                &format!("unread-{tag}"),
                &format!("{MANIFEST}{lint_config}"),
            );
            fixture.agent(
                "reviewer",
                "targets:\n  codex: {max_turns: 3}\n  claude-code: {t3_tools: [Read]}\n",
            );
            let lint = run(fixture.cmd("lint"));
            assert_eq!(lint.success, success, "{tag}: {}", lint.stderr);
            let (prefix, path) = kept;
            let host = if path == known {
                "codex"
            } else {
                "claude-code"
            };
            assert_one_finding(&lint.stderr, prefix, path, Some(&reviewer_context(host)));
            assert!(
                naming(&lint.stderr, gone).is_empty(),
                "{tag}: {}",
                lint.stderr
            );
        }
    }

    #[test]
    fn unread_override_findings_carry_their_plugin_and_source() {
        let fixture = plugin_fixture("unread-plugin", "claude-code, codex", "");
        let source = "plugins/demo/agents/reviewer.md";
        fixture.source(
            source,
            "Reviews files.",
            "targets:\n  codex: {max_turns: 3}\n",
            "Review.",
        );
        let lint = run(fixture.cmd("lint"));
        assert_one_finding(
            &lint.stderr,
            "warning[WLC003 field-not-represented]: [demo] ",
            "targets.codex.max_turns",
            Some(&context("reviewer", "codex", source)),
        );
    }

    /// A literal key `"when.fast.max_turns"` is its own leaf: it displays quoted and never merges
    /// with the nested `when.fast.max_turns` path.
    #[test]
    fn a_literal_dotted_key_and_the_nested_path_are_separate_findings() {
        let fixture = Fixture::new("unread-dotted", MANIFEST);
        fixture.agent(
            "reviewer",
            "targets:\n  codex:\n    \"when.fast.max_turns\": 3\n    when:\n      fast: {max_turns: 4}\n",
        );
        let lint = run(fixture.cmd("lint"));
        assert!(lint.success, "{}", lint.stderr);
        let codex = reviewer_context("codex");
        assert_one_finding(
            &lint.stderr,
            "warning[WLC003 ",
            "targets.codex.when.fast.max_turns",
            Some(&codex),
        );
        // The whole literal key is not a known field, so it is an unknown-field finding.
        assert_one_finding(
            &lint.stderr,
            "warning[WLC005 ",
            "targets.codex.\"when.fast.max_turns\"",
            Some(&codex),
        );
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn an_unread_override_advisory_identifies_a_non_utf8_source() {
        use super::field_lint_support::non_utf8_source;

        let fixture = Fixture::new("unread-non-utf8", MANIFEST);
        fixture.agent("reviewer", "targets:\n  codex: {max_turns: 3}\n");
        let display = non_utf8_source(&fixture, AGENT);
        let lint = run(fixture.cmd("lint"));
        assert!(lint.success, "{}", lint.stderr);
        assert_one_finding(
            &lint.stderr,
            "warning[WLC003 ",
            "targets.codex.max_turns",
            Some(&display),
        );
    }
}

mod antigravity_guard_lint {
    use super::field_lint_support::{assert_one_finding, context, findings, naming};
    use super::*;

    const MANIFEST: &str = "targets: {supported: [antigravity, claude-code]}\nparameters:\n  fast: {type: bool, default: false}\n";

    #[test]
    fn conditional_restrictions_are_checked_with_empty_or_foreign_views() {
        let fixture = flat_fixture("guard-raw-branch", "antigravity, codex");
        fixture.agent("reviewer", "targets:\n  antigravity:\n    when:\n      fast: {tools: [Read], inheritMcp: false}\n  codex: {model: gpt-6.2-sol}\n");
        let project = fixture.load();
        let agent = artifact(&project, "reviewer");
        let target = target_by_id("antigravity").unwrap();
        let foreign = view(select_flat(&project, "reviewer", "codex", &[]));
        let inactive = view(select_flat(&project, "reviewer", "antigravity", &[]));
        let active = view(select_flat(
            &project,
            "reviewer",
            "antigravity",
            &[("fast", "true")],
        ));
        for overrides in [OverrideView::empty(), foreign, inactive, active] {
            let findings = target.preflight(agent, &overrides);
            assert_eq!(findings.len(), 2, "{findings:?}");
            for key in ["tools", "inheritMcp"] {
                assert!(
                    findings.iter().any(|finding| {
                        finding.rule() == &rules::WLC018
                            && finding
                                .message
                                .contains(&format!("targets.antigravity.when.fast.{key}"))
                    }),
                    "{findings:?}"
                );
            }
            assert!(target.validate_artifact(agent, &overrides).is_err());
        }
    }

    /// The only finding naming `path` is the mandatory WLC018 error for the reviewer agent.
    fn assert_guard_error(stderr: &str, path: &str) {
        assert_one_finding(
            stderr,
            "error[WLC018 ",
            path,
            Some(&context("reviewer", "antigravity", AGENT)),
        );
    }

    /// Finding lines naming `path` with one artifact's attribution.
    fn naming_for<'a>(stderr: &'a str, path: &str, context: &str) -> Vec<&'a str> {
        naming(stderr, path)
            .into_iter()
            .filter(|line| line.contains(context))
            .collect()
    }

    #[test]
    fn the_antigravity_guard_ignores_configuration_of_its_own_rule() {
        for (tag, lint_config) in [
            ("wlc018-off", "lint: {rules: {WLC018: off}}\n"),
            ("wlc018-warn", "lint: {rules: {WLC018: warn}}\n"),
            ("wlc018-allow", "lint: {allow: {WLC018: [reviewer]}}\n"),
            (
                "wlc018-allow-kind",
                "lint: {allow: {WLC018: [subagent:reviewer]}}\n",
            ),
        ] {
            let fixture = Fixture::new(
                &format!("guard-mandatory-{tag}"),
                &format!("{MANIFEST}{lint_config}"),
            );
            fixture.agent("reviewer", "targets:\n  antigravity: {tools: [Read]}\n");
            let lint = run(fixture.cmd("lint"));
            assert!(!lint.success, "{tag}: {}", lint.stderr);
            assert_guard_error(&lint.stderr, "targets.antigravity.tools");
        }
    }

    /// `restriction_cases` in `host_targets_cli` covers the `snake_case` keys; this covers the
    /// camelCase inherit spellings in an inactive branch, each at its exact leaf.
    #[test]
    fn inactive_camel_cased_inherit_keys_are_rejected_at_their_exact_path() {
        let fixture = Fixture::new("guard-inactive-camel", MANIFEST);
        fixture.agent(
            "reviewer",
            "targets:\n  antigravity:\n    when:\n      fast: {inheritMcp: false, inheritCustomizations: false}\n",
        );
        let lint = run(fixture.cmd("lint"));
        assert!(!lint.success, "{}", lint.stderr);
        for key in ["inheritMcp", "inheritCustomizations"] {
            assert_guard_error(
                &lint.stderr,
                &format!("targets.antigravity.when.fast.{key}"),
            );
        }
    }

    #[test]
    fn a_guard_error_suppresses_only_the_advisory_for_its_own_leaf() {
        let fixture = Fixture::new(
            "guard-dedup",
            "targets: {supported: [antigravity, codex]}\nparameters:\n  fast: {type: bool, default: false}\n",
        );
        fixture.agent(
            "reviewer",
            "is_background: true\ntargets:\n  antigravity: {tools: [Read], max_turns: 3, t3_tools: [Read]}\n  codex: {tools: [Read]}\n",
        );
        let lint = run(fixture.cmd("lint"));
        assert!(!lint.success, "{}", lint.stderr);
        // Every non-admitted key is its own WLC018 error, which replaces that leaf's advisory.
        for leaf in ["tools", "max_turns", "t3_tools"] {
            assert_guard_error(&lint.stderr, &format!("targets.antigravity.{leaf}"));
        }
        assert_one_finding(
            &lint.stderr,
            "warning[WLC003 ",
            "targets.codex.tools",
            Some(&context("reviewer", "codex", AGENT)),
        );
        assert!(
            findings(&lint.stderr, "WLC003")
                .iter()
                .any(|line| line.starts_with("warning[")
                    && line.contains("`is_background` field for `antigravity`")),
            "{}",
            lint.stderr
        );
    }

    /// Dedup keys on the source identity: the same leaf in a same-named skill keeps its advisory.
    #[test]
    fn a_guard_error_leaves_the_same_leaf_of_another_artifact_its_advisory() {
        let fixture = Fixture::new("guard-identity", MANIFEST);
        let fields = "targets:\n  antigravity: {max_turns: 3}\n";
        fixture.agent("reviewer", fields);
        let skill = "skills/reviewer/SKILL.md";
        fixture.source(skill, "Reviews.", fields, "Review.");
        let lint = run(fixture.cmd("lint"));
        assert!(!lint.success, "{}", lint.stderr);
        let path = "targets.antigravity.max_turns";
        let agent = naming_for(
            &lint.stderr,
            path,
            &context("reviewer", "antigravity", AGENT),
        );
        assert!(
            agent.len() == 1 && agent[0].starts_with("error[WLC018 "),
            "{}",
            lint.stderr
        );
        let skill = naming_for(
            &lint.stderr,
            path,
            &context("reviewer", "antigravity", skill),
        );
        assert!(
            skill.len() == 1 && skill[0].starts_with("warning["),
            "{}",
            lint.stderr
        );
        assert_eq!(naming(&lint.stderr, path).len(), 2, "{}", lint.stderr);
    }

    #[test]
    fn a_nested_leaf_error_leaves_a_literal_dotted_key_its_own_error() {
        let fixture = Fixture::new("guard-dotted", MANIFEST);
        fixture.agent(
            "reviewer",
            "targets:\n  antigravity:\n    \"when.fast.tools\": [Read]\n    when:\n      fast: {tools: [Read]}\n",
        );
        let lint = run(fixture.cmd("lint"));
        assert!(!lint.success, "{}", lint.stderr);
        assert_guard_error(&lint.stderr, "targets.antigravity.when.fast.tools");
        assert_guard_error(&lint.stderr, "targets.antigravity.\"when.fast.tools\"");
    }

    /// Dedup also covers a top-level leaf: the error for `tools` replaces its WLC003 advisory.
    #[test]
    fn a_top_level_restriction_error_replaces_the_advisory_for_the_same_leaf() {
        let fixture = Fixture::new(
            "guard-top-level-dedup",
            "targets: {supported: [antigravity]}\n",
        );
        fixture.agent("reviewer", "tools: [Read]\n");
        let lint = run(fixture.cmd("lint"));
        assert_eq!(lint.code, Some(1), "{}", lint.stderr);
        let errors: Vec<&str> = findings(&lint.stderr, "WLC018")
            .into_iter()
            .filter(|line| {
                line.starts_with("error[")
                    && line.contains("`tools`")
                    && line.contains(&context("reviewer", "antigravity", AGENT))
            })
            .collect();
        assert_eq!(errors.len(), 1, "{}", lint.stderr);
        let advisories: Vec<&str> = findings(&lint.stderr, "WLC003")
            .into_iter()
            .filter(|line| {
                line.contains("`tools`")
                    && line.contains("`antigravity`")
                    && line.contains("(reviewer")
            })
            .collect();
        assert!(advisories.is_empty(), "{}", lint.stderr);
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn a_guard_error_identifies_a_non_utf8_source() {
        use super::field_lint_support::non_utf8_source;

        let fixture = Fixture::new("guard-non-utf8", MANIFEST);
        fixture.agent("reviewer", "targets:\n  antigravity: {tools: [Read]}\n");
        let display = non_utf8_source(&fixture, AGENT);
        let lint = run(fixture.cmd("lint"));
        assert!(!lint.success, "{}", lint.stderr);
        assert_one_finding(
            &lint.stderr,
            "error[WLC018 ",
            "targets.antigravity.tools",
            Some(&display),
        );
    }

    const PI: &str = "targets: {supported: [pi], pi: {subagents: pi-subagents-0.90.0}}\nparameters:\n  fast: {type: bool, default: false}\n";

    #[test]
    fn pi_keeps_its_configurable_guard_error_for_an_inactive_override() {
        let fixture = Fixture::new("guard-pi", PI);
        fixture.agent(
            "reviewer",
            "targets:\n  pi:\n    when:\n      fast: {model: flash}\n",
        );
        let lint = run(fixture.cmd("lint"));
        assert!(!lint.success, "{}", lint.stderr);
        assert_one_finding(
            &lint.stderr,
            "error[WLC003 ",
            "targets.pi.when.fast.model",
            Some(&context("reviewer", "pi", AGENT)),
        );
        assert!(
            findings(&lint.stderr, "WLC018").is_empty(),
            "{}",
            lint.stderr
        );
    }

    /// At its default error level the Pi adapter replaces the WLC005 that the relaxed levels keep.
    #[test]
    fn pi_guard_error_at_its_default_level_replaces_the_advisory_for_its_leaf() {
        let fixture = Fixture::new("guard-pi-default", PI);
        fixture.agent(
            "reviewer",
            "targets:\n  pi:\n    when:\n      fast: {t3_tools: [Read]}\n",
        );
        let lint = run(fixture.cmd("lint"));
        assert!(!lint.success, "{}", lint.stderr);
        assert_one_finding(
            &lint.stderr,
            "error[WLC003 ",
            "targets.pi.when.fast.t3_tools",
            Some(&context("reviewer", "pi", AGENT)),
        );
    }

    #[test]
    fn a_relaxed_pi_guard_leaves_independent_override_findings_in_place() {
        for level in ["warn", "off"] {
            let fixture = Fixture::new(
                &format!("guard-pi-{level}"),
                &format!("{PI}lint: {{rules: {{WLC003: {level}}}}}\n"),
            );
            fixture.agent(
                "reviewer",
                "targets:\n  pi:\n    when:\n      fast: {t3_tools: [Read]}\n",
            );
            let lint = run(fixture.cmd("lint"));
            assert!(lint.success, "{level}: {}", lint.stderr);
            let path = "targets.pi.when.fast.t3_tools";
            assert!(
                naming(&lint.stderr, path).iter().any(|line| {
                    line.starts_with("warning[WLC005 ")
                        && line.contains(&context("reviewer", "pi", AGENT))
                }),
                "{level}: {}",
                lint.stderr
            );
        }
    }
}

mod claude_readonly_lists {
    use super::field_lint_support::{context, findings, names_path, typed_frontmatter};
    use super::*;

    const MANIFEST: &str = "targets: {supported: [claude-code]}\nparameters:\n  fast: {type: bool, default: false}\n  deep: {type: bool, default: true}\n";
    const DENIED: [&str; 3] = ["Write", "Edit", "NotebookEdit"];

    fn readonly_lines<'a>(stderr: &'a str, agent: &str) -> Vec<&'a str> {
        findings(stderr, "WLC004")
            .into_iter()
            .filter(|line| line.contains(&format!("({agent}")))
            .collect()
    }

    /// Each build emits its selected list as authored beside the fixed denylist: the default
    /// declaration picks `default`, and `param` picks `selected`.
    fn assert_emitted(
        fixture: &Fixture,
        tag: &str,
        param: &str,
        selected: &[&str],
        default: &[&str],
    ) {
        let default_tag = format!("{tag}-default");
        fixture.build(&default_tag).assert().success();
        let mut selected_build = fixture.build(tag);
        selected_build.args(["--param", param]).assert().success();
        for (out, tools) in [(default_tag.as_str(), default), (tag, selected)] {
            let agent = typed_frontmatter(out, &fixture.read(&format!("{out}/{CLAUDE_AGENT}")));
            assert_eq!(agent["tools"], json!(tools), "{out}: {agent}");
            assert_eq!(agent["disallowedTools"], json!(DENIED), "{out}: {agent}");
        }
    }

    #[test]
    fn readonly_inactive_list_reports_denied_write() {
        let fixture = Fixture::new("readonly-inactive-write", MANIFEST);
        fixture.agent(
            "reviewer",
            "readonly: true\ntools: [Read, Grep]\ntargets:\n  claude-code:\n    when:\n      fast: {tools: [Read, Write]}\n",
        );
        let lint = run(fixture.cmd("lint"));
        assert!(lint.success, "{}", lint.stderr);
        let lines = readonly_lines(&lint.stderr, "reviewer");
        assert_eq!(lines.len(), 1, "{}", lint.stderr);
        assert!(
            names_path(lines[0], "targets.claude-code.when.fast.tools")
                && lines[0].contains("removes Write")
                && !lines[0].contains("launch"),
            "{}",
            lint.stderr
        );
        assert_emitted(
            &fixture,
            "readonly-inactive-write-fast",
            "fast=true",
            &["Read", "Write"],
            &["Read", "Grep"],
        );
    }

    #[test]
    fn readonly_inactive_all_denied_list_reports_launch_risk() {
        let fixture = Fixture::new("readonly-inactive-launch", MANIFEST);
        fixture.agent(
            "reviewer",
            "readonly: true\ntools: [Read]\ntargets:\n  claude-code:\n    when:\n      fast: {tools: [Write]}\n",
        );
        let lint = run(fixture.cmd("lint"));
        assert!(lint.success, "{}", lint.stderr);
        let lines = readonly_lines(&lint.stderr, "reviewer");
        assert_eq!(lines.len(), 1, "{}", lint.stderr);
        assert!(
            names_path(lines[0], "targets.claude-code.when.fast.tools")
                && lines[0].contains("removes Write")
                && lines[0].contains("launch"),
            "{}",
            lint.stderr
        );
        assert_emitted(
            &fixture,
            "readonly-inactive-launch-fast",
            "fast=true",
            &["Write"],
            &["Read"],
        );
    }

    #[test]
    fn readonly_unclassified_tool_survives_denylist() {
        let fixture = Fixture::new("readonly-unclassified", MANIFEST);
        // `deep` defaults to true and selects the clean list; the direct list is reachable when it
        // is false.
        fixture.agent(
            "reviewer",
            "readonly: true\ntargets:\n  claude-code:\n    tools: [Read, FutureTool]\n    when:\n      deep: {tools: [Read, Grep]}\n",
        );
        let lint = run(fixture.cmd("lint"));
        assert!(lint.success, "{}", lint.stderr);
        let lines = readonly_lines(&lint.stderr, "reviewer");
        assert_eq!(lines.len(), 1, "{}", lint.stderr);
        assert!(
            names_path(lines[0], "targets.claude-code.tools")
                && lines[0].contains("FutureTool")
                && lines[0].contains(&context("reviewer", "claude-code", AGENT)),
            "{}",
            lint.stderr
        );
        assert_emitted(
            &fixture,
            "readonly-unclassified-shallow",
            "deep=false",
            &["Read", "FutureTool"],
            &["Read", "Grep"],
        );
    }

    #[test]
    fn readonly_reachable_missing_allowlist_reports_host_defaults() {
        let fixture = Fixture::new("readonly-missing", MANIFEST);
        // `open` has a list under the default `deep: true` and none when `deep` is false.
        fixture.agent(
            "open",
            "readonly: true\ntargets:\n  claude-code:\n    when:\n      deep: {tools: [Read]}\n",
        );
        fixture.agent(
            "covered",
            "readonly: true\ntools: [Write]\ntargets:\n  claude-code:\n    tools: [Read]\n",
        );
        fixture.agent("empty", "readonly: true\ntools: []\n");
        fixture.agent("denied", "readonly: true\ntools: [Write]\n");
        let lint = run(fixture.cmd("lint"));
        assert!(lint.success, "{}", lint.stderr);

        let open = readonly_lines(&lint.stderr, "open");
        assert_eq!(open.len(), 1, "{}", lint.stderr);
        assert!(
            open[0].contains("default") && open[0].contains("tools") && open[0].ends_with("(open)"),
            "{}",
            lint.stderr
        );
        // A list on every selection, and an explicit empty list, leave no host-default gap.
        for silent in ["covered", "empty"] {
            assert!(
                readonly_lines(&lint.stderr, silent).is_empty(),
                "{silent}: {}",
                lint.stderr
            );
        }
        let denied = readonly_lines(&lint.stderr, "denied");
        assert_eq!(denied.len(), 1, "{}", lint.stderr);
        assert!(
            denied[0].contains("launch") && !denied[0].contains("default"),
            "{}",
            lint.stderr
        );
    }

    #[test]
    fn readonly_top_level_and_conditional_lists_keep_their_paths_and_source() {
        let fixture = Fixture::new("readonly-authored-paths", MANIFEST);
        fixture.agent(
            "reviewer",
            "readonly: true\ntools: [Write]\ntargets:\n  claude-code:\n    when:\n      fast: {tools: [Write]}\n",
        );
        let lint = run(fixture.cmd("lint"));
        assert!(lint.success, "{}", lint.stderr);
        let lines = readonly_lines(&lint.stderr, "reviewer");
        assert_eq!(lines.len(), 2, "{}", lint.stderr);
        let attribution = context("reviewer", "claude-code", AGENT);
        for path in ["tools", "targets.claude-code.when.fast.tools"] {
            let quoted = format!("`{path}`");
            let [diagnostic] = lines
                .iter()
                .copied()
                .filter(|line| line.contains(&quoted))
                .collect::<Vec<_>>()[..]
            else {
                panic!("expected one WLC004 at {path}: {}", lint.stderr);
            };
            assert!(
                diagnostic.contains(&attribution)
                    && diagnostic.contains("removes Write")
                    && diagnostic.contains("launch"),
                "{diagnostic}"
            );
        }
    }
}

mod advisory_collection {
    use super::field_lint_support::{assert_one_finding, context, findings, plugin_fixture};
    use super::*;

    const MANIFEST: &str = "targets: {supported: [antigravity]}\nparameters:\n  fast: {type: bool, default: false}\n  deep: {type: bool, default: true}\n";
    const PARAMS: [&str; 4] = ["--param", "fast=true", "--param", "deep=false"];

    /// An earlier agent with the `rejected` fields and a later agent whose advisories are
    /// independent of that rejection.
    fn rejected_then_advised(tag: &str, rejected: &str) -> Fixture {
        let fixture = Fixture::new(tag, MANIFEST);
        fixture.agent("a-rejected", rejected);
        fixture.agent(
            "z-advised",
            "is_background: true\ntargets:\n  antigravity:\n    when:\n      fast: {model: gemini}\n      deep: {model: gemini}\n",
        );
        fixture
    }

    const REJECTIONS: [(&str, &str, &str); 2] = [
        ("restricted", "tools: [Read]\n", "WLC018"),
        ("malformed", "main_agent: \"true\"\n", "WLS015"),
    ];

    fn assert_rejected(command: &str, stderr: &str, rule: &str) {
        assert!(
            findings(stderr, rule)
                .iter()
                .any(|line| line.starts_with("error[") && line.contains("a-rejected")),
            "{command}: {stderr}"
        );
    }

    fn assert_unmapped(stderr: &str, path: &str) {
        assert_one_finding(
            stderr,
            "warning[WLC017 ",
            path,
            Some(&context("z-advised", "antigravity", "agents/z-advised.md")),
        );
    }

    #[test]
    fn later_advisories_survive_an_earlier_rejected_antigravity_agent() {
        for (tag, rejected, rule) in REJECTIONS {
            let fixture = rejected_then_advised(&format!("advisories-{tag}"), rejected);
            let build = run({
                let mut command = fixture.build("dist");
                command.args(PARAMS);
                command
            });
            assert!(!build.success, "{tag}: {}", build.stderr);
            assert_rejected("build", &build.stderr, rule);
            assert_unmapped(&build.stderr, "targets.antigravity.when.fast.model");

            let lint = run(fixture.cmd("lint"));
            assert!(!lint.success, "{tag}: {}", lint.stderr);
            assert_rejected("lint", &lint.stderr, rule);
            assert_unmapped(&lint.stderr, "targets.antigravity.when.deep.model");
            assert!(
                findings(&lint.stderr, "WLC003").iter().any(|line| line
                    .contains("`is_background` field for `antigravity`")
                    && line.contains("z-advised")),
                "{tag}: {}",
                lint.stderr
            );
        }
    }

    #[test]
    fn tokens_with_params_keeps_later_rows_and_advisories_after_a_rejection() {
        for (tag, rejected, rule) in REJECTIONS {
            let fixture = rejected_then_advised(&format!("advisory-tokens-{tag}"), rejected);
            let tokens = run({
                let mut command = fixture.cmd("tokens");
                command.args(PARAMS);
                command
            });
            assert_eq!(tokens.code, Some(1), "{tag}: {}", tokens.stderr);
            assert_rejected("tokens", &tokens.stderr, rule);
            assert_unmapped(&tokens.stderr, "targets.antigravity.when.fast.model");
            assert!(
                tokens.stdout.contains("z-advised (subagent)"),
                "{tag}: {}",
                tokens.stdout
            );
            assert!(
                !tokens.stdout.contains("a-rejected"),
                "{tag}: {}",
                tokens.stdout
            );
        }
    }

    /// An invalid Boolean keeps its parameter error, the effort that no unresolved selector can
    /// replace and the guards that need no value, and prints no row for the unit (ADR-0035 D2).
    #[test]
    fn tokens_with_an_invalid_boolean_keeps_independent_findings_without_rows() {
        let fixture = Fixture::new(
            "advisory-tokens-bad-param",
            "targets: {supported: [codex, antigravity]}\nparameters:\n  fast: {type: bool, default: false}\n",
        );
        fixture.agent(
            "reviewer",
            "targets:\n  codex:\n    model_reasoning_effort: ultra\n    when:\n      fast: {model: \" gpt-6.2-sol \"}\n",
        );
        fixture.agent("restricted", "tools: [Read]\n");
        let tokens = run({
            let mut command = fixture.cmd("tokens");
            command.args(["--param", "fast=bogus"]);
            command
        });
        assert_eq!(tokens.code, Some(1), "{}", tokens.stderr);
        assert_eq!(
            lines_with(
                &tokens.stderr,
                "parameter `fast` expects a bool value, got `bogus`"
            )
            .len(),
            1,
            "{}",
            tokens.stderr
        );
        assert_one_finding(
            &tokens.stderr,
            "warning[WLC017 ",
            "targets.codex.model_reasoning_effort",
            Some(&context("reviewer", "codex", AGENT)),
        );
        assert!(
            !tokens.stderr.contains("when.fast.model"),
            "{}",
            tokens.stderr
        );
        assert!(
            findings(&tokens.stderr, "WLC018")
                .iter()
                .any(|line| line.starts_with("error[")
                    && line.contains(&context(
                        "restricted",
                        "antigravity",
                        "agents/restricted.md"
                    ))),
            "{}",
            tokens.stderr
        );
        assert!(!tokens.stdout.contains("(subagent)"), "{}", tokens.stdout);
    }

    /// A flat project fails on a bad parameter even when it has nothing to count.
    #[test]
    fn tokens_with_an_invalid_boolean_fails_without_countable_artifacts() {
        let fixture = Fixture::new(
            "advisory-tokens-bad-param-empty",
            "targets: {supported: [claude-code]}\nparameters:\n  fast: {type: bool, default: false}\n",
        );
        let tokens = run({
            let mut command = fixture.cmd("tokens");
            command.args(["--param", "fast=bogus"]);
            command
        });
        assert_eq!(tokens.code, Some(1), "{}", tokens.stderr);
        assert_eq!(
            lines_with(
                &tokens.stderr,
                "parameter `fast` expects a bool value, got `bogus`"
            )
            .len(),
            1,
            "{}",
            tokens.stderr
        );
    }

    #[test]
    fn lint_reports_the_attributed_core_model_finding_once() {
        let fixture = plugin_fixture(
            "advisory-core-model",
            "codex",
            "parameters:\n  fast: {type: bool, default: true}\n",
        );
        fixture.source(
            "plugins/demo/agents/reviewer.md",
            "Reviews files.",
            "targets:\n  codex:\n    when:\n      fast:\n        model: \" gpt-6.2-sol \"\n",
            "{{ host.nope }}",
        );
        let model_warning = |stderr: &str| {
            let lines = findings(stderr, "WLC017");
            assert_eq!(lines.len(), 1, "{stderr}");
            assert!(
                lines[0].starts_with(
                    "warning[WLC017 model-value-unmapped]: [demo] `targets.codex.when.fast.model`"
                ) && lines[0].contains(&context(
                    "reviewer",
                    "codex",
                    "plugins/demo/agents/reviewer.md"
                )),
                "{stderr}"
            );
        };
        let orphan = run(fixture.cmd("lint"));
        assert!(orphan.success, "{}", orphan.stderr);
        model_warning(&orphan.stderr);
        assert_eq!(
            findings(&orphan.stderr, "WLC001"),
            [
                "warning[WLC001 dropped]: [demo] subagent `reviewer` from `plugins/demo/agents/reviewer.md` has no eligible beneficiary on `codex` (reviewer → codex)"
            ],
            "{}",
            orphan.stderr
        );

        fixture.source(
            "plugins/demo/skills/review.md",
            "Reviews files.",
            "",
            "Review.",
        );
        let lint = run(fixture.cmd("lint"));
        assert!(!lint.success, "{}", lint.stderr);
        model_warning(&lint.stderr);
        assert_eq!(
            lines_with(&lint.stderr, "template render failed for codex: reviewer").len(),
            1,
            "{}",
            lint.stderr
        );
        assert!(
            findings(&lint.stderr, "WLC001").is_empty(),
            "{}",
            lint.stderr
        );
    }
}

mod guard_rule_registry {
    use super::*;

    #[test]
    fn antigravity_restriction_and_main_agent_type_rules_are_mandatory() {
        for (code, name, category) in [
            (
                "WLC018",
                "antigravity-restriction",
                rules::Category::Capability,
            ),
            ("WLS015", "main-agent-type", rules::Category::Schema),
        ] {
            let rule = rules::by_code(code).unwrap_or_else(|| panic!("{code} is registered"));
            assert_eq!(rule.name(), name);
            assert_eq!(rule.category(), category);
            assert_eq!(rule.owner(), rules::Owner::Weaft);
            assert!(rule.is_live(), "{code}");
            assert!(!rule.configurable(), "{code}");
            assert!(!rule.escalates(), "{code}");
            let doc = Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../../docs/src/rules")
                .join(format!("{}.md", code.to_lowercase()));
            let text = fs::read_to_string(&doc)
                .unwrap_or_else(|error| panic!("reading {}: {error}", doc.display()));
            assert!(text.contains(name), "{code} doc lacks its name");
        }
    }

    #[test]
    fn override_rule_pages_document_direct_and_conditional_override_paths() {
        for page in ["wlc003.md", "wlc005.md"] {
            let doc = Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../../docs/src/rules")
                .join(page);
            let text = fs::read_to_string(&doc).unwrap();
            for form in ["targets.<host>.<key>", "targets.<host>.when.<param>.<key>"] {
                assert!(text.contains(form), "{page} lacks `{form}`");
            }
        }
    }
}

mod shipment_regressions {
    use super::field_lint_support::{context, findings, plugin_fixture};
    use super::selected_scope::{assert_fast_error, codex_commands};
    use super::*;
    use weaft_core::{Severity, lint};

    const HELD: &str = "targets:\n  codex:\n    model_reasoning_effort: held\n";
    const EFFORT: &str = "targets.codex.model_reasoning_effort";
    const OTHER: &str = "description: Other.\nversion: 0.1.0\nauthor: {name: Fixture}\n";
    fn merged_skill_fixture(tag: &str, lint_rule: &str, hosts: &str) -> Fixture {
        let fixture = Fixture::new(
            tag,
            &format!(
                "plugins_dir: plugins\ntargets: {{supported: [{hosts}]}}\nmarketplace: {{name: fixture-market, owner: {{name: Fixture}}}}\nlint: {{rules: {{{lint_rule}: error}}}}\n"
            ),
        );
        fixture.write("plugins/demo/plugin.yaml", OTHER);
        fixture.write("plugins/other/plugin.yaml", OTHER);
        fixture
    }

    fn assert_held_effort(line: &str) {
        assert!(
            line.starts_with("warning[WLC017 ")
                && line.contains(&format!("`{EFFORT}` rejected value `held`"))
                && line.contains(&context("reviewer", "codex", AGENT)),
            "{line}"
        );
    }

    fn assert_malformed_effort_result(label: &str, result: &Run) {
        assert_eq!(result.code, Some(1), "{label}: {}", result.stderr);
        let errors = findings(&result.stderr, "WLC016");
        assert_eq!(errors.len(), 1, "{label}: {}", result.stderr);
        assert!(
            errors[0].starts_with("error[WLC016 ")
                && errors[0].contains("targets.codex.when.ghost")
                && errors[0].contains("not a declared Boolean parameter")
                && errors[0].contains(&context("reviewer", "codex", AGENT)),
            "{label}: {}",
            result.stderr
        );
        assert!(!result.stdout.contains("REJECTED-ROLE-BODY"), "{label}");
        if label == "tokens" {
            assert!(!result.stdout.contains("reviewer"), "{}", result.stdout);
        }
    }

    fn check_malformed_effort_branch(branch: &str, effort_is_known: bool) {
        let fixture = Fixture::new(
            &format!("fx3-effort-{effort_is_known}"),
            "targets: {supported: [codex]}\n",
        );
        fixture.agent(
            "reviewer",
            "targets: {codex: {model_reasoning_effort: low}}\n",
        );
        fixture.build("dist").assert().success();
        fixture.codex_zip().assert().success();
        let agent = format!("dist/{CODEX_AGENT}");
        let before = fixture.bytes(&agent);
        let archive = fixture.bytes("out/codex.zip");

        fixture.source(
            AGENT,
            "Reviews files.",
            &format!("{HELD}    when:\n      ghost: {{{branch}}}\n"),
            "REJECTED-ROLE-BODY",
        );
        let mut preview = fixture.cmd("preview");
        preview.args(["--target", "codex"]);
        let mut strict = fixture.cmd("lint");
        strict.arg("--strict");
        let runs = [
            ("build", run(fixture.build("dist"))),
            ("zip", run(fixture.codex_zip())),
            ("preview", run(preview)),
            ("lint", run(fixture.cmd("lint"))),
            ("strict lint", run(strict)),
            ("tokens", run(fixture.cmd("tokens"))),
        ];
        for (label, result) in &runs {
            assert_malformed_effort_result(label, result);
        }
        assert_eq!(fixture.bytes(&agent), before);
        assert_eq!(fixture.bytes("out/codex.zip"), archive);
        let counts: Vec<_> = runs
            .iter()
            .map(|(label, result)| (*label, findings(&result.stderr, "WLC017").len()))
            .collect();
        assert!(
            counts
                .iter()
                .all(|(_, count)| *count == usize::from(effort_is_known)),
            "{counts:?}"
        );
        if effort_is_known {
            for (_, result) in &runs {
                assert_held_effort(findings(&result.stderr, "WLC017")[0]);
            }
        }
    }

    #[test]
    fn fx3_held_effort_survives_unrelated_malformed_selector() {
        check_malformed_effort_branch("description: Ghost.", true);
    }

    #[test]
    fn fx3_held_effort_stays_silent_when_malformed_selector_may_replace_it() {
        check_malformed_effort_branch("model_reasoning_effort: low", false);
    }

    const UNSET_BOOL_BRANCHES: [(&str, &str, &str); 3] = [
        (
            "{when: {fast: {model_reasoning_effort: low}}}",
            "targets.codex.when.fast.when",
            "branches cannot nest",
        ),
        (
            "invalid",
            "targets.codex.when.fast",
            "must be a mapping of fields",
        ),
        (
            "{1: x, model_reasoning_effort: low}",
            "targets.codex.when.fast",
            "has a field name that is not a string",
        ),
    ];

    fn unset_bool_fixture(tag: &str) -> Fixture {
        Fixture::new(
            tag,
            "targets: {supported: [codex]}\nparameters:\n  fast: {type: bool}\n",
        )
    }

    fn unset_bool_commands(
        fixture: &Fixture,
        param: Option<&str>,
    ) -> impl Iterator<Item = (&'static str, Run)> {
        codex_commands(fixture, fixture.build("dist"))
            .into_iter()
            .chain([("tokens", fixture.cmd("tokens"))])
            .chain(param.is_none().then(|| ("lint", fixture.cmd("lint"))))
            .map(move |(label, mut command)| {
                if let Some(param) = param {
                    command.args(["--param", param]);
                }
                (label, run(command))
            })
    }

    fn check_unset_bool_branches(tag: &str, param: Option<&str>, branches: &[(&str, &str, &str)]) {
        let fixture = unset_bool_fixture(tag);
        fixture.agent(
            "reviewer",
            "targets: {codex: {model_reasoning_effort: low}}\n",
        );
        fixture.build("dist").assert().success();
        fixture.codex_zip().assert().success();
        let agent = format!("dist/{CODEX_AGENT}");
        let before = fixture.bytes(&agent);
        let archive = fixture.bytes("out/codex.zip");

        let mut counts = Vec::new();
        for &(branch, path, problem) in branches {
            fixture.source(
                AGENT,
                "Reviews files.",
                &format!("{HELD}    when: {{fast: {branch}}}\n"),
                "REJECTED-ROLE-BODY",
            );
            for (label, result) in unset_bool_commands(&fixture, param) {
                assert_eq!(result.code, Some(1), "{branch} {label}: {}", result.stderr);
                let errors = findings(&result.stderr, "WLC016");
                assert_eq!(errors.len(), 1, "{branch} {label}: {}", result.stderr);
                assert!(
                    errors[0].starts_with("error[WLC016 ")
                        && errors[0].contains(&format!("`{path}`"))
                        && errors[0].contains(problem)
                        && errors[0].contains(&context("reviewer", "codex", AGENT)),
                    "{branch} {label}: {}",
                    result.stderr
                );
                if param == Some("fast=maybe") {
                    assert_fast_error(label, &result.stderr);
                }
                if label == "preview" {
                    assert!(result.stdout.is_empty(), "{branch}: {}", result.stdout);
                }
                if label == "tokens" {
                    assert!(
                        !result.stdout.contains("reviewer (subagent)"),
                        "{branch}: {}",
                        result.stdout
                    );
                }
                let warnings = findings(&result.stderr, "WLC017");
                for warning in &warnings {
                    assert_held_effort(warning);
                }
                counts.push((branch, label, warnings.len()));
            }
            assert_eq!(fixture.bytes(&agent), before, "{branch}");
            assert_eq!(fixture.bytes("out/codex.zip"), archive, "{branch}");
        }
        let expected = usize::from(matches!(param, None | Some("fast=false")));
        assert!(
            counts.iter().all(|(_, _, count)| *count == expected),
            "{param:?}: expected {expected} WLC017 per command, got {counts:?}"
        );
    }

    #[test]
    fn unset_bool_malformed_branches_keep_the_direct_effort_warning() {
        check_unset_bool_branches("unset-bool", None, &UNSET_BOOL_BRANCHES);
    }

    #[test]
    fn unset_bool_malformed_branches_match_explicit_false() {
        check_unset_bool_branches(
            "unset-bool-explicit-false",
            Some("fast=false"),
            &UNSET_BOOL_BRANCHES,
        );
    }

    #[test]
    fn unset_bool_nonstring_key_alone_keeps_the_direct_effort_warning() {
        check_unset_bool_branches(
            "unset-bool-nonstring",
            None,
            &[(
                "{1: x}",
                "targets.codex.when.fast",
                "has a field name that is not a string",
            )],
        );
    }

    #[test]
    fn unset_bool_malformed_branches_with_active_or_rejected_input_keep_winners_uncertain() {
        for (tag, param) in [("active", "fast=true"), ("rejected", "fast=maybe")] {
            check_unset_bool_branches(
                &format!("unset-bool-{tag}"),
                Some(param),
                &UNSET_BOOL_BRANCHES,
            );
        }
    }

    #[test]
    fn unset_bool_valid_branch_only_replaces_the_direct_effort_when_true() {
        let fixture = unset_bool_fixture("unset-bool-valid");
        fixture.agent(
            "reviewer",
            &format!("{HELD}    when: {{fast: {{model_reasoning_effort: low}}}}\n"),
        );

        for param in [None, Some("fast=false"), Some("fast=true")] {
            let active = param == Some("fast=true");
            for (label, result) in unset_bool_commands(&fixture, param) {
                assert!(result.success, "{param:?} {label}: {}", result.stderr);
                assert!(
                    findings(&result.stderr, "WLC016").is_empty(),
                    "{param:?} {label}: {}",
                    result.stderr
                );
                let warnings = findings(&result.stderr, "WLC017");
                assert_eq!(
                    warnings.len(),
                    usize::from(!active),
                    "{param:?} {label}: {}",
                    result.stderr
                );
                if !active {
                    assert_held_effort(warnings[0]);
                }
            }
            let agent = fixture.read(&format!("dist/{CODEX_AGENT}"));
            assert_eq!(
                toml_value(&agent, "model_reasoning_effort"),
                active.then_some("low")
            );
        }
    }

    #[test]
    fn fx3_filtered_lint_checks_the_authored_codex_block_of_an_agents_md_contributor() {
        let fixture =
            merged_skill_fixture("fx3-merged-override-typo", "WLC005", "agents-md, codex");
        let guide = "plugins/other/skills/guide/SKILL.md";
        let private = "plugins/other/skills/private/SKILL.md";
        for (source, host, body) in [
            (guide, "agents-md", "MERGED-SIBLING-GUIDE"),
            (private, "codex", "PRIVATE-SIBLING-GUIDE"),
        ] {
            fixture.source(
                source,
                "Guides files.",
                &format!("targets:\n  supported: [{host}]\n  codex: {{allowd_tools: [Read]}}\n"),
                body,
            );
        }
        let mut preview = fixture.cmd("preview");
        preview.args(["--target", "agents-md", "--plugin", "demo"]);
        let preview = run(preview);
        assert!(preview.success, "{}", preview.stderr);
        assert!(preview.stdout.contains("AGENTS.md"), "{}", preview.stdout);
        assert!(
            preview.stdout.contains("MERGED-SIBLING-GUIDE"),
            "{}",
            preview.stdout
        );
        assert!(
            !preview.stdout.contains("PRIVATE-SIBLING-GUIDE"),
            "{}",
            preview.stdout
        );

        let mut filtered = fixture.cmd("lint");
        filtered.args(["--plugin", "demo"]);
        for (label, result, expected) in [
            (
                "full lint",
                run(fixture.cmd("lint")),
                vec![("guide", guide), ("private", private)],
            ),
            ("filtered lint", run(filtered), vec![("guide", guide)]),
        ] {
            let typos = findings(&result.stderr, "WLC005");
            assert_eq!(typos.len(), expected.len(), "{label}: {}", result.stderr);
            assert_eq!(result.code, Some(1), "{label}: {}", result.stderr);
            for (name, source) in expected {
                assert!(
                    typos.iter().any(|line| line
                        .starts_with("error[WLC005 field-unknown]: [other] ")
                        && line.contains("`targets.codex.allowd_tools`")
                        && line.contains(&context(name, "codex", source))),
                    "{label}: {}",
                    result.stderr
                );
            }
        }
    }

    #[test]
    fn fx3_filtered_lint_omits_authored_typos_when_project_or_plugin_excludes_merge_host() {
        let guide = "plugins/other/skills/guide/SKILL.md";
        for (tag, project_hosts, other_targets) in [
            ("fx3-typo-project-excludes-merge", "codex", ""),
            (
                "fx3-typo-plugin-excludes-merge",
                "agents-md, codex",
                "targets: {supported: [codex]}\n",
            ),
        ] {
            let fixture = merged_skill_fixture(tag, "WLC005", project_hosts);
            fixture.write(
                "plugins/other/plugin.yaml",
                format!("{OTHER}{other_targets}"),
            );
            fixture.source(
                guide,
                "Guides files.",
                "targets:\n  supported: [agents-md]\n  codex: {allowd_tools: [Read]}\n",
                "MERGED-SIBLING-GUIDE",
            );
            let full = run(fixture.cmd("lint"));
            let typos = findings(&full.stderr, "WLC005");
            assert_eq!(full.code, Some(1), "{tag}: {}", full.stderr);
            assert_eq!(typos.len(), 1, "{tag}: {}", full.stderr);
            assert!(
                typos[0].starts_with("error[WLC005 field-unknown]: [other] ")
                    && typos[0].contains("`targets.codex.allowd_tools`")
                    && typos[0].contains(&context("guide", "codex", guide)),
                "{tag}: {}",
                full.stderr
            );

            let mut filtered = fixture.cmd("lint");
            filtered.args(["--plugin", "demo"]);
            let filtered = run(filtered);
            assert!(filtered.success, "{tag}: {}", filtered.stderr);
            assert!(
                findings(&filtered.stderr, "WLC005").is_empty(),
                "{tag}: {}",
                filtered.stderr
            );
        }
    }

    #[test]
    fn fx3_filtered_lint_omits_top_level_advice_for_an_excluded_receiving_host() {
        let fixture =
            merged_skill_fixture("fx3-merged-top-level-advice", "WLC003", "agents-md, codex");
        fixture.source(
            "plugins/other/skills/guide/SKILL.md",
            "Guides files.",
            "allowed_tools: [Read]\n",
            "MERGED-SIBLING-GUIDE",
        );
        let mut preview = fixture.cmd("preview");
        preview.args(["--target", "agents-md", "--plugin", "demo"]);
        let preview = run(preview);
        assert!(preview.success, "{}", preview.stderr);
        assert!(
            preview.stdout.contains("MERGED-SIBLING-GUIDE"),
            "{}",
            preview.stdout
        );

        let full = run(fixture.cmd("lint"));
        let advisory = findings(&full.stderr, "WLC003");
        assert_eq!(full.code, Some(1), "{}", full.stderr);
        assert_eq!(advisory.len(), 1, "{}", full.stderr);
        assert!(
            advisory[0].starts_with("error[WLC003 field-not-represented]: [other] ")
                && advisory[0].contains("`allowed_tools` field for `codex`")
                && advisory[0].ends_with("(guide)"),
            "{}",
            full.stderr
        );

        let mut filtered = fixture.cmd("lint");
        filtered.args(["--plugin", "demo"]);
        let filtered = run(filtered);
        assert!(
            findings(&filtered.stderr, "WLC003").is_empty(),
            "{}",
            filtered.stderr
        );
        assert!(filtered.success, "{}", filtered.stderr);
    }

    const MERGED_GUIDE: &str = "plugins/other/instructions/guide.md";
    const MERGED_CONFLICT: &str = "plugins/other/instructions/conflict.md";
    const INVALID_FAST: &str = "`targets.codex.when.fast`: parameter `fast` is not a Boolean";
    const DEFAULT_CONFLICT: &str = "`targets.codex.when.broad.description` and `targets.codex.when.shallow.description` set `description` because `broad` and `shallow` are true";

    fn merged_selector_fixture(tag: &str, other_targets: &str) -> Fixture {
        let fixture = plugin_fixture(
            tag,
            "codex, claude-code",
            "parameters:\n  fast: {type: bool, default: true}\n  shallow: {type: bool, default: true}\n  deep: {type: bool, default: true}\n  broad: {type: bool, default: false}\n",
        );
        fixture.write(
            "plugins/other/plugin.yaml",
            format!("{OTHER}{other_targets}parameters:\n  fast: {{type: string, default: calm}}\n  shallow: {{type: bool, default: true}}\n  deep: {{type: bool, default: false}}\n  broad: {{type: bool, default: true}}\n"),
        );
        let block = "  codex:\n    when:\n      fast: {description: Fast.}\n";
        fixture.source(
            MERGED_GUIDE,
            "Guides files.",
            &format!("targets:\n{block}"),
            "Guide.",
        );
        fixture.source(
            "plugins/other/instructions/private.md",
            "Guides files.",
            &format!("targets:\n  supported: [claude-code]\n{block}"),
            "Private guide.",
        );
        // These writers conflict under demo's defaults. The sibling only activates shallow.
        fixture.source(
            "plugins/other/instructions/defaults.md",
            "Guides files.",
            "targets:\n  codex:\n    when:\n      shallow: {description: Shallow.}\n      deep: {description: Deep.}\n",
            "Defaults guide.",
        );
        fixture.source(
            MERGED_CONFLICT,
            "Guides files.",
            "targets:\n  codex:\n    when:\n      broad: {description: Broad.}\n      shallow: {description: Shallow.}\n",
            "Conflicting defaults guide.",
        );
        fixture
    }

    #[test]
    fn fx3_filtered_cli_lint_reports_each_merged_selector_error_once() {
        let fixture = merged_selector_fixture("fx3-cli-merged-selector", "");
        let mut cli = fixture.cmd("lint");
        cli.args(["--plugin", "demo"]);
        let cli = run(cli);
        let errors = findings(&cli.stderr, "WLC016");
        assert_eq!(cli.code, Some(1), "{}", cli.stderr);
        assert_eq!(errors.len(), 2, "{}", cli.stderr);
        for (name, source, message) in [
            ("guide", MERGED_GUIDE, INVALID_FAST),
            ("conflict", MERGED_CONFLICT, DEFAULT_CONFLICT),
        ] {
            let matching = errors.iter().filter(|line| {
                line.starts_with("error[WLC016 ")
                    && line.contains("[other] ")
                    && line.contains(message)
                    && line.contains(&context(name, "codex", source))
            });
            assert_eq!(matching.count(), 1, "{name}: {}", cli.stderr);
        }
    }

    #[test]
    fn fx3_filtered_core_lint_checks_merged_selectors_with_the_siblings_declarations() {
        let fixture = merged_selector_fixture("fx3-core-merged-selector", "");
        let project = fixture.load();
        let selected = lint::run(&project, false, &|plugin| {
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
    fn fx3_filtered_core_lint_omits_selectors_when_plugin_excludes_merge_host() {
        let fixture = merged_selector_fixture(
            "fx3-selector-plugin-excludes-merge",
            "targets: {supported: [claude-code]}\n",
        );
        let selected = lint::run(&fixture.load(), false, &|plugin| {
            plugin.is_none() || plugin == Some("demo")
        });
        assert!(
            selected.iter().all(|finding| finding.rule() != &WLC016),
            "{selected:?}"
        );
    }

    #[test]
    fn fx3_repeated_codex_hosts_report_and_write_a_role_once() {
        let fixture = Fixture::new(
            "fx3-duplicate-codex",
            "targets: {supported: [codex, codex]}\n",
        );
        fixture.agent("reviewer", HELD);
        let project = fixture.load();
        let diagnostics = lint::run(&project, false, &|_| true);
        let core: Vec<_> = diagnostics
            .iter()
            .filter(|finding| finding.rule() == &WLC017)
            .collect();

        let lint = run(fixture.cmd("lint"));
        let build = run(fixture.build("dist"));
        assert!(lint.success, "{}", lint.stderr);
        assert!(build.success, "{}", build.stderr);
        assert!(fixture.0.join("dist").join(CODEX_AGENT).is_file());
        let cli = findings(&lint.stderr, "WLC017");
        let written = findings(&build.stderr, "WLC017");
        let summaries = lines_with(&build.stderr, "built 1 file(s) for 1 target(s)");
        assert_eq!(
            (core.len(), cli.len(), written.len(), summaries.len()),
            (1, 1, 1, 1),
            "core: {core:?}\nlint: {}\nbuild: {}",
            lint.stderr,
            build.stderr
        );
        assert_held_effort(cli[0]);
        assert_held_effort(written[0]);
        assert_eq!(core[0].host.as_deref(), Some("codex"));
        assert_eq!(core[0].artifact.as_ref().unwrap().name, "reviewer");
        assert_eq!(
            core[0].location.as_deref(),
            Path::new(AGENT).components().collect::<PathBuf>().to_str()
        );
        assert!(
            core[0]
                .message
                .contains(&format!("`{EFFORT}` rejected value `held`"))
        );
    }

    #[test]
    fn fx3_host_enumeration_keeps_order_and_preserves_default_and_unknown_handling() {
        let default = Fixture::new("fx3-default-hosts", "targets: {supported: []}\n");
        assert_eq!(
            lint::project_hosts(&default.load())
                .iter()
                .map(|host| host.id)
                .collect::<Vec<_>>(),
            ["claude-code", "cursor", "agents-md", "opencode", "codex"],
        );
        let fixture = Fixture::new(
            "fx3-host-order",
            "targets: {supported: [cursor, codex, unknown-host, cursor, claude-code, codex]}\n",
        );
        let build = run(fixture.build("dist"));
        assert_eq!(build.code, Some(1), "{}", build.stderr);
        assert!(build.stderr.contains("unknown-host"), "{}", build.stderr);
        let lint = run(fixture.cmd("lint"));
        let unknown = findings(&lint.stderr, "WLF002");
        assert_eq!(lint.code, Some(1), "{}", lint.stderr);
        assert_eq!(unknown.len(), 1, "{}", lint.stderr);
        assert!(unknown[0].contains("unknown-host"), "{}", lint.stderr);
        assert_eq!(
            lint::project_hosts(&fixture.load())
                .iter()
                .map(|host| host.id)
                .collect::<Vec<_>>(),
            ["cursor", "codex", "claude-code"],
        );
    }
}

mod shipment_drops {
    use super::field_lint_support::{context, findings};
    use super::*;
    use std::collections::BTreeMap;

    fn antigravity_fixture(tag: &str) -> Fixture {
        let fixture = Fixture::new(tag, "targets: {supported: [antigravity]}\n");
        fixture.agent("reviewer", "main_agent: true\n");
        fixture.source("commands/dropped.md", "Drop.", "", "DROPPED-COMMAND-BODY");
        fixture.source(
            "commands/out-of-scope.md",
            "Outside the selected host.",
            "targets: {supported: [codex]}\n",
            "UNSELECTED-COMMAND-BODY",
        );
        fixture
    }

    fn antigravity_zip(fixture: &Fixture) -> Command {
        let mut zip = fixture.build("out");
        zip.args(["--target", "antigravity", "--zip"]);
        zip
    }

    fn antigravity_preview(fixture: &Fixture) -> Command {
        let mut preview = fixture.cmd("preview");
        preview.args(["--target", "antigravity"]);
        preview
    }

    fn assert_one_drop(label: &str, result: &Run) {
        let drops = findings(&result.stderr, "WLC001");
        assert_eq!(drops.len(), 1, "{label}: {}", result.stderr);
        assert!(
            drops[0].starts_with("warning[WLC001 ")
                && drops[0].contains("command `dropped`")
                && drops[0].contains("`antigravity`"),
            "{label}: {}",
            result.stderr
        );
        assert!(!result.stdout.contains("DROPPED-COMMAND-BODY"), "{label}");
        assert!(
            !result.stdout.contains("UNSELECTED-COMMAND-BODY"),
            "{label}"
        );
    }

    fn host_files(root: &Path) -> BTreeMap<PathBuf, Vec<u8>> {
        let mut files = BTreeMap::new();
        let mut directories = vec![root.to_path_buf()];
        while let Some(directory) = directories.pop() {
            for entry in fs::read_dir(directory).unwrap() {
                let path = entry.unwrap().path();
                if path.is_dir() {
                    directories.push(path);
                } else {
                    files.insert(
                        path.strip_prefix(root).unwrap().to_owned(),
                        fs::read(path).unwrap(),
                    );
                }
            }
        }
        files
    }

    fn assert_withheld_drop_failure(label: &str, result: &Run, fatal_render: bool) {
        assert_eq!(result.code, Some(1), "{label}: {}", result.stderr);
        let invalid = findings(&result.stderr, "WLS015");
        assert_eq!(invalid.len(), 1, "{label}: {}", result.stderr);
        assert!(
            invalid[0].starts_with("error[WLS015 ")
                && invalid[0].contains("main_agent")
                && invalid[0].contains(&context("reviewer", "antigravity", AGENT)),
            "{label}: {}",
            result.stderr
        );
        assert_eq!(
            result.stderr.contains("template render failed"),
            fatal_render,
            "{label}: {}",
            result.stderr
        );
        if fatal_render {
            assert!(
                result
                    .stderr
                    .contains("template render failed for antigravity: a-render")
                    && result.stderr.contains("undefined value"),
                "{label}: {}",
                result.stderr
            );
        }
        assert!(!result.stdout.contains("REJECTED-ROLE-BODY"), "{label}");
    }

    fn check_withheld_drop(tag: &str, render_body: &str, fatal_render: bool) {
        let fixture = antigravity_fixture(tag);
        fixture.source(
            "agents/a-clean.md",
            "Renders files.",
            "",
            "OLD-CLEAN-ROLE-BODY",
        );
        fixture.build("dist").assert().success();
        antigravity_zip(&fixture).assert().success();
        let host_root = fixture.0.join("dist/antigravity");
        let previous = host_files(&host_root);
        assert!(
            fixture
                .read("dist/antigravity/.agents/agents/a-clean.md")
                .contains("OLD-CLEAN-ROLE-BODY")
        );
        assert!(fixture.0.join("dist").join(ANTIGRAVITY_AGENT).is_file());
        let archive = fixture.bytes("out/antigravity.zip");

        fixture.source(
            "agents/a-clean.md",
            "Renders files.",
            "",
            "NEW-CLEAN-ROLE-BODY",
        );
        fixture.source("agents/a-render.md", "Renders files.", "", render_body);
        fixture.source(
            AGENT,
            "Reviews files.",
            "main_agent: \"true\"\n",
            "REJECTED-ROLE-BODY",
        );
        let runs = [
            ("build", run(fixture.build("dist"))),
            ("zip", run(antigravity_zip(&fixture))),
            ("preview", run(antigravity_preview(&fixture))),
        ];
        for (label, result) in &runs {
            assert_withheld_drop_failure(label, result, fatal_render);
        }
        assert!(runs[2].1.stdout.is_empty(), "preview: {}", runs[2].1.stdout);
        assert_eq!(host_files(&host_root), previous);
        assert_eq!(fixture.bytes("out/antigravity.zip"), archive);
        let drop_counts: Vec<_> = runs
            .iter()
            .map(|(label, result)| (*label, findings(&result.stderr, "WLC001").len()))
            .collect();
        assert_eq!(drop_counts, [("build", 1), ("zip", 1), ("preview", 1)]);
        for (label, result) in &runs {
            assert_one_drop(label, result);
        }
    }

    #[test]
    fn fx3_dropped_command_diagnostic_survives_fatal_render_and_preserves_output() {
        check_withheld_drop("fx3-fatal-render-drop", "{{ missing_value }}", true);
    }

    #[test]
    fn fx3_dropped_command_reports_once_when_render_succeeds_beside_malformed_flag() {
        check_withheld_drop("fx3-malformed-flag-drop", "RENDERED-ROLE-BODY", false);
    }

    #[test]
    fn fx3_dropped_command_reports_once_when_a_sibling_renders_successfully() {
        let fixture = antigravity_fixture("fx3-successful-render-drop");
        fixture.source(
            "agents/a-clean.md",
            "Renders files.",
            "",
            "NEW-CLEAN-ROLE-BODY",
        );
        fixture.source(
            "agents/a-render.md",
            "Renders files.",
            "",
            "RENDERED-ROLE-BODY",
        );
        let preview = run(antigravity_preview(&fixture));
        assert!(
            preview.stdout.contains("NEW-CLEAN-ROLE-BODY")
                && preview.stdout.contains("RENDERED-ROLE-BODY"),
            "{}",
            preview.stdout
        );
        for (label, result) in [
            ("build", run(fixture.build("dist"))),
            ("zip", run(antigravity_zip(&fixture))),
            ("preview", preview),
            ("lint", run(fixture.cmd("lint"))),
        ] {
            assert!(result.success, "{label}: {}", result.stderr);
            assert_one_drop(label, &result);
        }
        assert!(
            fixture
                .read("dist/antigravity/.agents/agents/a-render.md")
                .contains("RENDERED-ROLE-BODY")
        );
    }
}
