use super::*;

const WHEN_FAST: &str =
    "targets:\n  codex:\n    when:\n      fast: {model_reasoning_effort: ultra}\n";

fn add_fast_checker(fixture: &Fixture, plugin: &str, name: &str) {
    fixture.write(
        &format!("plugins/{plugin}/plugin.yaml"),
        format!("{PLUGIN}{FAST_PARAM}"),
    );
    fixture.source(
        &format!("plugins/{plugin}/agents/{name}.md"),
        "Checks.",
        WHEN_FAST,
        "CHECK-BODY",
    );
}

fn codex_runs(
    fixture: &Fixture,
    build: Command,
    param: &str,
) -> impl Iterator<Item = (&'static str, Run)> {
    codex_commands(fixture, build)
        .into_iter()
        .map(move |(command, mut invocation)| {
            invocation.args(["--param", param]);
            (command, run(invocation))
        })
}

fn assert_fast_failure(command: &str, failed: &Run) {
    assert_eq!(failed.code, Some(1), "{command}: {}", failed.stderr);
    assert_fast_error(command, &failed.stderr);
    assert!(failed.stdout.is_empty(), "{command}: {}", failed.stdout);
    assert!(
        !failed.stderr.contains("template render failed"),
        "{command}: {}",
        failed.stderr
    );
}

fn add_duplicate(fixture: &Fixture) {
    for path in ["skills/duplicate.md", "skills/duplicate/SKILL.md"] {
        fixture.source(&format!("plugins/a/{path}"), "Example.", "", "Example.");
    }
}

/// ADR-0030 D6: `a`'s malformed root variant must not hide `c`'s parameter error. The lookup
/// that needs the unresolved value is skipped; `b`'s independent held effort stays.
#[test]
fn a_malformed_root_variant_keeps_another_plugins_parameter_error() {
    let fixture = published_root_variant_fixture("root-variant-param");
    add_fast_checker(&fixture, "c", "checker");
    let held = held_effort_control(&fixture, fixture.mapped_build("dist"));
    let agent_before = fixture.bytes(B_REVIEWER_ROLE);
    let map_before = fixture.bytes("dist/.weaft/codex.sourcemap.json");
    let zip_before = fixture.bytes("out/codex.zip");

    fs::rename(
        fixture.0.join(VALID_VARIANT),
        fixture.0.join(MALFORMED_VARIANT),
    )
    .unwrap();
    for (command, failed) in codex_runs(&fixture, fixture.mapped_build("dist"), "fast=maybe") {
        assert_eq!(failed.code, Some(1), "{command}: {}", failed.stderr);
        assert_variant_and_effort(command, &failed.stderr, &held);
        assert_fast_error(command, &failed.stderr);
        assert!(
            !failed.stdout.contains("-BODY"),
            "{command}: {}",
            failed.stdout
        );
    }
    assert_eq!(fixture.bytes(B_REVIEWER_ROLE), agent_before);
    assert_eq!(
        fixture.bytes("dist/.weaft/codex.sourcemap.json"),
        map_before
    );
    assert_eq!(fixture.bytes("out/codex.zip"), zip_before);
}

