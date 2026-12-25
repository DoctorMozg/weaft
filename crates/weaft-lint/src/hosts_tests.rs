use super::{HOST_ALIASES, resolve_host, selectable_hosts};
use crate::discovery::{HOST_TARGET_LAYOUTS, PRECEDENCE, TABLE};
use crate::rules::tables::keys::{KEYS, VALUES};
use std::collections::BTreeSet;
use weaft_hosts::capability;

#[test]
fn registry_ids_are_resolvable() {
    let known: BTreeSet<_> = capability::all().iter().map(|host| host.id).collect();
    let selectable = selectable_hosts();
    assert_eq!(selectable, capability::known_ids());

    for &host in &selectable {
        assert_eq!(resolve_host(host), Some(host));
    }
    for &(alias, target) in HOST_ALIASES {
        assert!(
            known.contains(target),
            "alias {alias} points to unknown {target}"
        );
        assert_eq!(resolve_host(alias), Some(target));
    }

    assert_eq!(resolve_host("unknown"), None);
}

fn is_valid_host_doc_url(source: &str) -> bool {
    let Some(rest) = source.strip_prefix("https://") else {
        return false;
    };
    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
    !authority.is_empty() && authority.contains('.') && !source.chars().any(char::is_whitespace)
}

fn assert_host_doc_source(label: &str, source: &str, checked_on: &str) {
    assert!(
        is_valid_host_doc_url(source),
        "{label}: expected https:// host doc URL with non-empty authority and no whitespace, got `{source}`"
    );
    assert!(
        !checked_on.trim().is_empty(),
        "{label}: checked_on must not be empty"
    );
}

#[test]
fn host_doc_url_guard_rejects_empty_authority() {
    assert!(!is_valid_host_doc_url("https://"));
    assert!(!is_valid_host_doc_url("https:///path"));
    assert!(!is_valid_host_doc_url("https://?query"));
    assert!(!is_valid_host_doc_url("https://#frag"));
    assert!(!is_valid_host_doc_url("https://localhost/path"));
    assert!(!is_valid_host_doc_url("http://example.com/docs"));
    assert!(!is_valid_host_doc_url("https://example.com/has space"));
    assert!(is_valid_host_doc_url("https://opencode.ai/docs/skills/"));
}

#[test]
fn discovery_host_ids_are_registered_and_sourced() {
    let known: BTreeSet<_> = capability::all().iter().map(|host| host.id).collect();
    for entry in TABLE.iter().chain(HOST_TARGET_LAYOUTS) {
        assert_host_doc_source(entry.pattern, entry.source, entry.checked_on);
        if let Some(host) = entry.primary {
            assert!(known.contains(host), "unknown primary {host}");
        }
        for reader in entry.readers {
            assert!(
                known.contains(reader.host),
                "unknown reader {}",
                reader.host
            );
            assert_host_doc_source(
                &format!("{} reader {}", entry.pattern, reader.host),
                reader.source,
                reader.checked_on,
            );
        }
    }
    for precedence in PRECEDENCE {
        assert!(
            known.contains(precedence.host),
            "unknown precedence host {}",
            precedence.host
        );
        assert_host_doc_source(
            &format!("precedence {}", precedence.host),
            precedence.source,
            precedence.checked_on,
        );
    }
}

#[test]
fn read_side_key_and_value_tables_cite_https_host_docs() {
    let known: BTreeSet<_> = capability::all().iter().map(|host| host.id).collect();
    for row in KEYS {
        assert!(known.contains(row.host), "unknown key host {}", row.host);
        assert_host_doc_source(
            &format!("KEYS {} {} {}", row.host, row.kind.as_str(), row.key),
            row.source,
            row.checked_on,
        );
    }
    for row in VALUES {
        assert!(known.contains(row.host), "unknown value host {}", row.host);
        assert_host_doc_source(
            &format!("VALUES {} {}", row.host, row.key),
            row.source,
            row.checked_on,
        );
    }
}
