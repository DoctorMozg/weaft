//! Rendered host-family selection through weaft's public CLI.

use assert_cmd::Command;

use serde_json::Value;

use std::fs;

use std::path::Path;

use crate::support::Scratch;
use crate::support::zip::files::write;

use crate::support::template_imports::flat_stderr;
use crate::support::weaft;
use crate::support::zip::read_stored_zip;

const CLAUDE: &str = "claude-code";

const CODEX: &str = "codex";

const SKILL: &str = "skills/authored/SKILL.md";

const EMITTED_SKILL: &str = "skills/review/SKILL.md";

const SKILL_HEADER: &str = "---\nname: review\ndescription: Canonical description.\ntargets:\n  claude-code: {allowed_tools: [Read]}\n---\n";

const MANIFEST: &str = "name: rendered-fixture\nversion: 0.1.0\nplugins_dir: plugins\ntargets: {supported: [claude-code, codex]}\nmarketplace: {name: fixture-market, owner: {name: Fixture}}\nparameters:\n  t3: {type: bool, default: false}\n";

#[test]
fn authoring_lint_recognizes_logical_reference_names() {
    let project = Project::new();
    project.write(
        "weaft.yaml",
        format!("{MANIFEST}lint: {{profiles: [authoring]}}\n"),
    );
    project.skill("See [details](references/details.md).\n");
    for (name, body) in [
        ("details.md", "Default detail."),
        ("details##codex.md", "Codex detail."),
        ("unused##codex.md", "Unreferenced detail."),
    ] {
        project.plugin(&format!("skills/authored/references/{name}"), body);
    }
    let lint = project.cmd("lint").output().unwrap();
    assert!(
        lint.status.success(),
        "{}",
        String::from_utf8_lossy(&lint.stderr)
    );
    let diagnostics = String::from_utf8_lossy(&lint.stderr);
    assert!(
        diagnostics.contains("Reference `references/unused##codex.md` is unreferenced"),
        "{diagnostics}"
    );
    assert!(
        !diagnostics.contains("Reference `references/details##codex.md` is unreferenced"),
        "{diagnostics}"
    );
}

struct Project {
    scratch: Scratch,
}

impl Project {
    fn new() -> Self {
        let project = Self {
            scratch: Scratch::new(),
        };
        project.write("weaft.yaml", MANIFEST);
        project.plugin(
            "plugin.yaml",
            "version: 1.0.0\ndescription: Reviews files.\nauthor: {name: Fixture}\n",
        );
        project.skill("Review the files.\n");
        project
    }

    fn root(&self) -> &Path {
        &self.scratch
    }

    fn write(&self, path: &str, content: impl AsRef<[u8]>) {
        write(&self.root().join(path), content);
    }

    fn plugin(&self, path: &str, content: impl AsRef<[u8]>) {
        self.write(&format!("plugins/review/{path}"), content);
    }

    fn skill(&self, body: &str) {
        self.plugin(SKILL, format!("{SKILL_HEADER}{body}"));
    }

    fn cmd(&self, subcommand: &str) -> Command {
        let mut cmd = weaft();
        cmd.current_dir(self.root()).arg(subcommand);
        if subcommand == "build" {
            cmd.args(["--out", "out"]);
        }
        cmd
    }

    fn output(&self, host: &str, path: &str) -> String {
        fs::read_to_string(
            self.root()
                .join("out")
                .join(host)
                .join("plugins/review")
                .join(path),
        )
        .unwrap_or_else(|error| panic!("read {host}/{path}: {error}"))
    }

    fn emitted(&self, host: &str, path: &str) -> bool {
        self.root()
            .join("out")
            .join(host)
            .join("plugins/review")
            .join(path)
            .exists()
    }

    fn source_path(&self, host: &str, path: &str) -> String {
        let map = fs::read(
            self.root()
                .join(format!("out/.weaft/{host}.sourcemap.json")),
        )
        .unwrap();
        let root: Value = serde_json::from_slice(&map).unwrap();
        let path = format!("plugins/review/{path}");
        let entry = root["files"]
            .as_array()
            .unwrap()
            .iter()
            .find(|entry| entry["path"] == path)
            .unwrap_or_else(|| panic!("no source map for {path}: {root}"));
        entry["sources"][0]["source_path"]
            .as_str()
            .unwrap()
            .to_owned()
    }
}

fn assert_selected(body: &str, selected: &str, unselected: &str) {
    assert!(body.contains(selected), "expected {selected}: {body}");
    assert!(
        !body.contains(unselected),
        "unexpected {unselected}: {body}"
    );
}

