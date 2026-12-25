use crate::commands::{build, bundle_source, lint, preview, tokens};
use crate::target_selection::TargetLookup;
use crate::{Cli, Command};
use clap::Parser;
use std::collections::BTreeMap;
use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command as Process, ExitCode, Output};
use weaft_core::diag::{Diagnostic, WeftError};
use weaft_core::ir::Artifact;
use weaft_core::ir::Marketplace;
use weaft_core::pipeline::map::FieldTransformSet;
use weaft_core::pipeline::overrides::OverrideView;
use weaft_hosts::capability::{ANTIGRAVITY, HostCapabilities, PackageSpec, PluginCell};
use weaft_hosts::kind::ArtifactKind;
use weaft_hosts::rules::{self, Rule};
use weaft_targets::antigravity::Antigravity;
use weaft_targets::{EmittedFile, PluginPackage, Target, target_for_host};

static CANDIDATE: HostCapabilities = {
    let mut host = ANTIGRAVITY;
    host.package = Some(PackageSpec::new(
        Some("plugin.json"),
        None,
        Some("assets/logo.{ext}"),
        true,
    ));
    host.kinds.0[ArtifactKind::Skill.index()].plugin =
        PluginCell::native("skills/{name}/SKILL.md", false);
    host.kinds.0[ArtifactKind::Subagent.index()].plugin =
        PluginCell::native("agents/{name}.md", false);
    host.kinds.0[ArtifactKind::Hook.index()].plugin = PluginCell::native("hooks.json", true);
    host
};

struct Candidate;

impl Target for Candidate {
    fn id(&self) -> &'static str {
        CANDIDATE.id
    }

    fn capabilities(&self) -> &'static HostCapabilities {
        &CANDIDATE
    }

    fn validate_artifact(&self, artifact: &Artifact, view: &OverrideView) -> Result<(), WeftError> {
        Antigravity.validate_artifact(artifact, view)
    }

    fn preflight(&self, artifact: &Artifact, view: &OverrideView) -> Vec<Diagnostic> {
        Antigravity.preflight(artifact, view)
    }

    fn field_transforms(&self) -> &'static dyn FieldTransformSet {
        Antigravity.field_transforms()
    }

    fn package_files(
        &self,
        host: &HostCapabilities,
        packages: &[PluginPackage<'_>],
        marketplace: Option<&Marketplace>,
    ) -> Result<Vec<EmittedFile>, Vec<Diagnostic>> {
        Antigravity.package_files(host, packages, marketplace)
    }
}

fn candidate_target(host: &HostCapabilities) -> Option<&'static dyn Target> {
    if host.id == CANDIDATE.id {
        Some(&Candidate)
    } else {
        target_for_host(host)
    }
}

const COMMAND_INPUT: &str = "WEAFT_TEST_ANTIGRAVITY_COMMAND";
/// This file's own test that runs the CLI, as `--exact` in a child process expects it.
fn command_test() -> String {
    let (_crate_name, module) = module_path!().split_once("::").unwrap();
    format!("{module}::antigravity_candidate_compiles_unrestricted_package")
}
const MANIFEST: &str = "weaft.yaml";
const AGENT: &str = "plugins/review-kit/agents/reviewer.md";
const SKILL: &str = "plugins/review-kit/skills/review/SKILL.md";
const PACKAGE_MANIFEST: &str = "plugins/review-kit/plugin.yaml";
const HOOK: &str = "plugins/review-kit/hooks/hooks.json";
const SIDECAR: &str = ".weaft/antigravity.sourcemap.json";
const HOST_ZIP: &str = "antigravity.zip";

/// Reuse the real CLI parser and capture stdout, stderr and the command's exit code.
fn invoke(manifest: &Path, args: &[&str]) -> Output {
    Process::new(env::current_exe().unwrap())
        .args(["--exact", command_test().as_str(), "--nocapture"])
        .env(
            COMMAND_INPUT,
            serde_json::to_string(&(manifest, args)).unwrap(),
        )
        .output()
        .unwrap()
}

fn parse(manifest: &Path, args: &[&str]) -> Cli {
    Cli::parse_from(
        ["weaft", "--manifest-path", manifest.to_str().unwrap()]
            .into_iter()
            .chain(args.iter().copied()),
    )
}

