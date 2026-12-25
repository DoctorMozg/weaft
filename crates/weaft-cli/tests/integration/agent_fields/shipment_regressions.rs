use super::field_lint_support::{context, findings, plugin_fixture};

use super::selected_scope::{assert_fast_error, codex_commands};

use super::*;

use weaft_core::{Severity, lint};

const HELD: &str = "targets:\n  codex:\n    model_reasoning_effort: held\n";

const EFFORT: &str = "targets.codex.model_reasoning_effort";

const OTHER: &str = "description: Other.\nversion: 0.1.0\nauthor: {name: Fixture}\n";

fn merged_skill_fixture(tag: &str, lint_rule: &str, hosts: &str) -> Fixture {
    let fixture = Fixture::new(
        tag,
        &format!(
            "plugins_dir: plugins\ntargets: {{supported: [{hosts}]}}\nmarketplace: {{name: fixture-market, owner: {{name: Fixture}}}}\nlint: {{rules: {{{lint_rule}: error}}}}\n"
        ),
    );
    fixture.write("plugins/demo/plugin.yaml", OTHER);
    fixture.write("plugins/other/plugin.yaml", OTHER);
    fixture
}

fn assert_held_effort(line: &str) {
    assert!(
        line.starts_with("warning[WLC017 ")
            && line.contains(&format!("`{EFFORT}` rejected value `held`"))
            && line.contains(&context("reviewer", "codex", AGENT)),
        "{line}"
    );
}

fn assert_malformed_effort_result(label: &str, result: &Run) {
    assert_eq!(result.code, Some(1), "{label}: {}", result.stderr);
    let errors = findings(&result.stderr, "WLC016");
    assert_eq!(errors.len(), 1, "{label}: {}", result.stderr);
    assert!(
        errors[0].starts_with("error[WLC016 ")
            && errors[0].contains("targets.codex.when.ghost")
            && errors[0].contains("not a declared Boolean parameter")
            && errors[0].contains(&context("reviewer", "codex", AGENT)),
        "{label}: {}",
        result.stderr
    );
    assert!(!result.stdout.contains("REJECTED-ROLE-BODY"), "{label}");
    if label == "tokens" {
        assert!(!result.stdout.contains("reviewer"), "{}", result.stdout);
    }
}

fn check_malformed_effort_branch(branch: &str, effort_is_known: bool) {
    let fixture = Fixture::new(
        &format!("fx3-effort-{effort_is_known}"),
        "targets: {supported: [codex]}\n",
    );
    fixture.agent(
        "reviewer",
        "targets: {codex: {model_reasoning_effort: low}}\n",
    );
    fixture.build("dist").assert().success();
    fixture.codex_zip().assert().success();
    let agent = format!("dist/{CODEX_AGENT}");
    let before = fixture.bytes(&agent);
    let archive = fixture.bytes("out/codex.zip");

    fixture.source(
        AGENT,
        "Reviews files.",
        &format!("{HELD}    when:\n      ghost: {{{branch}}}\n"),
        "REJECTED-ROLE-BODY",
    );
    let mut preview = fixture.cmd("preview");
    preview.args(["--target", "codex"]);
    let mut strict = fixture.cmd("lint");
    strict.arg("--strict");
    let runs = [
        ("build", run(fixture.build("dist"))),
        ("zip", run(fixture.codex_zip())),
        ("preview", run(preview)),
        ("lint", run(fixture.cmd("lint"))),
        ("strict lint", run(strict)),
        ("tokens", run(fixture.cmd("tokens"))),
    ];
    for (label, result) in &runs {
        assert_malformed_effort_result(label, result);
    }
    assert_eq!(fixture.bytes(&agent), before);
    assert_eq!(fixture.bytes("out/codex.zip"), archive);
    let counts: Vec<_> = runs
        .iter()
        .map(|(label, result)| (*label, findings(&result.stderr, "WLC017").len()))
        .collect();
    assert!(
        counts
            .iter()
            .all(|(_, count)| *count == usize::from(effort_is_known)),
        "{counts:?}"
    );
    if effort_is_known {
        for (_, result) in &runs {
            assert_held_effort(findings(&result.stderr, "WLC017")[0]);
        }
    }
}

