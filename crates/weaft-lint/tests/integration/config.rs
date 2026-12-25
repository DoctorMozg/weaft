//! Configuration through the installed-file lint CLI.

use crate::support::Project;

use predicates::prelude::*;

/// All malformed fixtures use the same YAML parse error.
const INVALID_FRONTMATTER: &str = "---\nname: example\nbad: @\n---\n# Example\n";

/// Claude Code skips a subagent whose frontmatter cannot be parsed.
const AGENT: &str = ".claude/agents/x.md";

/// A Claude Code skill can still load with degraded metadata.
const SKILL: &str = ".claude/skills/example/SKILL.md";

/// Full text header for a YAML finding at error severity.
const YAML_ERROR: &str = "error[WLS004 yaml-parse]: ";

/// Full text header for a YAML finding at warning severity.
const YAML_WARNING: &str = "warning[WLS004 yaml-parse]: ";

/// Configuration notices always use this warning header.
const CONFIG_NOTICE: &str = "warning[WLF003 config-notice]: ";

/// Create a checkout from the specified discovered files.
fn checkout(files: &[(&str, &str)]) -> Project {
    let tree = Project::new();
    tree.git_dir(".");
    for (path, contents) in files {
        tree.file(path, contents);
    }
    tree
}

#[test]
fn unconfigured_malformed_claude_subagent_exits_one() {
    let tree = checkout(&[(AGENT, INVALID_FRONTMATTER)]);

    tree.cmd()
        .assert()
        .code(1)
        .stdout(predicate::str::contains(YAML_ERROR).count(1));
}

#[test]
fn exact_off_disables_yaml_parse_without_removing_the_file() {
    let tree = checkout(&[(AGENT, INVALID_FRONTMATTER)]);
    tree.file(
        "weaft-lint.toml",
        "version = 1\n[rules]\nWLS004 = \"off\"\n",
    );

    tree.cmd()
        .assert()
        .success()
        .stdout("1 file checked, no issues\n");
}

#[test]
fn exact_selector_beats_category_and_wl_in_either_order() {
    let tree = checkout(&[(AGENT, INVALID_FRONTMATTER)]);
    for levels in [
        "WL = \"off\"\nWLS = \"error\"\nWLS004 = \"warn\"\n",
        "WLS004 = \"warn\"\nWLS = \"error\"\nWL = \"off\"\n",
    ] {
        tree.file("weaft-lint.toml", format!("version = 1\n[rules]\n{levels}"));

        tree.cmd()
            .assert()
            .success()
            .stdout(predicate::str::contains(YAML_WARNING).count(1))
            .stdout(predicate::str::ends_with("0 errors, 1 warning in 1 file\n"));
    }
}

#[test]
fn category_beats_wl_in_either_order() {
    let tree = checkout(&[(AGENT, INVALID_FRONTMATTER)]);
    for levels in [
        "WL = \"off\"\nWLS = \"warn\"\n",
        "WLS = \"warn\"\nWL = \"off\"\n",
    ] {
        tree.file("weaft-lint.toml", format!("version = 1\n[rules]\n{levels}"));

        tree.cmd()
            .assert()
            .success()
            .stdout(predicate::str::contains(YAML_WARNING).count(1))
            .stdout(predicate::str::ends_with("0 errors, 1 warning in 1 file\n"));
    }
}

#[test]
fn wl_level_applies_when_no_specific_selector_matches() {
    let tree = checkout(&[(SKILL, INVALID_FRONTMATTER)]);
    tree.file("weaft-lint.toml", "version = 1\n[rules]\nWL = \"error\"\n");

    tree.cmd()
        .assert()
        .code(1)
        .stdout(predicate::str::contains(YAML_ERROR).count(1));
}

