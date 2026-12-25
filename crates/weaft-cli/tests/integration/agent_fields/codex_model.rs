use super::*;

const MANIFEST: &str =
    "targets: {supported: [codex]}\nparameters:\n  fast: {type: bool, default: false}\n";

fn emitted(fixture: &Fixture, out: &str, name: &str) -> String {
    fixture.read(&format!("{out}/codex/.codex/agents/{name}.toml"))
}

fn codex_fixture(tag: &str) -> Fixture {
    let fixture = Fixture::new(tag, MANIFEST);
    fixture.agent("model-only", "targets:\n  codex: {model: gpt-6.2-sol}\n");
    fixture.agent(
        "effort-only",
        "targets:\n  codex: {model_reasoning_effort: xhigh}\n",
    );
    fixture.agent(
        "paired",
        "targets:\n  codex: {model: gpt-6.2-astra, model_reasoning_effort: xhigh}\n",
    );
    fixture.agent("alias-only", "model: opus\n");
    fixture.agent(
            "fast-pin",
            "targets:\n  codex:\n    when:\n      fast: {model: gpt-6.1-terra, model_reasoning_effort: low}\n",
        );
    fixture
}

#[test]
fn model_and_effort_are_independent_override_only_fields() {
    let fixture = codex_fixture("codex-independent");
    let build = run(fixture.build("dist"));
    assert!(build.success, "{}", build.stderr);
    assert!(!build.stderr.contains("WLC017"), "{}", build.stderr);
    let lint = run(fixture.cmd("lint"));
    assert!(lint.success, "{}", lint.stderr);
    assert!(!lint.stderr.contains("WLC017"), "{}", lint.stderr);
    for (name, model, effort) in [
        ("model-only", Some("gpt-6.2-sol"), None),
        ("effort-only", None, Some("xhigh")),
        ("paired", Some("gpt-6.2-astra"), Some("xhigh")),
        ("alias-only", None, None),
        ("fast-pin", None, None),
    ] {
        let agent = emitted(&fixture, "dist", name);
        assert_eq!(toml_value(&agent, "model"), model, "{name}: {agent}");
        assert_eq!(
            toml_value(&agent, "model_reasoning_effort"),
            effort,
            "{name}: {agent}"
        );
    }

    fixture
        .build("fast")
        .args(["--param", "fast=true"])
        .assert()
        .success();
    let fast = emitted(&fixture, "fast", "fast-pin");
    assert_eq!(toml_value(&fast, "model"), Some("gpt-6.1-terra"), "{fast}");
    assert_eq!(
        toml_value(&fast, "model_reasoning_effort"),
        Some("low"),
        "{fast}"
    );
}

#[test]
fn a_top_level_model_stays_unrepresented_on_codex() {
    let fixture = codex_fixture("codex-top-level");
    let lint = run(fixture.cmd("lint"));
    assert!(lint.success, "{}", lint.stderr);
    assert!(
        lines_with(&lint.stderr, "WLC003").iter().any(|line| line
            .contains("weaft does not emit the authored `model` field for `codex`")
            && line.contains("alias-only")),
        "{}",
        lint.stderr
    );
    for represented in [
        "`targets.codex.model`",
        "`targets.codex.model_reasoning_effort`",
    ] {
        assert!(
            !lint.stderr.contains(represented),
            "{represented}: {}",
            lint.stderr
        );
    }
    assert!(!lint.stderr.contains("WLC017"), "{}", lint.stderr);
}

#[test]
fn a_bare_top_level_codex_effort_warns_by_default() {
    let fixture = Fixture::new("codex-bare-effort", "targets: {supported: [codex]}\n");
    fixture.agent("reviewer", "model_reasoning_effort: high\n");

    let lint = run(fixture.cmd("lint"));
    assert!(lint.success, "{}", lint.stderr);
    let findings = lines_with(&lint.stderr, "warning[WLC005 ");
    assert_eq!(findings.len(), 1, "{}", lint.stderr);
    assert!(
        findings[0].contains("unknown field `model_reasoning_effort`")
            && findings[0].contains("reviewer"),
        "{}",
        lint.stderr
    );
}

