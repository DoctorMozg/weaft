use super::Emissions;
use crate::compile::output::Companion;
use crate::output::archive::inventory::FileOrigin;
use std::path::PathBuf;
use weaft_core::diag::Diagnostic;
use weaft_core::ir::{Artifact, ArtifactMeta};
use weaft_core::pipeline::resolve::{Placement, Resolved, Scope, resolve};
use weaft_hosts::capability::{self, HostCapabilities};
use weaft_hosts::kind::ArtifactKind;
use weaft_hosts::rules;
use weaft_hosts::sourcemap::{SourceEntry, SourceMapOmitted};
use weaft_targets::{EmittedFile, InlineArtifact};

fn host() -> &'static HostCapabilities {
    capability::by_id("claude-code").unwrap()
}

fn instruction() -> Artifact {
    Artifact {
        kind: ArtifactKind::Instruction,
        frontmatter: ArtifactMeta {
            name: "rules".into(),
            description: String::new(),
            targets: Default::default(),
            kind_override: None,
            when: None,
            fields: Default::default(),
        },
        body: String::new(),
        source_path: PathBuf::from("/r/instructions/rules.md"),
    }
}

fn packaged<'a>(plugin: &'a str, host_id: &'static str) -> Resolved<'a> {
    let mut resolved = resolve(&instruction(), host(), Scope::Project);
    resolved.placement = Placement::Package;
    resolved.plugin = Some(plugin);
    resolved.host_id = host_id;
    resolved
}

fn source() -> SourceEntry {
    SourceEntry {
        artifact: "rules".into(),
        kind: "instruction".into(),
        source_path: "instructions/rules.md".into(),
    }
}

fn emit(emissions: &mut Emissions, resolved: &Resolved<'_>, path: &str) {
    emissions.push_emitted(resolved, EmittedFile::text(path, "body".into()), source());
}

fn companion(path: &str, bytes: Option<&[u8]>) -> Companion {
    Companion {
        path: PathBuf::from(path),
        plugin: Some("alpha".into()),
        source: source(),
        bytes: bytes.map(<[u8]>::to_vec),
        stream_source: None,
        mode: 0o644,
        budget: None,
        icon: false,
        origin: FileOrigin::Local,
        reserved: false,
    }
}

fn finish(emissions: Emissions) -> crate::compile::output::CompileOutput {
    emissions.into_output(false, host(), Vec::new(), Vec::new())
}

#[test]
fn package_placement_records_the_emitted_path_under_its_plugin() {
    let mut emissions = Emissions::default();
    emit(
        &mut emissions,
        &packaged("alpha", "claude-code"),
        "plugins/alpha/a.md",
    );
    let mut project_level = packaged("alpha", "claude-code");
    project_level.placement = Placement::Project;
    emit(&mut emissions, &project_level, "b.md");

    let out = finish(emissions);

    assert_eq!(out.package_paths.len(), 1);
    assert_eq!(
        out.package_paths["alpha"],
        [PathBuf::from("plugins/alpha/a.md")]
    );
    assert_eq!(out.specs.len(), 2);
}

#[test]
fn first_emission_at_a_path_decides_its_host_and_budget() {
    let skill_of = |host_id: &'static str| {
        let mut resolved = packaged("alpha", host_id);
        resolved.cell = capability::by_id(host_id)
            .unwrap()
            .kinds
            .get(ArtifactKind::Skill);
        resolved
    };
    let mut emissions = Emissions::default();
    emit(&mut emissions, &skill_of("claude-code"), "dir/a.md");
    emit(&mut emissions, &skill_of("cursor"), "dir\\a.md");
    emit(&mut emissions, &skill_of("cursor"), "dir/b.md");

    let out = finish(emissions);

    let decided: Vec<_> = out
        .specs
        .iter()
        .map(|spec| (spec.host_id, spec.budget.unwrap().limit))
        .collect();
    assert_eq!(
        decided,
        [
            ("claude-code", 8000),
            ("claude-code", 8000),
            ("cursor", 6000)
        ]
    );
}

#[test]
fn retain_drops_package_paths_nothing_emitted_backs() {
    let mut emissions = Emissions::default();
    emissions.add_package_path("alpha", PathBuf::from("alpha/gone.md"));
    emissions.add_package_path("beta", PathBuf::from("beta/gone.md"));
    emit(
        &mut emissions,
        &packaged("alpha", "claude-code"),
        "alpha/kept.md",
    );

    emissions.retain_emitted_package_paths();

    assert!(emissions.has_package_files("alpha"));
    assert!(!emissions.has_package_files("beta"));
    let out = finish(emissions);
    assert_eq!(out.package_paths["alpha"], [PathBuf::from("alpha/kept.md")]);
}

#[test]
fn retain_counts_rendered_companions_but_not_reserved_ones() {
    let mut emissions = Emissions::default();
    emissions.add_package_path("alpha", PathBuf::from("alpha/rendered.txt"));
    emissions.add_package_path("beta", PathBuf::from("beta/reserved.txt"));
    emissions.push_companion(companion("alpha/rendered.txt", Some(b"x")));
    emissions.push_companion(companion("beta/reserved.txt", None));

    emissions.retain_emitted_package_paths();

    assert!(emissions.has_package_files("alpha"));
    assert!(!emissions.has_package_files("beta"));
}

#[test]
fn a_package_is_anchored_by_files_or_inline_artifacts() {
    let mut emissions = Emissions::default();
    assert!(!emissions.has_package("alpha"));
    emissions.add_package_path("alpha", PathBuf::from("alpha/a.md"));
    emissions.push_inline(
        "beta",
        InlineArtifact {
            kind: ArtifactKind::Command,
            name: "run".into(),
            description: String::new(),
            body: String::new(),
            fields: Vec::new(),
        },
    );

    assert!(emissions.has_package("alpha"));
    assert!(emissions.has_package("beta"));
    assert!(!emissions.has_package_files("beta"));
    assert!(!emissions.has_package("gamma"));
}

#[test]
fn emitted_roles_are_remembered_by_source_path() {
    let mut emissions = Emissions::default();
    emissions.mark_role_emitted(PathBuf::from("/r/agents/a.md"));
    assert!(emissions.role_emitted(&PathBuf::from("/r/agents/a.md")));
    assert!(!emissions.role_emitted(&PathBuf::from("/r/agents/b.md")));
}

#[test]
fn output_keeps_findings_and_sorts_omitted_by_path_then_source() {
    let mut emissions = Emissions::default();
    for (path, source_path) in [("b", "x"), ("a", "z"), ("a", "y")] {
        emissions.push_omitted(SourceMapOmitted {
            path: path.into(),
            source_path: source_path.into(),
            when: "w".into(),
        });
    }
    let diags = vec![Diagnostic::warning(&rules::WLC001, "kept")];

    let out = emissions.into_output(true, host(), diags, Vec::new());

    let order: Vec<_> = out
        .omitted
        .iter()
        .map(|o| (o.path.as_str(), o.source_path.as_str()))
        .collect();
    assert_eq!(order, [("a", "y"), ("a", "z"), ("b", "x")]);
    assert!(out.is_collection);
    assert_eq!(out.diags[0].message, "kept");
}