#[expect(
    clippy::exit,
    clippy::disallowed_methods,
    reason = "this test subprocess returns the real CLI result"
)]
fn dispatch(input: &str) -> ! {
    let (manifest, args): (PathBuf, Vec<String>) = serde_json::from_str(input).unwrap();
    let args: Vec<_> = args.iter().map(String::as_str).collect();
    let cli = parse(&manifest, &args);
    let manifest = &cli.manifest_path;
    let result = match cli.command {
        Command::Build(args) => build::run_with_targets(manifest, &args, candidate_target),
        Command::Preview(args) => preview::run_with_targets(manifest, &args, candidate_target),
        Command::Tokens(args) => tokens::run_with_targets(manifest, &args, candidate_target),
        Command::BundleSource(args) => bundle_source::run(&args),
        _ => unreachable!("candidate command: {args:?}"),
    };
    match result {
        Ok(exit) if exit == ExitCode::SUCCESS => std::process::exit(0),
        Ok(_) => std::process::exit(1),
        Err(error) => {
            eprintln!("{error:?}");
            std::process::exit(1);
        },
    }
}

struct Fixture {
    _tmp: tempfile::TempDir,
    root: PathBuf,
    out: PathBuf,
    zip: PathBuf,
}

impl Fixture {
    fn new() -> Self {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("source");
        let authored =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/antigravity_candidate");
        for (path, bytes) in tree(&authored) {
            write(&root.join(path), bytes);
        }
        Self {
            root,
            out: tmp.path().join("dist"),
            zip: tmp.path().join("archives"),
            _tmp: tmp,
        }
    }

    fn edit(&self, path: &str, update: impl FnOnce(String) -> String) {
        let path = self.root.join(path);
        let text = fs::read_to_string(&path).unwrap();
        fs::write(path, update(text)).unwrap();
    }

    fn run(&self, args: &[&str]) -> Output {
        invoke(&self.root, args)
    }

    fn build(&self, args: &[&str]) -> Output {
        let mut command = vec!["build", "--out", self.out.to_str().unwrap()];
        command.extend_from_slice(args);
        self.run(&command)
    }

    fn zip(&self, output: &Path, args: &[&str]) -> Output {
        let mut command = vec![
            "build",
            "--zip",
            "--target",
            CANDIDATE.id,
            "--out",
            output.to_str().unwrap(),
        ];
        command.extend_from_slice(args);
        self.run(&command)
    }

    fn lint(&self, lookup: TargetLookup, args: &[&str]) -> (ExitCode, Vec<Diagnostic>) {
        let mut command = vec!["lint"];
        command.extend_from_slice(args);
        let cli = parse(&self.root, &command);
        let Command::Lint(args) = cli.command else {
            unreachable!()
        };
        lint::run_with_targets(&cli.manifest_path, &args, lookup).unwrap()
    }

    fn seed(&self) -> Published {
        expect_exit(&self.build(&["--target", CANDIDATE.id, "--sourcemap"]), 0);
        expect_exit(&self.zip(&self.zip, &[]), 0);
        let tree = tree(&self.out.join(CANDIDATE.id));
        let sidecar = fs::read(self.out.join(SIDECAR)).unwrap();
        let zip = fs::read(self.zip.join(HOST_ZIP)).unwrap();
        assert!(tree.contains_key(Path::new("plugins/review-kit/plugin.json")));
        assert!(zip_members(&zip).contains_key("plugins/review-kit/plugin.json"));
        let map: serde_json::Value = serde_json::from_slice(&sidecar).unwrap();
        assert_eq!(map["version"], 1);
        Published { tree, sidecar, zip }
    }
}

struct Published {
    tree: BTreeMap<PathBuf, Vec<u8>>,
    sidecar: Vec<u8>,
    zip: Vec<u8>,
}

impl Published {
    fn expect_directory_preserved(&self, fixture: &Fixture) {
        assert_eq!(tree(&fixture.out.join(CANDIDATE.id)), self.tree);
        assert_eq!(fs::read(fixture.out.join(SIDECAR)).unwrap(), self.sidecar);
        assert!(fixture.out.join("claude-code").join(SKILL).is_file());
    }

    fn expect_zip_preserved(
        &self,
        fixture: &Fixture,
        args: &[&str],
        rule: &str,
        fragments: &[&str],
    ) {
        let run = fixture.zip(&fixture.zip, args);
        expect_exit(&run, 1);
        assert_error(&run, rule, fragments);
        assert_eq!(fs::read(fixture.zip.join(HOST_ZIP)).unwrap(), self.zip);
        let fresh = fixture.zip.join("fresh");
        let run = fixture.zip(&fresh, args);
        expect_exit(&run, 1);
        assert_error(&run, rule, fragments);
        assert!(!fresh.join(HOST_ZIP).exists());
    }
}

