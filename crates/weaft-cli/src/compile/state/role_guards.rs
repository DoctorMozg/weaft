//! Deduplicated `WLC019` findings for emitted Codex role prompts, keeping beneficiary order stable.

use std::collections::{BTreeMap, BTreeSet};
use weaft_core::diag::{Diagnostic, Severity};

type RoleGuardKey = (
    Option<String>,
    Option<String>,
    Option<String>,
    Option<String>,
    String,
);

struct RoleGuardEntry {
    diag: Diagnostic,
    beneficiaries: BTreeSet<String>,
}

/// Emitted role guard findings keyed by source, owner, artifact, host and message.
#[derive(Default)]
pub(crate) struct RoleGuards {
    entries: BTreeMap<RoleGuardKey, RoleGuardEntry>,
}

impl RoleGuards {
    /// Record one emitted role guard finding, merging cross-plugin beneficiaries onto the same row.
    pub(crate) fn record(&mut self, diag: Diagnostic, beneficiary: Option<&str>) {
        let key = (
            diag.location.clone(),
            diag.plugin.clone(),
            diag.artifact.as_ref().map(|a| a.name.clone()),
            diag.host.clone(),
            diag.message.clone(),
        );
        let entry = self.entries.entry(key).or_insert_with(|| RoleGuardEntry {
            diag,
            beneficiaries: BTreeSet::new(),
        });
        if let Some(name) = beneficiary {
            entry.beneficiaries.insert(name.to_owned());
        }
    }

    /// Drain findings in deterministic order, formatting beneficiary lists and strict severity.
    pub(crate) fn take(&mut self, strict_migration: bool) -> Vec<Diagnostic> {
        std::mem::take(&mut self.entries)
            .into_values()
            .map(|mut entry| {
                append_beneficiaries(&mut entry.diag.message, &entry.beneficiaries);
                if strict_migration {
                    entry.diag.severity = Severity::Error;
                }
                entry.diag
            })
            .collect()
    }
}

fn append_beneficiaries(message: &mut String, beneficiaries: &BTreeSet<String>) {
    match beneficiaries.len() {
        0 => {},
        1 => {
            let name = beneficiaries.iter().next().expect("nonempty");
            message.push_str(" for beneficiary `");
            message.push_str(name);
            message.push('`');
        },
        _ => {
            message.push_str(" for beneficiaries ");
            for (index, name) in beneficiaries.iter().enumerate() {
                if index > 0 {
                    message.push_str(", ");
                }
                message.push('`');
                message.push_str(name);
                message.push('`');
            }
        },
    }
}
