//! Machine-readable input dispositions, relocations and reference checks.

use super::inventory::{ReadmeLinkRewrite, Reference, ReferenceStatus};
use super::mapping;
use super::selection::Selection;
use crate::paths::filesystem_member_path;
use serde::{Serialize, Serializer};
use serde_json::Value;
use std::path::{Path, PathBuf};

#[derive(Serialize)]
pub(super) struct Report {
    schema: u8,
    plugin: String,
    targets: Vec<String>,
    upstream_marketplace_source: Option<String>,
    pub entries: Vec<Entry>,
    pub issues: Vec<String>,
    pub references: Vec<Value>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub readme_link_rewrites: Vec<ReadmeLinkRewrite>,
}

impl Report {
    pub(super) fn new(name: &str, targets: &[String], selection: &Selection) -> Self {
        let mut issues = mapping::plugin_metadata(selection).1;
        for omission in &selection.omissions {
            let location = omission
                .path
                .as_deref()
                .map_or_else(String::new, |path| format!("{}: ", path.display()));
            issues.push(format!("{location}{}: {}", omission.field, omission.reason));
        }
        let manifest_name = selection.manifest.get("name").and_then(Value::as_str);
        let listing_name = selection
            .marketplace_entry
            .as_ref()
            .and_then(|entry| entry.get("name"))
            .and_then(Value::as_str);
        if let Some(upstream) = manifest_name.filter(|upstream| *upstream != name) {
            issues.push(format!(
                "component namespace changed from {upstream} to {name}"
            ));
        }
        if let Some(upstream) = listing_name.filter(|upstream| *upstream != name) {
            issues.push(format!(
                "marketplace install name changed from {upstream} to {name}"
            ));
        }
        if let Some(upstream) = &selection.marketplace_source {
            issues.push(format!(
                "marketplace source changed from {upstream} to ./plugins/{name}"
            ));
        }
        if selection
            .marketplace_entry
            .as_ref()
            .is_some_and(|entry| entry.contains_key("defaultEnabled"))
        {
            issues.push(
                "verify default enablement against the selected host and installation method"
                    .into(),
            );
        }
        Self {
            schema: 1,
            plugin: name.into(),
            targets: targets.to_vec(),
            upstream_marketplace_source: selection.marketplace_source.clone(),
            entries: Vec::new(),
            issues,
            references: Vec::new(),
            readme_link_rewrites: Vec::new(),
        }
    }
}

#[derive(Serialize)]
pub(super) struct Entry {
    #[serde(serialize_with = "serialize_path")]
    pub source: PathBuf,
    destination: Option<String>,
    pub component: &'static str,
    targets: Vec<String>,
    reason: Option<String>,
    pub mode_evidence: Option<String>,
    pub executable: Option<bool>,
}

impl Entry {
    pub(super) fn mapped(
        from: &Path,
        to: &Path,
        component: &'static str,
        targets: &[&str],
    ) -> Self {
        Self {
            source: from.into(),
            destination: Some(filesystem_member_path(to)),
            component,
            targets: targets.iter().map(|id| (*id).into()).collect(),
            reason: None,
            mode_evidence: None,
            executable: None,
        }
    }

    pub(super) fn omitted(path: &Path, reason: impl Into<String>) -> Self {
        Self {
            source: path.into(),
            destination: None,
            component: "omitted",
            targets: Vec::new(),
            reason: Some(reason.into()),
            mode_evidence: None,
            executable: None,
        }
    }
}

fn serialize_path<S: Serializer>(path: &Path, serializer: S) -> Result<S::Ok, S::Error> {
    serializer.serialize_str(&filesystem_member_path(path))
}

pub(super) fn reference(reference: &Reference) -> Value {
    let status = match reference.status {
        ReferenceStatus::Verified => "verified",
        ReferenceStatus::Missing => "missing",
        ReferenceStatus::Relocated => "relocated",
        ReferenceStatus::Dynamic => "dynamic",
        ReferenceStatus::Escapes => "escapes",
    };
    serde_json::json!({
        "source": filesystem_member_path(&reference.source),
        "destination": filesystem_member_path(&reference.destination),
        "literal": reference.literal,
        "source_target": reference.source_target.as_deref().map(filesystem_member_path),
        "expected_output": reference.expected_output.as_deref().map(filesystem_member_path),
        "actual_output": reference.actual_output.as_deref().map(filesystem_member_path),
        "status": status,
    })
}