/// ADR-0012 item 11 keeps the collection-wide WLP015 stop, even with `a` filtered out, and
/// ADR-0039 D7 still reports `b`'s held effort once beside it.
#[test]
fn a_duplicate_in_one_plugin_keeps_another_plugins_rejected_effort() {
    let fixture = published_root_variant_fixture("duplicate-effort");
    add_fast_checker(&fixture, "c", "checker");
    let held = held_effort_control(&fixture, fixture.build("dist"));
    let agent_before = fixture.bytes(B_REVIEWER_ROLE);
    let zip_before = fixture.bytes("out/codex.zip");

    let check_duplicate = |command: &str, run: &Run| {
        assert_eq!(run.code, Some(1), "{command}: {}", run.stderr);
        let duplicate = lines_with(&run.stderr, "WLP015");
        assert_eq!(duplicate.len(), 1, "{command}: {}", run.stderr);
        assert!(
            duplicate[0].contains("plugin `a` declares skill `duplicate` twice"),
            "{command}: {}",
            run.stderr
        );
        assert_eq!(
            lines_with(&run.stderr, "WLC017"),
            [held.as_str()],
            "{command}"
        );
        assert!(run.stdout.is_empty(), "{command}: {}", run.stdout);
    };
    for (command, control) in codex_runs(&fixture, fixture.build("dist"), "fast=maybe") {
        assert_eq!(control.code, Some(1), "{command}: {}", control.stderr);
        assert_fast_error(command, &control.stderr);
        assert_eq!(lines_with(&control.stderr, "WLC017"), [held.as_str()]);
    }
    add_duplicate(&fixture);
    for (command, failed) in codex_runs(&fixture, fixture.build("dist"), "fast=maybe") {
        check_duplicate(command, &failed);
        assert_fast_error(command, &failed.stderr);
    }
    for command in ["build", "preview"] {
        check_duplicate(command, &filtered(&fixture, command, "b"));
    }
    assert_eq!(fixture.bytes(B_REVIEWER_ROLE), agent_before);
    assert_eq!(fixture.bytes("out/codex.zip"), zip_before);
}

#[test]
fn a_duplicate_with_repeated_targets_reports_the_held_effort_once() {
    let fixture = root_variant_fixture("duplicate-repeated-host");
    let manifest = fixture
        .read("weaft.yaml")
        .replace("[codex]", "[codex, codex]");
    fixture.write("weaft.yaml", manifest);
    add_duplicate(&fixture);
    let mut explicit = fixture.build("dist");
    explicit.args(["--target", "codex"]);
    let explicit = run(explicit);
    let implicit = run(fixture.build("dist"));
    for failed in [&explicit, &implicit] {
        assert_eq!(failed.code, Some(1), "{}", failed.stderr);
        assert_eq!(
            lines_with(&failed.stderr, "WLP015").len(),
            1,
            "{}",
            failed.stderr
        );
        assert_eq!(
            lines_with(&failed.stderr, "WLC017").len(),
            1,
            "{}",
            failed.stderr
        );
    }
    assert_eq!(implicit.stderr, explicit.stderr);
}

#[test]
fn an_earlier_fatal_render_keeps_another_plugins_parameter_error() {
    let fixture = published_root_variant_fixture("fatal-render-param");
    fixture.source("plugins/a/skills/check.md", "Checks files.", "", "Check.");
    add_fast_checker(&fixture, "c", "checker");
    let held = held_effort_control(&fixture, fixture.build("dist"));
    let agent_before = fixture.bytes(B_REVIEWER_ROLE);
    let zip_before = fixture.bytes("out/codex.zip");

    fixture.source("plugins/a/agents/first.md", "First.", "", "{{ missing }}");
    for (command, failed) in codex_runs(&fixture, fixture.build("dist"), "fast=maybe") {
        assert_eq!(failed.code, Some(1), "{command}: {}", failed.stderr);
        let render = "template render failed for codex: first";
        assert_eq!(
            lines_with(&failed.stderr, render).len(),
            1,
            "{command}: {}",
            failed.stderr
        );
        assert_eq!(
            lines_with(&failed.stderr, "WLC017"),
            [held.as_str()],
            "{command}"
        );
        assert_fast_error(command, &failed.stderr);
        assert!(failed.stdout.is_empty(), "{command}: {}", failed.stdout);
    }
    assert_eq!(fixture.bytes(B_REVIEWER_ROLE), agent_before);
    assert_eq!(fixture.bytes("out/codex.zip"), zip_before);
}