fn write(path: &Path, contents: impl AsRef<[u8]>) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, contents).unwrap();
}

fn tree(root: &Path) -> BTreeMap<PathBuf, Vec<u8>> {
    walkdir::WalkDir::new(root)
        .into_iter()
        .map(Result::unwrap)
        .filter(|entry| entry.file_type().is_file())
        .map(|entry| {
            let path = entry.path();
            (
                path.strip_prefix(root).unwrap().to_owned(),
                fs::read(path).unwrap(),
            )
        })
        .collect()
}

/// Inspect the actual stored members, including the permissions recorded in the central directory.
fn zip_members(bytes: &[u8]) -> BTreeMap<String, (Vec<u8>, u32)> {
    let archive = rawzip::ZipArchive::from_slice(bytes).unwrap();
    let mut entries = archive.entries();
    let mut members = BTreeMap::new();
    while let Some(entry) = entries.next_entry().unwrap() {
        if entry.is_dir() {
            continue;
        }
        let path = entry
            .file_path()
            .try_normalize()
            .unwrap()
            .as_ref()
            .to_owned();
        assert_eq!(entry.compression_method(), rawzip::CompressionMethod::STORE);
        let data = archive
            .get_entry(entry.wayfinder())
            .unwrap()
            .data()
            .to_vec();
        assert!(
            members
                .insert(path, (data, (entry.external_attributes() >> 16) & 0o777))
                .is_none()
        );
    }
    members
}

fn expect_exit(run: &Output, code: i32) {
    assert_eq!(run.status.code(), Some(code), "{run:?}");
}

fn stdout(run: &Output) -> &str {
    std::str::from_utf8(&run.stdout).unwrap()
}

fn stderr(run: &Output) -> String {
    std::str::from_utf8(&run.stderr).unwrap().replace('\\', "/")
}

fn assert_error(run: &Output, rule: &str, fragments: &[&str]) {
    let text = stderr(run);
    let prefix = format!("error[{rule} ");
    let matching: Vec<_> = text
        .lines()
        .filter(|line| {
            line.starts_with(&prefix) && fragments.iter().all(|fragment| line.contains(fragment))
        })
        .collect();
    assert_eq!(matching.len(), 1, "{rule} {fragments:?}\n{text}");
}

fn assert_lint_error(
    diags: &[Diagnostic],
    rule: &Rule,
    source: &str,
    artifact: &str,
    subject: &str,
) {
    let matching: Vec<_> = diags
        .iter()
        .filter(|d| d.rule() == rule && d.host.as_deref() == Some(CANDIDATE.id))
        .filter(|d| {
            d.artifact.as_ref().is_some_and(|a| a.name == artifact) && d.message.contains(subject)
        })
        .collect();
    assert_eq!(matching.len(), 1, "{diags:#?}");
    let diag = matching[0];
    assert!(diag.is_error(), "{diag:?}");
    assert_eq!(diag.plugin.as_deref(), Some("review-kit"));
    assert_eq!(diag.location.as_ref().unwrap().replace('\\', "/"), source);
}

fn assert_tokens(run: &Output, invalid: bool) {
    expect_exit(run, i32::from(invalid));
    let rows = stdout(run);
    let (_, remainder) = rows.split_once("Antigravity (antigravity):").unwrap();
    let (agy, claude) = remainder.split_once("Claude Code (claude-code):").unwrap();
    assert_eq!(
        agy.contains("[review-kit] reviewer (subagent)"),
        !invalid,
        "{rows}"
    );
    assert!(agy.contains("[review-kit] z-valid (subagent)"), "{rows}");
    assert!(agy.contains("[review-kit] review:"), "{rows}");
    assert!(claude.contains("[review-kit] review:"), "{rows}");
    assert!(
        rows.contains("token counts are tokenizer approximations"),
        "{rows}"
    );
}

