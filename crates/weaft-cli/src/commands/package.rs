//! Package stage: build per-plugin manifests and the per-host marketplace index (ADR-0013).

use super::gate::RoleGates;
use super::pipeline::{CompileInput, CompileOutput, TaggedSpec, same_role_finding};
use std::collections::BTreeSet;
use weaft_core::diag::Diagnostic;
use weaft_core::ir::Project;
use weaft_core::pipeline::emit::EmittedSpec;
use weaft_core::plugin::{Collection, Marketplace, Plugin};
use weaft_hosts::capability::HostCapabilities;
use weaft_hosts::rules::{self, Category};
use weaft_targets::package::manifest_metadata_advisories;
use weaft_targets::{EmittedFile, PluginPackage, Target};

/// True when any diagnostic is a plugin or hook error (`WLP*` per ADR-0016 §5, `WLH*` per
/// ADR-0027 D6). These errors withhold the affected host in builds and previews.
pub(crate) fn withholds_host(diags: &[Diagnostic]) -> bool {
    diags
        .iter()
        .any(|d| d.is_error() && matches!(d.rule().category(), Category::Plugin | Category::Hooks))
}

/// Within-plugin logical duplicates checked once per command before the host loop, collections
/// only (decision 16): two artifacts sharing `(kind, frontmatter name)`, or a flat `skills/x.md`
/// shadowed by `skills/x/SKILL.md`. Untagged errors so `--plugin` never hides them.
pub(crate) fn logical_duplicates(
    project: &Project,
    targets: &[&dyn Target],
    overrides: &[(String, String)],
) -> Vec<Diagnostic> {
    let Some(collection) = &project.collection else {
        return Vec::new();
    };
    let mut diags = Vec::new();
    let hosts: Vec<_> = targets.iter().map(|t| t.capabilities()).collect();
    for plugin in &collection.plugins {
        let unit = weaft_core::ir::Unit {
            project,
            plugin: Some(plugin),
        };
        let mut reported = BTreeSet::new();
        for (_, artifact) in weaft_core::lint::required::duplicates(unit, &hosts, overrides) {
            if reported.insert((artifact.kind.index(), &artifact.frontmatter.name)) {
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
        .map(|plugin| plugin_package(plugin, out))
        .collect();

    let has_non_empty = packages.iter().any(|pkg| !pkg.is_empty());
    let marketplace = select_marketplace(input, collection, host, has_non_empty, &mut out.diags);

    match target.package_files(host, &packages, marketplace) {
        Ok(files) => {
            out.diags.extend(manifest_metadata_advisories(
                host,
                &packages,
                marketplace,
                &files,
            ));
            append_package_files(out, files);
        },
        Err(diags) => out.diags.extend(diags),
    }
}

/// Evaluate each beneficiary's manifest independently of the host's marketplace.
pub(super) fn token_role_package_gates(
    input: &CompileInput<'_>,
    target: &dyn Target,
    out: &mut CompileOutput,
    relevant: &BTreeSet<String>,
    gates: &mut RoleGates,
) {
    let Some(collection) = &input.project.collection else {
        return;
    };
    let packages: Vec<_> = collection
        .plugins
        .iter()
        .filter(|plugin| relevant.contains(&plugin.name))
        .map(|plugin| plugin_package(plugin, out))
        .collect();
    let mut index_findings = Vec::new();
    let marketplace = select_marketplace(
        input,
        collection,
        out.host,
        !packages.is_empty(),
        &mut index_findings,
    );
    let mut manifest_findings = Vec::new();
    for package in &packages {
        match target.package_files(out.host, std::slice::from_ref(package), None) {
            Ok(files) => append_package_files(out, files),
            Err(findings) => {
                gates.block_package(package.name);
                manifest_findings.extend(findings);
            },
        }
    }
    if let Some(marketplace) = marketplace.filter(|_| !packages.is_empty()) {
        match target.package_files(out.host, &packages, Some(marketplace)) {
            Ok(mut files) => {
                let index = out.host.package.and_then(|spec| spec.index_path);
                files.retain(|file| {
                    index.is_some_and(|index| file.relative_path == std::path::Path::new(index))
                });
                append_package_files(out, files);
            },
            Err(findings) => {
                // The marketplace is the only input changed in this validation.
                index_findings.extend(findings.into_iter().filter(|finding| {
                    !manifest_findings
                        .iter()
                        .any(|known| same_role_finding(known, finding))
                }));
            },
        }
    }
    gates.host_blocked |= index_findings.iter().any(Diagnostic::is_error);
    out.diags.extend(manifest_findings);
    out.diags.extend(index_findings);
}

fn plugin_package<'a>(plugin: &'a Plugin, out: &CompileOutput) -> PluginPackage<'a> {
    let icon_path = out
        .companions
        .iter()
        .find(|companion| {
            companion.icon
                && companion.bytes.is_some()
                && companion.plugin.as_deref() == Some(plugin.name.as_str())
        })
        .map(|companion| companion.path.clone());
    let mut files = out
        .package_paths
        .get(&plugin.name)
        .cloned()
        .unwrap_or_default();
    files.extend(icon_path.iter().cloned());
    PluginPackage {
        name: &plugin.name,
        manifest: &plugin.manifest,
        files,
        icon_path,
        inline: out.inline.get(&plugin.name).cloned().unwrap_or_default(),
    }
}

fn append_package_files(out: &mut CompileOutput, files: Vec<EmittedFile>) {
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
            host_id: out.host.id,
            source: None,
        });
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