#[test]
fn an_invalid_boolean_keeps_only_condition_free_effort_in_the_same_plugin() {
    for checker in ["a-checker", "z-checker"] {
        let fixture = root_variant_fixture(checker);
        add_fast_checker(&fixture, "b", checker);
        let controls = codex_runs(&fixture, fixture.build("dist"), "fast=false");
        let rejected = codex_runs(&fixture, fixture.build("dist"), "fast=maybe");
        for ((command, control), (_, failed)) in controls.zip(rejected) {
            assert!(control.success, "{command}: {}", control.stderr);
            let held = held_effort_line(&control.stderr);
            assert_eq!(failed.code, Some(1), "{command}: {}", failed.stderr);
            assert_fast_error(command, &failed.stderr);
            assert_eq!(
                lines_with(&failed.stderr, "WLC017"),
                [held],
                "{command}: {}",
                failed.stderr
            );
            assert!(failed.stdout.is_empty(), "{command}: {}", failed.stdout);
        }
    }
}

#[test]
fn an_invalid_boolean_keeps_effort_from_a_known_selector() {
    let fixture = root_variant_fixture("known-effort-selector");
    fixture.write(
        "plugins/b/plugin.yaml",
        format!("{PLUGIN}{FAST_PARAM}  effort: {{type: bool, default: true}}\n"),
    );
    fixture.source(
            "plugins/b/agents/reviewer.md",
            "Reviews files.",
            "targets:\n  codex:\n    model_reasoning_effort: low\n    when:\n      effort: {model_reasoning_effort: ultra}\n",
            "REVIEW-BODY",
        );
    for (command, failed) in codex_runs(&fixture, fixture.build("dist"), "fast=maybe") {
        assert_fast_failure(command, &failed);
        let held = effort_line(
            &failed.stderr,
            "when.effort.model_reasoning_effort",
            "plugins/b/agents/reviewer.md",
        );
        assert!(held.contains("[b]"), "{command}: {}", failed.stderr);
    }
    for (command, control) in codex_runs(&fixture, fixture.build("dist"), "effort=false") {
        assert!(control.success, "{command}: {}", control.stderr);
        assert!(
            !control.stderr.contains("WLC017"),
            "{command}: {}",
            control.stderr
        );
    }
}

#[test]
fn an_unresolved_selector_blocks_only_fields_it_can_replace() {
    let fixture = root_variant_fixture("unresolved-effort-selector");
    fixture.write("plugins/b/plugin.yaml", format!("{PLUGIN}{FAST_PARAM}"));
    for (branch, warns) in [
        ("model_reasoning_effort: low", false),
        ("model: gpt-6.2-sol", true),
    ] {
        fixture.source(
                "plugins/b/agents/reviewer.md",
                "Reviews files.",
                &format!("targets:\n  codex:\n    model_reasoning_effort: ultra\n    when:\n      fast: {{{branch}}}\n"),
                "REVIEW-BODY",
            );
        for (command, failed) in codex_runs(&fixture, fixture.build("dist"), "fast=maybe") {
            assert_fast_failure(command, &failed);
            if warns {
                held_effort_line(&failed.stderr);
            } else {
                assert!(
                    !failed.stderr.contains("WLC017"),
                    "{command}: {}",
                    failed.stderr
                );
            }
        }
    }
    for (command, control) in codex_runs(&fixture, fixture.build("dist"), "fast=false") {
        assert!(control.success, "{command}: {}", control.stderr);
        held_effort_line(&control.stderr);
    }
}