#[test]
fn antigravity_candidate_compiles_unrestricted_package() {
    if let Ok(input) = env::var(COMMAND_INPUT) {
        dispatch(&input);
    }
    let fixture = Fixture::new();
    let published = fixture.seed();
    assert_package(&fixture, &published);
    let manifest = fs::read_to_string(fixture.root.join(MANIFEST)).unwrap();
    fixture.edit(MANIFEST, |s| {
        s.lines()
            .filter(|line| !line.starts_with("marketplace:"))
            .collect::<Vec<_>>()
            .join("\n")
    });
    expect_exit(&fixture.build(&["--target", CANDIDATE.id]), 0);
    fixture.edit(MANIFEST, |_| manifest);
    let preview = fixture.run(&["preview", "--target", CANDIDATE.id]);
    expect_exit(&preview, 0);
    assert!(stdout(&preview).contains(AGENT), "{preview:?}");
    assert!(
        stdout(&preview).contains("Candidate reviewer."),
        "{preview:?}"
    );
    assert_tokens(&fixture.run(&["tokens"]), false);
    check_placement_lint(&fixture);
    check_hook_and_namespace_boundaries(&fixture);
}

fn assert_package(fixture: &Fixture, published: &Published) {
    let prefix = Path::new("plugins/review-kit");
    let expected_paths = [
        "README.md",
        "agents/reviewer.md",
        "agents/z-valid.md",
        "assets/logo.svg",
        "hooks.json",
        "plugin.json",
        "references/guide.md",
        "scripts/check.sh",
        "shared/example.txt",
        "skills/review/SKILL.md",
        "skills/review/guide.md",
    ];
    assert_eq!(
        published
            .tree
            .keys()
            .map(|path| path.strip_prefix(prefix).unwrap().to_owned())
            .collect::<Vec<_>>(),
        expected_paths.map(PathBuf::from),
    );
    assert_manifest(fixture, published, prefix);
    assert_output_modes(fixture, published);
}

fn assert_manifest(fixture: &Fixture, published: &Published, prefix: &Path) {
    let manifest: serde_json::Value =
        serde_json::from_slice(&published.tree[&prefix.join("plugin.json")]).unwrap();
    assert_eq!(
        manifest,
        serde_json::json!({
            "$schema": "https://antigravity.google/schemas/v1/plugin.json",
            "name": "review-kit",
            "displayName": "Review kit",
            "description": "Review package.",
            "version": "1.2.3",
            "author": {"name": "Fixture", "email": "fixture@example.com", "url": "https://example.com/team"},
            "homepage": "https://example.com/home",
            "repository": "https://example.com/repo",
            "license": "MIT",
            "keywords": ["review", "fixture"],
            "logo": "assets/logo.svg"
        })
    );
    let logo = manifest["logo"].as_str().unwrap();
    assert_eq!(
        published.tree[&prefix.join(logo)],
        fs::read(fixture.root.join(prefix).join("icon.svg")).unwrap()
    );
    let agent = std::str::from_utf8(&published.tree[Path::new(AGENT)]).unwrap();
    for metadata in [
        "description: Candidate reviewer.",
        "model: flash",
        "subagent: true",
        "mainAgent: false",
    ] {
        assert!(agent.contains(metadata), "{agent}");
    }
    let hooks: serde_json::Value =
        serde_json::from_slice(&published.tree[&prefix.join("hooks.json")]).unwrap();
    assert!(hooks.to_string().contains("./scripts/check.sh"), "{hooks}");
}

fn assert_output_modes(fixture: &Fixture, published: &Published) {
    let zip = zip_members(&published.zip);
    assert_eq!(zip.len(), published.tree.len());
    for (path, bytes) in &published.tree {
        let member = path.to_str().unwrap().replace('\\', "/");
        let expected_mode = if member.ends_with("/scripts/check.sh") {
            0o755
        } else {
            0o644
        };
        assert_eq!(&zip[&member], &(bytes.clone(), expected_mode), "{member}");
        let output = fixture.out.join(CANDIDATE.id).join(path);
        let metadata = fs::metadata(output).unwrap();
        assert!(metadata.is_file(), "{member}");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(
                metadata.permissions().mode() & 0o777,
                expected_mode,
                "{member}"
            );
        }
    }
}

