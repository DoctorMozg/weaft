//! Companion discovery, transport and failures through weaft's public commands.

#![allow(clippy::unwrap_used, clippy::expect_used)]

#[expect(dead_code, reason = "this suite uses only part of the shared fixture")]
mod zip_support;

use assert_cmd::Command;
use serde_json::{Value, json};
use std::fs;
use std::process::Output;
use unicode_normalization::UnicodeNormalization;
use weaft_hosts::sourcemap::fnv1a64_hex;
use zip_support::files::{Scratch, inventory, write};

const ROOT: &str = "name: companion-fixture\nversion: 0.1.0\n";
const CLAUDE: &str = "targets: {supported: [claude-code]}\n";
const TWO_HOSTS: &str = "targets: {supported: [claude-code, codex]}\n";
const SKILL: &str = "skills/review/SKILL.md";
const COMPANION: &str = "skills/review/references/guide.md";
const ASSET: &str = "assets/references/guide.md";
const CODEX_SKILL: &str = "out/codex/.agents/skills/review/SKILL.md";
const AUTHORED_GUIDE: &str = "skills/authored-review/references/guide.md";

struct Project {
    scratch: Scratch,
}

impl Project {
    fn new(manifest: &str) -> Self {
        let project = Self {
            scratch: Scratch::new(),
        };
        project.write("weaft.yaml", format!("{ROOT}{manifest}"));
        project.skill(SKILL, "review", "Review the files.");
        project
    }

    fn write(&self, path: &str, bytes: impl AsRef<[u8]>) {
        write(&self.scratch.0.join(path), bytes);
    }

    fn skill(&self, path: &str, name: &str, body: &str) {
        self.write(
            path,
            format!("---\nname: {name}\ndescription: Reviews files.\n---\n{body}\n"),
        );
    }

    fn cmd(&self, subcommand: &str) -> Command {
        let mut cmd = zip_support::weaft();
        cmd.current_dir(&self.scratch.0)
            .args([subcommand, "--manifest-path", "weaft.yaml"]);
        if subcommand == "build" {
            cmd.args(["--out", "out"]);
        }
        cmd
    }

    fn read(&self, path: &str) -> Vec<u8> {
        fs::read(self.scratch.0.join(path)).unwrap_or_else(|error| panic!("read {path}: {error}"))
    }

    fn exists(&self, path: &str) -> bool {
        self.scratch.0.join(path).exists()
    }

    fn sidecar(&self, host: &str) -> Value {
        serde_json::from_slice(&self.read(&format!("out/.weaft/{host}.sourcemap.json"))).unwrap()
    }
}

fn stderr(output: &Output) -> &str {
    std::str::from_utf8(&output.stderr).unwrap()
}

fn when(expr: &str, body: &str) -> String {
    format!("---\nwhen: {expr}\n---\n{body}")
}

#[test]
fn build_maps_rendered_and_raw_companion_bytes_to_their_own_sources() {
    let project = Project::new(TWO_HOSTS);
    project.skill("skills/authored/SKILL.md", "review", "Review the files.");
    fs::remove_file(project.scratch.0.join(SKILL)).unwrap();
    project.write(
        "skills/authored/references/guide.md",
        "Guide for {{ host.id }}.\n",
    );
    project.write("skills/authored/data/blob.bin", [0, 255, b'\r', b'\n']);
    project.write(
        "skills/authored/data/raw.yaml",
        b"---\r\nwhen: false\r\n---\r\n{{ host.id }}\r\n",
    );
    project.write(
        "skills/authored/references/fence.md",
        "---\n---\n---\ntitle: Literal\n---\n",
    );

    project.cmd("build").arg("--sourcemap").assert().success();
    for (host, prefix) in [
        ("claude-code", "skills/review"),
        ("codex", ".agents/skills/review"),
    ] {
        let map = project.sidecar(host);
        assert_eq!(map["version"], 1);
        assert!(map.get("omitted").is_none(), "{map}");
        for (relative, contents) in [
            (
                "references/guide.md",
                format!("Guide for {host}.\n").into_bytes(),
            ),
            ("data/blob.bin", vec![0, 255, b'\r', b'\n']),
            (
                "data/raw.yaml",
                b"---\r\nwhen: false\r\n---\r\n{{ host.id }}\r\n".to_vec(),
            ),
            (
                "references/fence.md",
                b"---\ntitle: Literal\n---\n".to_vec(),
            ),
        ] {
            let path = format!("{prefix}/{relative}");
            assert_eq!(
                project.read(&format!("out/{host}/{path}")),
                contents,
                "{path}"
            );
            assert!(
                map["files"].as_array().unwrap().contains(&json!({
                    "path": path,
                    "fnv1a64": fnv1a64_hex(&contents),
                    "sources": [{
                        "artifact": "review",
                        "kind": "companion",
                        "source_path": format!("skills/authored/{relative}"),
                    }],
                })),
                "{map}"
            );
        }
    }
}

#[test]
fn unsupported_placement_warns_without_rendering_and_an_ineligible_parent_does_not_warn() {
    let project = Project::new("targets: {supported: [claude-code, cursor, opencode]}\n");
    project.write(COMPANION, when("params.undefined", "{{ broken"));
    project.write("skills/review/data/raw.txt", "raw");
    project.write(
        "skills/private/SKILL.md",
        "---\nname: private\ndescription: Reviews files.\ntargets: {supported: [claude-code]}\n---\nPrivate.\n",
    );
    project.write("skills/private/hidden.md", "{{ broken");

    for host in ["cursor", "opencode"] {
        let result = project
            .cmd("build")
            .args(["--target", host, "--sourcemap"])
            .assert()
            .success();
        let output = stderr(result.get_output());
        let warnings: Vec<_> = output
            .lines()
            .filter(|line| line.contains("companion-skipped"))
            .collect();
        assert_eq!(warnings.len(), 1, "{output}");
        for expected in ["review", host, "2"] {
            assert!(warnings[0].contains(expected), "{output}");
        }
        let map = project.sidecar(host);
        let files = map["files"].as_array().unwrap();
        assert_eq!(files.len(), 1, "{map}");
        assert_eq!(files[0]["sources"][0]["artifact"], "review");
        assert!(map.get("omitted").is_none(), "{map}");
    }
}

#[test]
fn literal_includes_still_inline_without_a_standalone_member() {
    let project = Project::new(CLAUDE);
    project.skill(SKILL, "review", "{% include 'phases/inline.md' %}");
    project.write(
        "skills/review/phases/inline.md",
        "Inlined for {{ host.id }}.\n",
    );
    project.cmd("build").arg("--sourcemap").assert().success();
    assert!(
        String::from_utf8(project.read(&format!("out/claude-code/{SKILL}")))
            .unwrap()
            .contains("Inlined for claude-code.")
    );
    let map = project.sidecar("claude-code");
    assert_eq!(map["files"].as_array().unwrap().len(), 1, "{map}");
    assert!(!project.exists("out/claude-code/skills/review/phases/inline.md"));
    assert!(map.get("omitted").is_none(), "{map}");
}

#[test]
fn literal_includes_still_count_toward_the_skill_token_budget() {
    let project = Project::new(CLAUDE);
    project.skill(SKILL, "review", "{% include 'phases/inline.md' %}");
    project.write("skills/review/phases/inline.md", " word".repeat(8_100));

    let result = project.cmd("lint").arg("--strict").assert().code(1);
    let output = stderr(result.get_output());
    assert!(
        output.lines().any(
            |line| line.starts_with("error[WLB001 ") && line.contains("(review → claude-code)")
        ),
        "{output}"
    );
}