#[test]
fn top_level_codex_effort_keeps_wlc005_independent_of_override_values() {
    let fixture = Fixture::new(
        "codex-top-level-effort-rule",
        "targets: {supported: [codex]}\nlint: {rules: {WLC003: off, WLC005: error}}\n",
    );
    fixture.agent(
        "reviewer",
        "targets: {codex: {model_reasoning_effort: low}}\n",
    );
    let clean = run(fixture.cmd("lint"));
    assert!(
        clean.success && !clean.stderr.contains("WLC017"),
        "{}",
        clean.stderr
    );

    for (native_value, emitted_effort) in [("low", Some("low")), ("ultra", None)] {
        fixture.agent(
                "reviewer",
                &format!("model_reasoning_effort: high\ntargets: {{codex: {{model_reasoning_effort: {native_value}}}}}\n"),
            );
        let build = run(fixture.build("dist"));
        assert!(build.success, "{}", build.stderr);
        let agent = emitted(&fixture, "dist", "reviewer");
        assert_eq!(
            toml_value(&agent, "model_reasoning_effort"),
            emitted_effort,
            "{agent}"
        );

        let lint = run(fixture.cmd("lint"));
        assert!(!lint.stderr.contains("WLC003"), "{}", lint.stderr);
        let effort = lines_with(&lint.stderr, "warning[WLC017 ");
        if emitted_effort.is_some() {
            assert!(effort.is_empty(), "{}", lint.stderr);
        } else {
            assert_eq!(effort.len(), 1, "{}", lint.stderr);
            assert!(
                effort[0].contains("`targets.codex.model_reasoning_effort` rejected value `ultra`"),
                "{}",
                lint.stderr
            );
        }
        assert_eq!(lint.code, Some(1), "{native_value}: {}", lint.stderr);
        let unknown = lines_with(&lint.stderr, "error[WLC005 ");
        assert_eq!(unknown.len(), 1, "{}", lint.stderr);
        assert!(
            unknown[0].contains("unknown field `model_reasoning_effort`")
                && unknown[0].contains("reviewer"),
            "{}",
            lint.stderr
        );
    }
}

#[test]
fn a_malformed_model_retains_the_independent_held_effort_warning() {
    assert_malformed_model_retains_held_effort("targets.codex.model_reasoning_effort", |model| {
        format!(
            "targets:\n  codex:\n    model_reasoning_effort: held\n    when:\n      fast: {{model: {model}}}\n"
        )
    });
}

#[test]
fn a_malformed_model_retains_the_held_effort_in_the_same_active_branch() {
    assert_malformed_model_retains_held_effort(
        "targets.codex.when.fast.model_reasoning_effort",
        |model| {
            format!(
                "targets:\n  codex:\n    model_reasoning_effort: low\n    when:\n      fast: {{model: {model}, model_reasoning_effort: held}}\n"
            )
        },
    );
}

fn assert_malformed_model_retains_held_effort(effort_path: &str, fields: impl Fn(&str) -> String) {
    let fixture = Fixture::new(
        &format!("codex-independent-effort-{effort_path}"),
        "targets: {supported: [codex]}\nparameters:\n  fast: {type: bool, default: true}\n",
    );
    fixture.agent("reviewer", &fields("gpt-6.2-sol"));
    let initial = run(fixture.build("dist"));
    assert!(initial.success, "{}", initial.stderr);
    let agent = emitted(&fixture, "dist", "reviewer");
    assert_eq!(
        toml_value(&agent, "model_reasoning_effort"),
        None,
        "{agent}"
    );
    let effort = lines_with(&initial.stderr, "warning[WLC017 ");
    assert_eq!(effort.len(), 1, "{}", initial.stderr);
    assert!(
        effort[0].contains(&format!("`{effort_path}` rejected value `held`"))
            && effort[0].rsplit_once(" (").is_some_and(|(_, attribution)| {
                attribution.replace('\\', "/") == "reviewer → codex, agents/reviewer.md)"
            }),
        "{}",
        initial.stderr
    );
    let agent_path = format!("dist/{CODEX_AGENT}");
    let before = fixture.bytes(&agent_path);

    fixture.agent("reviewer", &fields("true"));
    for command in [fixture.build("dist"), fixture.cmd("lint")] {
        let result = run(command);
        let findings = lines_with(&result.stderr, "error[WLC016 ");
        assert_eq!(result.code, Some(1), "{}", result.stderr);
        assert_eq!(findings.len(), 1, "{}", result.stderr);
        assert!(
            findings[0].contains("`targets.codex.when.fast.model` must be a string")
                && findings[0]
                    .rsplit_once(" (")
                    .is_some_and(|(_, attribution)| {
                        attribution.replace('\\', "/") == "reviewer → codex, agents/reviewer.md)"
                    }),
            "{}",
            result.stderr
        );
        assert_eq!(
            lines_with(&result.stderr, "warning[WLC017 "),
            effort,
            "{}",
            result.stderr
        );
    }
    assert_eq!(fixture.bytes(&agent_path), before);
}