#[test]
fn an_invalid_boolean_keeps_shape_errors_and_the_later_clean_host() {
    let fixture = Fixture::new("param-and-shape", COLLECTION);
    let bad_agent = "plugins/bad/agents/reviewer.md";
    let clean_agent = "plugins/clean/agents/reviewer.md";
    fixture.write(
            "plugins/bad/plugin.yaml",
            format!("{PLUGIN}targets: {{supported: [codex]}}\n{FAST_PARAM}  inactive: {{type: bool, default: false}}\n"),
        );
    fixture.write(
        "plugins/clean/plugin.yaml",
        format!("{PLUGIN}targets: {{supported: [claude-code]}}\n"),
    );
    fixture.source(bad_agent, "Reviews files.", "", "BEFORE");
    let skill = "plugins/bad/skills/review.md";
    fixture.source(skill, "Reviews files.", "", "Review.");
    fixture.mapped_build("dist").assert().success();
    assert!(run(fixture.codex_zip()).success);
    let agent_path = "dist/codex/plugins/bad/roles/reviewer.md";
    let map_path = "dist/.weaft/codex.sourcemap.json";
    let agent_before = fixture.bytes(agent_path);
    assert_eq!(agent_before, b"BEFORE\n");
    let map_before = fixture.bytes(map_path);
    let zip_before = fixture.bytes("out/codex.zip");
    for (block, leaf) in [
        ("model: [gpt-6.2-sol]", "model"),
        (
            "when: {inactive: {model: [gpt-6.2-sol]}}",
            "when.inactive.model",
        ),
        ("when: {ghost: {model: gpt-6.2-sol}}", "when.ghost"),
        ("when: {inactive: []}", "when.inactive"),
    ] {
        let clean_body = format!("Clean body for {leaf}.");
        fixture.source(clean_agent, "Reviews files.", "", &clean_body);
        fixture.source(
            bad_agent,
            "Reviews files.",
            &format!("targets:\n  codex:\n    {block}\n"),
            "FAILED-AFTER {{ missing }}",
        );
        for (command, failed) in codex_runs(&fixture, fixture.mapped_build("dist"), "fast=maybe") {
            assert_fast_failure(command, &failed);
            assert!(
                shape_line(&failed.stderr, leaf, "codex").contains("[bad]"),
                "{command}: {}",
                failed.stderr
            );
        }
        assert_eq!(fixture.bytes(agent_path), agent_before);
        assert_eq!(fixture.bytes(map_path), map_before);
        assert_eq!(fixture.bytes("out/codex.zip"), zip_before);
        assert!(
            fixture
                .read(&format!("dist/claude-code/{clean_agent}"))
                .contains(&clean_body)
        );
    }
}

#[test]
fn directory_io_failure_keeps_rejected_effort() {
    let flat = Fixture::new("output-file-flat", "targets: {supported: [codex]}\n");
    flat.agent("reviewer", HELD_EFFORT);
    let collection = root_variant_fixture("output-file-collection");
    for (fixture, error, source) in [
        (&flat, "creating blocked", AGENT),
        (
            &collection,
            "inspecting output destination blocked: expected a directory",
            "plugins/b/agents/reviewer.md",
        ),
    ] {
        fixture.write("blocked", "Prior file.");
        let failed = run(fixture.build("blocked"));
        assert_eq!(failed.code, Some(1), "{}", failed.stderr);
        assert!(failed.stderr.contains(error), "{}", failed.stderr);
        effort_line(&failed.stderr, "model_reasoning_effort", source);
        assert_eq!(fixture.read("blocked"), "Prior file.");
    }
}

#[cfg(unix)]
#[test]
fn zip_keeps_shape_and_portable_member_errors() {
    let fixture = Fixture::new(
        "zip-shape-inventory",
        "targets: {supported: [claude-code]}\n",
    );
    fixture.source(SKILL, "Reviews files.", "", "Review.");
    let zip = || {
        let mut zip = fixture.build("out");
        zip.args(["--target", "claude-code", "--zip"]);
        run(zip)
    };
    assert!(zip().success);
    let archive = "out/claude-code.zip";
    let before = fixture.bytes(archive);
    fixture.write("assets/CON.bin", "Not portable.");
    let control = zip();
    assert_eq!(control.code, Some(1), "{}", control.stderr);
    assert!(
        control
            .stderr
            .contains("invalid archive path component \"CON.bin\""),
        "{}",
        control.stderr
    );

    fixture.agent(
        "reviewer",
        "targets:\n  claude-code:\n    when: {ghost: {tools: [Read]}}\n",
    );
    let failed = zip();
    assert_eq!(failed.code, Some(1), "{}", failed.stderr);
    shape_line(&failed.stderr, "when.ghost", "claude-code");
    assert!(
        failed.stderr.contains(control.stderr.trim()),
        "{}",
        failed.stderr
    );
    assert_eq!(fixture.bytes(archive), before);
}