#[test]
fn preview_sorts_selected_text_binary_and_omitted_members_by_path() {
    let project = Project::new(CLAUDE);
    project.write("skills/review/z-guide.md", "Rendered for {{ host.id }}.\n");
    project.write("skills/review/a-blob.bin", [0, 255, b'\r', b'\n']);
    project.write(
        "skills/review/m-absent.md",
        when("host_is(\"codex\")", "DO NOT PRINT {{ broken"),
    );

    let result = project
        .cmd("preview")
        .args(["--target", "claude-code"])
        .assert()
        .success();
    let preview = std::str::from_utf8(&result.get_output().stdout).unwrap();
    let positions = [
        SKILL,
        "skills/review/a-blob.bin",
        "skills/review/m-absent.md",
        "skills/review/z-guide.md",
    ]
    .map(|path| {
        preview
            .find(path)
            .unwrap_or_else(|| panic!("missing {path}:\n{preview}"))
    });
    assert!(
        positions.windows(2).all(|pair| pair[0] < pair[1]),
        "{preview}"
    );
    assert!(
        preview
            .lines()
            .any(|line| line.contains("a-blob.bin") && line.contains("4 bytes")),
        "{preview}"
    );
    assert!(
        preview.contains(
            "# === skills/review/m-absent.md (omitted: when host_is(\"codex\") is false) ==="
        ),
        "{preview}"
    );
    assert!(preview.contains("Rendered for claude-code."), "{preview}");
    assert!(!preview.contains("DO NOT PRINT"), "{preview}");
}

#[test]
fn false_condition_prevents_even_a_malformed_body_from_rendering() {
    let project = Project::new(&format!(
        "{CLAUDE}parameters:\n  flag: {{type: bool, default: false}}\n"
    ));
    project.write(COMPANION, when("params.flag", "{{ broken"));
    let build = project.cmd("build").arg("--sourcemap").assert().success();
    let preview = project
        .cmd("preview")
        .args(["--target", "claude-code"])
        .assert()
        .success();
    for output in [build.get_output(), preview.get_output()] {
        let output = stderr(output);
        assert!(
            !output
                .lines()
                .any(|line| line.trim_start().starts_with("warning")),
            "{output}"
        );
    }
    assert!(!project.exists(&format!("out/claude-code/{COMPANION}")));
    assert_eq!(
        project.sidecar("claude-code")["omitted"],
        json!([{
            "path": COMPANION, "source_path": COMPANION, "when": "params.flag",
        }])
    );

    let error = project
        .cmd("build")
        .args(["--param", "flag=true"])
        .assert()
        .code(1);
    let output = stderr(error.get_output());
    assert!(
        output.contains("review/references/guide.md")
            && output.contains("claude-code")
            && output.contains("syntax error: unexpected end of input"),
        "{output}"
    );
}

#[test]
fn malformed_condition_names_the_companion_and_suppresses_preview_body() {
    let project = Project::new(CLAUDE);
    project.skill(SKILL, "review", "PREVIEW SENTINEL");
    project.write(COMPANION, "---\nwhen: false\n---\nValid body.\n");

    let error = project
        .cmd("preview")
        .args(["--target", "claude-code"])
        .assert()
        .code(1);
    let output = stderr(error.get_output()).replace('\\', "/");
    assert!(
        output.contains("review/references/guide.md")
            && output.contains("when")
            && output.contains("expression"),
        "{output}"
    );
    let preview = String::from_utf8_lossy(&error.get_output().stdout);
    assert!(!preview.contains("PREVIEW SENTINEL"), "{preview}");
}

#[test]
fn non_boolean_and_unknown_host_conditions_are_reported_as_errors() {
    let project = Project::new(CLAUDE);
    let host_hint = format!(
        "unknown host `codx`; known hosts: {}",
        weaft_hosts::capability::known_ids().join(", ")
    );
    for (expr, required) in [
        ("'\"text\"'", "type: bool"),
        ("host_is(\"codx\")", host_hint.as_str()),
    ] {
        project.write(COMPANION, when(expr, "Valid body.\n"));
        let error = project
            .cmd("build")
            .env("NO_GRAPHICS", "1")
            .assert()
            .code(1);
        let output = stderr(error.get_output());
        assert!(
            output.contains("review/references/guide.md")
                && output.contains("claude-code")
                && output.contains(required),
            "{output}"
        );
    }
}

#[test]
fn empty_render_warning_can_be_disabled_only_in_lint() {
    let project = Project::new(CLAUDE);
    let rendered_whitespace = "skills/review/references/rendered-whitespace.md";
    project.write(COMPANION, "{% if false %}Unused content.{% endif %}");
    project.write(
        rendered_whitespace,
        "{% if false %}Unused content.{% endif %}\n",
    );
    project.write("skills/review/references/blank.md", b"");
    project.write("skills/review/references/ws.md", b"\n");
    project.write("skills/review/data/__init__.py", b"");
    let lint = project.cmd("lint").arg("--strict").assert().success();
    assert_empty_render_lint_warnings(lint.get_output());

    project.write(
        "weaft.yaml",
        format!("{ROOT}{CLAUDE}lint: {{rules: {{empty_render: off}}}}\n"),
    );
    let lint = project.cmd("lint").assert().success();
    assert!(
        !stderr(lint.get_output()).contains("WLT003"),
        "{:?}",
        lint.get_output()
    );
    assert!(
        !stderr(lint.get_output()).contains("WLF001"),
        "{:?}",
        lint.get_output()
    );
    for subcommand in ["build", "preview"] {
        let result = project
            .cmd(subcommand)
            .args(["--target", "claude-code"])
            .assert()
            .success();
        for filename in ["guide.md", "rendered-whitespace.md"] {
            assert!(
                stderr(result.get_output())
                    .lines()
                    .any(|line| line.contains("WLT003") && line.contains(filename)),
                "{:?}",
                result.get_output()
            );
        }
    }
    for (path, contents) in [
        (COMPANION, b"".as_slice()),
        (rendered_whitespace, b"\n"),
        ("skills/review/references/blank.md", b""),
        ("skills/review/references/ws.md", b"\n"),
        ("skills/review/data/__init__.py", b""),
    ] {
        assert_eq!(project.read(&format!("out/claude-code/{path}")), contents);
    }
}

fn assert_empty_render_lint_warnings(output: &Output) {
    let warnings: Vec<_> = stderr(output)
        .lines()
        .filter(|line| line.contains("WLT003"))
        .collect();
    assert_eq!(warnings.len(), 2, "{output:?}");
    for filename in ["guide.md", "rendered-whitespace.md"] {
        assert!(
            warnings.iter().any(|line| line.starts_with("warning[")
                && line.contains("review")
                && line.contains(filename)
                && line.contains("claude-code")),
            "{output:?}"
        );
    }
}

#[test]
fn tokens_remain_artifact_only_and_never_evaluate_companion_conditions() {
    let project = Project::new(CLAUDE);
    let original = project.cmd("tokens").assert().success();
    assert!(
        std::str::from_utf8(&original.get_output().stdout)
            .unwrap()
            .contains("review")
    );
    project.write(COMPANION, when("host_is(\"not-a-host\")", "{{ broken"));
    let with_companion = project.cmd("tokens").assert().success();
    assert_eq!(
        with_companion.get_output().stdout,
        original.get_output().stdout
    );
    assert_eq!(
        with_companion.get_output().stderr,
        original.get_output().stderr
    );
}

#[test]
fn unused_parameter_check_counts_eligible_companion_conditions_and_bodies() {
    let project = Project::new(&format!(
        "{CLAUDE}parameters:\n  flag: {{type: bool, default: true}}\n  word: {{type: string, default: hello}}\n  idle: {{type: string, default: idle}}\n"
    ));
    project.write(COMPANION, when("params.flag", "Say {{ params.word }}.\n"));
    project.write(
        "skills/review/data/raw.yaml",
        "literal: '{{ params.idle }}'\n",
    );
    let result = project.cmd("lint").assert().success();
    let output = stderr(result.get_output());
    let warnings: Vec<_> = output
        .lines()
        .filter(|line| line.contains("WLT002"))
        .collect();
    assert_eq!(warnings.len(), 1, "{output}");
    assert!(warnings[0].contains("idle"), "{output}");
}