pub(crate) mod hooks {
    //! Plugin hook publication (ADR-0027 D6, ADR-0028 D7): one host's translation of a Hook artifact
    //! with its route accounting, and the compiler lint for routes whose host never reads them.

    use crate::commands::build::filesystem_member_path;
    use crate::commands::plugin_filter::PluginFilter;
    use std::path::Path;
    use weaft_core::diag::Diagnostic;
    use weaft_core::hooks::{HookDocument, HookHandler, RouteAction};
    use weaft_core::ir::{Artifact, Project};
    use weaft_core::pipeline::resolve::{Placement, Scope, resolve};
    use weaft_hosts::capability::{self, HostCapabilities};
    use weaft_hosts::hooks::{HookDialect, TransitionAction, pointer_push};
    use weaft_hosts::kind::ArtifactKind;
    use weaft_hosts::rules;
    use weaft_targets::hooks::{
        HookContext, HookRouteNotice, HookTranslationAdvisory, HookTranslationError, RouteOutcome,
        translate,
    };

    /// One host's translation of one hooks.json: the bytes to emit, if any handler survives, and the
    /// route notices, advisories or host-local errors it produced.
    pub(crate) struct Published {
        pub output: Option<weaft_targets::hooks::TranslatedHooks>,
        pub diags: Vec<Diagnostic>,
    }

    /// Translate `artifact` for `host`. `source_path` is the project-relative hooks.json path.
    pub(crate) fn publish(
        artifact: &Artifact,
        host: &HostCapabilities,
        plugin: Option<&str>,
        source_path: &str,
    ) -> miette::Result<Published> {
        let Some(dialect) = host.hook_dialect else {
            miette::bail!("`{}` places plugin hooks but has no hook dialect", host.id);
        };
        let doc = HookDocument::from_artifact(artifact).ok_or_else(|| {
            miette::miette!("`{}` is not a Hook artifact", artifact.frontmatter.name)
        })?;
        let ctx = HookContext {
            host: host.id,
            plugin,
            source_path: Path::new(source_path),
        };
        Ok(match translate(&doc, dialect, &ctx) {
            Ok(translation) => {
                let mut diags: Vec<_> = translation.notices.iter().map(route_notice).collect();
                diags.extend(
                    translation
                        .advisories
                        .iter()
                        .map(|advisory| translation_advisory(advisory, &ctx)),
                );
                Published {
                    output: translation.output,
                    diags,
                }
            },
            Err(errors) => Published {
                output: None,
                diags: errors
                    .iter()
                    .map(|error| translation_failure(error, &doc, dialect))
                    .collect(),
            },
        })
    }

