//! Machine formats through the CLI, including their preservation of the text log.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use crate::support::Project;

/// A duplicate nested key makes YAML report its parent key verbatim.
const MULTILINE_YAML: &str =
    "---\n\"percent%: comma,\\nnext\\rline\":\n     x: 1\n     x: 2\n---\n";

/// A fatal empty scan still reports a previously discovered notice in text.
const FATAL_NOTICES: &str = concat!(
    "warning[WLF003 config-notice]: `.weaft-lint.toml` was ignored. ",
    "Use `weaft-lint.toml` to configure weaft-lint.\n",
    "  --> weaft-lint.toml\n",
    "0 errors, 1 warning in 0 files\n",
);

/// Exercise a multiline error with coordinates and a config warning without them.
fn findings_tree() -> Project {
    let tree = Project::new();
    tree.git_dir(".");
    tree.file(".claude/agents/example.md", MULTILINE_YAML);
    tree.file(".weaft-lint.toml", "ignored configuration");
    tree
}

#[test]
fn json_preserves_v1_key_order_and_multiline_diagnostics() {
    let tree = findings_tree();
    let result = tree.cmd().args(["--format", "json"]).assert().code(1);
    let stdout = std::str::from_utf8(&result.get_output().stdout).unwrap();
    insta::assert_snapshot!("json_v1", stdout);
}

#[test]
fn github_escapes_multiline_annotations_and_appends_the_full_text_log() {
    let tree = findings_tree();
    let result = tree.cmd().args(["--format", "github"]).assert().code(1);
    let stdout = std::str::from_utf8(&result.get_output().stdout).unwrap();
    let default = tree.cmd().assert().code(1);

    let (_, rest) = stdout.split_once('\n').unwrap();
    let (_, text_log) = rest.split_once('\n').unwrap();
    assert_eq!(text_log.as_bytes(), default.get_output().stdout);
    insta::assert_snapshot!("github", stdout);
}

#[cfg(unix)]
#[test]
fn github_escapes_separators_in_file_properties() {
    let tree = Project::new();
    tree.git_dir(".");
    tree.file(".claude/agents/100%:review,\r\nextra.md", MULTILINE_YAML);

    let result = tree.cmd().args(["--format", "github"]).assert().code(1);
    let stdout = std::str::from_utf8(&result.get_output().stdout).unwrap();

    assert!(stdout.starts_with(concat!(
        "::error file=.claude/agents/100%25%3Areview%2C%0D%0Aextra.md,",
        "line=3,col=6,title=WLS004 yaml-parse::",
        "Invalid YAML frontmatter: percent%25: comma,%0Anext%0Dline:"
    )));
}

#[test]
fn text_default_keeps_fatal_configuration_notices() {
    let tree = Project::new();
    tree.git_dir(".");
    tree.file(".weaft-lint.toml", "ignored configuration");

    tree.cmd().assert().code(2).stdout(FATAL_NOTICES);
}

#[test]
fn explicit_text_preserves_output_and_exit_codes() {
    let tree = Project::new();
    tree.git_dir(".");
    tree.file(".weaft-lint.toml", "ignored configuration");

    for (args, code) in [(&["--allow-empty"][..], 0), (&[][..], 2)] {
        let default = tree.cmd().args(args).assert().code(code);
        let explicit = tree
            .cmd()
            .args(["--format", "text"])
            .args(args)
            .assert()
            .code(code);
        assert_eq!(default.get_output().stdout, FATAL_NOTICES.as_bytes());
        assert_eq!(explicit.get_output().stdout, default.get_output().stdout);
        assert_eq!(explicit.get_output().stderr, default.get_output().stderr);
    }

    let findings = findings_tree();
    let default = findings.cmd().assert().code(1);
    let explicit = findings.cmd().args(["--format", "text"]).assert().code(1);
    let text = std::str::from_utf8(&default.get_output().stdout).unwrap();
    assert!(text.starts_with("error[WLS004 yaml-parse]: "), "{text}");
    assert!(text.ends_with("1 error, 1 warning in 1 file\n"), "{text}");
    assert_eq!(explicit.get_output().stdout, default.get_output().stdout);
    assert_eq!(explicit.get_output().stderr, default.get_output().stderr);
}

#[test]
fn github_uses_the_final_annotation_level_and_exit_code_under_strict() {
    let tree = Project::new();
    tree.git_dir(".");
    tree.file(".claude/skills/example/SKILL.md", MULTILINE_YAML);

    for (args, level, code) in [
        (&[][..], "::warning ", 0),
        (&["--strict"][..], "::error ", 1),
    ] {
        let output = tree
            .cmd()
            .args(["--format", "github"])
            .args(args)
            .assert()
            .code(code);
        let stdout = std::str::from_utf8(&output.get_output().stdout).unwrap();
        assert!(stdout.starts_with(level));
    }
}

#[test]
fn github_tool_errors_exit_two() {
    use predicates::prelude::*;

    let tree = Project::new();
    tree.git_dir(".");
    tree.cmd()
        .args(["--format", "github"])
        .assert()
        .code(2)
        .stderr(predicate::str::contains("no files found"));
}