#[test]
fn fx3_held_effort_survives_unrelated_malformed_selector() {
    check_malformed_effort_branch("description: Ghost.", true);
}

#[test]
fn fx3_held_effort_stays_silent_when_malformed_selector_may_replace_it() {
    check_malformed_effort_branch("model_reasoning_effort: low", false);
}

const UNSET_BOOL_BRANCHES: [(&str, &str, &str); 3] = [
    (
        "{when: {fast: {model_reasoning_effort: low}}}",
        "targets.codex.when.fast.when",
        "branches cannot nest",
    ),
    (
        "invalid",
        "targets.codex.when.fast",
        "must be a mapping of fields",
    ),
    (
        "{1: x, model_reasoning_effort: low}",
        "targets.codex.when.fast",
        "has a field name that is not a string",
    ),
];

fn unset_bool_fixture(tag: &str) -> Fixture {
    Fixture::new(
        tag,
        "targets: {supported: [codex]}\nparameters:\n  fast: {type: bool}\n",
    )
}

fn unset_bool_commands(
    fixture: &Fixture,
    param: Option<&str>,
) -> impl Iterator<Item = (&'static str, Run)> {
    codex_commands(fixture, fixture.build("dist"))
        .into_iter()
        .chain([("tokens", fixture.cmd("tokens"))])
        .chain(param.is_none().then(|| ("lint", fixture.cmd("lint"))))
        .map(move |(label, mut command)| {
            if let Some(param) = param {
                command.args(["--param", param]);
            }
            (label, run(command))
        })
}

fn check_unset_bool_branches(tag: &str, param: Option<&str>, branches: &[(&str, &str, &str)]) {
    let fixture = unset_bool_fixture(tag);
    fixture.agent(
        "reviewer",
        "targets: {codex: {model_reasoning_effort: low}}\n",
    );
    fixture.build("dist").assert().success();
    fixture.codex_zip().assert().success();
    let agent = format!("dist/{CODEX_AGENT}");
    let before = fixture.bytes(&agent);
    let archive = fixture.bytes("out/codex.zip");

    let mut counts = Vec::new();
    for &(branch, path, problem) in branches {
        fixture.source(
            AGENT,
            "Reviews files.",
            &format!("{HELD}    when: {{fast: {branch}}}\n"),
            "REJECTED-ROLE-BODY",
        );
        for (label, result) in unset_bool_commands(&fixture, param) {
            assert_eq!(result.code, Some(1), "{branch} {label}: {}", result.stderr);
            let errors = findings(&result.stderr, "WLC016");
            assert_eq!(errors.len(), 1, "{branch} {label}: {}", result.stderr);
            assert!(
                errors[0].starts_with("error[WLC016 ")
                    && errors[0].contains(&format!("`{path}`"))
                    && errors[0].contains(problem)
                    && errors[0].contains(&context("reviewer", "codex", AGENT)),
                "{branch} {label}: {}",
                result.stderr
            );
            if param == Some("fast=maybe") {
                assert_fast_error(label, &result.stderr);
            }
            if label == "preview" {
                assert!(result.stdout.is_empty(), "{branch}: {}", result.stdout);
            }
            if label == "tokens" {
                assert!(
                    !result.stdout.contains("reviewer (subagent)"),
                    "{branch}: {}",
                    result.stdout
                );
            }
            let warnings = findings(&result.stderr, "WLC017");
            for warning in &warnings {
                assert_held_effort(warning);
            }
            counts.push((branch, label, warnings.len()));
        }
        assert_eq!(fixture.bytes(&agent), before, "{branch}");
        assert_eq!(fixture.bytes("out/codex.zip"), archive, "{branch}");
    }
    let expected = usize::from(matches!(param, None | Some("fast=false")));
    assert!(
        counts.iter().all(|(_, _, count)| *count == expected),
        "{param:?}: expected {expected} WLC017 per command, got {counts:?}"
    );
}

