//! Independent package and reporting baselines for shared resources.

#[expect(dead_code, reason = "this suite uses only part of the fixture support")]
mod shared_resources_support;
#[expect(dead_code, reason = "this suite uses only the scratch fixture")]
mod zip_support;

use shared_resources_support::{
    COMBOS, FIXTURE, Project, baseline, copy_tree, stderr, zip_members,
};
use std::fs;
use std::path::Path;
use std::process::Output;
use weaft_hosts::sourcemap::SourceMap;
use zip_support::files::Scratch;

fn fixture(name: &str) -> Project {
    let project = Project(Scratch::new());
    copy_tree(&Path::new(FIXTURE).join(name), project.path());
    project
}

fn success(out: Output) -> Output {
    assert!(out.status.success(), "{}", stderr(&out));
    out
}

fn build_zip(project: &Project, host: &str, t3: &str, out: &str) {
    success(project.run(
        "build",
        &["--zip", "--target", host, "--param", t3, "--out", out],
    ));
}

fn check_baseline(form: &str) {
    let project = fixture(form);
    let expected = baseline();
    for (host, t3) in COMBOS {
        let param = format!("t3={t3}");
        let label = format!("{host}-t3-{t3}");
        let case = &expected.matrix[&label];
        build_zip(&project, host, &param, &label);
        let actual = zip_members(&project.path().join(&label).join(format!("{host}.zip")));
        let missing: Vec<_> = case
            .members
            .keys()
            .filter(|path| !actual.contains_key(*path))
            .collect();
        let extra: Vec<_> = actual
            .keys()
            .filter(|path| !case.members.contains_key(*path))
            .collect();
        assert!(
            missing.is_empty() && extra.is_empty(),
            "{form} {label}: missing {missing:?}, extra {extra:?}"
        );
        for (path, member) in &case.members {
            assert_eq!(&actual[path], member, "{form} {label}: {path}");
        }

        let args = ["--target", host, "--param", &param];
        assert_eq!(
            success(project.run("preview", &args)).stdout,
            case.preview.as_bytes(),
            "{form} {label} preview"
        );
        assert_eq!(
            success(project.run("tokens", &args)).stdout,
            case.tokens.as_bytes(),
            "{form} {label} tokens"
        );
    }
    let lint = project.run("lint", &[]);
    assert_eq!(
        lint.status.code(),
        Some(expected.lint_exit),
        "{}",
        stderr(&lint)
    );
    assert_eq!(stderr(&lint), expected.lint_stderr);
}

#[test]
fn physical_fixture_matches_frozen_baseline() {
    check_baseline("physical");
}

#[test]
fn shared_fixture_matches_frozen_baseline() {
    check_baseline("shared");
}

fn sidecar(project: &Project, t3: &str, out: &str) -> SourceMap {
    success(project.run(
        "build",
        &[
            "--target",
            "codex",
            "--param",
            t3,
            "--sourcemap",
            "--out",
            out,
        ],
    ));
    let bytes = fs::read(project.path().join(out).join(".weaft/codex.sourcemap.json")).unwrap();
    serde_json::from_slice(&bytes).unwrap()
}

#[test]
fn shared_sourcemap_names_declared_sources() {
    let physical = fixture("physical");
    let shared = fixture("shared");
    for t3 in ["false", "true"] {
        let param = format!("t3={t3}");
        let physical_map = sidecar(&physical, &param, t3);
        let shared_map = sidecar(&shared, &param, t3);
        assert_eq!(
            physical_map
                .files
                .iter()
                .map(|entry| &entry.path)
                .collect::<Vec<_>>(),
            shared_map
                .files
                .iter()
                .map(|entry| &entry.path)
                .collect::<Vec<_>>(),
            "t3={t3}"
        );
        for (physical, shared) in physical_map.files.iter().zip(&shared_map.files) {
            if let Some((_, rel)) = shared.path.split_once("/shared/") {
                let authored = if rel == "bin/tool.sh" {
                    "bin/tool##codex.sh"
                } else {
                    rel
                };
                assert_eq!(shared.sources.len(), 1, "{}", shared.path);
                assert_eq!(
                    shared.sources[0].source_path,
                    format!("resources/common/{authored}")
                );
                assert_eq!(shared.sources[0].kind, "plugin-file");
                assert_eq!(shared.fnv1a64, physical.fnv1a64, "{}", shared.path);
            } else {
                assert_eq!(shared, physical);
            }
        }
        let guarded = "plugins/alpha/shared/host-t3.md";
        if t3 == "false" {
            let omitted = shared_map
                .omitted
                .iter()
                .find(|entry| entry.path == guarded)
                .unwrap();
            assert_eq!(omitted.source_path, "resources/common/host-t3.md");
        } else {
            assert!(shared_map.files.iter().any(|entry| entry.path == guarded));
        }
    }
}

#[test]
fn migration_check_reports_members_missing_without_declaration() {
    let project = fixture("shared");
    let manifest = fs::read_to_string(project.path().join("weaft.yaml")).unwrap();
    let (legacy, _) = manifest.split_once("\nshared_resources:").unwrap();
    project.write("weaft.yaml", legacy);
    build_zip(&project, "claude-code", "t3=true", "zip");
    let built = zip_members(&project.path().join("zip/claude-code.zip"));
    let expected = baseline();
    let expected = &expected.matrix["claude-code-t3-true"].members;
    let missing: Vec<_> = expected
        .keys()
        .filter(|path| !built.contains_key(*path))
        .collect();
    let shared: Vec<_> = expected
        .keys()
        .filter(|path| path.contains("/shared/"))
        .collect();
    assert_eq!(shared.len(), 16);
    assert_eq!(missing, shared);
}

#[test]
fn shared_zip_builds_are_deterministic() {
    let project = fixture("shared");
    build_zip(&project, "codex", "t3=true", "first");
    build_zip(&project, "codex", "t3=true", "second");
    let first = fs::read(project.path().join("first/codex.zip")).unwrap();
    let second = fs::read(project.path().join("second/codex.zip")).unwrap();
    assert_eq!(first, second);
}
