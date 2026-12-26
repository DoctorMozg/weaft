//! `--strict-migration` on `build`, `build --zip` and `preview`.

use super::projections::exclude_from_cursor;
use super::roles::{ALWAYS, ON_CLAUDE, excluded_role};
use super::*;

const READER_LOSS: [Loss<'_>; 1] = [Loss("reader", "cursor", "tools")];

/// A clean skill beside an agent whose allowlist Cursor cannot enforce.
fn mixed() -> Fixture {
    let fixture = Fixture::flat("claude-code, cursor", "");
    fixture.skill("", "open", "");
    fixture.agent("", "reader", READER);
    fixture
}

#[test]
fn a_loss_withholds_only_the_affected_target() {
    let fixture = mixed();
    fixture
        .run("build", &["--out", "ordinary", "--sourcemap"])
        .exits(0);
    let strict = fixture.build(&["--sourcemap", STRICT]).exits(1);
    strict.has_losses("error", &READER_LOSS);
    assert_eq!(
        tree(&fixture, "out/claude-code"),
        tree(&fixture, "ordinary/claude-code")
    );
    assert!(fixture.exists("out/.weaft/claude-code.sourcemap.json"));
    assert!(!fixture.exists("out/cursor"));
    assert!(!fixture.exists("out/.weaft/cursor.sourcemap.json"));
}

#[test]
fn a_withheld_build_leaves_earlier_output_alone() {
    let fixture = mixed();
    fixture.build(&["--sourcemap"]).exits(0);
    let cursor = tree(&fixture, "out/cursor");
    let map = fixture.read("out/.weaft/cursor.sourcemap.json");
    fixture
        .build(&["--sourcemap", STRICT])
        .exits(1)
        .has_losses("error", &READER_LOSS);
    assert_eq!(tree(&fixture, "out/cursor"), cursor);
    assert_eq!(fixture.read("out/.weaft/cursor.sourcemap.json"), map);
}

#[test]
fn a_withheld_archive_is_neither_created_nor_replaced() {
    let fixture = mixed();
    let zip = ["--zip", "--target", "cursor"];
    fixture
        .run("build", &[&["--out", "fresh", STRICT], &zip[..]].concat())
        .exits(1)
        .has_losses("error", &READER_LOSS);
    assert!(!fixture.exists("fresh/cursor.zip"));

    fixture.build(&zip).exits(0);
    let before = tree(&fixture, "out");
    assert!(before.contains_key("cursor.zip"));
    fixture
        .build(&[&zip[..], &[STRICT]].concat())
        .exits(1)
        .has_losses("error", &READER_LOSS);
    assert_eq!(tree(&fixture, "out"), before);
}

#[test]
fn an_excluded_artifact_passes_but_its_old_file_survives_a_reused_destination() {
    let fixture = mixed();
    fixture.build(&[]).exits(0);
    let stale = fixture.read("out/cursor/agents/reader.md");
    exclude_from_cursor(&fixture);
    fixture.build(&[STRICT]).exits(0).has_no_losses();
    assert_eq!(fixture.read("out/cursor/agents/reader.md"), stale);
    fixture
        .run("build", &["--out", "fresh", STRICT])
        .exits(0)
        .has_no_losses();
    assert!(!fixture.exists("fresh/cursor/agents/reader.md"));
    assert!(fixture.exists("fresh/cursor/rules/open.mdc"));
}

#[test]
fn a_preview_prints_only_an_unaffected_target() {
    let fixture = mixed();
    let cursor = fixture
        .run("preview", &["--target", "cursor", STRICT])
        .exits(1);
    cursor.has_losses("error", &READER_LOSS);
    assert!(cursor.stdout.is_empty(), "{}", cursor.stdout);
    let claude = fixture
        .run("preview", &["--target", "claude-code", STRICT])
        .exits(0);
    let ordinary = fixture
        .run("preview", &["--target", "claude-code"])
        .exits(0);
    assert_eq!(claude.stdout, ordinary.stdout);
}

#[test]
fn an_unrelated_false_condition_keeps_the_flag_on() {
    let fixture = mixed();
    fixture.skill("", "later", "when: params.live\n");
    fixture
        .build(&["--target", "cursor", STRICT])
        .exits(1)
        .has_losses("error", &READER_LOSS);
    assert!(!fixture.exists("out/cursor"));
}

#[test]
fn a_claude_only_activation_guard_withholds_the_other_hosts() {
    let fixture = Fixture::flat(ALL_HOSTS, "");
    fixture.skill(
        "",
        "manual",
        "targets:\n  claude-code: {disable_model_invocation: true}\n",
    );
    fixture.build(&[STRICT]).exits(1).has_losses(
        "error",
        &[
            Loss("manual", "cursor", CLAUDE_PATH),
            Loss("manual", "agents-md", CLAUDE_PATH),
        ],
    );
    assert!(fixture.exists("out/claude-code/skills/manual/SKILL.md"));
    assert!(!fixture.exists("out/cursor") && !fixture.exists("out/agents-md"));
}

#[test]
fn a_merged_contributor_outside_the_filter_withholds_the_file() {
    let fixture = Fixture::collection("agents-md", &["alpha", "beta"]);
    fixture.skill("plugins/alpha/", "open", "");
    fixture.skill(
        "plugins/beta/",
        "manual",
        "disable-model-invocation: true\n",
    );
    fixture
        .build(&["--plugin", "alpha", STRICT])
        .exits(1)
        .has_losses(
            "error",
            &[Loss("manual", "agents-md", "disable-model-invocation")],
        );
    assert!(!fixture.exists("out/agents-md"));
}

#[test]
fn emitted_codex_roles_withhold_the_package() {
    let roles = ["local", "idle", "reviewer"].map(|role| Loss(role, "codex", "tools"));
    for filter in [&["--plugin", "alpha"][..], &[]] {
        let fixture = role_inventory();
        fixture
            .build(&[filter, &[STRICT]].concat())
            .exits(1)
            .has_losses("error", &roles);
        assert!(!fixture.exists("out/codex"));
    }
}

#[test]
fn an_excluded_codex_role_passes_once_its_call_is_conditional() {
    let args = ["--target", "codex", STRICT];
    let failed = excluded_role(ALWAYS).build(&args).exits(1);
    assert!(
        failed.stderr.contains("is excluded for codex"),
        "{}",
        failed.stderr
    );
    excluded_role(ON_CLAUDE)
        .build(&args)
        .exits(0)
        .has_no_losses();
}

#[test]
fn an_invalid_guard_withholds_every_target_it_applies_to() {
    let fixture = Fixture::flat("claude-code, cursor", "");
    fixture.skill("", "manual", "disable-model-invocation: \"true\"\n");
    fixture.build(&[STRICT]).exits(1).has_losses(
        "error",
        &[
            Loss("manual", "claude-code", "disable-model-invocation"),
            Loss("manual", "cursor", "disable-model-invocation"),
        ],
    );
    assert!(!fixture.exists("out/claude-code") && !fixture.exists("out/cursor"));
}

#[test]
fn unresolved_claude_branches_withhold_cursor_unless_known_false() {
    for case in &UNRESOLVED {
        let fixture = case.fixture();
        let withheld = case.path.is_some();
        let build = fixture
            .build(&[case.params, &[STRICT]].concat())
            .exits(i32::from(withheld));
        case.check(&build, "error");
        assert_eq!(
            fixture.exists("out/cursor/rules/manual.mdc"),
            !withheld,
            "{}",
            case.label
        );
        assert_eq!(fixture.exists("out/cursor"), !withheld, "{}", case.label);
    }
}