#[test]
fn strict_applies_after_a_configured_level_downgrade() {
    let tree = checkout(&[(AGENT, INVALID_FRONTMATTER)]);
    tree.file(
        "weaft-lint.toml",
        "version = 1\n[rules]\nWLS004 = \"warn\"\n",
    );

    tree.cmd()
        .assert()
        .success()
        .stdout(predicate::str::contains(YAML_WARNING).count(1));
    tree.cmd()
        .arg("--strict")
        .assert()
        .code(1)
        .stdout(predicate::str::contains(YAML_ERROR).count(1));
}

#[test]
fn invalid_selectors_fail_in_both_rules_and_ignores() {
    let tree = checkout(&[("AGENTS.md", "# Instructions\n")]);
    for (key, problem) in [
        ("WLC001", "Lint rule `WLC001` belongs to `weaft`"),
        ("WLZ", "Unknown lint selector `WLZ`"),
        ("wls004", "Unknown lint selector `wls004`"),
        (
            "WLF003",
            "Lint selector `WLF003` targets non-configurable rule `WLF003`",
        ),
    ] {
        for config in [
            format!("version = 1\n[rules]\n{key} = \"off\"\n"),
            format!("version = 1\n[ignore]\n\"legacy/\" = [\"{key}\"]\n"),
        ] {
            tree.file("weaft-lint.toml", config);

            tree.cmd()
                .assert()
                .code(2)
                .stderr(format!("weaft-lint: weaft-lint.toml: {problem}\n"));
        }
    }
}

#[test]
fn invalid_config_values_exit_two_and_name_the_problem() {
    let tree = checkout(&[("AGENTS.md", "# Instructions\n")]);
    for (config, problem) in [
        (
            "hosts = [\"nope\"]",
            "unknown or unavailable host `nope`; supported hosts: \
             claude-code, cursor, agents-md, opencode, codex, antigravity, pi",
        ),
        ("profiles = [\"nope\"]", "unknown profile `nope`"),
        ("profiles = [\"PORTABLE\"]", "unknown profile `PORTABLE`"),
        (
            "[rules]\nWLS004 = \"fatal\"",
            "rules.WLS004 expects `off`, `warn` or `error`, got `fatal`",
        ),
    ] {
        tree.file("weaft-lint.toml", format!("version = 1\n{config}\n"));

        tree.cmd()
            .assert()
            .code(2)
            .stderr(format!("weaft-lint: weaft-lint.toml: {problem}\n"));
    }

    tree.file("weaft-lint.toml", "version = 1\nunexpected_key = true\n");
    tree.cmd().assert().code(2).stderr(
        predicate::str::starts_with(
            "weaft-lint: weaft-lint.toml: TOML parse error at line 2, column 1\n",
        )
        .and(predicate::str::contains("unknown field `unexpected_key`")),
    );

    tree.file("weaft-lint.toml", "version = 2\n");
    tree.cmd()
        .assert()
        .code(2)
        .stderr("weaft-lint: weaft-lint.toml: unsupported version 2; expected 1\n");
}

#[test]
fn malformed_toml_exits_two_and_names_the_file() {
    let tree = checkout(&[("AGENTS.md", "# Instructions\n")]);
    tree.file("weaft-lint.toml", "version = 1\nhosts = [\n");

    tree.cmd().assert().code(2).stderr(
        predicate::str::starts_with(
            "weaft-lint: weaft-lint.toml: TOML parse error at line 2, column 10\n",
        )
        .and(predicate::str::contains("unclosed array, expected `]`")),
    );
}