fn check_placement_lint(fixture: &Fixture) {
    let lint_rules = [&rules::WLC001, &rules::WLC003, &rules::WLC005];
    let (exit, eligible) = fixture.lint(candidate_target, &[]);
    assert_eq!(exit, ExitCode::SUCCESS, "{eligible:#?}");
    let assert_admitted = |diags: &[Diagnostic]| {
        assert!(
            !diags.iter().any(|d| {
                lint_rules.contains(&d.rule())
                    && d.host.as_deref() == Some(CANDIDATE.id)
                    && d.artifact
                        .as_ref()
                        .is_some_and(|a| matches!(a.name.as_str(), "review" | "reviewer"))
            }),
            "{diags:#?}"
        );
    };
    assert_admitted(&eligible);
    let (exit, held) = fixture.lint(target_for_host, &[]);
    assert_eq!(exit, ExitCode::FAILURE, "{held:#?}");
    for name in ["review", "reviewer"] {
        assert!(
            held.iter().any(|d| {
                d.rule() == &rules::WLC001
                    && d.is_error()
                    && d.message.contains("`antigravity`")
                    && d.artifact.as_ref().is_some_and(|a| a.name == name)
            }),
            "{held:#?}"
        );
    }

    let command = fixture
        .root
        .join("plugins/review-kit/commands/unsupported-command.md");
    write(
        &command,
        "---\nname: unsupported-command\ndescription: Unsupported.\ntargets: {supported: [antigravity]}\n---\nUnsupported command.\n",
    );
    let (exit, dropped) = fixture.lint(candidate_target, &[]);
    assert_eq!(exit, ExitCode::FAILURE, "{dropped:#?}");
    assert_admitted(&dropped);
    let drops: Vec<_> = dropped
        .iter()
        .filter(|d| d.rule() == &rules::WLC001)
        .collect();
    assert_eq!(drops.len(), 1, "{dropped:#?}");
    assert!(drops[0].is_error());
    assert!(drops[0].message.contains("`antigravity`"));
    assert_eq!(
        drops[0].artifact.as_ref().unwrap().name,
        "unsupported-command"
    );
    fs::remove_file(command).unwrap();

    check_inactive_host_lint(fixture);
}

fn check_inactive_host_lint(fixture: &Fixture) {
    // D12 uses Antigravity's package reader even outside the active invocation.
    fixture.edit(MANIFEST, |s| {
        s.replace("[antigravity, claude-code]", "[claude-code]")
    });
    let (exit, outside) = fixture.lint(candidate_target, &[]);
    assert_eq!(exit, ExitCode::SUCCESS, "{outside:#?}");
    assert!(
        !outside
            .iter()
            .any(|d| [&rules::WLC003, &rules::WLC005].contains(&d.rule())
                && d.message.contains("targets.antigravity")),
        "{outside:#?}"
    );
    fixture.edit(MANIFEST, |s| {
        s.replace("[claude-code]", "[antigravity, claude-code]")
    });
}

fn check_hook_and_namespace_boundaries(fixture: &Fixture) {
    // Two packages may use the conventional hook identity and each owns its own root hooks.json.
    let sibling = fixture.root.join("plugins/second-kit");
    write(&sibling.join("plugin.yaml"), "version: 1.0.0\n");
    write(
        &sibling.join("hooks/hooks.json"),
        fs::read(fixture.root.join(HOOK)).unwrap(),
    );
    write(&sibling.join("scripts/check.sh"), b"#!/bin/sh\nexit 0\n");
    write(
        &sibling.join("skills/sibling/SKILL.md"),
        "---\nname: sibling\ndescription: Second skill.\n---\nSibling skill.\n",
    );
    expect_exit(&fixture.build(&["--target", CANDIDATE.id]), 0);
    assert!(
        fixture
            .out
            .join("antigravity/plugins/second-kit/hooks.json")
            .is_file()
    );
    let filtered = fixture.out.join("filtered");
    expect_exit(
        &fixture.run(&[
            "build",
            "--target",
            CANDIDATE.id,
            "--plugin",
            "review-kit",
            "--out",
            filtered.to_str().unwrap(),
        ]),
        0,
    );
    assert!(
        filtered
            .join("antigravity/plugins/review-kit/hooks.json")
            .is_file()
    );
    assert!(!filtered.join("antigravity/plugins/second-kit").exists());

    for (path, authored) in [
        ("skills/review/SKILL.md", SKILL),
        ("agents/reviewer.md", AGENT),
    ] {
        let duplicate = sibling.join(path);
        write(&duplicate, fs::read(fixture.root.join(authored)).unwrap());
        let run = fixture.build(&["--target", CANDIDATE.id, "--plugin", "review-kit"]);
        expect_exit(&run, 1);
        assert_error(&run, "WLP002", &["antigravity", "review-kit", "second-kit"]);
        fs::remove_file(duplicate).unwrap();
    }

    fixture.edit(HOOK, |s| s.replace("SessionStart", "UserPromptSubmit"));
    let run = fixture.build(&["--target", CANDIDATE.id, "--plugin", "review-kit"]);
    expect_exit(&run, 1);
    assert_error(
        &run,
        "WLH006",
        &["review-kit", "antigravity", "UserPromptSubmit"],
    );
}