#[test]
fn logical_skill_include_uses_host_body_and_canonical_metadata() {
    let project = Project::new();
    project.skill("{% include 'phases/body.md' %}\n");
    project.plugin(
        "skills/authored/phases/body.md",
        "FALLBACK BODY for {{ skill.name }}.\n",
    );
    project.plugin(
        "skills/authored/phases/body##codex.md",
        "CODEX BODY for {{ skill.name }}.\n{% include 'phases/leaf.md' %}\n",
    );
    project.plugin("skills/authored/phases/leaf.md", "TRANSITIVE INCLUDE\n");

    project.cmd("build").arg("--sourcemap").assert().success();
    let claude = project.output(CLAUDE, EMITTED_SKILL);
    let codex = project.output(CODEX, EMITTED_SKILL);
    assert_selected(&claude, "FALLBACK BODY for review", "CODEX BODY");
    assert_selected(&codex, "CODEX BODY for review", "FALLBACK BODY");
    assert!(codex.contains("TRANSITIVE INCLUDE"), "{codex}");
    for body in [&claude, &codex] {
        assert!(body.contains("Canonical description."), "{body}");
    }
    assert!(
        claude.contains("allowed-tools:") && claude.contains("Read"),
        "{claude}"
    );
    assert!(!codex.contains("allowed-tools:"), "{codex}");
    for host in [CLAUDE, CODEX] {
        for name in ["body.md", "body##codex.md", "leaf.md"] {
            assert!(
                !project.emitted(host, &format!("skills/review/phases/{name}")),
                "{host}: {name}"
            );
        }
        assert_eq!(
            project.source_path(host, EMITTED_SKILL),
            format!("plugins/review/{SKILL}")
        );
    }
}

fn packaged_variants() -> Project {
    let project = Project::new();
    project.plugin("README.md.j2", "FALLBACK README {{ plugin.name }}\n");
    project.plugin("README.md##codex.j2", "CODEX README {{ plugin.name }}\n");
    project.plugin(
        "references/guide.md",
        "FALLBACK REFERENCE {{ plugin.name }}\n",
    );
    project.plugin(
        "references/guide##codex.md",
        "CODEX REFERENCE {{ plugin.name }}\n",
    );
    project.plugin("shared/index.md", "{% include 'references/guide.md' %}\n");
    project
}

#[test]
fn rendered_package_variants_keep_logical_output_and_authored_provenance() {
    let project = packaged_variants();
    project.cmd("build").arg("--sourcemap").assert().success();
    for (host, chosen, other) in [(CLAUDE, "FALLBACK", "CODEX"), (CODEX, "CODEX", "FALLBACK")] {
        assert_selected(
            &project.output(host, "README.md"),
            &format!("{chosen} README review"),
            other,
        );
        for path in ["references/guide.md", "shared/index.md"] {
            assert_selected(
                &project.output(host, path),
                &format!("{chosen} REFERENCE review"),
                other,
            );
        }
        assert!(!project.emitted(host, "README.md##codex.j2"));
        assert!(!project.emitted(host, "references/guide##codex.md"));
    }
    for (logical, authored) in [
        ("README.md", "README.md##codex.j2"),
        ("references/guide.md", "references/guide##codex.md"),
    ] {
        assert_eq!(
            project.source_path(CODEX, logical),
            format!("plugins/review/{authored}")
        );
    }
}

#[test]
fn host_zip_and_source_bundle_distinguish_logical_and_authored_names() {
    let project = packaged_variants();
    project
        .cmd("build")
        .args(["--target", CODEX, "--zip"])
        .assert()
        .success();
    let host = read_stored_zip(&project.root().join("out/codex.zip"));
    assert!(host.keys().all(|name| !name.contains("##")), "{host:?}");
    for (path, marker) in [
        ("README.md", "CODEX README review"),
        ("references/guide.md", "CODEX REFERENCE review"),
    ] {
        let body =
            String::from_utf8_lossy(host[&format!("plugins/review/{path}")].as_deref().unwrap());
        assert_selected(&body, marker, "FALLBACK");
    }

    let scratch = Scratch::new();
    let archive = scratch.join("source.zip");
    weaft()
        .args(["bundle-source", "--out"])
        .arg(&archive)
        .arg(project.root())
        .assert()
        .success();
    let source = read_stored_zip(&archive);
    for path in [
        "README.md.j2",
        "README.md##codex.j2",
        "references/guide.md",
        "references/guide##codex.md",
    ] {
        let path = format!("plugins/review/{path}");
        assert_eq!(
            source[&path].as_deref(),
            Some(fs::read(project.root().join(&path)).unwrap().as_slice()),
            "{path}"
        );
    }
}

