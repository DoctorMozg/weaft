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

mod fixtures;
use fixtures::*;
mod inventory_tests;
mod main_agent_tests;
mod restriction_tests;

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
            crate::console::errln!("{error:?}");
            std::process::exit(1);
        },
    }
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
    // Lint checks an authored block even when its host is not selected (ADR-0032 item 6).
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