#[test]
fn antigravity_candidate_withholds_missing_version() {
    let fixture = Fixture::new();
    let published = fixture.seed();
    fixture.edit(PACKAGE_MANIFEST, |s| s.replace("version: 1.2.3\n", ""));
    let run = fixture.build(&["--sourcemap"]);
    expect_exit(&run, 1);
    let fragments = ["review-kit", "antigravity", "version"];
    assert_error(&run, "WLP005", &fragments);
    published.expect_directory_preserved(&fixture);

    published.expect_zip_preserved(&fixture, &[], "WLP005", &fragments);
    let fresh = fixture.out.join("new");
    let run = fixture.run(&["build", "--out", fresh.to_str().unwrap(), "--sourcemap"]);
    expect_exit(&run, 1);
    assert_error(&run, "WLP005", &fragments);
    assert!(!fresh.join(CANDIDATE.id).exists());
    assert!(!fresh.join(SIDECAR).exists());
    assert!(fresh.join("claude-code").join(SKILL).is_file());
}

fn additional_fields(agent: &str, fields: &str) -> String {
    agent.replacen(
        "main_agent: false\n",
        &format!("main_agent: false\n{fields}"),
        1,
    )
}

fn override_fields(agent: &str, fields: &str) -> String {
    agent.replace(
        "    model: flash\n    when:",
        &format!("    model: flash\n{fields}    when:"),
    )
}

#[test]
fn antigravity_candidate_restriction_is_hard_in_selected_package() {
    let fixture = Fixture::new();
    let baseline = fixture.seed();
    let original = fs::read_to_string(fixture.root.join(AGENT)).unwrap();
    // This independent finding stays subject to WLC003 even when the reviewer is rejected.
    fixture.edit(SKILL, |s| {
        s.replace(
            "description: Review a change.",
            "description: Review a change.\nallowed_tools: [Read]",
        )
    });
    let variants = [
        (
            override_fields(&original, "    inherit_mcp: false\n"),
            "targets.antigravity.inherit_mcp",
            false,
        ),
        (
            original.replace("      fast:\n", "      fast:\n        inherit_mcp: false\n"),
            "targets.antigravity.when.fast.inherit_mcp",
            true,
        ),
        (
            override_fields(
                &additional_fields(&original, "readonly: true\ntools: [Read, Bash]\n"),
                "    tools: [read_file]\n",
            ),
            "targets.antigravity.tools",
            false,
        ),
    ];
    for (text, leaf, activate) in variants {
        fixture.edit(AGENT, |_| text);
        check_restriction_lint(&fixture, leaf);
        let params: &[&str] = if activate {
            &["--param", "fast=true"]
        } else {
            &[]
        };
        let mut build = vec!["--sourcemap"];
        build.extend_from_slice(params);
        let run = fixture.build(&build);
        expect_exit(&run, 1);
        let fragments = ["review-kit", "reviewer", CANDIDATE.id, AGENT, leaf];
        assert_error(&run, "WLC018", &fragments);
        if leaf == "targets.antigravity.tools" {
            assert_error(&run, "WLC018", &["readonly", "Bash", "tools[1]", AGENT]);
        }
        baseline.expect_directory_preserved(&fixture);
        check_preview_and_tokens(&fixture, params, "WLC018", &fragments);
        baseline.expect_zip_preserved(&fixture, params, "WLC018", &fragments);
    }
    check_inactive_overrides(&fixture, &original);
    verify_source_roundtrip(&fixture, &original);
}

