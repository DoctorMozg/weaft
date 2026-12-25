use super::field_lint_support::{assert_one_finding, context, findings, plugin_fixture};

use super::*;

const MANIFEST: &str = "targets: {supported: [antigravity]}\nparameters:\n  fast: {type: bool, default: false}\n  deep: {type: bool, default: true}\n";

const PARAMS: [&str; 4] = ["--param", "fast=true", "--param", "deep=false"];

/// An earlier agent with the `rejected` fields and a later agent whose advisories are
/// independent of that rejection.
fn rejected_then_advised(tag: &str, rejected: &str) -> Fixture {
    let fixture = Fixture::new(tag, MANIFEST);
    fixture.agent("a-rejected", rejected);
    fixture.agent(
            "z-advised",
            "is_background: true\ntargets:\n  antigravity:\n    when:\n      fast: {model: gemini}\n      deep: {model: gemini}\n",
        );
    fixture
}

const REJECTIONS: [(&str, &str, &str); 2] = [
    ("restricted", "tools: [Read]\n", "WLC018"),
    ("malformed", "main_agent: \"true\"\n", "WLS015"),
];

fn assert_rejected(command: &str, stderr: &str, rule: &str) {
    assert!(
        findings(stderr, rule)
            .iter()
            .any(|line| line.starts_with("error[") && line.contains("a-rejected")),
        "{command}: {stderr}"
    );
}

fn assert_unmapped(stderr: &str, path: &str) {
    assert_one_finding(
        stderr,
        "warning[WLC017 ",
        path,
        Some(&context("z-advised", "antigravity", "agents/z-advised.md")),
    );
}

#[test]
fn later_advisories_survive_an_earlier_rejected_antigravity_agent() {
    for (tag, rejected, rule) in REJECTIONS {
        let fixture = rejected_then_advised(&format!("advisories-{tag}"), rejected);
        let build = run({
            let mut command = fixture.build("dist");
            command.args(PARAMS);
            command
        });
        assert_eq!(build.code, Some(1), "{tag}: {}", build.stderr);
        assert_rejected("build", &build.stderr, rule);
        assert_unmapped(&build.stderr, "targets.antigravity.when.fast.model");

        let lint = run(fixture.cmd("lint"));
        assert_eq!(lint.code, Some(1), "{tag}: {}", lint.stderr);
        assert_rejected("lint", &lint.stderr, rule);
        assert_unmapped(&lint.stderr, "targets.antigravity.when.deep.model");
        assert!(
            findings(&lint.stderr, "WLC003").iter().any(|line| line
                .contains("`is_background` field for `antigravity`")
                && line.contains("z-advised")),
            "{tag}: {}",
            lint.stderr
        );
    }
}

#[test]
fn tokens_with_params_keeps_later_rows_and_advisories_after_a_rejection() {
    for (tag, rejected, rule) in REJECTIONS {
        let fixture = rejected_then_advised(&format!("advisory-tokens-{tag}"), rejected);
        let tokens = run({
            let mut command = fixture.cmd("tokens");
            command.args(PARAMS);
            command
        });
        assert_eq!(tokens.code, Some(1), "{tag}: {}", tokens.stderr);
        assert_rejected("tokens", &tokens.stderr, rule);
        assert_unmapped(&tokens.stderr, "targets.antigravity.when.fast.model");
        assert!(
            tokens.stdout.contains("z-advised (subagent)"),
            "{tag}: {}",
            tokens.stdout
        );
        assert!(
            !tokens.stdout.contains("a-rejected"),
            "{tag}: {}",
            tokens.stdout
        );
    }
}