#[test]
fn unset_bool_malformed_branches_keep_the_direct_effort_warning() {
    check_unset_bool_branches("unset-bool", None, &UNSET_BOOL_BRANCHES);
}

#[test]
fn unset_bool_malformed_branches_match_explicit_false() {
    check_unset_bool_branches(
        "unset-bool-explicit-false",
        Some("fast=false"),
        &UNSET_BOOL_BRANCHES,
    );
}

#[test]
fn unset_bool_nonstring_key_alone_keeps_the_direct_effort_warning() {
    check_unset_bool_branches(
        "unset-bool-nonstring",
        None,
        &[(
            "{1: x}",
            "targets.codex.when.fast",
            "has a field name that is not a string",
        )],
    );
}

#[test]
fn unset_bool_malformed_branches_with_active_or_rejected_input_keep_winners_uncertain() {
    for (tag, param) in [("active", "fast=true"), ("rejected", "fast=maybe")] {
        check_unset_bool_branches(
            &format!("unset-bool-{tag}"),
            Some(param),
            &UNSET_BOOL_BRANCHES,
        );
    }
}

#[test]
fn unset_bool_valid_branch_only_replaces_the_direct_effort_when_true() {
    let fixture = unset_bool_fixture("unset-bool-valid");
    fixture.agent(
        "reviewer",
        &format!("{HELD}    when: {{fast: {{model_reasoning_effort: low}}}}\n"),
    );

    for param in [None, Some("fast=false"), Some("fast=true")] {
        let active = param == Some("fast=true");
        for (label, result) in unset_bool_commands(&fixture, param) {
            assert!(result.success, "{param:?} {label}: {}", result.stderr);
            assert!(
                findings(&result.stderr, "WLC016").is_empty(),
                "{param:?} {label}: {}",
                result.stderr
            );
            let warnings = findings(&result.stderr, "WLC017");
            assert_eq!(
                warnings.len(),
                usize::from(!active),
                "{param:?} {label}: {}",
                result.stderr
            );
            if !active {
                assert_held_effort(warnings[0]);
            }
        }
        let agent = fixture.read(&format!("dist/{CODEX_AGENT}"));
        assert_eq!(
            toml_value(&agent, "model_reasoning_effort"),
            active.then_some("low")
        );
    }
}

#[test]
fn fx3_filtered_lint_checks_the_authored_codex_block_of_an_agents_md_contributor() {
    let fixture = merged_skill_fixture("fx3-merged-override-typo", "WLC005", "agents-md, codex");
    let guide = "plugins/other/skills/guide/SKILL.md";
    let private = "plugins/other/skills/private/SKILL.md";
    for (source, host, body) in [
        (guide, "agents-md", "MERGED-SIBLING-GUIDE"),
        (private, "codex", "PRIVATE-SIBLING-GUIDE"),
    ] {
        fixture.source(
            source,
            "Guides files.",
            &format!("targets:\n  supported: [{host}]\n  codex: {{allowd_tools: [Read]}}\n"),
            body,
        );
    }
    let mut preview = fixture.cmd("preview");
    preview.args(["--target", "agents-md", "--plugin", "demo"]);
    let preview = run(preview);
    assert!(preview.success, "{}", preview.stderr);
    assert!(preview.stdout.contains("AGENTS.md"), "{}", preview.stdout);
    assert!(
        preview.stdout.contains("MERGED-SIBLING-GUIDE"),
        "{}",
        preview.stdout
    );
    assert!(
        !preview.stdout.contains("PRIVATE-SIBLING-GUIDE"),
        "{}",
        preview.stdout
    );

    let mut filtered = fixture.cmd("lint");
    filtered.args(["--plugin", "demo"]);
    for (label, result, expected) in [
        (
            "full lint",
            run(fixture.cmd("lint")),
            vec![("guide", guide), ("private", private)],
        ),
        ("filtered lint", run(filtered), vec![("guide", guide)]),
    ] {
        let typos = findings(&result.stderr, "WLC005");
        assert_eq!(typos.len(), expected.len(), "{label}: {}", result.stderr);
        assert_eq!(result.code, Some(1), "{label}: {}", result.stderr);
        for (name, source) in expected {
            assert!(
                typos.iter().any(
                    |line| line.starts_with("error[WLC005 field-unknown]: [other] ")
                        && line.contains("`targets.codex.allowd_tools`")
                        && line.contains(&context(name, "codex", source))
                ),
                "{label}: {}",
                result.stderr
            );
        }
    }
}

