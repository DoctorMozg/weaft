use super::*;
use crate::capability::{EffortValues, ModelNames, PI_SUBAGENTS, all};
use serde_json::Value as Json;
use std::collections::BTreeSet;
use std::fs;
use std::path::Path;

fn outcome(value: MappedValue) -> String {
    match value {
        MappedValue::Absent => "absent".to_owned(),
        MappedValue::Mapped(value) => format!("mapped:{value}"),
        MappedValue::Rejected { value } => format!("rejected:{value}"),
    }
}

fn subagent_lookup(host: &str, field: &str, value: Option<&str>) -> String {
    outcome(lookup(host, ArtifactKind::Subagent, field, value))
}

/// The dated value tables for a subagent field on one host.
fn subagent_tables(host: &str, field: &str) -> Vec<&'static ValueTable> {
    tables()
        .iter()
        .filter(|table| {
            table.host == host && table.kind == ArtifactKind::Subagent && table.field == field
        })
        .collect()
}

/// `YYYY-MM-DD` with a month of 01-12 and a day of 01-31.
fn is_iso_date(text: &str) -> bool {
    let digits = |part: &str, len: usize| {
        part.len() == len && part.bytes().all(|byte| byte.is_ascii_digit())
    };
    let parts: Vec<&str> = text.split('-').collect();
    let [year, month, day] = parts.as_slice() else {
        return false;
    };
    digits(year, 4)
        && digits(month, 2)
        && digits(day, 2)
        && (1..=12).contains(&month.parse::<u32>().unwrap())
        && (1..=31).contains(&day.parse::<u32>().unwrap())
}

/// A value table names where its data came from and when it was checked.
fn assert_dated(table: &ValueTable) {
    let label = format!("{} {}", table.host, table.field);
    assert!(!table.source.trim().is_empty(), "{label}: empty source");
    assert!(
        is_iso_date(table.checked_on),
        "{label}: checked_on {:?} is not YYYY-MM-DD",
        table.checked_on
    );
}

#[test]
fn the_alias_table_is_case_sensitive_and_closed() {
    for (value, expected) in [
        (None, "absent"),
        (Some("Opus"), "rejected:Opus"),
        (Some(""), "rejected:"),
        (Some("claude-opus-4-1"), "rejected:claude-opus-4-1"),
    ] {
        assert_eq!(
            subagent_lookup("antigravity", "model", value),
            expected,
            "{value:?}"
        );
    }
}

#[test]
fn the_alias_table_is_dated_and_lists_the_canonical_mappings() {
    let found = subagent_tables("antigravity", "model");
    assert!(!found.is_empty(), "no Antigravity subagent model table");
    for table in &found {
        assert_dated(table);
    }
    let entries: BTreeSet<(&str, &str)> = found
        .iter()
        .flat_map(|table| table.entries.iter().copied())
        .collect();
    for pair in [
        ("opus", "pro"),
        ("fable", "pro"),
        ("sonnet", "inherit"),
        ("haiku", "flash"),
        ("inherit", "inherit"),
    ] {
        assert!(entries.contains(&pair), "{pair:?}: {entries:?}");
    }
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
        .join("tests/fixtures")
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

/// A lookup without a table accepts every value, and Antigravity has a second table of aliases.
#[test]
fn every_host_that_points_at_a_dated_table_checks_against_its_own_names() {
    let mut fields = Vec::new();
    for host in all().iter().copied().chain([&PI_SUBAGENTS]) {
        let Some(rules) = host.models else { continue };
        if rules.names == ModelNames::DatedTable {
            fields.push((host.id, "model"));
        }
        if let Some(effort) = rules
            .effort
            .filter(|effort| effort.values == EffortValues::DatedTable)
        {
            fields.push((host.id, effort.field));
        }
    }
    let own_names = [CODEX_REASONING_EFFORTS, ANTIGRAVITY_MODEL_NATIVE];
    assert_eq!(fields, own_names.map(|table| (table.host, table.field)));

    for table in own_names {
        assert!(has_policy(table.host, table.kind, table.field));
        let accepted = |value: &str| table.entries.iter().any(|(from, _)| *from == value);
        for (value, _) in subagent_tables(table.host, table.field)
            .iter()
            .flat_map(|table| table.entries)
            .chain(&[("unlisted", "")])
        {
            let found = lookup_override(table.host, table.kind, table.field, Some(value));
            assert_eq!(
                matches!(found, MappedValue::Mapped(_)),
                accepted(value),
                "{} {value}",
                table.host
            );
        }
    }
}