    fn route_notice(notice: &HookRouteNotice) -> Diagnostic {
        let matcher = notice
            .matcher
            .as_ref()
            .map_or_else(String::new, |matcher| format!(" matcher `{matcher}`"));
        let outcome = match &notice.outcome {
            RouteOutcome::Adapted { event } => format!("adapted to `{event}`"),
            RouteOutcome::Moved { event } => format!("moved to `{event}`"),
            RouteOutcome::Replaced {
                event,
                matcher: None,
            } => format!("replaced on `{event}`"),
            RouteOutcome::Replaced {
                event,
                matcher: Some(matcher),
            } => format!("replaced on `{event}` with matcher `{matcher}`"),
            RouteOutcome::Dropped => "withdrawn (drop)".to_owned(),
        };
        Diagnostic::warning(
            &rules::WLH005,
            format!(
                "{}: hook `{}`{matcher} at {} {outcome}",
                notice.host, notice.event, notice.pointer
            ),
        )
        .with_host(notice.host)
        .with_plugin(notice.plugin.as_deref())
        .with_location(filesystem_member_path(&notice.source_path))
    }

    fn translation_advisory(
        advisory: &HookTranslationAdvisory,
        ctx: &HookContext<'_>,
    ) -> Diagnostic {
        let host = ctx.host;
        let diagnostic = match advisory {
            HookTranslationAdvisory::OmittedCosmetic { pointer, key } => Diagnostic::warning(
                &rules::WLC003,
                format!(
                    "{host}: hook key `{key}` at {pointer} has no field on this host and is left out"
                ),
            ),
            HookTranslationAdvisory::Empty => Diagnostic::warning(
                &rules::WLH007,
                format!(
                    "{host}: no hook handler is left for this host, so no hook file is emitted"
                ),
            ),
        };
        diagnostic
            .with_host(host)
            .with_plugin(ctx.plugin)
            .with_location(filesystem_member_path(ctx.source_path))
    }

    fn translation_failure(
        error: &HookTranslationError,
        doc: &HookDocument,
        dialect: &HookDialect,
    ) -> Diagnostic {
        let at = if error.pointer.is_empty() {
            String::new()
        } else {
            format!(" at {}", error.pointer)
        };
        let hint = route_hint(doc, dialect, error.host, &error.pointer)
            .map_or_else(String::new, |hint| format!(" (hint: {hint})"));
        Diagnostic::error(
            &rules::WLH006,
            format!(
                "{}: hook{at} cannot be published: {}{hint}",
                error.host, error.reason
            ),
        )
        .with_host(error.host)
        .with_plugin(error.plugin.as_deref())
        .with_location(filesystem_member_path(&error.source_path))
    }