#[test]
fn a_malformed_or_ambiguous_effort_winner_has_no_value_warning() {
    let fixture = Fixture::new(
        "codex-uncertain-effort-winner",
        "targets: {supported: [codex]}\nparameters:\n  fast: {type: bool, default: true}\n  deep: {type: bool, default: true}\n",
    );
    for branches in [
        "      fast: {model_reasoning_effort: 42}\n",
        "      fast: {model_reasoning_effort: held}\n      deep: {model_reasoning_effort: ultra}\n",
    ] {
        fixture.agent(
            "reviewer",
            &format!("targets:\n  codex:\n    model_reasoning_effort: held\n    when:\n{branches}"),
        );
        for command in [fixture.build("dist"), fixture.cmd("lint")] {
            let result = run(command);
            assert_eq!(result.code, Some(1), "{}", result.stderr);
            let errors = lines_with(&result.stderr, "error[WLC016 ");
            assert_eq!(errors.len(), 1, "{}", result.stderr);
            assert!(
                errors[0].contains("model_reasoning_effort"),
                "{}",
                result.stderr
            );
            assert!(!result.stderr.contains("WLC017"), "{}", result.stderr);
        }
        assert!(!fixture.0.join("dist").join(CODEX_AGENT).exists());
    }
}

#[test]
fn invalid_native_values_are_reported_once_and_omitted() {
    let fixture = Fixture::new("codex-invalid", MANIFEST);
    fixture.agent(
        "spaced-model",
        "targets:\n  codex: {model: \" gpt-x \", model_reasoning_effort: low}\n",
    );
    fixture.agent(
        "empty-model",
        "targets:\n  codex: {model: \"\", model_reasoning_effort: medium}\n",
    );
    fixture.agent(
        "held-effort",
        "targets:\n  codex: {model: gpt-6.2-sol, model_reasoning_effort: ultra}\n",
    );
    let build = run(fixture.build("dist"));
    assert!(build.success, "{}", build.stderr);
    for output in [&build.stderr, &run(fixture.cmd("lint")).stderr] {
        let findings = lines_with(output, "WLC017");
        assert_eq!(findings.len(), 3, "{output}");
        // The rejected value is rendered between backticks, so whitespace and emptiness show.
        for (name, path, value) in [
            ("spaced-model", "targets.codex.model", "` gpt-x `"),
            ("empty-model", "targets.codex.model", "``"),
            (
                "held-effort",
                "targets.codex.model_reasoning_effort",
                "`ultra`",
            ),
        ] {
            assert!(
                findings.iter().any(|line| line.contains(name)
                    && line.contains(path)
                    && line.contains(value)
                    && line.contains("codex")),
                "{name}: {output}"
            );
        }
        // Only the effort row names the pinned release; model slugs keep their text.
        let release = "`ultra` is outside weaft's accepted Codex effort vocabulary for \
                           openai/codex rust-v0.177.4";
        let named: Vec<&&str> = findings
            .iter()
            .filter(|l| l.contains("vocabulary"))
            .collect();
        assert!(
            named.len() == 1 && named[0].contains("held-effort") && named[0].contains(release),
            "{output}"
        );
    }
    for (name, model, effort) in [
        ("spaced-model", None, Some("low")),
        ("empty-model", None, Some("medium")),
        ("held-effort", Some("gpt-6.2-sol"), None),
    ] {
        let agent = emitted(&fixture, "dist", name);
        assert_eq!(toml_value(&agent, "model"), model, "{name}: {agent}");
        assert_eq!(
            toml_value(&agent, "model_reasoning_effort"),
            effort,
            "{name}: {agent}"
        );
        assert!(agent.contains("Review files."), "{agent}");
    }
}