fn check_restriction_lint(fixture: &Fixture, leaf: &str) {
    let manifest = fs::read_to_string(fixture.root.join(MANIFEST)).unwrap();
    for (config, advisory) in [
        ("", true),
        ("\nlint: {rules: {WLC003: off}}\n", false),
        ("\nlint: {rules: {WLC003: warn}}\n", true),
        ("\nlint: {allow: {WLC003: [subagent:reviewer]}}\n", true),
    ] {
        fixture.edit(MANIFEST, |_| {
            format!("{}{config}", manifest.split("\nlint:").next().unwrap())
        });
        let (exit, diags) = fixture.lint(candidate_target, &["--plugin", "review-kit"]);
        assert_eq!(exit, ExitCode::FAILURE, "{diags:#?}");
        assert_lint_error(&diags, &rules::WLC018, AGENT, "reviewer", leaf);
        assert!(
            !diags
                .iter()
                .any(|d| [&rules::WLC003, &rules::WLC005].contains(&d.rule())
                    && d.message.contains(leaf)),
            "{diags:#?}"
        );
        assert_eq!(
            diags.iter().any(|d| d.rule() == &rules::WLC003
                && !d.is_error()
                && d.field_covers(Some(CANDIDATE.id), "allowed_tools")
                && d.artifact.as_ref().is_some_and(|a| a.name == "review")
                && d.message.contains("allowed_tools")),
            advisory,
            "{diags:#?}"
        );
    }
    fixture.edit(MANIFEST, |_| manifest);
}

fn check_preview_and_tokens(fixture: &Fixture, params: &[&str], rule: &str, fragments: &[&str]) {
    let mut preview = vec!["preview", "--target", CANDIDATE.id];
    preview.extend_from_slice(params);
    let run = fixture.run(&preview);
    expect_exit(&run, 1);
    assert_error(&run, rule, fragments);
    assert!(!stdout(&run).contains("# preview:"), "{run:?}");
    assert!(!stdout(&run).contains("Review the changes for"), "{run:?}");

    let mut tokens = vec!["tokens"];
    tokens.extend_from_slice(params);
    let run = fixture.run(&tokens);
    assert_tokens(&run, true);
    assert_error(&run, rule, fragments);
}

fn check_inactive_overrides(fixture: &Fixture, original: &str) {
    fixture.edit(AGENT, |_| original.to_owned());
    let (exit, diagnostics) = fixture.lint(candidate_target, &["--plugin", "review-kit"]);
    assert_eq!(exit, ExitCode::SUCCESS, "{diagnostics:#?}");
    for (replacement, rule, subject) in [
        (
            "        inherit_mcp: false\n        description: Fast candidate reviewer.",
            &rules::WLC018,
            "targets.antigravity.when.fast.inherit_mcp",
        ),
        (
            "        when: {fast: {description: Invalid nesting.}}",
            &rules::WLC016,
            "targets.antigravity.when.fast.when",
        ),
    ] {
        fixture.edit(AGENT, |_| {
            original.replace("        description: Fast candidate reviewer.", replacement)
        });
        let (exit, diags) = fixture.lint(candidate_target, &["--plugin", "review-kit"]);
        assert_eq!(exit, ExitCode::FAILURE, "{diags:#?}");
        assert_lint_error(&diags, rule, AGENT, "reviewer", subject);
    }
}

fn verify_source_roundtrip(fixture: &Fixture, original: &str) {
    fixture.edit(AGENT, |_| {
        override_fields(original, "    inherit_mcp: false\n")
    });
    let archive = fixture.out.join("source.zip");
    let run = fixture.run(&[
        "bundle-source",
        fixture.root.to_str().unwrap(),
        "--out",
        archive.to_str().unwrap(),
    ]);
    expect_exit(&run, 0);
    let extracted = tempfile::tempdir().unwrap();
    for (path, (bytes, _)) in zip_members(&fs::read(archive).unwrap()) {
        write(&extracted.path().join(path), bytes);
    }
    let run = invoke(
        extracted.path(),
        &[
            "build",
            "--target",
            CANDIDATE.id,
            "--out",
            fixture.out.to_str().unwrap(),
        ],
    );
    expect_exit(&run, 1);
    assert_error(
        &run,
        "WLC018",
        &[
            "review-kit",
            "reviewer",
            CANDIDATE.id,
            AGENT,
            "targets.antigravity.inherit_mcp",
        ],
    );
}