#[test]
fn github_neutralizes_markers_in_the_plain_log_only() {
    // These incomplete synthetic markers have no command names or terminators.
    let tree = Project::new();
    tree.git_dir(".");
    tree.file(
        ".claude/agents/example.md",
        "---\n\"one##[two\\n:: three\\r\\t:: four and :: five\":\n  x: 1\n  x: 2\n---\n",
    );

    let text = tree.cmd().assert().code(1);
    let plain = std::str::from_utf8(&text.get_output().stdout).unwrap();
    assert!(plain.contains("one##[two\n  :: three\r\t:: four and :: five:"));

    let json = tree.cmd().args(["--format", "json"]).assert().code(1);
    let result: serde_json::Value = serde_json::from_slice(&json.get_output().stdout).unwrap();
    assert_eq!(
        result["findings"][0]["message"].as_str(),
        Some(concat!(
            "Invalid YAML frontmatter: one##[two\n:: three\r\t:: four and :: five: ",
            "duplicate entry with key \"x\" at line 3 column 3"
        ))
    );

    let github = tree.cmd().args(["--format", "github"]).assert().code(1);
    let stdout = std::str::from_utf8(&github.get_output().stdout).unwrap();
    let (annotation, log) = stdout.split_once('\n').unwrap();
    assert_eq!(
        annotation,
        concat!(
            "::error file=.claude/agents/example.md,line=3,col=3,title=WLS004 yaml-parse::",
            "Invalid YAML frontmatter: one##[two%0A:: three%0D\t:: four and :: five: ",
            "duplicate entry with key \"x\" at line 3 column 3"
        )
    );
    assert_eq!(
        log,
        plain.replacen(
            "one##[two\n  :: three\r\t:: four and :: five:",
            "one##\\[two\n  \\:: three\r\t\\:: four and :: five:",
            1
        )
    );
}

#[test]
fn github_neutralizes_an_embedded_legacy_marker_in_fatal_stderr() {
    assert_fatal_marker_is_neutralized("missing##[fixture.md", "missing##\\[fixture.md");
}

#[cfg(unix)]
#[test]
fn github_neutralizes_a_line_start_marker_in_fatal_stderr() {
    assert_fatal_marker_is_neutralized(
        "missing\r\n\t:: fixture.md",
        "missing\r\n\t\\:: fixture.md",
    );
}

/// Preserve the failing path in each format, with neutralization in GitHub stderr.
fn assert_fatal_marker_is_neutralized(path: &str, neutral_path: &str) {
    let tree = Project::new();
    tree.git_dir(".");
    let text = tree.cmd().arg(path).assert().code(2);
    let error = std::str::from_utf8(&text.get_output().stderr).unwrap();
    assert!(error.contains(path));

    let json = tree.cmd().args(["--format", "json", path]).assert().code(2);
    let result: serde_json::Value = serde_json::from_slice(&json.get_output().stdout).unwrap();
    assert_eq!(
        result["error"]["message"].as_str(),
        error
            .strip_prefix("weaft-lint: ")
            .unwrap()
            .strip_suffix('\n')
    );

    let github = tree
        .cmd()
        .args(["--format", "github", path])
        .assert()
        .code(2);
    assert_eq!(
        github.get_output().stderr,
        error.replacen(path, neutral_path, 1).as_bytes()
    );
}

#[test]
fn a_problem_shared_by_hosts_is_shown_once_outside_json() {
    let tree = Project::new();
    tree.git_dir(".");
    tree.file(
        ".claude/agents/review.md",
        "---\nname: other\ndescription: Reviews files.\n---\nBody.\n",
    );
    tree.file(
        "weaft-lint.toml",
        "version = 1\nhosts = [\"claude-code\", \"cursor\"]\n",
    );
    let json = tree.cmd().args(["--format", "json"]).output().unwrap();
    let json: serde_json::Value = serde_json::from_slice(&json.stdout).unwrap();
    assert_eq!(json["summary"]["warnings"], 2);
    let log = concat!(
        "warning[WLS012 agent-name-filename-mismatch]: ",
        "Agent name `other` differs from filename stem `review`\n",
        "  --> .claude/agents/review.md:2\n",
        "0 errors, 1 warning in 1 file\n",
    );
    tree.cmd().assert().success().stdout(log);
    let annotation = concat!(
        "::warning file=.claude/agents/review.md,line=2,title=WLS012 agent-name-filename-mismatch",
        "::Agent name `other` differs from filename stem `review`\n",
    );
    tree.cmd()
        .args(["--format", "github"])
        .assert()
        .success()
        .stdout(format!("{annotation}{log}"));
}

#[cfg(unix)]
#[test]
fn exit_codes_survive_a_reader_that_is_gone() {
    // The peer is closed before the linter starts, as after `| head` exits.
    let closed = || -> std::process::Stdio {
        let (writer, reader) = std::os::unix::net::UnixStream::pair().unwrap();
        drop(reader);
        std::os::fd::OwnedFd::from(writer).into()
    };
    let findings = findings_tree();
    let empty = Project::new();
    empty.git_dir(".");
    for (tree, code) in [(&findings, 1), (&empty, 2)] {
        for format in ["text", "json", "github"] {
            let status = std::process::Command::new(env!("CARGO_BIN_EXE_weaft-lint"))
                .current_dir(tree.path())
                .args(["--format", format])
                .stdout(closed())
                .stderr(closed())
                .status()
                .unwrap();
            assert_eq!(status.code(), Some(code), "{format}");
        }
    }
}