#[test]
fn fx3_filtered_lint_omits_authored_typos_when_project_or_plugin_excludes_merge_host() {
    let guide = "plugins/other/skills/guide/SKILL.md";
    for (tag, project_hosts, other_targets) in [
        ("fx3-typo-project-excludes-merge", "codex", ""),
        (
            "fx3-typo-plugin-excludes-merge",
            "agents-md, codex",
            "targets: {supported: [codex]}\n",
        ),
    ] {
        let fixture = merged_skill_fixture(tag, "WLC005", project_hosts);
        fixture.write(
            "plugins/other/plugin.yaml",
            format!("{OTHER}{other_targets}"),
        );
        fixture.source(
            guide,
            "Guides files.",
            "targets:\n  supported: [agents-md]\n  codex: {allowd_tools: [Read]}\n",
            "MERGED-SIBLING-GUIDE",
        );
        let full = run(fixture.cmd("lint"));
        let typos = findings(&full.stderr, "WLC005");
        assert_eq!(full.code, Some(1), "{tag}: {}", full.stderr);
        assert_eq!(typos.len(), 1, "{tag}: {}", full.stderr);
        assert!(
            typos[0].starts_with("error[WLC005 field-unknown]: [other] ")
                && typos[0].contains("`targets.codex.allowd_tools`")
                && typos[0].contains(&context("guide", "codex", guide)),
            "{tag}: {}",
            full.stderr
        );

        let mut filtered = fixture.cmd("lint");
        filtered.args(["--plugin", "demo"]);
        let filtered = run(filtered);
        assert!(filtered.success, "{tag}: {}", filtered.stderr);
        assert!(
            findings(&filtered.stderr, "WLC005").is_empty(),
            "{tag}: {}",
            filtered.stderr
        );
    }
}

#[test]
fn fx3_filtered_lint_omits_top_level_advice_for_an_excluded_receiving_host() {
    let fixture = merged_skill_fixture("fx3-merged-top-level-advice", "WLC003", "agents-md, codex");
    fixture.source(
        "plugins/other/skills/guide/SKILL.md",
        "Guides files.",
        "allowed_tools: [Read]\n",
        "MERGED-SIBLING-GUIDE",
    );
    let mut preview = fixture.cmd("preview");
    preview.args(["--target", "agents-md", "--plugin", "demo"]);
    let preview = run(preview);
    assert!(preview.success, "{}", preview.stderr);
    assert!(
        preview.stdout.contains("MERGED-SIBLING-GUIDE"),
        "{}",
        preview.stdout
    );

    let full = run(fixture.cmd("lint"));
    let advisory = findings(&full.stderr, "WLC003");
    assert_eq!(full.code, Some(1), "{}", full.stderr);
    assert_eq!(advisory.len(), 1, "{}", full.stderr);
    assert!(
        advisory[0].starts_with("error[WLC003 field-not-represented]: [other] ")
            && advisory[0].contains("`allowed_tools` field for `codex`")
            && advisory[0].ends_with("(guide)"),
        "{}",
        full.stderr
    );

    let mut filtered = fixture.cmd("lint");
    filtered.args(["--plugin", "demo"]);
    let filtered = run(filtered);
    assert!(
        findings(&filtered.stderr, "WLC003").is_empty(),
        "{}",
        filtered.stderr
    );
    assert!(filtered.success, "{}", filtered.stderr);
}

const MERGED_GUIDE: &str = "plugins/other/instructions/guide.md";