#[test]
fn lint_reports_exact_companion_host_path_pairs_even_after_an_independent_render_error() {
    let project = Project::new(TWO_HOSTS);
    fs::remove_file(project.scratch.0.join(SKILL)).unwrap();
    project.skill("skills/authored/SKILL.md", "review", "Review the files.");
    project.write("skills/broken.md", "---\nname: broken\ndescription: Reviews files.\ntargets: {supported: [claude-code]}\n---\n{{ missing_artifact }}\n");
    project.write(
        "skills/authored/references/bad-when.md",
        when("params.undefined", "Body.\n"),
    );
    project.write(
        "skills/authored/references/bad-body.md",
        when("host_is(\"codex\")", "{{ missing_companion }}\n"),
    );

    let result = project.cmd("lint").assert().code(1);
    let output = stderr(result.get_output());
    let mut contexts: Vec<_> = output
        .lines()
        .filter_map(|line| {
            let (severity, diagnostic) = line.split_once("[WLT001 ")?;
            assert_eq!(severity, "error", "{line}");
            let (_, context) = diagnostic.rsplit_once(" (").expect("WLT001 context");
            Some(context.strip_suffix(')').expect("closing context"))
        })
        .collect();
    contexts.sort_unstable();
    assert_eq!(
        contexts,
        [
            "broken → claude-code",
            "skills/authored/references/bad-body.md → codex",
            "skills/authored/references/bad-when.md → claude-code",
            "skills/authored/references/bad-when.md → codex",
        ],
        "{output}"
    );
}

#[test]
fn lint_checks_standalone_companions_after_the_parent_render_fails() {
    let project = Project::new(TWO_HOSTS);
    project.skill(SKILL, "review", "{{ missing_parent }}");
    project.write(COMPANION, when("params.undefined", "Guide.\n"));
    let body = "skills/review/references/body.md";
    project.write(body, when("host_is(\"codex\")", "{{ missing_body }}\n"));
    let good = "skills/review/references/good.md";
    project.write(good, "A short, unreferenced guide.\n");
    project.write(
        "weaft.yaml",
        format!("{ROOT}{TWO_HOSTS}lint: {{profiles: [authoring]}}\n"),
    );

    let result = project.cmd("lint").assert().code(1);
    let output = stderr(result.get_output());
    let render: Vec<_> = output
        .lines()
        .filter(|line| line.contains("error[WLT001 "))
        .collect();
    assert_eq!(render.len(), 5, "{output}");
    for (path, host) in [
        (COMPANION, "claude-code"),
        (COMPANION, "codex"),
        (body, "codex"),
    ] {
        let context = format!("({path} → {host})");
        assert_eq!(
            render
                .iter()
                .filter(|line| line.ends_with(&context))
                .count(),
            1,
            "{output}"
        );
    }
    assert!(
        !output.lines().any(|line| line.contains("WLG005")
            && line.contains("good.md")
            && line.contains(" → ")),
        "{output}"
    );
}

#[test]
fn lint_keeps_other_skills_diagnostics_after_companion_discovery_fails() {
    let project = Project::new(CLAUDE);
    project.skill("skills/broken/SKILL.md", "broken", "{{ missing_parent }}");
    let nested = "skills/broken/references/SKILL.md";
    project.write(nested, "Nested skill file.\n");
    project.skill("skills/alpha/SKILL.md", "alpha", "Review files.");
    let alpha = "skills/alpha/references/guide.md";
    project.write(alpha, when("params.undefined", "Guide.\n"));
    project.write(COMPANION, "{{ missing_body }}\n");

    let result = project.cmd("lint").assert().code(1);
    let output = stderr(result.get_output());
    let findings: Vec<_> = output
        .lines()
        .filter(|line| line.contains("error[WLT001 "))
        .collect();
    assert_eq!(findings.len(), 4, "{output}");
    for source in [alpha, nested, COMPANION] {
        let context = format!("({source} → claude-code)");
        assert!(
            findings.iter().any(|line| line.ends_with(&context)),
            "{output}"
        );
    }
}

#[test]
fn lint_retains_companion_error_alongside_backend_validation_error() {
    let project = Project::new("targets: {supported: [antigravity]}\n");
    project.write(COMPANION, when("params.undefined", "Guide.\n"));
    project.write(
        "agents/reviewer.md",
        "---\nname: reviewer\ndescription: Reviews files.\ntools: [Read]\n---\nReview files.\n",
    );
    let result = project.cmd("lint").assert().code(1);
    let output = stderr(result.get_output()).replace('\\', "/");
    assert!(
        output.lines().any(|line| line.contains("error[WLC018")
            && line.ends_with("(reviewer → antigravity, agents/reviewer.md)")),
        "{output}"
    );
    assert!(
        output.lines().any(|line| line.contains("error[WLT001")
            && line.ends_with("(skills/review/references/guide.md → antigravity)")),
        "{output}"
    );
}

#[test]
fn lint_only_reports_missing_references_in_known_inventories() {
    let project = Project::new(CLAUDE);
    project.skill(SKILL, "review", "See [guide](references/guide.md).");
    project.write(COMPANION, "Guide.\n");
    project.write("skills/review/references/SKILL.md", "Nested file.\n");
    project.skill(
        "skills/review-extra/SKILL.md",
        "review-extra",
        "See [missing](references/missing.md).",
    );

    let result = project.cmd("lint").assert().code(1);
    let output = stderr(result.get_output());
    assert!(
        output.lines().any(|line| line.contains("error[WLT001 ")
            && line.ends_with("(skills/review/references/SKILL.md → claude-code)")),
        "{output}"
    );
    let reference_findings: Vec<_> = output
        .lines()
        .filter(|line| line.contains("[WLX006 "))
        .collect();
    assert_eq!(reference_findings.len(), 1, "{output}");
    assert!(
        reference_findings[0].contains("references/missing.md"),
        "{output}"
    );
}

#[test]
fn portable_companion_collision_preserves_directory_sidecar_and_zip() {
    for (companion, asset) in [
        (COMPANION, "assets/references/Guide.md"),
        (
            "skills/review/references/café.md",
            "assets/references/cafe\u{301}.md",
        ),
        (
            "skills/review/references/group/guide.md",
            "assets/references/Group",
        ),
    ] {
        let project = Project::new(CLAUDE);
        project.cmd("build").arg("--sourcemap").assert().success();
        project
            .cmd("build")
            .args(["--target", "claude-code", "--zip"])
            .assert()
            .success();
        let before = inventory(&project.scratch.0.join("out"));
        project.write(companion, "Companion author.\n");
        project.write(asset, "Asset author.\n");
        for flags in [&["--sourcemap"][..], &["--target", "claude-code", "--zip"]] {
            let result = project.cmd("build").args(flags).assert().code(1);
            let output: String = stderr(result.get_output())
                .replace('\\', "/")
                .nfd()
                .collect();
            let companion: String = companion.nfd().collect();
            let asset: String = asset.nfd().collect();
            assert!(
                output.lines().any(|line| line.contains("WLP015")
                    && line.contains(&companion)
                    && line.contains(&asset)
                    && line.contains("claude-code")),
                "{output}"
            );
            assert_eq!(inventory(&project.scratch.0.join("out")), before);
        }
    }
}

#[test]
fn archive_directory_alias_reports_both_authored_members() {
    let project = Project::new(CLAUDE);
    let flags = ["--target", "claude-code", "--zip"];
    project.cmd("build").args(flags).assert().success();
    let before = project.read("out/claude-code.zip");
    let companion = "skills/review/references/guides/intro.md";
    let asset = "assets/references/Guides/appendix.md";
    project.write(companion, "Companion author.\n");
    project.write(asset, "Asset author.\n");
    let result = project
        .cmd("build")
        .args(flags)
        .env("NO_GRAPHICS", "1")
        .assert()
        .code(1);
    let output = stderr(result.get_output()).replace('\\', "/");
    assert!(
        output.contains(companion) && output.contains(asset),
        "{output}"
    );
    assert_eq!(project.read("out/claude-code.zip"), before);
}