    /// The dialect hint of the authored route on the handler at or above `pointer`.
    fn route_hint(
        doc: &HookDocument,
        dialect: &HookDialect,
        host: &str,
        pointer: &str,
    ) -> Option<&'static str> {
        let (event, _, handler) = handlers(doc).into_iter().find(|(_, at, _)| {
            pointer
                .strip_prefix(at.as_str())
                .is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
        })?;
        let (action, to) = match route(handler, host)? {
            RouteAction::Move { event } => (TransitionAction::Move, event),
            RouteAction::Replace { event, .. } => (TransitionAction::Replace, event),
            RouteAction::Drop | RouteAction::Adapt => return None,
        };
        dialect.transition(action, event, to)?.hint
    }

    fn route<'h>(handler: &'h HookHandler, host: &str) -> Option<&'h RouteAction> {
        handler
            .routes
            .iter()
            .find(|(id, _)| id == host)
            .map(|(_, action)| action)
    }

    /// Every handler in source order with its event and JSON pointer.
    fn handlers(doc: &HookDocument) -> Vec<(&str, String, &HookHandler)> {
        let mut out = Vec::new();
        for event in &doc.events {
            let event_pointer = pointer_push("/hooks", &event.name);
            for (gi, group) in event.groups.iter().enumerate() {
                let hooks = pointer_push(&pointer_push(&event_pointer, &gi.to_string()), "hooks");
                for (hi, handler) in group.handlers.iter().enumerate() {
                    out.push((
                        event.name.as_str(),
                        pointer_push(&hooks, &hi.to_string()),
                        handler,
                    ));
                }
            }
        }
        out
    }

    /// Well-formed `targets.<host>` routes on selected hook sources whose host drops hooks at that
    /// unit's scope: WLC003 when the route is fully known, WLC005 when no host knows its event.
    pub(crate) fn unread_routes(
        project: &Project,
        filter: &PluginFilter,
        overrides: &[(String, String)],
    ) -> Vec<Diagnostic> {
        let mut out = Vec::new();
        for unit in project.units() {
            let plugin = unit.plugin_name();
            if !filter.includes(plugin) {
                continue;
            }
            let hooks = unit
                .artifacts()
                .iter()
                .filter(|a| a.kind == ArtifactKind::Hook);
            for artifact in hooks {
                let Some(doc) = HookDocument::from_artifact(artifact) else {
                    continue;
                };
                let values =
                    weaft_core::params::resolve_for_selection(&unit.info().parameters, overrides);
                let source = artifact.source_path.as_path();
                let path =
                    filesystem_member_path(source.strip_prefix(&project.root).unwrap_or(source));
                for (_, pointer, handler) in handlers(&doc) {
                    for (host_id, action) in &handler.routes {
                        let Some(host) = capability::by_id(host_id) else {
                            continue;
                        };
                        // Core lint owns invalid condition diagnostics.
                        if !matches!(
                            weaft_core::compile::lint_artifact_enabled_for(artifact, host, &values),
                            Ok(Some(true))
                        ) {
                            continue;
                        }
                        let placement = resolve(artifact, host, Scope::for_unit(unit)).placement;
                        if !matches!(placement, Placement::Drop | Placement::Pending) {
                            continue;
                        }
                        let at = pointer_push(&pointer_push(&pointer, "targets"), host_id);
                        let unread =
                            format!("hook route `targets.{host_id}` at {at} in {path} is unread");
                        let diagnostic = match unknown_event(action) {
                            Some(event) => Diagnostic::warning(
                                &rules::WLC005,
                                format!("{unread}, and no host knows its event `{event}`"),
                            ),
                            None => Diagnostic::warning(
                                &rules::WLC003,
                                format!("{unread}: `{host_id}` does not publish these hooks"),
                            ),
                        };
                        out.push(
                            diagnostic
                                .with_artifact(ArtifactKind::Hook, &artifact.frontmatter.name)
                                .with_host(host_id.as_str())
                                .with_plugin(plugin),
                        );
                    }
                }
            }
        }
        out
    }

    /// The destination event of a move or replacement when no host's dialect knows it.
    fn unknown_event(action: &RouteAction) -> Option<&str> {
        let event = match action {
            RouteAction::Move { event } | RouteAction::Replace { event, .. } => event,
            RouteAction::Drop | RouteAction::Adapt => return None,
        };
        let known = capability::all()
            .iter()
            .filter_map(|host| host.hook_dialect)
            .any(|dialect| dialect.event(event).is_some());
        (!known).then_some(event.as_str())
    }
}

#[cfg(test)]
mod tests {
    use crate::commands::pipeline::{CompileInput, compile_target, finish_target};
    use crate::commands::plugin_filter::PluginFilter;
    use std::path::Path;
    use weaft_core::diag::Diagnostic;
    use weaft_core::parse;
    use weaft_hosts::rules;
    use weaft_targets::opencode::Opencode;

    #[test]
    fn opencode_index_goldens_forced_on() {
        let fixture =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/plugin-collection");
        let project = parse::load_project(&fixture).expect("load install fixture");
        let filter = PluginFilter::All;
        let input = CompileInput::new(&project, &[], false, &filter);
        let out = compile_target(&input, &Opencode).expect("compile opencode");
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