// Registry resolver tests cover retired IDs, redirects and conflicts with fixture rows.
#[test]
fn noop_category_notice_stays_at_warning_under_strict_and_global_off() {
    let tree = checkout(&[("AGENTS.md", "# Instructions\n")]);
    for selectors in [
        "[rules]\nWLT = \"off\"\n",
        "[rules]\nWLT = \"off\"\nWL = \"off\"\n",
        "[rules]\nWL = \"error\"\n[ignore]\n\"weaft-lint.toml\" = [\"WL\", \"WLT\"]\n",
    ] {
        tree.file("weaft-lint.toml", format!("version = 1\n{selectors}"));

        tree.cmd()
            .arg("--strict")
            .assert()
            .success()
            .stdout(predicate::str::contains(CONFIG_NOTICE).count(1))
            .stdout(predicate::str::contains("WLT").and(predicate::str::contains("has no effect")))
            .stdout(predicate::str::contains("  --> weaft-lint.toml\n"))
            .stdout(predicate::str::ends_with("0 errors, 1 warning in 1 file\n"));
    }
}

#[test]
fn dotfile_alone_warns_and_uses_defaults() {
    let tree = checkout(&[(AGENT, INVALID_FRONTMATTER)]);
    tree.file(
        ".weaft-lint.toml",
        "version = 1\n[rules]\nWLS004 = \"off\"\n",
    );

    tree.cmd()
        .assert()
        .code(1)
        .stdout(predicate::str::contains(YAML_ERROR).count(1))
        .stdout(predicate::str::contains(CONFIG_NOTICE).count(1))
        .stdout(predicate::str::contains(".weaft-lint.toml"))
        .stdout(predicate::str::ends_with("1 error, 1 warning in 1 file\n"));
}

