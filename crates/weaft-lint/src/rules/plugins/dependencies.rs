//! Declared plugin dependencies and their versions.

use crate::context::CheckedFile;
use crate::finding::Finding;
use crate::hosts::rules::{WLP016, WLP018};
use crate::rules::plugins::model::{
    Marketplace, MarketplaceEntry, Plugins, dependency, unique, version, warning,
};
use serde_json::Value;
use std::collections::BTreeSet;

impl Plugins<'_> {
    pub(crate) fn declared(&self, findings: &mut Vec<Finding>) {
        for (root, manifest) in &self.manifests {
            let market = self.location(root).map(|(market, _)| market);
            if market.is_none() && self.ctx.virtual_assets.is_none() {
                continue;
            }
            self.check_declarations(manifest.file, &manifest.data, market, findings);
        }
        for market in &self.markets {
            for entry in &market.entries {
                if entry.root.is_some()
                    && unique(
                        market
                            .entries
                            .iter()
                            .filter(|candidate| candidate.name == entry.name),
                    )
                    .is_some()
                {
                    self.check_declarations(market.file, &entry.data, Some(market), findings);
                }
                self.version(market, entry, findings);
            }
        }
    }

    fn check_declarations(
        &self,
        file: &CheckedFile,
        data: &Value,
        market: Option<&Marketplace<'_>>,
        findings: &mut Vec<Finding>,
    ) {
        let Some(values) = data.get("dependencies").and_then(Value::as_array) else {
            return;
        };
        let marketplace = market
            .map(|market| market.name.as_str())
            .or(self.ctx.compiler_marketplace.as_deref());
        let local: BTreeSet<_> = values
            .iter()
            .filter_map(dependency)
            .filter(|dependency| {
                dependency.marketplace.is_none() || dependency.marketplace == marketplace
            })
            .map(|dependency| dependency.name)
            .collect();
        for name in local {
            if self.local_availability(market, name) == Some(false) {
                let owner = data.get("name").and_then(Value::as_str).unwrap_or("plugin");
                findings.push(warning(
                    &WLP016,
                    &file.rel,
                    format!(
                        "Plugin `{owner}` declares local dependency `{name}`, which is unavailable"
                    ),
                ));
            }
        }
    }

    pub(crate) fn version(
        &self,
        market: &Marketplace<'_>,
        entry: &MarketplaceEntry,
        findings: &mut Vec<Finding>,
    ) {
        let Some(manifest) = entry
            .root
            .as_deref()
            .and_then(|root| self.manifests.get(root))
        else {
            return;
        };
        let Some(manifest_version) = version(&manifest.data) else {
            return;
        };
        let entry_version = version(&entry.data);
        let other = entry_version
            .filter(|entry_version| *entry_version != manifest_version)
            .map(|version| ("marketplace entry", version))
            .or_else(|| {
                if self.ctx.profiles.contains("authoring")
                    && entry_version.is_none_or(|version| version == manifest_version)
                {
                    market
                        .version
                        .as_deref()
                        .filter(|version| *version != manifest_version)
                        .map(|version| ("marketplace-wide metadata", version))
                } else {
                    None
                }
            });
        if let Some((location, other_version)) = other {
            findings.push(warning(
                &WLP018, &manifest.file.rel,
                format!("Plugin `{}` declares version `{manifest_version}` in its manifest and `{other_version}` in {location}", entry.name),
            ));
        }
    }
}