#[cfg(unix)]
#[test]
fn directory_build_preserves_literal_backslash_in_a_legacy_asset() {
    let project = Project::new(CLAUDE);
    let literal = "references\\guide.md";
    project.write(&format!("assets/{literal}"), "Legacy asset.\n");
    project.write(COMPANION, "Standalone guide.\n");

    project.cmd("build").arg("--sourcemap").assert().success();
    assert_eq!(
        project.read(&format!("out/claude-code/skills/review/{literal}")),
        b"Legacy asset.\n"
    );
    assert_eq!(
        project.read(&format!("out/claude-code/{COMPANION}")),
        b"Standalone guide.\n"
    );
    let preview = project
        .cmd("preview")
        .args(["--target", "claude-code"])
        .assert()
        .success();
    let output = std::str::from_utf8(&preview.get_output().stdout).unwrap();
    assert!(
        output.contains(&format!("# === skills/review/{literal} ===\nLegacy asset.")),
        "{output}"
    );
    assert!(
        output.contains(&format!("# === {COMPANION} ===\nStandalone guide.")),
        "{output}"
    );
}

#[cfg(unix)]
#[test]
fn companion_preserves_literal_path_in_output_sidecar_and_lint() {
    let project = Project::new(CLAUDE);
    let literal = "skills/review/references\\guide.md";
    project.write(literal, "Literal.\n");
    project.write(COMPANION, "Nested.\n");
    project.cmd("build").arg("--sourcemap").assert().success();
    let sidecar = project.sidecar("claude-code");
    for (path, bytes) in [
        (literal, b"Literal.\n".as_slice()),
        (COMPANION, b"Nested.\n".as_slice()),
    ] {
        assert_eq!(
            project.read(&format!("out/claude-code/{path}")),
            bytes,
            "{path}"
        );
        let row = sidecar["files"]
            .as_array()
            .unwrap()
            .iter()
            .find(|row| row["path"] == path)
            .unwrap_or_else(|| panic!("{path}: {sidecar}"));
        assert_eq!(row["sources"][0]["source_path"], path, "{row}");
    }
    for path in [literal, COMPANION] {
        project.write(path, when("params.undefined", "Guide.\n"));
    }
    let result = project.cmd("lint").assert().code(1);
    let output = stderr(result.get_output());
    for path in [literal, COMPANION] {
        assert!(
            output.lines().any(|line| line.contains("error[WLT001 ")
                && line.ends_with(&format!("({path} → claude-code)"))),
            "{output}"
        );
    }
}

#[test]
fn later_fatal_render_retains_the_earlier_host_collision_diagnostic() {
    let project = Project::new(TWO_HOSTS);
    project.cmd("build").arg("--sourcemap").assert().success();
    let before = inventory(&project.scratch.0.join("out"));
    project.write(COMPANION, when("host_is(\"claude-code\")", "Guide.\n"));
    project.write(ASSET, "Asset author.\n");
    project.write(
        "skills/review/references/body.md",
        when("host_is(\"codex\")", "{{ missing_body }}\n"),
    );

    let result = project.cmd("build").arg("--sourcemap").assert().code(1);
    let output = stderr(result.get_output()).replace('\\', "/");
    assert!(
        output.lines().any(|line| line.contains("WLP015")
            && line.contains(COMPANION)
            && line.contains(ASSET)
            && line.contains("claude-code")),
        "{output}"
    );
    assert!(
        output.contains("codex: review/references/body.md"),
        "{output}"
    );
    assert_eq!(inventory(&project.scratch.0.join("out")), before);
}

#[test]
fn first_host_collision_preserves_its_previous_tree_and_sidecar_while_later_host_publishes() {
    let project = Project::new(TWO_HOSTS);
    fs::rename(
        project.scratch.0.join("skills/review"),
        project.scratch.0.join("skills/authored-review"),
    )
    .unwrap();
    project.write(AUTHORED_GUIDE, "Previous Claude guide.\n");
    project
        .cmd("build")
        .args(["--target", "claude-code", "--sourcemap"])
        .assert()
        .success();
    let before = inventory(&project.scratch.0.join("out/claude-code"));
    let map = project.read("out/.weaft/claude-code.sourcemap.json");

    project.skill(
        "skills/authored-review/SKILL.md",
        "review",
        "New skill body.",
    );
    project.write(
        AUTHORED_GUIDE,
        when("host_is(\"claude-code\")", "Collision body.\n"),
    );
    project.write(ASSET, "Surviving asset.\n");
    let result = project.cmd("build").arg("--sourcemap").assert().code(1);
    let output = stderr(result.get_output());
    let output = output.replace('\\', "/");
    assert!(
        output.lines().any(|line| line.contains(AUTHORED_GUIDE)
            && line.contains(ASSET)
            && line.contains("claude-code")),
        "{output}"
    );
    assert_eq!(
        inventory(&project.scratch.0.join("out/claude-code")),
        before
    );
    assert_eq!(project.read("out/.weaft/claude-code.sourcemap.json"), map);
    assert!(
        String::from_utf8(project.read(CODEX_SKILL))
            .unwrap()
            .contains("New skill body.")
    );
    assert_eq!(
        project.read("out/codex/.agents/skills/review/references/guide.md"),
        b"Surviving asset.\n"
    );
    assert_eq!(
        project.sidecar("codex")["omitted"],
        json!([{
            "path": ".agents/skills/review/references/guide.md", "source_path": AUTHORED_GUIDE, "when": "host_is(\"claude-code\")",
        }])
    );
}

#[test]
fn an_ancestor_collision_on_the_second_host_preserves_only_that_hosts_tree_and_sidecar() {
    let project = Project::new(TWO_HOSTS);
    fs::rename(
        project.scratch.0.join("skills/review"),
        project.scratch.0.join("skills/authored-review"),
    )
    .unwrap();
    project.write(AUTHORED_GUIDE, "Previous Codex guide.\n");
    project
        .cmd("build")
        .args(["--target", "codex", "--sourcemap"])
        .assert()
        .success();
    let before = inventory(&project.scratch.0.join("out/codex"));
    let map = project.read("out/.weaft/codex.sourcemap.json");

    project.write(
        AUTHORED_GUIDE,
        when("host_is(\"codex\")", "Conflicting file.\n"),
    );
    let asset = "assets/references/guide.md/child.txt";
    project.write(asset, "Surviving child.\n");
    let result = project.cmd("build").arg("--sourcemap").assert().code(1);
    let output = stderr(result.get_output()).replace('\\', "/");
    assert!(
        output.lines().any(|line| line.contains(AUTHORED_GUIDE)
            && line.contains(asset)
            && line.contains("codex")),
        "{output}"
    );
    assert_eq!(inventory(&project.scratch.0.join("out/codex")), before);
    assert_eq!(project.read("out/.weaft/codex.sourcemap.json"), map);
    assert_eq!(
        project.read("out/claude-code/skills/review/references/guide.md/child.txt"),
        b"Surviving child.\n"
    );
}

#[test]
fn preview_hides_the_host_body_after_a_companion_collision() {
    let project = Project::new(CLAUDE);
    project.skill(SKILL, "review", "Preview skill sentinel.");
    project.write(COMPANION, "Preview companion sentinel.\n");
    project.write(ASSET, "Conflicting asset.\n");

    let result = project
        .cmd("preview")
        .args(["--target", "claude-code"])
        .assert()
        .code(1);
    let output = stderr(result.get_output());
    assert!(output.contains("WLP015"), "{output}");
    let preview = std::str::from_utf8(&result.get_output().stdout).unwrap();
    assert!(!preview.contains("Preview skill sentinel."), "{preview}");
    assert!(
        !preview.contains("Preview companion sentinel."),
        "{preview}"
    );
}