#[test]
fn dotfile_notice_is_reported_even_when_no_files_are_checked() {
    let tree = checkout(&[]);
    tree.file(".weaft-lint.toml", "not valid TOML!");

    tree.cmd()
        .assert()
        .code(2)
        .stderr(predicate::str::contains("no files found"))
        .stdout(predicate::str::contains(CONFIG_NOTICE).count(1))
        .stdout(predicate::str::contains(".weaft-lint.toml"));
    tree.cmd()
        .args(["--allow-empty", "--strict"])
        .assert()
        .success()
        .stdout(predicate::str::contains(CONFIG_NOTICE).count(1))
        .stdout(predicate::str::contains(".weaft-lint.toml"))
        .stdout(predicate::str::ends_with(
            "0 errors, 1 warning in 0 files\n",
        ));
    tree.cmd()
        .arg("missing.md")
        .assert()
        .code(2)
        .stderr(predicate::str::contains(format!(
            "cannot inspect input {}:",
            // The fixture root is canonical, which on Windows adds a verbatim `\\?\` prefix.
            tree.path()
                .join("missing.md")
                .display()
                .to_string()
                .trim_start_matches(r"\\?\")
        )))
        .stdout(predicate::str::contains(CONFIG_NOTICE).count(1))
        .stdout(predicate::str::contains(".weaft-lint.toml"));
}

#[cfg(unix)]
#[test]
fn closed_stdout_preserves_the_fatal_input_error() -> std::io::Result<()> {
    use assert_cmd::assert::OutputAssertExt;
    use std::os::fd::OwnedFd;
    use std::os::unix::net::UnixStream;
    use std::process::{Command, Stdio};

    let tree = checkout(&[]);
    tree.file(".weaft-lint.toml", "not valid TOML!");
    let (writer, peer) = UnixStream::pair()?;
    drop(peer);

    Command::new(env!("CARGO_BIN_EXE_weaft-lint"))
        .current_dir(tree.path())
        .arg("missing.md")
        .stdout(Stdio::from(OwnedFd::from(writer)))
        .output()?
        .assert()
        .code(2)
        .stderr(predicate::str::contains(format!(
            "cannot inspect input {}:",
            tree.path().join("missing.md").display()
        )));

    Ok(())
}

#[test]
fn canonical_config_takes_effect_when_both_filenames_exist() {
    let tree = checkout(&[(AGENT, INVALID_FRONTMATTER)]);
    tree.file(
        "weaft-lint.toml",
        "version = 1\n[rules]\nWLS004 = \"off\"\n",
    );
    tree.file(".weaft-lint.toml", "not valid TOML!");

    tree.cmd()
        .assert()
        .success()
        .stdout("1 file checked, no issues\n");
}

#[cfg(unix)]
#[test]
fn dangling_canonical_config_fails_without_falling_back_to_dotfile() {
    let tree = checkout(&[("AGENTS.md", "# Instructions\n")]);
    tree.file(".weaft-lint.toml", "version = 1\n");
    tree.symlink("weaft-lint.toml", "missing-config.toml");
    let canonical_path = tree.path().join("weaft-lint.toml");

    tree.cmd()
        .assert()
        .code(2)
        .stderr(predicate::str::contains(format!(
            "cannot read config {}:",
            canonical_path.display()
        )))
        .stdout(predicate::str::contains(CONFIG_NOTICE).not());
}

#[test]
fn config_is_read_from_the_repository_root_when_called_from_a_subdirectory() {
    let tree = checkout(&[(AGENT, INVALID_FRONTMATTER)]);
    tree.file(
        "weaft-lint.toml",
        "version = 1\n[rules]\nWLS004 = \"off\"\n",
    );
    tree.file("pkg/src/weaft-lint.toml", "version = 2\n");

    tree.cmd()
        .current_dir(tree.path().join("pkg/src"))
        .assert()
        .success()
        .stdout("1 file checked, no issues\n");
}

#[test]
fn root_override_selects_its_own_config() {
    let tree = checkout(&[("pkg/.claude/agents/x.md", INVALID_FRONTMATTER)]);
    tree.file("weaft-lint.toml", "version = 2\n");
    tree.file(
        "pkg/weaft-lint.toml",
        "version = 1\n[rules]\nWLS004 = \"off\"\n",
    );

    tree.cmd()
        .args(["--root", "pkg"])
        .assert()
        .success()
        .stdout("1 file checked, no issues\n");
}

#[test]
fn path_ignore_wins_over_a_level_for_only_its_prefix() {
    let tree = checkout(&[
        ("legacy/.claude/skills/x/SKILL.md", INVALID_FRONTMATTER),
        ("legacy-new/.claude/skills/x/SKILL.md", INVALID_FRONTMATTER),
    ]);
    for prefix in ["legacy/", "legacy", "legacy/.claude/skills/x/SKILL.md"] {
        tree.file(
            "weaft-lint.toml",
            format!(
                "version = 1\n[rules]\nWLS004 = \"error\"\n[ignore]\n\"{prefix}\" = [\"WLS\"]\n"
            ),
        );

        tree.cmd()
            .assert()
            .code(1)
            .stdout(predicate::str::contains(YAML_ERROR).count(1))
            .stdout(predicate::str::contains(
                "  --> legacy-new/.claude/skills/x/SKILL.md:",
            ))
            .stdout(predicate::str::contains("  --> legacy/.claude/skills/x/SKILL.md:").not())
            .stdout(predicate::str::ends_with(
                "1 error, 0 warnings in 2 files\n",
            ));
    }
}

#[test]
fn exclude_prunes_the_walk_even_inside_host_directories() {
    let tree = checkout(&[
        ("legacy-new/AGENTS.md", "# Instructions\n"),
        (
            ".claude/agents/dev.md",
            "---\nname: dev\ndescription: Development agent\n---\n# Agent\n",
        ),
        (
            ".claude/agents/dev-ops/dev-ops.md",
            "---\nname: dev-ops\ndescription: Operations agent\n---\n# Agent\n",
        ),
    ]);
    tree.file("legacy/AGENTS.md", [0xff]);
    tree.file(".claude/skills/legacy/SKILL.md", [0xff]);
    tree.file(".claude/agents/dev/agent.md", [0xff]);
    tree.file(
        "weaft-lint.toml",
        "version = 1\nexclude = [\"legacy\", \".claude/skills/legacy/\", \".claude/agents/dev\"]\n",
    );

    tree.cmd()
        .assert()
        .success()
        .stdout("3 files checked, no issues\n");
}

#[test]
fn empty_path_prefixes_fail_configuration() {
    let tree = checkout(&[(AGENT, INVALID_FRONTMATTER)]);
    for (section, config) in [
        ("exclude", "version = 1\nexclude = [\"\"]\n"),
        ("ignore", "version = 1\n[ignore]\n\"\" = [\"WLS\"]\n"),
    ] {
        tree.file("weaft-lint.toml", config);
        tree.cmd()
            .assert()
            .code(2)
            .stderr(predicate::str::contains(format!(
                "weaft-lint.toml: {section} contains an empty path prefix"
            )));
    }
}

#[test]
fn explicitly_named_file_bypasses_walk_exclude() {
    let path = "legacy/.claude/agents/x.md";
    let tree = checkout(&[(path, INVALID_FRONTMATTER)]);
    tree.file("weaft-lint.toml", "version = 1\nexclude = [\"legacy/\"]\n");

    tree.cmd()
        .arg(path)
        .assert()
        .code(1)
        .stdout(predicate::str::contains(YAML_ERROR).count(1))
        .stdout(predicate::str::contains(format!("  --> {path}:")))
        .stdout(predicate::str::ends_with("1 error, 0 warnings in 1 file\n"));
}

#[test]
fn config_without_hosts_still_infers_primary_readers() {
    let tree = checkout(&[(AGENT, INVALID_FRONTMATTER)]);
    tree.file("weaft-lint.toml", "version = 1\nprofiles = []\n");

    tree.cmd()
        .assert()
        .code(1)
        .stdout(predicate::str::contains(YAML_ERROR).count(1));
}

#[test]
fn selected_claude_preserves_the_subagent_error_and_skill_warning() {
    let tree = checkout(&[(AGENT, INVALID_FRONTMATTER), (SKILL, INVALID_FRONTMATTER)]);
    tree.file(
        "weaft-lint.toml",
        "version = 1\nhosts = [\"claude-code\"]\n",
    );

    for (path, code, header) in [(AGENT, 1, YAML_ERROR), (SKILL, 0, YAML_WARNING)] {
        tree.cmd()
            .arg(path)
            .assert()
            .code(code)
            .stdout(predicate::str::contains(header).count(1))
            .stdout(predicate::str::contains(format!("  --> {path}:")));
    }
}

#[test]
fn selected_nonprimary_cursor_reader_warns_for_claude_subagent_only() {
    let tree = checkout(&[(AGENT, INVALID_FRONTMATTER), (SKILL, INVALID_FRONTMATTER)]);
    tree.file("weaft-lint.toml", "version = 1\nhosts = [\"cursor\"]\n");

    tree.cmd()
        .assert()
        .success()
        .stdout(predicate::str::contains(YAML_WARNING).count(1))
        .stdout(predicate::str::contains(format!("  --> {AGENT}:")))
        .stdout(predicate::str::contains(format!("  --> {SKILL}:")).not())
        .stdout(predicate::str::ends_with(
            "0 errors, 1 warning in 2 files\n",
        ));
    tree.cmd()
        .arg("--strict")
        .assert()
        .code(1)
        .stdout(predicate::str::contains(YAML_ERROR).count(1))
        .stdout(predicate::str::contains(format!("  --> {AGENT}:")))
        .stdout(predicate::str::ends_with(
            "1 error, 0 warnings in 2 files\n",
        ));
}

#[test]
fn selecting_no_reader_suppresses_yaml_findings_without_hiding_files() {
    let tree = checkout(&[(AGENT, INVALID_FRONTMATTER), (SKILL, INVALID_FRONTMATTER)]);
    for hosts in ["[\"codex\"]", "[]"] {
        tree.file("weaft-lint.toml", format!("version = 1\nhosts = {hosts}\n"));

        tree.cmd()
            .arg("--strict")
            .assert()
            .success()
            .stdout("2 files checked, no issues\n");
    }
}