const MERGED_CONFLICT: &str = "plugins/other/instructions/conflict.md";

const INVALID_FAST: &str = "`targets.codex.when.fast`: parameter `fast` is not a Boolean";

const DEFAULT_CONFLICT: &str = "`targets.codex.when.broad.description` and `targets.codex.when.shallow.description` set `description` because `broad` and `shallow` are true";

fn merged_selector_fixture(tag: &str, other_targets: &str) -> Fixture {
    let fixture = plugin_fixture(
        tag,
        "codex, claude-code",
        "parameters:\n  fast: {type: bool, default: true}\n  shallow: {type: bool, default: true}\n  deep: {type: bool, default: true}\n  broad: {type: bool, default: false}\n",
    );
    fixture.write(
            "plugins/other/plugin.yaml",
            format!("{OTHER}{other_targets}parameters:\n  fast: {{type: string, default: calm}}\n  shallow: {{type: bool, default: true}}\n  deep: {{type: bool, default: false}}\n  broad: {{type: bool, default: true}}\n"),
        );
    let block = "  codex:\n    when:\n      fast: {description: Fast.}\n";
    fixture.source(
        MERGED_GUIDE,
        "Guides files.",
        &format!("targets:\n{block}"),
        "Guide.",
    );
    fixture.source(
        "plugins/other/instructions/private.md",
        "Guides files.",
        &format!("targets:\n  supported: [claude-code]\n{block}"),
        "Private guide.",
    );
    // These writers conflict under demo's defaults. The sibling only activates shallow.
    fixture.source(
            "plugins/other/instructions/defaults.md",
            "Guides files.",
            "targets:\n  codex:\n    when:\n      shallow: {description: Shallow.}\n      deep: {description: Deep.}\n",
            "Defaults guide.",
        );
    fixture.source(
            MERGED_CONFLICT,
            "Guides files.",
            "targets:\n  codex:\n    when:\n      broad: {description: Broad.}\n      shallow: {description: Shallow.}\n",
            "Conflicting defaults guide.",
        );
    fixture
}

#[test]
fn fx3_filtered_cli_lint_reports_each_merged_selector_error_once() {
    let fixture = merged_selector_fixture("fx3-cli-merged-selector", "");
    let mut cli = fixture.cmd("lint");
    cli.args(["--plugin", "demo"]);
    let cli = run(cli);
    let errors = findings(&cli.stderr, "WLC016");
    assert_eq!(cli.code, Some(1), "{}", cli.stderr);
    assert_eq!(errors.len(), 2, "{}", cli.stderr);
    for (name, source, message) in [
        ("guide", MERGED_GUIDE, INVALID_FAST),
        ("conflict", MERGED_CONFLICT, DEFAULT_CONFLICT),
    ] {
        let matching = errors.iter().filter(|line| {
            line.starts_with("error[WLC016 ")
                && line.contains("[other] ")
                && line.contains(message)
                && line.contains(&context(name, "codex", source))
        });
        assert_eq!(matching.count(), 1, "{name}: {}", cli.stderr);
    }
}

#[test]
fn fx3_filtered_core_lint_checks_merged_selectors_with_the_siblings_declarations() {
    let fixture = merged_selector_fixture("fx3-core-merged-selector", "");
    let project = fixture.load();
    let selected = lint::run(&project, false, &|plugin| {
        plugin.is_none() || plugin == Some("demo")
    });
    let errors: Vec<_> = selected
        .iter()
        .filter(|finding| finding.rule() == &WLC016)
        .collect();
    assert_eq!(errors.len(), 2, "{selected:?}");
    for (name, source, message) in [
        ("guide", MERGED_GUIDE, INVALID_FAST),
        ("conflict", MERGED_CONFLICT, DEFAULT_CONFLICT),
    ] {
        let error = errors
            .iter()
            .find(|error| error.artifact.as_ref().unwrap().name == name)
            .unwrap_or_else(|| panic!("missing {name}: {errors:?}"));
        assert_eq!(error.plugin.as_deref(), Some("other"), "{error:?}");
        assert_eq!(error.host.as_deref(), Some("codex"), "{error:?}");
        assert_eq!(error.severity, Severity::Error, "{error:?}");
        assert_eq!(
            error.location.as_deref(),
            Path::new(source).components().collect::<PathBuf>().to_str(),
            "{error:?}"
        );
        assert!(error.message.contains(message), "{error:?}");
    }
}