#[cfg(target_os = "linux")]
#[test]
fn held_effort_warning_identifies_a_non_utf8_source() {
    use std::ffi::OsStr;
    use std::os::unix::ffi::OsStrExt;

    let fixture = Fixture::new("non-utf8-held-effort", MANIFEST);
    fixture.agent(
        "held-effort",
        "targets:\n  codex: {model_reasoning_effort: ultra}\n",
    );
    let source = fixture.0.join("agents/held-effort.md");
    let native_name = OsStr::from_bytes(b"reviewer\xfe.md");
    fs::rename(&source, source.with_file_name(native_name)).unwrap();
    let lookalike = "agents/reviewer\u{fffd}.md";
    fixture.write(
        lookalike,
        "---\nname: clean\ndescription: Reviews.\n---\nReview.\n",
    );

    for command in [fixture.build("dist"), fixture.cmd("lint")] {
        let result = run(command);
        assert!(result.success, "{}", result.stderr);
        let findings = lines_with(&result.stderr, "WLC017");
        assert_eq!(findings.len(), 1, "{}", result.stderr);
        assert!(
            findings[0].contains(r#""agents/reviewer\xFE.md""#) && !findings[0].contains(lookalike),
            "{}",
            result.stderr
        );
    }
    let role = emitted(&fixture, "dist", "held-effort");
    assert!(!role.contains("model_reasoning_effort"), "{role}");
}

#[test]
fn catalog_shared_efforts_are_admitted_and_others_are_held() {
    for (effort, expected) in [
        ("low", "mapped:low"),
        ("medium", "mapped:medium"),
        ("high", "mapped:high"),
        ("xhigh", "mapped:xhigh"),
        ("max", "rejected:max"),
        ("ultra", "rejected:ultra"),
        ("persistent", "rejected:persistent"),
        ("Low", "rejected:Low"),
        ("", "rejected:"),
        (" low ", "rejected: low "),
    ] {
        assert_eq!(
            subagent_lookup("codex", "model_reasoning_effort", Some(effort)),
            expected
        );
    }
    assert_eq!(
        subagent_lookup("codex", "model_reasoning_effort", None),
        "absent"
    );
    for (model, expected) in [
        ("gpt-6.2-sol", "mapped:gpt-6.2-sol"),
        ("provider/custom-model", "mapped:provider/custom-model"),
        (" gpt-x ", "rejected: gpt-x "),
        ("gpt-6.2-sol\t", "rejected:gpt-6.2-sol\t"),
        ("gpt-6.2-sol\n", "rejected:gpt-6.2-sol\n"),
        ("", "rejected:"),
    ] {
        assert_eq!(
            subagent_lookup("codex", "model", Some(model)),
            expected,
            "{model:?}"
        );
    }
}

fn fixture_json(name: &str) -> Json {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/port_agent_fields")
        .join(name);
    serde_json::from_str(&fs::read_to_string(path).unwrap()).unwrap()
}

/// The upstream catalog evidence `scripts/codex-effort-catalog.sh` writes (ADR-0039).
fn catalogs() -> Json {
    fixture_json("codex-effort-catalogs.json")
}

fn codex_effort_table() -> &'static ValueTable {
    let found = subagent_tables("codex", "model_reasoning_effort");
    assert_eq!(found.len(), 1, "expected one Codex effort table");
    found[0]
}

#[test]
fn the_catalog_fixture_records_the_floor_to_pin_range() {
    let evidence = catalogs();
    assert_eq!(evidence["floor"], "rust-v0.173.0");
    assert_eq!(evidence["pin"], "rust-v0.177.4");
    let tags = evidence["tags"].as_array().unwrap();
    assert_eq!(tags.first().unwrap()["tag"], "rust-v0.173.0");
    let pin = tags.last().unwrap();
    assert_eq!(pin["tag"], "rust-v0.177.4");
    assert_eq!(
        pin["tag_object"],
        "14cc20e95e9a22439fdd9a5ae1a52a6b3269263e"
    );
    assert_eq!(pin["commit"], "50c90d2e9294930c2a5ee77eb106498f1e2a096e");
    assert_eq!(
        pin["catalog_blob"],
        "4a770ec93bc3850a64b7335cd47bcae47e129a5e"
    );
    let catalogs = evidence["catalogs"].as_object().unwrap();
    let blobs: BTreeSet<&str> = tags
        .iter()
        .map(|tag| tag["catalog_blob"].as_str().unwrap())
        .collect();
    assert_eq!(blobs, catalogs.keys().map(String::as_str).collect());
    let pinned = &catalogs["4a770ec93bc3850a64b7335cd47bcae47e129a5e"];
    assert_eq!(
        pinned["sha256"],
        "46a084eb29fd60c0c70794695f30cf0a427f02622e5c5888001bd010de64d8cb"
    );
    assert_eq!(pinned["models"].as_object().unwrap().len(), 15);
    for tag in tags {
        // No tagged schema closes the vocabulary; the catalogs are the evidence.
        let schema = &tag["schema_reasoning_effort"];
        assert_eq!(schema["type"], "string", "{tag}");
        assert!(schema.get("enum").is_none(), "{tag}");
    }
}

