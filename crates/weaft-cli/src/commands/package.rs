//! Package stage: build per-plugin manifests and the per-host marketplace index (ADR-0013).

use super::pipeline::{CompileInput, CompileOutput, TaggedSpec};
use std::collections::BTreeSet;
use weaft_core::diag::Diagnostic;
use weaft_core::ir::Project;
use weaft_core::pipeline::emit::EmittedSpec;
use weaft_core::plugin::{Collection, Marketplace};
use weaft_hosts::capability::HostCapabilities;
use weaft_hosts::rules::{self, Category};
use weaft_targets::{PluginPackage, Target};

/// True when any diagnostic is a plugin-category error (`WLP*`, ADR-0016 §5 / alignment A4).
/// Hosts with such errors are withheld in collection builds and previews.
pub(crate) fn has_plugin_error(diags: &[Diagnostic]) -> bool {
    diags
        .iter()
        .any(|d| d.is_error() && d.rule().category() == Category::Plugin)
}

/// Within-plugin logical duplicates checked once per command before the host loop, collections
/// only (decision 16): two artifacts sharing `(kind, frontmatter name)`, or a flat `skills/x.md`
/// shadowed by `skills/x/SKILL.md`. Untagged errors so `--plugin` never hides them.
pub(crate) fn logical_duplicates(project: &Project) -> Vec<Diagnostic> {
    let Some(collection) = &project.collection else {
        return Vec::new();
    };
    let mut diags = Vec::new();
    for plugin in &collection.plugins {
        let mut seen: BTreeSet<(usize, &str)> = BTreeSet::new();
        let mut reported: BTreeSet<(usize, &str)> = BTreeSet::new();
        for artifact in &plugin.artifacts {
            let key = (artifact.kind.index(), artifact.frontmatter.name.as_str());
            if !seen.insert(key) && reported.insert(key) {
                diags.push(Diagnostic::error(
                    &rules::WLP015,
                    format!(
                        "plugin `{}` declares {} `{}` twice",
                        plugin.name,
                        artifact.kind.serde_name(),
                        artifact.frontmatter.name
                    ),
                ));
            }
        }
        for shadowed in &plugin.shadowed_skills {
            let stem = shadowed
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or_default();
            diags.push(Diagnostic::error(
                &rules::WLP015,
                format!(
                    "plugin `{}` declares skill `{stem}` twice: \
                     `skills/{stem}.md` and `skills/{stem}/SKILL.md`",
                    plugin.name
                ),
            ));
        }
    }
    diags
}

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

#[cfg(all(test, feature = "unstable-plugin-packages"))]
mod tests {
    use crate::commands::pipeline::{CompileInput, compile_target, finish_target};
    use crate::commands::plugin_filter::PluginFilter;
    use std::path::Path;
    use weaft_core::diag::Diagnostic;
    use weaft_core::parse;
    use weaft_core::plugin::Marketplace;
    use weaft_hosts::capability::{self, HostCapabilities, KindCapabilitiesTable, PluginCell};
    use weaft_hosts::kind::ArtifactKind;
    use weaft_hosts::rules;
    use weaft_targets::{EmittedFile, PluginPackage, Target, opencode::Opencode};

    struct InlineOpencode {
        caps: &'static HostCapabilities,
    }

    impl InlineOpencode {
        fn new() -> Self {
            let mut host = capability::OPENCODE.clone();
            let mut cells = host.kinds.0;
            cells[ArtifactKind::Skill.index()].plugin = PluginCell::INLINE;
            cells[ArtifactKind::Subagent.index()].plugin = PluginCell::INLINE;
            host.kinds = KindCapabilitiesTable(cells);
            Self {
                caps: Box::leak(Box::new(host)),
            }
        }
    }

    impl Target for InlineOpencode {
        fn id(&self) -> &'static str {
            "opencode"
        }

        fn capabilities(&self) -> &'static HostCapabilities {
            self.caps
        }

        fn package_files(
            &self,
            packages: &[PluginPackage<'_>],
            marketplace: Option<&Marketplace>,
        ) -> Result<Vec<EmittedFile>, Vec<Diagnostic>> {
            Opencode.package_files(packages, marketplace)
        }
    }

    #[test]
    fn opencode_index_goldens_forced_on() {
        let fixture =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/plugin-collection");
        let project = parse::load_project(&fixture).expect("load install fixture");
        let filter = PluginFilter::All;
        let input = CompileInput {
            project: &project,
            overrides: &[],
            explicit_target: false,
            filter: &filter,
        };
        let target = InlineOpencode::new();
        let out = compile_target(&input, &target).expect("compile forced-on opencode");
        let (merged, diags) = finish_target(out, &filter);

        let inline_assets: Vec<&Diagnostic> = diags
            .iter()
            .filter(|d| d.rule() == &rules::WLP014)
            .collect();
        assert_eq!(
            inline_assets.len(),
            1,
            "expected one WLP014 inline-assets warning for greet; got: {diags:#?}"
        );
        assert_eq!(inline_assets[0].plugin.as_deref(), Some("greeter"));
        assert!(inline_assets[0].message.contains("skill `greet`"));

        let greeter = merged
            .get(Path::new("plugins/greeter/index.ts"))
            .expect("plugins/greeter/index.ts must be emitted");
        let reviewer = merged
            .get(Path::new("plugins/reviewer-kit/index.ts"))
            .expect("plugins/reviewer-kit/index.ts must be emitted");

        insta::assert_snapshot!(
            "opencode_index_greeter",
            String::from_utf8(greeter.contents.clone()).unwrap()
        );
        insta::assert_snapshot!(
            "opencode_index_reviewer_kit",
            String::from_utf8(reviewer.contents.clone()).unwrap()
        );
    }
}