#[test]
fn flat_invalid_params_keep_effort_without_publishing() {
    let fixture = Fixture::new(
        "flat-param-effort",
        &format!("targets: {{supported: [codex]}}\n{FAST_PARAM}"),
    );
    fixture.agent("reviewer", HELD_EFFORT);
    for (command, control) in codex_runs(&fixture, fixture.mapped_build("dist"), "fast=false") {
        assert!(control.success, "{command}: {}", control.stderr);
        effort_line(&control.stderr, "model_reasoning_effort", AGENT);
    }
    let paths = [
        format!("dist/{CODEX_AGENT}"),
        "dist/.weaft/codex.sourcemap.json".into(),
        "out/codex.zip".into(),
    ];
    let before = paths.each_ref().map(|path| fixture.bytes(path));
    fixture.source(
        AGENT,
        "Reviews files.",
        HELD_EFFORT,
        "CHANGED {{ missing }}",
    );
    fixture.write(
        "weaft.yaml",
        format!(
            "name: fixture\nversion: 0.1.0\ntargets: {{supported: [codex, codex]}}\n{FAST_PARAM}"
        ),
    );
    for (command, failed) in codex_runs(&fixture, fixture.mapped_build("dist"), "fast=maybe") {
        assert_fast_failure(command, &failed);
        effort_line(&failed.stderr, "model_reasoning_effort", AGENT);
    }
    fs::remove_file(fixture.0.join(AGENT)).unwrap();
    for (command, failed) in codex_runs(&fixture, fixture.mapped_build("dist"), "fast=maybe") {
        assert_fast_failure(command, &failed);
        assert_eq!(
            failed
                .stderr
                .lines()
                .filter(|line| !line.is_empty())
                .count(),
            2,
            "{command}: {}",
            failed.stderr
        );
    }
    assert_eq!(paths.each_ref().map(|path| fixture.bytes(path)), before);
}

#[test]
fn a_plugin_redeclaring_a_root_parameter_selects_its_own_default() {
    let fixture = Fixture::new(
        "plugin-redeclared",
        &format!("{COLLECTION}parameters:\n  fast: {{type: bool, default: false}}\n"),
    );
    fixture.write(
        "plugins/demo/plugin.yaml",
        format!("{PLUGIN}parameters:\n  fast: {{type: bool, default: true}}\n"),
    );
    fixture.write("plugins/other/plugin.yaml", PLUGIN);
    let pinned = "targets:\n  codex:\n    when:\n      fast: {model: gpt-6.2-sol}\n";
    fixture.source(
        "plugins/demo/agents/reviewer.md",
        "Reviews files.",
        pinned,
        "Review.",
    );
    fixture.source("plugins/other/agents/helper.md", "Helps.", pinned, "Help.");
    for (plugin, name) in [("demo", "reviewer"), ("other", "helper")] {
        fixture.source(
            &format!("plugins/{plugin}/skills/review.md"),
            "Dispatches the role.",
            "",
            &format!("{{{{ dispatch('{name}') }}}}"),
        );
    }
    fixture.build("dist").assert().success();
    let redeclared = fixture.read("dist/codex/plugins/demo/skills/review/SKILL.md");
    assert!(redeclared.contains("roles/reviewer.md"), "{redeclared}");
    assert_eq!(
        redeclared.matches(r#""model": "gpt-6.2-sol""#).count(),
        2,
        "{redeclared}"
    );
    let inherited = fixture.read("dist/codex/plugins/other/skills/review/SKILL.md");
    assert!(inherited.contains("roles/helper.md"), "{inherited}");
    assert!(!inherited.contains(r#""model":"#), "{inherited}");
}