#[test]
fn antigravity_candidate_rejects_malformed_main_agent() {
    let fixture = Fixture::new();
    let baseline = fixture.seed();
    let original = fs::read_to_string(fixture.root.join(AGENT)).unwrap();
    let manifest = fs::read_to_string(fixture.root.join(MANIFEST)).unwrap();
    for (value, found) in [
        ("\"true\"", "a string"),
        ("null", "null"),
        ("42", "a number"),
        ("[true]", "a list"),
    ] {
        fixture.edit(AGENT, |_| {
            original.replace("main_agent: false", &format!("main_agent: {value}"))
        });
        let fragments = [
            "review-kit",
            "reviewer",
            CANDIDATE.id,
            AGENT,
            "main_agent",
            found,
        ];
        let run = fixture.build(&["--sourcemap"]);
        expect_exit(&run, 1);
        assert_error(&run, "WLS015", &fragments);
        baseline.expect_directory_preserved(&fixture);
        check_preview_and_tokens(&fixture, &[], "WLS015", &fragments);
        baseline.expect_zip_preserved(&fixture, &[], "WLS015", &fragments);
        for config in [
            "lint: {rules: {WLS015: warn}}",
            "lint: {rules: {WLS015: off}}",
            "lint: {allow: {WLS015: [subagent:reviewer]}}",
        ] {
            fixture.edit(MANIFEST, |_| {
                format!("{}\n{config}\n", manifest.split("\nlint:").next().unwrap())
            });
            let (exit, diags) = fixture.lint(candidate_target, &["--plugin", "review-kit"]);
            assert_eq!(exit, ExitCode::FAILURE, "{diags:#?}");
            assert_lint_error(&diags, &rules::WLS015, AGENT, "reviewer", found);
        }
    }
    check_render_and_flag_order(&fixture, &baseline);
}

fn check_render_and_flag_order(fixture: &Fixture, baseline: &Published) {
    for name in ["a-render", "z-render"] {
        let path = fixture
            .root
            .join(format!("plugins/review-kit/agents/{name}.md"));
        write(
            &path,
            format!(
                "---\nname: {name}\ndescription: Render error.\ntargets: {{supported: [antigravity]}}\n---\n{{{{ host.invalid_candidate_probe }}}}\n"
            ),
        );
        let (exit, diags) = fixture.lint(candidate_target, &["--plugin", "review-kit"]);
        assert_eq!(exit, ExitCode::FAILURE, "{diags:#?}");
        assert_lint_error(&diags, &rules::WLS015, AGENT, "reviewer", "main_agent");
        assert!(
            diags.iter().any(|d| d.rule() == &rules::WLT001
                && d.is_error()
                && d.host.as_deref() == Some(CANDIDATE.id)
                && d.message.contains("invalid_candidate_probe")),
            "{diags:#?}"
        );
        let build = fixture.build(&["--sourcemap"]);
        expect_exit(&build, 1);
        assert_error(
            &build,
            "WLS015",
            &["reviewer", AGENT, "main_agent", "a list"],
        );
        assert!(stderr(&build).contains("undefined value"), "{build:?}");
        baseline.expect_directory_preserved(fixture);

        let run = fixture.run(&["preview", "--target", CANDIDATE.id]);
        expect_exit(&run, 1);
        assert_error(&run, "WLS015", &["reviewer", AGENT, "main_agent", "a list"]);
        assert!(
            stderr(&run).contains(name) && stderr(&run).contains("undefined value"),
            "{run:?}"
        );
        assert!(!stdout(&run).contains("# preview:"), "{run:?}");
        fs::remove_file(path).unwrap();
    }
}

#[path = "../../tests/fixtures/port_inventory/support.rs"]
mod port_inventory;

#[test]
fn antigravity_inventory_matches_the_portable_baseline() {
    let baseline = port_inventory::fixture_root().join("expected/candidate/antigravity");
    for reverse in [false, true] {
        let fixture = port_inventory::Fixture::new(reverse);
        let out = fixture.out.to_str().unwrap();
        for flag in ["--sourcemap", "--zip"] {
            let output = invoke(
                &fixture.project,
                &["build", "--target", "antigravity", "--out", out, flag],
            );
            assert!(
                output.status.success(),
                "{}",
                String::from_utf8_lossy(&output.stderr)
            );
        }
        fixture.assert_inventory("antigravity", &baseline).unwrap();
        for (plugin, display) in [("alpha", "Alpha Review"), ("beta", "Beta Release")] {
            let relative = Path::new("plugins").join(plugin);
            let package = fixture.out.join("antigravity").join(&relative);
            let manifest: serde_json::Value =
                serde_json::from_slice(&fs::read(package.join("plugin.json")).unwrap()).unwrap();
            assert_eq!(manifest["displayName"], display);
            assert_eq!(manifest["logo"], "assets/logo.png");
            assert_eq!(
                fs::read(package.join(manifest["logo"].as_str().unwrap())).unwrap(),
                fs::read(fixture.project.join(relative).join("icon.png")).unwrap()
            );
            for key in ["category", "documentation_url", "support_url", "interface"] {
                assert!(manifest.get(key).is_none(), "{plugin} emitted {key}");
            }
        }
    }
}