#[test]
fn false_condition_on_selected_variant_omits_it_without_falling_back() {
    let project = Project::new();
    project.plugin("references/guarded.md", "FALLBACK SHOULD NOT SHIP\n");
    project.plugin(
        "references/guarded##codex.md",
        "---\nwhen: params.t3\n---\nCODEX GUARDED BODY\n",
    );

    project
        .cmd("build")
        .args(["--target", CODEX, "--sourcemap"])
        .assert()
        .success();
    assert!(!project.emitted(CODEX, "references/guarded.md"));
    let map = fs::read_to_string(project.root().join("out/.weaft/codex.sourcemap.json")).unwrap();
    let map: Value = serde_json::from_str(&map).unwrap();
    let omitted = map["omitted"].as_array().unwrap();
    assert!(
        omitted
            .iter()
            .any(|item| item["source_path"] == "plugins/review/references/guarded##codex.md"),
        "{map}"
    );

    project
        .cmd("build")
        .args(["--target", CODEX, "--param", "t3=true"])
        .assert()
        .success();
    let body = project.output(CODEX, "references/guarded.md");
    assert_selected(&body, "CODEX GUARDED BODY", "FALLBACK SHOULD NOT SHIP");
}

#[test]
fn direct_marked_include_is_rejected_even_on_its_host() {
    let project = Project::new();
    project.skill("{% include 'phases/body##codex.md' %}\n");
    project.plugin(
        "skills/authored/phases/body##codex.md",
        "UNAUTHORIZED DIRECT MARKER\n",
    );
    for host in [CLAUDE, CODEX] {
        let result = project
            .cmd("preview")
            .args(["--target", host])
            .output()
            .unwrap();
        let log = String::from_utf8_lossy(&result.stderr);
        assert_eq!(result.status.code(), Some(1), "{host}: {log}");
        assert!(
            log.contains("WLP019") && log.contains("body##codex.md"),
            "{host}: {log}"
        );
        assert!(
            result.stdout.is_empty(),
            "{host}: {}",
            String::from_utf8_lossy(&result.stdout)
        );
    }
}

#[test]
fn raw_readme_conflicts_with_rendered_family() {
    let project = Project::new();
    project.plugin("README.md", "Plain README\n");
    project.plugin("README.md##codex.j2", "Rendered README\n");
    let result = project
        .cmd("build")
        .args(["--target", CODEX])
        .output()
        .unwrap();
    assert_eq!(result.status.code(), Some(1));
    assert!(
        flat_stderr(&result).contains("plugin `review`: choose either README.md or README.md.j2"),
        "{}",
        flat_stderr(&result)
    );
    assert!(!project.emitted(CODEX, "README.md"));
}

#[test]
fn variant_skill_entry_point_is_still_rejected() {
    let project = Project::new();
    project.plugin(
        "skills/authored/SKILL##codex.md",
        "Noncanonical entry point\n",
    );
    let result = project
        .cmd("build")
        .args(["--target", CODEX])
        .output()
        .unwrap();
    let log = String::from_utf8_lossy(&result.stderr);
    assert_eq!(result.status.code(), Some(1), "{log}");
    assert!(
        log.contains("WLP019") && log.contains("SKILL##codex.md"),
        "{log}"
    );
    assert!(!project.emitted(CODEX, EMITTED_SKILL));
}

#[test]
fn project_fragment_family_shadows_local_file_on_all_hosts() {
    let project = Project::new();
    project.skill("{% include 'fragments/body.j2' %}\n");
    project.plugin("skills/authored/fragments/body.j2", "LOCAL SHADOW\n");
    project.write("fragments/body##codex.j2", "PROJECT CODEX BODY\n");

    project
        .cmd("build")
        .args(["--target", CODEX])
        .assert()
        .success();
    assert_selected(
        &project.output(CODEX, EMITTED_SKILL),
        "PROJECT CODEX BODY",
        "LOCAL SHADOW",
    );
    let claude = project
        .cmd("preview")
        .args(["--target", CLAUDE])
        .output()
        .unwrap();
    let log = String::from_utf8_lossy(&claude.stderr);
    assert_eq!(claude.status.code(), Some(1), "{log}");
    assert!(
        log.contains("template not found") && log.contains("fragments/") && log.contains("body.j2"),
        "{log}"
    );
    assert!(
        claude.stdout.is_empty(),
        "{}",
        String::from_utf8_lossy(&claude.stdout)
    );
}

#[test]
fn absent_standalone_sibling_reports_missing_variant_without_emitting_it() {
    let project = Project::new();
    project.plugin("references/optional##codex.md", "CODEX REFERENCE\n");

    let claude = project
        .cmd("build")
        .args(["--target", CLAUDE])
        .output()
        .unwrap();
    let log = String::from_utf8_lossy(&claude.stderr);
    assert!(claude.status.success(), "{log}");
    assert!(
        log.contains("WLP020") && log.contains("references/optional.md"),
        "{log}"
    );
    assert!(!project.emitted(CLAUDE, "references/optional.md"));
    project
        .cmd("build")
        .args(["--target", CODEX])
        .assert()
        .success();
    assert!(
        project
            .output(CODEX, "references/optional.md")
            .contains("CODEX REFERENCE")
    );
}

