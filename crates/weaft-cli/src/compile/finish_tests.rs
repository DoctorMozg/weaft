use super::finish_target;
use crate::compile::output::CompileOutput;
use crate::compile::plugin_filter::PluginFilter;
use std::collections::{BTreeMap, BTreeSet};
use weaft_core::diag::Diagnostic;
use weaft_hosts::rules;

#[test]
fn finish_target_filters_plugin_diags_and_keeps_untagged() {
    let out = CompileOutput {
        is_collection: false,
        host: weaft_hosts::capability::by_id("claude-code").unwrap(),
        specs: Vec::new(),
        diags: vec![
            Diagnostic::warning(&rules::WLC001, "alpha drop").with_plugin(Some("alpha")),
            Diagnostic::warning(&rules::WLC001, "beta drop").with_plugin(Some("beta")),
            Diagnostic::warning(&rules::WLC001, "root drop"),
        ],
        dependency_role_diags: Vec::new(),
        assets: Vec::new(),
        inline: BTreeMap::new(),
        package_paths: BTreeMap::new(),
        unrendered: Vec::new(),
        companions: Vec::new(),
        omitted: Vec::new(),
        incomplete_companion_roots: Vec::new(),
        entries: Vec::new(),
    };
    let filter = PluginFilter::Only(BTreeSet::from(["alpha".to_owned()]));
    let (_, diags) = finish_target(out, &filter);
    let messages: Vec<&str> = diags.iter().map(|d| d.message.as_str()).collect();
    assert_eq!(messages, vec!["alpha drop", "root drop"]);
}