#[test]
fn ordinary_companion_body_render_error_stops_before_a_later_clean_host() {
    let project = Project::new(TWO_HOSTS);
    project.write(COMPANION, "Before.\n");
    project
        .cmd("build")
        .args(["--target", "claude-code", "--sourcemap"])
        .assert()
        .success();
    let before = inventory(&project.scratch.0.join("out/claude-code"));
    let map = project.read("out/.weaft/claude-code.sourcemap.json");
    project.write(
        COMPANION,
        "{% if host.id == 'claude-code' %}{{ missing_name }}{% else %}Ready for {{ host.id }}.{% endif %}\n",
    );

    let result = project.cmd("build").arg("--sourcemap").assert().code(1);
    let output = stderr(result.get_output());
    assert!(
        output.contains("claude-code")
            && output.contains("review/references/guide.md")
            && output.contains("undefined value"),
        "{output}"
    );
    assert_eq!(
        inventory(&project.scratch.0.join("out/claude-code")),
        before
    );
    assert_eq!(project.read("out/.weaft/claude-code.sourcemap.json"), map);
    assert!(!project.exists(CODEX_SKILL));
    assert!(!project.exists("out/.weaft/codex.sourcemap.json"));

    project
        .cmd("build")
        .args(["--target", "codex"])
        .assert()
        .success();
    assert!(project.exists(CODEX_SKILL));
    assert_eq!(
        project.read("out/codex/.agents/skills/review/references/guide.md"),
        b"Ready for codex.\n"
    );
}

const COLLECTION: &str = "targets: {supported: [claude-code]}\nplugins_dir: plugins\nmarketplace: {name: fixture-market, owner: {name: Fixture}}\n";
const EXCLUDED_COMPANION: &str = "plugins/other/skills/authored-other/references/guide.md";
const EXCLUDED_ASSET: &str = "plugins/other/assets/references/guide.md";

fn collection() -> Project {
    let project = Project {
        scratch: Scratch::new(),
    };
    project.write("weaft.yaml", format!("{ROOT}{COLLECTION}"));
    for name in ["chosen", "other"] {
        project.write(
            &format!("plugins/{name}/plugin.yaml"),
            "version: 1.0.0\ndescription: Reviews files.\nauthor: {name: Fixture}\n",
        );
        let source = if name == "other" {
            "authored-other"
        } else {
            name
        };
        project.skill(
            &format!("plugins/{name}/skills/{source}/SKILL.md"),
            name,
            "Review files.",
        );
    }
    project
}

#[test]
fn rejected_skill_override_keeps_its_companion_name_error() {
    let project = collection();
    let skill = "plugins/chosen/skills/chosen/SKILL.md";
    let malformed = "plugins/chosen/skills/chosen/scripts/demo##unknown.sh";
    let sibling = "plugins/other/skills/authored-other/scripts/other##unknown.sh";
    let build = || {
        project
            .cmd("build")
            .args(["--plugin", "chosen"])
            .output()
            .unwrap()
    };
    let host_dir = project.scratch.0.join("out/claude-code");
    let control = build();
    assert!(control.status.success(), "{}", stderr(&control));
    let before = inventory(&host_dir);

    project.write(malformed, "Inert fixture.\n");
    project.write(sibling, "Inert fixture.\n");
    let name_only = build();
    let name_log = stderr(&name_only).replace('\\', "/");
    assert_eq!(name_only.status.code(), Some(1), "{name_log}");
    assert!(!name_log.contains("WLC016"), "{name_log}");
    let names = companion_name_lines(&name_log);
    assert_eq!(names.len(), 1, "{name_log}");
    assert!(
        names[0].contains("[chosen] `claude-code`") && names[0].contains(malformed),
        "{name_log}"
    );

    project.write(
        skill,
        "---\nname: chosen\ndescription: Reviews files.\ntargets:\n  claude-code: {when: {ghost: {allowed_tools: [Read]}}}\n---\nReplacement body.\n",
    );
    let failed = build();
    let log = stderr(&failed).replace('\\', "/");
    assert_eq!(failed.status.code(), Some(1), "{log}");
    let overrides: Vec<_> = log
        .lines()
        .filter(|line| line.starts_with("error[WLC016 "))
        .collect();
    assert_eq!(overrides.len(), 1, "{log}");
    assert!(
        overrides[0].contains("[chosen]")
            && overrides[0].contains("targets.claude-code.when.ghost")
            && overrides[0].ends_with(&format!("(chosen → claude-code, {skill})")),
        "{log}"
    );
    assert_eq!(companion_name_lines(&log), names, "{log}");
    assert!(!log.contains(sibling), "{log}");
    assert_eq!(inventory(&host_dir), before);

    fs::remove_file(project.scratch.0.join(malformed)).unwrap();
    project.skill(skill, "chosen", "Review files.");
    let restored = build();
    assert!(restored.status.success(), "{}", stderr(&restored));
    assert!(
        !stderr(&restored).contains("WLP019"),
        "{}",
        stderr(&restored)
    );
    assert_eq!(inventory(&host_dir), before);
}

#[test]
fn rejected_skill_discovery_error_keeps_later_companion_name_error() {
    let project = collection();
    let later = "plugins/chosen/skills/later/SKILL.md";
    project.skill(later, "later", "Review files.");
    let build = || {
        project
            .cmd("build")
            .args(["--plugin", "chosen"])
            .output()
            .unwrap()
    };
    let host_dir = project.scratch.0.join("out/claude-code");
    let control = build();
    assert!(control.status.success(), "{}", stderr(&control));
    let before = inventory(&host_dir);

    project.write(
        "plugins/chosen/skills/chosen/SKILL.md",
        "---\nname: chosen\ndescription: Reviews files.\ntargets:\n  claude-code: {when: {ghost: {allowed_tools: [Read]}}}\n---\nReview files.\n",
    );
    let nested = "plugins/chosen/skills/chosen/references/SKILL.md";
    let malformed = "plugins/chosen/skills/later/scripts/demo##unknown.sh";
    let excluded = "plugins/other/skills/authored-other/scripts/other##unknown.sh";
    project.write(nested, "Nested fixture.\n");
    project.write(malformed, "Inert fixture.\n");
    project.write(excluded, "Inert fixture.\n");

    let failed = build();
    let log = stderr(&failed).replace('\\', "/");
    assert_eq!(failed.status.code(), Some(1), "{log}");
    let companion_names = companion_name_lines(&log);
    assert_eq!(companion_names.len(), 1, "{log}");
    assert!(
        companion_names[0].contains("[chosen] `claude-code`")
            && companion_names[0].contains(malformed),
        "{log}"
    );
    assert!(
        log.lines().any(|line| line.starts_with("error[WLT001 ")
            && line.contains("[chosen]")
            && line.contains("nested SKILL.md")
            && line.ends_with(&format!("({nested} → claude-code)"))),
        "{log}"
    );
    assert!(log.contains("error[WLC016 "), "{log}");
    assert!(!log.contains(excluded), "{log}");
    assert_eq!(inventory(&host_dir), before);
}

const BAD_FAST_PARAM: &str = "parameter `fast` expects a bool value, got `maybe`";

fn collection_with_bool_parameter() -> Project {
    let project = collection();
    project.write(
        "weaft.yaml",
        format!(
            "{ROOT}{}",
            COLLECTION.replace("[claude-code]", "[codex, claude-code]")
        ),
    );
    project.write(
        "plugins/chosen/plugin.yaml",
        "version: 1.0.0\ndescription: Reviews files.\nauthor: {name: Fixture}\nparameters:\n  fast: {type: bool, default: false}\n",
    );
    project
}

fn malformed_companion_name_control(project: &Project) -> Vec<String> {
    let malformed = "plugins/chosen/skills/chosen/scripts/demo##unknown.sh";
    project.write(malformed, "Inert fixture.\n");
    let bad_name = project
        .cmd("build")
        .args(["--param", "fast=false"])
        .output()
        .unwrap();
    let name_log = stderr(&bad_name).replace('\\', "/");
    assert_eq!(bad_name.status.code(), Some(1), "{name_log}");
    assert!(!name_log.contains(BAD_FAST_PARAM), "{name_log}");
    let name_errors: Vec<_> = name_log
        .lines()
        .filter(|line| line.starts_with("error[WLP019 "))
        .map(str::to_owned)
        .collect();
    assert_eq!(name_errors.len(), 2, "{name_log}");
    for host in ["codex", "claude-code"] {
        assert!(
            name_errors.iter().any(
                |line| line.contains(&format!("[chosen] `{host}`")) && line.contains(malformed)
            ),
            "{name_log}"
        );
    }
    name_errors
}