/// The table is exactly the intersection of every model's efforts across every catalog.
#[test]
fn the_codex_effort_table_is_the_catalog_intersection() {
    let evidence = catalogs();
    let mut lists = evidence["catalogs"]
        .as_object()
        .unwrap()
        .values()
        .flat_map(|catalog| catalog["models"].as_object().unwrap().values())
        .map(|efforts| {
            efforts
                .as_array()
                .unwrap()
                .iter()
                .map(|effort| effort.as_str().unwrap())
                .collect::<BTreeSet<&str>>()
        });
    let first = lists.next().expect("at least one catalog model");
    let shared = lists.fold(first, |shared, efforts| &shared & &efforts);

    let table = codex_effort_table();
    assert_dated(table);
    assert!(
        table.source.contains("rust-v0.177.4") && table.source.contains("46a084eb"),
        "{}",
        table.source
    );
    let admitted: Vec<&str> = table.entries.iter().map(|&(from, _)| from).collect();
    let distinct: BTreeSet<&str> = admitted.iter().copied().collect();
    assert_eq!(admitted.len(), distinct.len(), "{admitted:?}");
    assert_eq!(distinct, shared);
    assert_eq!(shared, BTreeSet::from(["high", "low", "medium", "xhigh"]));
    for &(from, to) in table.entries {
        assert_eq!(from, to);
    }
}

#[test]
fn the_pinned_port_inventory_uses_only_admitted_efforts() {
    let inventory = fixture_json("port-effort-inventory.json");
    assert_eq!(inventory["repo"], "mozg-pipelines-weaft");
    assert_eq!(
        inventory["commit"],
        "4c2c86b27a7968af8ea7fef66eab043b53bd6fc9"
    );
    let counts = inventory["model_reasoning_effort"].as_object().unwrap();
    let mut total = 0;
    for (effort, count) in counts {
        assert_eq!(
            subagent_lookup("codex", "model_reasoning_effort", Some(effort.as_str())),
            format!("mapped:{effort}")
        );
        total += count.as_u64().unwrap();
    }
    assert_eq!(total, 107, "{counts:?}");
}

#[test]
fn a_rejected_conditional_value_is_reported_once_with_its_leaf_path() {
    let fixture = Fixture::new(
        "codex-conditional-invalid",
        "targets: {supported: [codex]}\nparameters:\n  fast: {type: bool, default: true}\n",
    );
    fixture.agent(
            "reviewer",
            "targets:\n  codex:\n    model: gpt-6.2-sol\n    model_reasoning_effort: low\n    when:\n      fast: {model: \" gpt-x \"}\n",
        );
    let build = run(fixture.build("dist"));
    assert!(build.success, "{}", build.stderr);
    let lint = run(fixture.cmd("lint"));
    for output in [&build.stderr, &lint.stderr] {
        let findings = lines_with(output, "WLC017");
        assert_eq!(findings.len(), 1, "{output}");
        let finding = findings[0];
        for part in ["targets.codex.when.fast.model", "` gpt-x `", "reviewer"] {
            assert!(finding.contains(part), "{part}: {output}");
        }
        assert!(!finding.contains("targets.codex.model"), "{output}");
    }
    let agent = emitted(&fixture, "dist", "reviewer");
    assert_eq!(toml_value(&agent, "model"), None, "{agent}");
    assert_eq!(
        toml_value(&agent, "model_reasoning_effort"),
        Some("low"),
        "{agent}"
    );

    let off = run({
        let mut command = fixture.build("off");
        command.args(["--param", "fast=false"]);
        command
    });
    assert!(off.success, "{}", off.stderr);
    assert!(!off.stderr.contains("WLC017"), "{}", off.stderr);
    let direct = emitted(&fixture, "off", "reviewer");
    assert_eq!(
        toml_value(&direct, "model"),
        Some("gpt-6.2-sol"),
        "{direct}"
    );
}

