//! Comparison of generated tables with the ones in `tests/fixtures/`.

use std::fmt::Write;
use std::path::Path;
use weaft_hosts::capability::{HostCapabilities, PI_SUBAGENTS, all};

/// The registered hosts, then Pi with the subagent extension, which shares Pi's id.
fn hosts() -> Vec<(&'static str, &'static HostCapabilities)> {
    let mut hosts: Vec<_> = all().iter().map(|host| (host.id, *host)).collect();
    hosts.push(("pi+subagents", &PI_SUBAGENTS));
    hosts
}

/// Append `title` and one answer per host.
pub(super) fn record(
    table: &mut String,
    title: &str,
    answer: impl Fn(&'static HostCapabilities) -> String,
) {
    writeln!(table, "\n{title}").unwrap();
    for (label, host) in hosts() {
        writeln!(table, "  {label}: {}", answer(host)).unwrap();
    }
}

pub(super) fn assert_recorded(file: &str, actual: &str) {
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