fn invalid_unit_parameter_control(project: &Project) {
    let bad_param = project
        .cmd("build")
        .args(["--param", "fast=maybe"])
        .output()
        .unwrap();
    let log = stderr(&bad_param);
    assert_eq!(bad_param.status.code(), Some(1), "{log}");
    assert!(
        log.contains(BAD_FAST_PARAM) && !log.contains("WLP019"),
        "{log}"
    );
}

#[test]
fn malformed_companion_name_survives_an_independent_unit_parameter_error() {
    let project = collection_with_bool_parameter();
    project.cmd("build").arg("--sourcemap").assert().success();
    let zip = &["--target", "codex", "--zip"][..];
    project.cmd("build").args(zip).assert().success();
    let out = project.scratch.0.join("out");
    let before = inventory(&out);

    invalid_unit_parameter_control(&project);
    assert_eq!(inventory(&out), before);
    let name_errors = malformed_companion_name_control(&project);
    project.skill(
        "plugins/other/skills/authored-other/SKILL.md",
        "other",
        "Review the updated files.",
    );

    let mut missing = Vec::new();
    for (command, args, host_count) in [
        ("build", &["--sourcemap"][..], 2),
        ("build", zip, 1),
        ("preview", &["--target", "codex"][..], 1),
    ] {
        let result = project
            .cmd(command)
            .args(args)
            .args(["--param", "fast=maybe"])
            .output()
            .unwrap();
        let log = stderr(&result).replace('\\', "/");
        assert_eq!(result.status.code(), Some(1), "{command} {args:?}: {log}");
        assert!(log.contains(BAD_FAST_PARAM), "{command} {args:?}: {log}");
        assert!(
            result.stdout.is_empty(),
            "{}",
            String::from_utf8_lossy(&result.stdout)
        );
        let expected = name_errors
            .iter()
            .filter(|line| host_count == 2 || line.contains("`codex`"))
            .map(String::as_str)
            .collect::<Vec<_>>();
        let actual = log
            .lines()
            .filter(|line| line.starts_with("error[WLP019 "))
            .collect::<Vec<_>>();
        if actual.len() != expected.len() || !expected.iter().all(|line| actual.contains(line)) {
            missing.push(format!("{command} {args:?}: {log}"));
        }
        assert_eq!(inventory(&out), before);
    }
    assert!(
        missing.is_empty(),
        "missing companion name diagnostics\n{}",
        missing.join("\n")
    );
}

fn missing_companion_names(
    result: &Output,
    host: &str,
    plugin: &str,
    paths: &[&str],
) -> Option<String> {
    let log = stderr(result).replace('\\', "/");
    assert_eq!(result.status.code(), Some(1), "{log}");
    assert!(result.stdout.is_empty(), "{result:?}");
    assert!(log.contains(BAD_FAST_PARAM), "{log}");
    let names: Vec<_> = log
        .lines()
        .filter(|line| line.starts_with("error[WLP019 "))
        .collect();
    let context = format!("[{plugin}] `{host}`");
    let matches = names.len() == paths.len()
        && paths.iter().all(|path| {
            names
                .iter()
                .any(|line| line.contains(&context) && line.contains(path))
        });
    (!matches).then_some(log)
}

fn collection_with_merged_sibling() -> Project {
    let project = collection_with_bool_parameter();
    project.write(
        "weaft.yaml",
        format!(
            "{ROOT}{}",
            COLLECTION.replace("[claude-code]", "[agents-md, claude-code]")
        ),
    );
    let chosen = "plugins/chosen/plugin.yaml";
    let other = "plugins/other/plugin.yaml";
    let bool_meta = project.read(chosen);
    project.write(chosen, project.read(other));
    project.write(other, bool_meta);
    project.write(
        "plugins/other/skills/authored-other/SKILL.md",
        "---\nname: other\ndescription: Reviews files.\ntargets: {supported: [agents-md]}\n---\nMERGED SIBLING\n",
    );
    project.write(
        "plugins/other/skills/z-native/SKILL.md",
        "---\nname: native\ndescription: Reviews files.\ntargets: {supported: [claude-code]}\n---\nReview files.\n",
    );
    let preview = project
        .cmd("preview")
        .args(["--plugin", "chosen", "--target", "agents-md"])
        .assert()
        .success();
    assert!(String::from_utf8_lossy(&preview.get_output().stdout).contains("MERGED SIBLING"));
    project
}

fn with_bad_parameter(project: &Project, command: &str, flags: &[&str]) -> Output {
    project
        .cmd(command)
        .args(flags)
        .args(["--param", "fast=maybe"])
        .output()
        .unwrap()
}

#[test]
fn flat_parameter_failure_keeps_companion_name_when_no_skill_renders() {
    let project = Project::new(&format!(
        "{TWO_HOSTS}parameters:\n  fast: {{type: bool, default: false}}\n"
    ));
    let build = ["--target", "codex", "--sourcemap"];
    let zip = ["--target", "codex", "--zip"];
    project.cmd("build").args(build).assert().success();
    project.cmd("build").args(zip).assert().success();
    let out = project.scratch.0.join("out");
    let before = inventory(&out);

    project.write(
        SKILL,
        "---\nname: review\ndescription: Reviews files.\ntargets: {supported: [claude-code]}\n---\nReview files.\n",
    );
    let malformed = "skills/review/scripts/demo##unknown.sh";
    project.write(malformed, "Inert fixture.\n");

    let mut missing = Vec::new();
    for (command, flags) in [
        ("build", &build[..]),
        ("preview", &["--target", "codex"]),
        ("build", &zip),
    ] {
        assert_companion_names_only(
            project
                .cmd(command)
                .args(flags)
                .args(["--param", "fast=false"]),
            "`codex`",
            &[malformed],
        );
        let combined = with_bad_parameter(&project, command, flags);
        let log = stderr(&combined).replace('\\', "/");
        assert_eq!(combined.status.code(), Some(1), "{log}");
        assert!(combined.stdout.is_empty(), "{combined:?}");
        assert!(log.contains(BAD_FAST_PARAM), "{log}");
        let names = companion_name_lines(&log);
        if names.len() != 1 || !names[0].contains("`codex`") || !names[0].contains(malformed) {
            missing.push(format!("{command} {flags:?}: {log}"));
        }
        assert_eq!(inventory(&out), before, "{command} {flags:?}");
    }
    assert!(missing.is_empty(), "{}", missing.join("\n"));
}