fn assert_attributed_control_warnings(output: &str) {
    let output = output.replace("plugins\\demo\\agents\\", "plugins/demo/agents/");
    let findings = lines_with(&output, "WLC017");
    assert_eq!(findings.len(), 3, "{output}");
    for (name, path, value, occurrences) in [
        ("tabbed", "targets.codex.model", r"`gpt-6.2-sol\t`", 1),
        ("wrapped", "targets.codex.model", r"`gpt-6.2-sol\n`", 1),
        (
            "effort",
            r"targets.codex.when.fast\n\u{2028}selector.model_reasoning_effort",
            r"`low\nextra\r\u{2029}`",
            2,
        ),
    ] {
        let context = format!("({name} → codex, plugins/demo/agents/{name}.md)");
        let attributed: Vec<_> = findings
            .iter()
            .filter(|line| line.ends_with(&context))
            .collect();
        assert_eq!(attributed.len(), 1, "{context}: {output}");
        let line = attributed[0];
        assert!(
            line.starts_with("warning[WLC017 ") && line.contains("[demo]") && line.contains(path),
            "{line}"
        );
        assert_eq!(line.matches(value).count(), occurrences, "{line}");
        assert!(!line.chars().any(char::is_control), "{line:?}");
    }
    assert!(!output.contains("low\nextra"), "{output}");
    assert!(!output.contains(['\u{2028}', '\u{2029}']), "{output}");
}

#[test]
fn codex_models_with_a_trailing_tab_or_newline_are_rejected() {
    let fixture = Fixture::new(
        "codex-trailing-whitespace",
        "plugins_dir: plugins\ntargets: {supported: [codex]}\nmarketplace: {name: fixture-market, owner: {name: Fixture}}\n",
    );
    let parameters = "parameters:\n  \"fast\\n\\u2028selector\": {type: bool, default: true}\n";
    fixture.write(
        "plugins/demo/plugin.yaml",
        format!(
            "version: 1.0.0\ndescription: Reviews files.\nauthor: {{name: Fixture}}\n{parameters}"
        ),
    );
    let native = Fixture::new(
        "codex-trailing-whitespace-native",
        &format!("targets: {{supported: [codex]}}\n{parameters}"),
    );
    for (name, fields) in [
        (
            "tabbed",
            "targets:\n  codex: {model: \"gpt-6.2-sol\\t\", model_reasoning_effort: low}\n",
        ),
        (
            "wrapped",
            "targets:\n  codex: {model: \"gpt-6.2-sol\\n\", model_reasoning_effort: low}\n",
        ),
        (
            "effort",
            "targets:\n  codex:\n    when:\n      \"fast\\n\\u2028selector\": {model_reasoning_effort: \"low\\nextra\\r\\u2029\"}\n",
        ),
    ] {
        fixture.source(
            &format!("plugins/demo/agents/{name}.md"),
            "Reviews files.",
            fields,
            "Review files.",
        );
        native.agent(name, fields);
    }
    let build = run(fixture.build("dist"));
    assert!(build.success, "{}", build.stderr);
    let lint = run(fixture.cmd("lint"));
    assert!(lint.success, "{}", lint.stderr);
    assert_attributed_control_warnings(&build.stderr);
    assert_attributed_control_warnings(&lint.stderr);
    native.build("dist").assert().success();
    for name in ["tabbed", "wrapped"] {
        let agent = emitted(&native, "dist", name);
        assert_eq!(toml_value(&agent, "model"), None, "{name}: {agent}");
        assert_eq!(
            toml_value(&agent, "model_reasoning_effort"),
            Some("low"),
            "{name}: {agent}"
        );
    }
    let effort = emitted(&native, "dist", "effort");
    assert_eq!(toml_value(&effort, "model_reasoning_effort"), None);
}
