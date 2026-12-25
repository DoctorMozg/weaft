//! Shared package resources through the public build, preview, lint, tokens and bundle commands.

mod includes_and_declarations;
mod recipients_and_hooks;

use crate::support::shared_resources::{Member, Project, rule_lines, stderr, zip_members};

use std::collections::BTreeMap;

use std::process::Output;

use crate::support::Scratch;
use crate::support::zip::files::{Inventory, inventory, materialize};

fn tail(plugins: &str) -> String {
    format!("shared_resources:\n  - from: resources/common\n    plugins: [{plugins}]\n")
}

/// A collection of anchored plugins where `recipients` receive `resources/common`.
fn collection(hosts: &str, plugins: &[&str], recipients: &str) -> Project {
    let project = Project::new(hosts, &tail(recipients));
    for plugin in plugins {
        project.plugin(plugin, true, "");
    }
    project
}

fn expect(project: &Project, sub: &str, args: &[&str], code: i32) -> String {
    let out = project.run(sub, args);
    let log = stderr(&out);
    assert_eq!(out.status.code(), Some(code), "{sub} {args:?}: {log}");
    log
}

fn files(project: &Project, rel: &str) -> BTreeMap<String, Vec<u8>> {
    inventory(&project.path().join(rel))
        .into_iter()
        .filter_map(|(path, bytes)| bytes.map(|bytes| (path, bytes)))
        .collect()
}
