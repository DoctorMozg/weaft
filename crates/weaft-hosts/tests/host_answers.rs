//! Every host's operation support, tool names and locations, compared with recorded tables.
//!
//! After an intended change, run with `WEAFT_ANSWERS_BLESS=1` and review the diff.

use std::fmt::Write;
use std::path::Path;
use weaft_hosts::capability::{HostCapabilities, PI_SUBAGENTS, all};
use weaft_hosts::operations::{OPERATIONS, location, support, tool_name};

/// The registered hosts, then Pi with the subagent extension, which shares Pi's id.
fn hosts() -> Vec<(&'static str, &'static HostCapabilities)> {
    let mut hosts: Vec<_> = all().iter().map(|host| (host.id, *host)).collect();
    hosts.push(("pi+subagents", &PI_SUBAGENTS));
    hosts
}

fn assert_recorded(file: &str, actual: &str) {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures")
        .join(file);
    if std::env::var("WEAFT_ANSWERS_BLESS").as_deref() == Ok("1") {
        std::fs::write(&path, actual).unwrap();
    }
    let recorded = std::fs::read_to_string(&path).unwrap();
    let changed: Vec<_> = recorded
        .lines()
        .zip(actual.lines())
        .filter(|(old, new)| old != new)
        .collect();
    assert!(
        changed.is_empty(),
        "{file} (recorded, actual): {changed:#?}"
    );
    assert_eq!(recorded.lines().count(), actual.lines().count(), "{file}");
}

#[test]
fn operation_support_matches_the_recorded_table() {
    let mut table = String::from("operation: host=<outside a subagent>/<inside a subagent>\n");
    for operation in OPERATIONS {
        write!(table, "{operation}:").unwrap();
        for (label, host) in hosts() {
            let answer = |in_agent| support(host, operation, in_agent).unwrap().as_str();
            write!(table, " {label}={}/{}", answer(false), answer(true)).unwrap();
        }
        table.push('\n');
    }
    assert_recorded("operation-support.txt", &table);
}

#[test]
fn tool_names_match_the_recorded_table() {
    let mut table = String::from("host operation: tool\n");
    for (label, host) in hosts() {
        for operation in OPERATIONS {
            if let Some(tool) = tool_name(host, operation) {
                writeln!(table, "{label} {operation}: {tool}").unwrap();
            }
        }
    }
    assert_recorded("tool-names.txt", &table);
}

#[test]
fn locations_match_the_recorded_table() {
    let mut table = String::from("host location scope: path\n");
    for (label, host) in hosts() {
        for name in OPERATIONS {
            for scope in ["runtime", "project", "user", "relative", "plugin"] {
                if let Some(path) = location(host.id, name, scope) {
                    writeln!(table, "{label} {name} {scope}: {path}").unwrap();
                }
            }
        }
    }
    assert_recorded("locations.txt", &table);
}