/// An invalid Boolean keeps its parameter error, the effort that no unresolved selector can
/// replace and the guards that need no value, and prints no row for the unit (ADR-0035 D2).
#[test]
fn tokens_with_an_invalid_boolean_keeps_independent_findings_without_rows() {
    let fixture = Fixture::new(
        "advisory-tokens-bad-param",
        "targets: {supported: [codex, antigravity]}\nparameters:\n  fast: {type: bool, default: false}\n",
    );
    fixture.agent(
            "reviewer",
            "targets:\n  codex:\n    model_reasoning_effort: ultra\n    when:\n      fast: {model: \" gpt-6.2-sol \"}\n",
        );
    fixture.agent("restricted", "tools: [Read]\n");
    let tokens = run({
        let mut command = fixture.cmd("tokens");
        command.args(["--param", "fast=bogus"]);
        command
    });
    assert_eq!(tokens.code, Some(1), "{}", tokens.stderr);
    assert_eq!(
        lines_with(
            &tokens.stderr,
            "parameter `fast` expects a bool value, got `bogus`"
        )
        .len(),
        1,
        "{}",
        tokens.stderr
    );
    assert_one_finding(
        &tokens.stderr,
        "warning[WLC017 ",
        "targets.codex.model_reasoning_effort",
        Some(&context("reviewer", "codex", AGENT)),
    );
    assert!(
        !tokens.stderr.contains("when.fast.model"),
        "{}",
        tokens.stderr
    );
    assert!(
        findings(&tokens.stderr, "WLC018")
            .iter()
            .any(|line| line.starts_with("error[")
                && line.contains(&context(
                    "restricted",
                    "antigravity",
                    "agents/restricted.md"
                ))),
        "{}",
        tokens.stderr
    );
    assert!(!tokens.stdout.contains("(subagent)"), "{}", tokens.stdout);
}

/// A flat project fails on a bad parameter even when it has nothing to count.
#[test]
fn tokens_with_an_invalid_boolean_fails_without_countable_artifacts() {
    let fixture = Fixture::new(
        "advisory-tokens-bad-param-empty",
        "targets: {supported: [claude-code]}\nparameters:\n  fast: {type: bool, default: false}\n",
    );
    let tokens = run({
        let mut command = fixture.cmd("tokens");
        command.args(["--param", "fast=bogus"]);
        command
    });
    assert_eq!(tokens.code, Some(1), "{}", tokens.stderr);
    assert_eq!(
        lines_with(
            &tokens.stderr,
            "parameter `fast` expects a bool value, got `bogus`"
        )
        .len(),
        1,
        "{}",
        tokens.stderr
    );
}

#[test]
fn lint_reports_the_attributed_core_model_finding_once() {
    let fixture = plugin_fixture(
        "advisory-core-model",
        "codex",
        "parameters:\n  fast: {type: bool, default: true}\n",
    );
    fixture.source(
        "plugins/demo/agents/reviewer.md",
        "Reviews files.",
        "targets:\n  codex:\n    when:\n      fast:\n        model: \" gpt-6.2-sol \"\n",
        "{{ host.nope }}",
    );
    let model_warning = |stderr: &str| {
        let lines = findings(stderr, "WLC017");
        assert_eq!(lines.len(), 1, "{stderr}");
        assert!(
            lines[0].starts_with(
                "warning[WLC017 model-value-unmapped]: [demo] `targets.codex.when.fast.model`"
            ) && lines[0].contains(&context(
                "reviewer",
                "codex",
                "plugins/demo/agents/reviewer.md"
            )),
            "{stderr}"
        );
    };
    let orphan = run(fixture.cmd("lint"));
    assert!(orphan.success, "{}", orphan.stderr);
    model_warning(&orphan.stderr);
    assert_eq!(
        findings(&orphan.stderr, "WLC001"),
        [
            "warning[WLC001 dropped]: [demo] subagent `reviewer` from `plugins/demo/agents/reviewer.md` has no eligible beneficiary on `codex` (reviewer → codex)"
        ],
        "{}",
        orphan.stderr
    );

    fixture.source(
        "plugins/demo/skills/review.md",
        "Reviews files.",
        "",
        "Review.",
    );
    let lint = run(fixture.cmd("lint"));
    assert_eq!(lint.code, Some(1), "{}", lint.stderr);
    model_warning(&lint.stderr);
    assert_eq!(
        lines_with(&lint.stderr, "template render failed for codex: reviewer").len(),
        1,
        "{}",
        lint.stderr
    );
    assert!(
        findings(&lint.stderr, "WLC001").is_empty(),
        "{}",
        lint.stderr
    );
}
