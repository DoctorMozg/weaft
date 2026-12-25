//! Same-path and file-versus-directory conflicts between claims.

use super::findings::CollisionFindings;
use crate::compile::claims::{Claim, ClaimKind};
use crate::output::archive::inventory::reservation_exempt;
use std::collections::{BTreeMap, BTreeSet};
use weaft_core::diag::Diagnostic;
use weaft_hosts::rules;

pub(super) fn check_path_collisions(
    paths: &BTreeMap<String, Vec<Claim<'_>>>,
    host: &str,
    companions: bool,
    diags: &mut CollisionFindings<'_>,
) {
    for (path, claims) in paths {
        let mut owners = BTreeSet::new();
        for (i, a) in claims.iter().enumerate() {
            for b in &claims[i + 1..] {
                if companions != (a.companion || b.companion) {
                    continue;
                }
                if companions {
                    if reservation_exempt(a.provenance, b.provenance) {
                        continue;
                    }
                    diags.push(
                        companion_collision(host, a, b, "both write", &a.destination_path()),
                        [a.plugin, b.plugin].into_iter().flatten(),
                    );
                } else if a.kind == ClaimKind::ReferenceRole || b.kind == ClaimKind::ReferenceRole {
                    let beneficiary = if a.kind == ClaimKind::ReferenceRole {
                        a.plugin
                    } else {
                        b.plugin
                    };
                    let beneficiary = beneficiary.expect("reference roles belong to a package");
                    let source_a = a.authored.unwrap_or("generated output");
                    let source_b = b.authored.unwrap_or("generated output");
                    diags.push(Diagnostic::error(
                        if a.plugin == b.plugin { &rules::WLP015 } else { &rules::WLP002 },
                        format!("`{source_a}` and `{source_b}` both write `{path}` for beneficiary `{beneficiary}` on `{host}`"),
                    ), [a.plugin, b.plugin].into_iter().flatten());
                } else if !(a.kind == ClaimKind::Merged && b.kind == ClaimKind::Merged) {
                    owners.insert((a.plugin.min(b.plugin), a.plugin.max(b.plugin)));
                }
            }
        }
        for (a, b) in owners {
            diags.push(
                path_collision_diag(path, a, b, host),
                [a, b].into_iter().flatten(),
            );
        }
    }
}

fn companion_collision(
    host: &str,
    a: &Claim<'_>,
    b: &Claim<'_>,
    reason: &str,
    path: &str,
) -> Diagnostic {
    let rule = if a.plugin == b.plugin {
        &rules::WLP015
    } else {
        &rules::WLP002
    };
    let source_a = a.authored.unwrap_or("generated output");
    let source_b = b.authored.unwrap_or("generated output");
    Diagnostic::error(
        rule,
        format!("`{source_a}` and `{source_b}` {reason} `{path}` on `{host}`"),
    )
}

fn path_collision_diag(path: &str, a: Option<&str>, b: Option<&str>, host_id: &str) -> Diagnostic {
    if a == b {
        let msg = match a {
            Some(p) => format!("plugin `{p}` writes `{path}` twice on `{host_id}`"),
            None => format!("weaft.yaml writes `{path}` twice on `{host_id}`"),
        };
        Diagnostic::error(&rules::WLP015, msg)
    } else {
        let msg = match (a, b) {
            (Some(p1), Some(p2)) => {
                format!("plugins `{p1}` and `{p2}` both write `{path}` on `{host_id}`")
            },
            (None, Some(p)) | (Some(p), None) => {
                format!("weaft.yaml and plugin `{p}` both write `{path}` on `{host_id}`")
            },
            (None, None) => unreachable!("a != b"),
        };
        Diagnostic::error(&rules::WLP002, msg)
    }
}

/// A file may conflict with any proper path ancestor, even if the claims differ in depth.
pub(super) fn check_ancestor_conflicts(
    paths: &BTreeMap<String, Vec<Claim<'_>>>,
    host: &str,
    companions: bool,
    diags: &mut CollisionFindings<'_>,
) {
    for (path, children) in paths {
        for (slash, _) in path.match_indices('/') {
            let ancestor = &path[..slash];
            let Some(parents) = paths.get(ancestor) else {
                continue;
            };
            let mut legacy_same_owner = None;
            let mut owners = BTreeSet::new();
            for parent in parents {
                for child in children {
                    if companions != (parent.companion || child.companion) {
                        continue;
                    }
                    if companions {
                        if reservation_exempt(parent.provenance, child.provenance) {
                            continue;
                        }
                        diags.push(
                            companion_collision(
                                host,
                                parent,
                                child,
                                "have a file/directory conflict at",
                                &parent.destination_path(),
                            ),
                            [parent.plugin, child.plugin].into_iter().flatten(),
                        );
                    } else {
                        *legacy_same_owner.get_or_insert(true) &= parent.plugin == child.plugin;
                        owners.extend([parent.plugin, child.plugin].into_iter().flatten());
                    }
                }
            }
            if let Some(same_owner) = legacy_same_owner {
                let rule = if same_owner {
                    &rules::WLP015
                } else {
                    &rules::WLP002
                };
                diags.push(Diagnostic::error(
                    rule,
                    format!("`{ancestor}` is written as a file on `{host}`, but `{path}` needs it as a directory"),
                ), owners);
            }
        }
    }
}
