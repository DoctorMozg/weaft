//! Package stage: build per-plugin manifests and the per-host marketplace index (ADR-0013).

use super::pipeline::{CompileInput, CompileOutput, TaggedSpec};
use weaft_core::diag::Diagnostic;
use weaft_core::pipeline::emit::EmittedSpec;
use weaft_core::plugin::{Collection, Marketplace};
use weaft_hosts::capability::HostCapabilities;
use weaft_hosts::rules;
use weaft_targets::{PluginPackage, Target};

/// Run `Target::package_files` for a collection's included plugins and append the generated files
/// (with `source: None` for source maps, alignment A10) or validation diagnostics to `out`.
pub(crate) fn package_stage(
    input: &CompileInput<'_>,
    target: &dyn Target,
    out: &mut CompileOutput,
) {
    let Some(collection) = &input.project.collection else {
        return;
    };
    let host = target.capabilities();
    let packages: Vec<PluginPackage<'_>> = collection
        .plugins
        .iter()
        .filter(|plugin| input.filter.includes(Some(&plugin.name)))
        .map(|plugin| PluginPackage {
            name: &plugin.name,
            manifest: &plugin.manifest,
            files: out
                .package_paths
                .get(&plugin.name)
                .cloned()
                .unwrap_or_default(),
            inline: out.inline.get(&plugin.name).cloned().unwrap_or_default(),
        })
        .collect();

    let has_non_empty = packages.iter().any(|pkg| !pkg.is_empty());
    let marketplace = select_marketplace(input, collection, host, has_non_empty, &mut out.diags);

    match target.package_files(&packages, marketplace) {
        Ok(files) => {
            for file in files {
                let contents = String::from_utf8(file.contents)
                    .expect("package files are UTF-8 text (manifests and indexes)");
                out.specs.push(TaggedSpec {
                    spec: EmittedSpec {
                        relative_path: file.relative_path,
                        contents,
                        merge: false,
                        plugin: file.plugin,
                    },
                    budget: None,
                    host_id: host.id,
                    source: None,
                });
            }
        },
        Err(diags) => out.diags.extend(diags),
    }
}

fn select_marketplace<'a>(
    input: &CompileInput<'_>,
    collection: &'a Collection,
    host: &HostCapabilities,
    has_non_empty: bool,
    diags: &mut Vec<Diagnostic>,
) -> Option<&'a Marketplace> {
    let has_index = host.package.and_then(|spec| spec.index_path).is_some();
    if input.filter.is_filtered() {
        if has_index {
            diags.push(
                Diagnostic::warning(
                    &rules::WLP013,
                    format!(
                        "no marketplace index written for `{}`: `--plugin` leaves other packages \
                         out of this build",
                        host.id
                    ),
                )
                .with_host(host.id),
            );
        }
        None
    } else if collection.marketplace.is_none() && has_index && has_non_empty {
        diags.push(
            Diagnostic::error(
                &rules::WLP007,
                format!(
                    "`{}` needs `marketplace:` in weaft.yaml to write its marketplace index",
                    host.id
                ),
            )
            .with_host(host.id),
        );
        None
    } else {
        collection.marketplace.as_ref()
    }
}
