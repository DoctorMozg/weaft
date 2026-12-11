//! Adapter for the shared host and rule registries.

use weaft_hosts::capability;

#[expect(unused_imports, reason = "findings use this registry in U16")]
pub use weaft_hosts::rules;

/// Registered hosts whose input formats are outside this linter's scope.
pub const NOT_SELECTABLE: &[&str] = &["antigravity"];

/// Previously accepted host IDs and their canonical replacements.
pub const HOST_ALIASES: &[(&str, &str)] = &[];

/// Selectable IDs in registry order.
#[cfg_attr(
    not(test),
    expect(dead_code, reason = "config diagnostics use this list in U17")
)]
pub fn selectable_hosts() -> Vec<&'static str> {
    capability::all()
        .iter()
        .map(|host| host.id)
        .filter(|id| !NOT_SELECTABLE.contains(id))
        .collect()
}

/// Resolve an ID or its alias to a selectable canonical ID.
pub fn resolve_host(id: &str) -> Option<&'static str> {
    let canonical = HOST_ALIASES
        .iter()
        .find_map(|(alias, target)| (*alias == id).then_some(*target));
    let host = capability::by_id(canonical.unwrap_or(id))?;
    (!NOT_SELECTABLE.contains(&host.id)).then_some(host.id)
}

#[cfg(test)]
mod tests {
    use super::{HOST_ALIASES, NOT_SELECTABLE, resolve_host, selectable_hosts};
    use crate::discovery::TABLE;
    use std::collections::BTreeSet;
    use weaft_hosts::capability;

    #[test]
    fn registry_ids_are_partitioned_and_resolvable() {
        assert_eq!(NOT_SELECTABLE, &["antigravity"]);
        let known: BTreeSet<_> = capability::all().iter().map(|host| host.id).collect();
        let selectable = selectable_hosts();

        for &host in &selectable {
            assert!(known.contains(host), "unknown selectable host {host}");
            assert_eq!(resolve_host(host), Some(host));
        }
        for &host in NOT_SELECTABLE {
            assert!(known.contains(host), "unknown unavailable host {host}");
            assert_eq!(resolve_host(host), None);
        }
        for host in &known {
            assert_ne!(
                selectable.contains(host),
                NOT_SELECTABLE.contains(host),
                "{host}"
            );
        }
        for &(alias, target) in HOST_ALIASES {
            assert!(
                known.contains(target),
                "alias {alias} points to unknown {target}"
            );
            assert_eq!(resolve_host(alias), Some(target));
        }

        assert!(!selectable.contains(&"antigravity"));
        assert_eq!(resolve_host("unknown"), None);
    }

    #[test]
    fn discovery_host_ids_are_registered_and_sourced() {
        let known: BTreeSet<_> = capability::all().iter().map(|host| host.id).collect();
        for entry in TABLE {
            assert!(!entry.source.trim().is_empty(), "{}", entry.pattern);
            assert!(!entry.checked_on.trim().is_empty(), "{}", entry.pattern);
            if let Some(host) = entry.primary {
                assert!(known.contains(host), "unknown primary {host}");
            }
            for reader in entry.readers {
                assert!(
                    known.contains(reader.host),
                    "unknown reader {}",
                    reader.host
                );
                assert!(!reader.source.trim().is_empty(), "{}", reader.host);
                assert!(!reader.checked_on.trim().is_empty(), "{}", reader.host);
            }
        }
    }
}