#[test]
fn lint_counts_parameters_used_only_by_variant_include() {
    let project = Project::new();
    project.skill("{% include 'phases/body.md' %}\n");
    project.plugin("skills/authored/phases/body.md", "FALLBACK BODY\n");
    project.plugin(
        "skills/authored/phases/body##codex.md",
        "CODEX BODY {{ params.t3 }}\n",
    );

    let lint = project.cmd("lint").output().unwrap();
    let log = String::from_utf8_lossy(&lint.stderr);
    assert!(lint.status.success(), "{log}");
    assert!(!log.contains("WLT002"), "{log}");

    // Control: when the variant does not read `t3`, the same lint reports it as unused.
    project.plugin(
        "skills/authored/phases/body##codex.md",
        "CODEX BODY without parameters\n",
    );
    let control = project.cmd("lint").output().unwrap();
    let log = String::from_utf8_lossy(&control.stderr);
    assert!(
        log.contains(
            "warning[WLT002 unused-parameter]: parameter `t3` is declared but never referenced"
        ),
        "{log}"
    );
    project.plugin(
        "skills/authored/phases/body##codex.md",
        "CODEX BODY {{ params.t3 }}\n",
    );
    let tokens = project
        .cmd("tokens")
        .args(["--target", CODEX])
        .output()
        .unwrap();
    assert!(
        tokens.status.success(),
        "{}",
        String::from_utf8_lossy(&tokens.stderr)
    );
}

#[test]
fn selected_render_error_points_at_authored_sibling() {
    let project = Project::new();
    project.plugin("references/guide.md", "VALID FALLBACK\n");
    project.plugin("references/guide##codex.md", "{% if %}\n");

    project
        .cmd("build")
        .args(["--target", CLAUDE])
        .assert()
        .success();
    assert!(
        project
            .output(CLAUDE, "references/guide.md")
            .contains("VALID FALLBACK")
    );
    let codex = project
        .cmd("preview")
        .args(["--target", CODEX])
        .output()
        .unwrap();
    let log = String::from_utf8_lossy(&codex.stderr);
    assert_eq!(codex.status.code(), Some(1), "{log}");
    assert!(
        log.contains("syntax error") && log.contains("guide##codex.md"),
        "{log}"
    );
    assert!(codex.stdout.is_empty(), "{codex:?}");
}

#[test]
fn reached_when_header_is_rejected_by_include_but_allowed_in_import() {
    let project = Project::new();
    project.plugin("skills/authored/phases/body.md", "FALLBACK BODY\n");
    project.plugin(
        "skills/authored/phases/body##codex.md",
        "---\nwhen: params.t3\n---\n{% macro message() %}CODEX MACRO{% endmacro %}\n",
    );
    project.skill("{% include 'phases/body.md' %}\n");

    let include = project
        .cmd("preview")
        .args(["--target", CODEX])
        .output()
        .unwrap();
    assert_eq!(include.status.code(), Some(1));
    let log = flat_stderr(&include);
    assert!(
        log.contains(
            "template render failed for codex: review invalid operation: included template \
             `phases/body.md` declares `when:`; use a caller-side {% if %} guard instead"
        ),
        "{log}"
    );

    project.skill("{% from 'phases/body.md' import message %}\n{{ message() }}\n");
    project
        .cmd("build")
        .args(["--target", CODEX])
        .assert()
        .success();
    assert_selected(
        &project.output(CODEX, EMITTED_SKILL),
        "CODEX MACRO",
        "FALLBACK BODY",
    );
}

#[cfg(unix)]
#[test]
fn unmarked_alias_cannot_open_marked_template() {
    let project = Project::new();
    project.skill("{% include 'phases/alias.md' %}\n");
    project.plugin("skills/authored/phases/body##codex.md", "MARKED BODY\n");
    std::os::unix::fs::symlink(
        "body##codex.md",
        project
            .root()
            .join("plugins/review/skills/authored/phases/alias.md"),
    )
    .unwrap();

    for host in [CLAUDE, CODEX] {
        let result = project
            .cmd("preview")
            .args(["--target", host])
            .output()
            .unwrap();
        let log = String::from_utf8_lossy(&result.stderr);
        assert_eq!(result.status.code(), Some(1), "{host}: {log}");
        assert!(
            log.contains("WLP019") && log.contains("body##codex.md"),
            "{host}: {log}"
        );
        assert!(result.stdout.is_empty(), "{host}: {result:?}");
    }
}
