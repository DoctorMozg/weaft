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