#[test]
fn fx3_filtered_core_lint_omits_selectors_when_plugin_excludes_merge_host() {
    let fixture = merged_selector_fixture(
        "fx3-selector-plugin-excludes-merge",
        "targets: {supported: [claude-code]}\n",
    );
    let selected = lint::run(&fixture.load(), false, &|plugin| {
        plugin.is_none() || plugin == Some("demo")
    });
    assert!(
        selected.iter().all(|finding| finding.rule() != &WLC016),
        "{selected:?}"
    );
}

#[test]
fn fx3_repeated_codex_hosts_report_and_write_a_role_once() {
    let fixture = Fixture::new(
        "fx3-duplicate-codex",
        "targets: {supported: [codex, codex]}\n",
    );
    fixture.agent("reviewer", HELD);
    let project = fixture.load();
    let diagnostics = lint::run(&project, false, &|_| true);
    let core: Vec<_> = diagnostics
        .iter()
        .filter(|finding| finding.rule() == &WLC017)
        .collect();

    let lint = run(fixture.cmd("lint"));
    let build = run(fixture.build("dist"));
    assert!(lint.success, "{}", lint.stderr);
    assert!(build.success, "{}", build.stderr);
    assert!(fixture.0.join("dist").join(CODEX_AGENT).is_file());
    let cli = findings(&lint.stderr, "WLC017");
    let written = findings(&build.stderr, "WLC017");
    let summaries = lines_with(&build.stderr, "built 1 file(s) for 1 target(s)");
    assert_eq!(
        (core.len(), cli.len(), written.len(), summaries.len()),
        (1, 1, 1, 1),
        "core: {core:?}\nlint: {}\nbuild: {}",
        lint.stderr,
        build.stderr
    );
    assert_held_effort(cli[0]);
    assert_held_effort(written[0]);
    assert_eq!(core[0].host.as_deref(), Some("codex"));
    assert_eq!(core[0].artifact.as_ref().unwrap().name, "reviewer");
    assert_eq!(
        core[0].location.as_deref(),
        Path::new(AGENT).components().collect::<PathBuf>().to_str()
    );
    assert!(
        core[0]
            .message
            .contains(&format!("`{EFFORT}` rejected value `held`"))
    );
}

#[test]
fn fx3_host_enumeration_keeps_order_and_preserves_default_and_unknown_handling() {
    let default = Fixture::new("fx3-default-hosts", "targets: {supported: []}\n");
    assert_eq!(
        lint::project_hosts(&default.load())
            .iter()
            .map(|host| host.id)
            .collect::<Vec<_>>(),
        ["claude-code", "cursor", "agents-md", "opencode", "codex"],
    );
    let fixture = Fixture::new(
        "fx3-host-order",
        "targets: {supported: [cursor, codex, unknown-host, cursor, claude-code, codex]}\n",
    );
    let build = run(fixture.build("dist"));
    assert_eq!(build.code, Some(1), "{}", build.stderr);
    assert!(build.stderr.contains("unknown-host"), "{}", build.stderr);
    let lint = run(fixture.cmd("lint"));
    let unknown = findings(&lint.stderr, "WLF002");
    assert_eq!(lint.code, Some(1), "{}", lint.stderr);
    assert_eq!(unknown.len(), 1, "{}", lint.stderr);
    assert!(unknown[0].contains("unknown-host"), "{}", lint.stderr);
    assert_eq!(
        lint::project_hosts(&fixture.load())
            .iter()
            .map(|host| host.id)
            .collect::<Vec<_>>(),
        ["cursor", "codex", "claude-code"],
    );
}