#[test]
fn merged_sibling_companion_name_survives_a_parameter_error_under_plugin_filter() {
    let project = collection_with_merged_sibling();
    project.cmd("build").arg("--sourcemap").assert().success();
    let zip = ["--target", "agents-md", "--zip"];
    project.cmd("build").args(zip).assert().success();
    let out = project.scratch.0.join("out");
    let before = inventory(&out);

    let malformed = "plugins/other/skills/authored-other/scripts/merged##unknown.sh";
    project.write(malformed, "Inert fixture.\n");
    let zip_result = with_bad_parameter(&project, "build", &zip);
    assert_eq!(inventory(&out), before);

    let unrelated = "plugins/other/skills/z-native/scripts/excluded##unknown.sh";
    project.write(unrelated, "Inert fixture.\n");
    project.skill(
        "plugins/chosen/skills/chosen/SKILL.md",
        "chosen",
        "Updated review.",
    );
    let preview_result = with_bad_parameter(
        &project,
        "preview",
        &["--plugin", "chosen", "--target", "agents-md"],
    );
    assert_eq!(inventory(&out), before);
    let build_result = with_bad_parameter(&project, "build", &["--plugin", "chosen"]);

    let mut after = inventory(&out);
    after.retain(|path, _| path.contains("agents-md"));
    assert_eq!(
        after,
        before
            .into_iter()
            .filter(|(path, _)| path.contains("agents-md"))
            .collect()
    );
    let mut failures: Vec<_> = [
        ("preview", &preview_result),
        ("build", &build_result),
        ("ZIP", &zip_result),
    ]
    .into_iter()
    .filter_map(|(command, result)| {
        missing_companion_names(result, "agents-md", "other", &[malformed])
            .map(|log| format!("{command}: {log}"))
    })
    .collect();
    assert!(!stderr(&build_result).contains(unrelated));
    let skill = project.read("out/claude-code/plugins/chosen/skills/chosen/SKILL.md");
    if !String::from_utf8_lossy(&skill).contains("Updated review.") {
        failures.push("later Claude Code host did not publish the updated skill".into());
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

#[test]
fn selected_plugins_host_excluded_companion_names_survive_a_parameter_error_once() {
    let project = collection_with_bool_parameter();
    for skill in ["a-earlier", "z-later"] {
        project.write(
            &format!("plugins/chosen/skills/{skill}/SKILL.md"),
            format!("---\nname: {skill}\ndescription: Reviews files.\ntargets: {{supported: [claude-code]}}\n---\nReview files.\n"),
        );
    }
    project.cmd("build").arg("--sourcemap").assert().success();
    let codex = ["--target", "codex"];
    project
        .cmd("build")
        .args(codex)
        .arg("--zip")
        .assert()
        .success();
    let out = project.scratch.0.join("out");
    let before = inventory(&out);
    let malformed = [
        "plugins/chosen/skills/a-earlier/scripts/earlier##unknown.sh",
        "plugins/chosen/skills/z-later/scripts/later##unknown.sh",
    ];
    for path in malformed {
        project.write(path, "Inert fixture.\n");
    }
    let zip_result = with_bad_parameter(&project, "build", &["--target", "codex", "--zip"]);
    assert_eq!(inventory(&out), before);

    project.write(
        "plugins/other/skills/authored-other/scripts/excluded##unknown.sh",
        "Inert fixture.\n",
    );
    let mut failures = Vec::new();
    for command in ["build", "preview"] {
        let result = with_bad_parameter(
            &project,
            command,
            &["--target", "codex", "--plugin", "chosen"],
        );
        if let Some(log) = missing_companion_names(&result, "codex", "chosen", &malformed) {
            failures.push(format!("{command}: {log}"));
        }
        assert_eq!(inventory(&out), before, "{command}");
    }
    if let Some(log) = missing_companion_names(&zip_result, "codex", "chosen", &malformed) {
        failures.push(format!("ZIP: {log}"));
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

#[test]
fn parameter_failure_keeps_host_excluded_names_from_a_later_selected_plugin() {
    let project = collection_with_bool_parameter();
    project.write(
        "plugins/other/plugin.yaml",
        "version: 1.0.0\ndescription: Reviews files.\nauthor: {name: Fixture}\ntargets: {supported: [claude-code]}\n",
    );
    let target = ["--target", "codex"];
    let filtered = [
        "--target", "codex", "--plugin", "chosen", "--plugin", "other",
    ];
    let zip = ["--target", "codex", "--zip"];
    project
        .cmd("build")
        .args(target)
        .arg("--sourcemap")
        .assert()
        .success();
    project.cmd("build").args(zip).assert().success();
    let out = project.scratch.0.join("out");
    let before = inventory(&out);
    project.skill(
        "plugins/chosen/skills/chosen/SKILL.md",
        "chosen",
        "Updated selected skill.",
    );
    let malformed = [
        "plugins/other/skills/authored-other/scripts/later##unknown.sh",
        "plugins/other/skills/authored-other/scripts/another##unknown.sh",
    ];
    for path in malformed {
        project.write(path, "Inert fixture.\n");
    }

    let mut missing = Vec::new();
    for (command, flags) in [
        ("build", &filtered[..]),
        ("preview", &filtered),
        ("build", &zip),
    ] {
        assert_companion_names_only(
            project.cmd(command).args(flags),
            "[other] `codex`",
            &malformed,
        );
        let combined = with_bad_parameter(&project, command, flags);
        if let Some(log) = missing_companion_names(&combined, "codex", "other", &malformed) {
            missing.push(format!("{command} {flags:?}: {log}"));
        }
        assert_eq!(inventory(&out), before);
    }
    assert!(missing.is_empty(), "{}", missing.join("\n"));
}

#[test]
fn parameter_failure_keeps_later_merged_names_without_expanding_the_normal_filter() {
    let project = collection_with_earlier_parameter();
    let zip = ["--target", "agents-md", "--zip"];
    project.cmd("build").arg("--sourcemap").assert().success();
    project.cmd("build").args(zip).assert().success();
    let out = project.scratch.0.join("out");
    let mut before = inventory(&out);
    project.skill(
        "plugins/alpha/skills/first/SKILL.md",
        "first",
        "Updated earlier skill.",
    );
    project.skill(
        "plugins/chosen/skills/chosen/SKILL.md",
        "chosen",
        "Updated healthy skill.",
    );

    let malformed = "plugins/other/skills/authored-other/scripts/merged##unknown.sh";
    project.write(malformed, "Inert fixture.\n");
    assert_companion_names_only(
        project.cmd("build").args(zip),
        "[other] `agents-md`",
        &[malformed],
    );
    assert_eq!(inventory(&out), before);
    let combined_zip = with_bad_parameter(&project, "build", &zip);
    assert_eq!(inventory(&out), before);

    let unrelated = add_unrelated_companion(&project);
    let filter = ["--plugin", "alpha", "--plugin", "chosen"];
    let combined_preview = with_bad_parameter(&project, "preview", &filter);
    assert_eq!(inventory(&out), before);
    let combined_build = with_bad_parameter(&project, "build", &filter);

    let mut after = inventory(&out);
    for entries in [&mut before, &mut after] {
        entries.retain(|path, _| path.contains("agents-md"));
    }
    assert_eq!(after, before);
    let healthy = project.read("out/claude-code/plugins/chosen/skills/chosen/SKILL.md");
    let mut failures = Vec::new();
    if !String::from_utf8_lossy(&healthy).contains("Updated healthy skill.") {
        failures.push("later Claude Code host did not publish the updated skill".into());
    }
    for (command, result) in [
        ("ZIP", combined_zip),
        ("preview", combined_preview),
        ("build", combined_build),
    ] {
        if let Some(log) = missing_companion_names(&result, "agents-md", "other", &[malformed]) {
            failures.push(format!("{command}: {log}"));
        }
        assert!(!stderr(&result).contains(unrelated), "{result:?}");
    }

    failures.extend(filtered_merged_contributor_failures(&project, &filter));
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

fn collection_with_earlier_parameter() -> Project {
    let project = collection_with_merged_sibling();
    project.write(
        "plugins/other/plugin.yaml",
        project.read("plugins/chosen/plugin.yaml"),
    );
    project.write(
        "plugins/alpha/plugin.yaml",
        "version: 1.0.0\ndescription: Reviews files.\nauthor: {name: Fixture}\ntargets: {supported: [agents-md]}\nparameters:\n  fast: {type: bool, default: false}\n",
    );
    project.skill(
        "plugins/alpha/skills/first/SKILL.md",
        "first",
        "Initial earlier skill.",
    );
    project
}

fn add_unrelated_companion(project: &Project) -> &'static str {
    project.write(
        "plugins/unrelated/plugin.yaml",
        project.read("plugins/other/plugin.yaml"),
    );
    project.write(
        "plugins/unrelated/skills/unrelated/SKILL.md",
        "---\nname: unrelated\ndescription: Reviews files.\ntargets: {supported: [claude-code]}\n---\nUnrelated skill.\n",
    );
    let unrelated = "plugins/unrelated/skills/unrelated/scripts/unrelated##unknown.sh";
    project.write(unrelated, "Inert fixture.\n");
    unrelated
}

fn filtered_merged_contributor_failures(project: &Project, filter: &[&str]) -> Vec<String> {
    let mut failures = Vec::new();
    for command in ["build", "preview", "lint"] {
        for params in [&[][..], &["--param", "fast=true"][..]] {
            if command == "lint" && !params.is_empty() {
                continue;
            }
            let result = project
                .cmd(command)
                .args(filter)
                .args(params)
                .output()
                .unwrap();
            let log = stderr(&result);
            if !result.status.success() || log.contains("WLP019") {
                failures.push(format!("filtered {command} {params:?}: {log}"));
            } else if command == "preview" {
                assert!(
                    String::from_utf8_lossy(&result.stdout).contains("MERGED SIBLING"),
                    "{result:?}"
                );
            } else if command == "build" {
                assert!(
                    String::from_utf8_lossy(&project.read("out/agents-md/AGENTS.md"))
                        .contains("MERGED SIBLING")
                );
            }
        }
    }
    failures
}

fn assert_companion_names_only(command: &mut Command, owner: &str, paths: &[&str]) {
    let names_only = command.output().unwrap();
    assert_eq!(names_only.status.code(), Some(1), "{names_only:?}");
    let log = stderr(&names_only);
    assert!(!log.contains(BAD_FAST_PARAM), "{log}");
    let names = companion_name_lines(log);
    assert_eq!(names.len(), paths.len(), "{log}");
    for path in paths {
        assert!(
            names
                .iter()
                .any(|line| line.contains(owner) && line.contains(*path)),
            "{log}"
        );
    }
}

fn companion_name_lines(log: &str) -> Vec<&str> {
    log.lines()
        .filter(|line| line.starts_with("error[WLP019 "))
        .collect()
}

#[test]
fn excluded_plugin_reserves_companion_claims_without_evaluating_them() {
    assert_excluded_companion_collision("params.unknown");
}

#[test]
fn excluded_plugin_reserves_even_a_false_companion_claim() {
    assert_excluded_companion_collision("host_is(\"codex\")");
}

fn assert_excluded_companion_collision(expr: &str) {
    let project = collection();
    project.write(EXCLUDED_COMPANION, when(expr, "{{ broken"));
    project.write(EXCLUDED_ASSET, "Existing asset.\n");
    let result = project
        .cmd("build")
        .args(["--plugin", "chosen"])
        .assert()
        .code(1);
    let output = stderr(result.get_output()).replace('\\', "/");
    assert!(
        output.lines().any(|line| line.contains(EXCLUDED_COMPANION)
            && line.contains(EXCLUDED_ASSET)
            && line.contains("WLP015")),
        "{expr}: {output}"
    );
    assert!(!output.contains("undefined"), "{expr}: {output}");
    assert!(!project.exists("out/claude-code"), "{expr}");
}

#[test]
fn included_false_companion_cannot_collide_with_an_existing_asset() {
    let project = collection();
    project.write(EXCLUDED_COMPANION, when("host_is(\"codex\")", "{{ broken"));
    project.write(EXCLUDED_ASSET, "Existing asset.\n");
    project.cmd("build").assert().success();
    let output = inventory(&project.scratch.0.join("out/claude-code"));
    let matching: Vec<_> = output
        .iter()
        .filter(|(path, _)| path.ends_with("skills/other/references/guide.md"))
        .map(|(_, bytes)| bytes.as_deref())
        .collect();
    assert_eq!(
        matching,
        [Some(b"Existing asset.\n".as_slice())],
        "{output:?}"
    );
}

#[test]
fn included_companion_collision_preserves_collection_directory_and_sidecar() {
    let project = collection();
    project.write(EXCLUDED_COMPANION, "Previous guide.\n");
    project.cmd("build").arg("--sourcemap").assert().success();
    let before = inventory(&project.scratch.0.join("out/claude-code"));
    let map = project.read("out/.weaft/claude-code.sourcemap.json");
    assert_eq!(
        before["plugins/other/skills/other/references/guide.md"].as_deref(),
        Some(b"Previous guide.\n".as_slice())
    );

    project.write(EXCLUDED_COMPANION, "New companion guide.\n");
    project.write(EXCLUDED_ASSET, "Conflicting asset.\n");
    let result = project.cmd("build").arg("--sourcemap").assert().code(1);
    let output = stderr(result.get_output()).replace('\\', "/");
    assert!(
        output.lines().any(|line| line.contains(EXCLUDED_COMPANION)
            && line.contains(EXCLUDED_ASSET)
            && line.contains("claude-code")
            && line.contains("WLP015")),
        "{output}"
    );
    assert_eq!(
        inventory(&project.scratch.0.join("out/claude-code")),
        before
    );
    assert_eq!(project.read("out/.weaft/claude-code.sourcemap.json"), map);
}

#[test]
fn unselected_plugin_conditions_are_not_evaluated_on_filtered_build_or_preview() {
    let project = collection();
    project.write(EXCLUDED_COMPANION, when("params.unknown", "{{ broken"));
    project
        .cmd("build")
        .args(["--plugin", "chosen"])
        .assert()
        .success();
    let result = project
        .cmd("preview")
        .args(["--plugin", "chosen", "--target", "claude-code"])
        .assert()
        .success();
    let preview = std::str::from_utf8(&result.get_output().stdout).unwrap();
    assert!(preview.contains("skills/chosen/SKILL.md"), "{preview}");
    assert!(!preview.contains("skills/other/"), "{preview}");
}

#[test]
fn large_standalone_companions_are_outside_skill_tokens_and_the_codex_instruction_cap() {
    let project = Project::new(TWO_HOSTS);
    let bytes = b"data\n".repeat(32_768);
    project.write("skills/review/data/blob.txt", &bytes);
    let long_body = "word iteration breaks token limits\n".repeat(9_000);
    project.write(COMPANION, format!("{{{{ host.id }}}}\n{long_body}"));
    let result = project.cmd("lint").arg("--strict").assert().success();
    assert!(
        !stderr(result.get_output()).contains("WLB001"),
        "{:?}",
        result.get_output()
    );
    project.cmd("build").assert().success();
    assert_eq!(
        project.read(&format!("out/claude-code/{COMPANION}")),
        format!("claude-code\n{long_body}").as_bytes()
    );
    assert_eq!(
        project.read("out/codex/.agents/skills/review/data/blob.txt"),
        bytes
    );
    let instructions = "instructions/limits.md";
    let header = "---\nname: limits\ndescription: Workspace instructions.\n---\n";
    project.write(instructions, format!("{header}{}\n", "a".repeat(32_767)));
    project.cmd("build").assert().success();
    let at_limit = project.read("out/codex/AGENTS.md");
    assert_eq!(at_limit.len(), 32_768);

    project.write(instructions, format!("{header}{}\n", "a".repeat(32_768)));
    let result = project.cmd("build").assert().code(1);
    let output = stderr(result.get_output());
    assert!(
        output.contains("WLB003") && output.contains("AGENTS.md"),
        "{output}"
    );
}

#[test]
fn dropped_package_skill_retains_its_parent_warning_without_a_sidecar() {
    let project = collection();
    project.write(
        "weaft.yaml",
        format!("{ROOT}{}", COLLECTION.replace("claude-code", "antigravity")),
    );
    project.write(EXCLUDED_COMPANION, when("params.unknown", "{{ broken"));
    let result = project
        .cmd("build")
        .args(["--target", "antigravity", "--sourcemap"])
        .assert()
        .success();
    let output = stderr(result.get_output());
    assert!(
        output.lines().any(|line| line.starts_with("warning[")
            && line.contains("other")
            && line.contains("antigravity")),
        "{output}"
    );
    assert!(!output.contains("companion-skipped"), "{output}");
    assert!(!project.exists("out/.weaft/antigravity.sourcemap.json"));
}
