//! Planning a plugin's root files, shared resources and icon into its package.

use super::companions::{RenderedAt, RenderedCompanion, handle_companion_render};
use crate::compile::findings::required_companion_error;
use crate::compile::locations::package_file_candidates;
use crate::compile::mode::{CompileMode, HostRun};
use crate::compile::output::{Companion, DECLARED_PACKAGE_FILE_KIND};
use crate::compile::site::UnitRender;
use crate::compile::state::Built;
use crate::output::archive::inventory::FileOrigin;
use crate::paths::{file_mode, filesystem_member_path};
use miette::WrapErr;
use std::path::Path;
use weaft_core::companions::CompanionFinding;
use weaft_core::diag::Diagnostic;
use weaft_core::fs;
use weaft_core::ir::{DeclaredPackageFile, Unit, package_root};
use weaft_core::plugin::{diags, files};
use weaft_core::render::{self, RenderCtx};
use weaft_hosts::capability::PackageSpec;
use weaft_hosts::rules;
use weaft_hosts::sourcemap::SourceEntry;

/// One file headed for a package: where it came from and where it lands.
struct PackageFile<'a> {
    file: &'a fs::CompanionFile,
    path: &'a Path,
    logical: &'a Path,
    shared_root: Option<&'a Path>,
}

struct PluginFiles<'s, 'a> {
    run: &'s HostRun<'a>,
    built: &'s mut Built,
    unit: Unit<'a>,
    render: Option<&'s UnitRender<'a>>,
    included: bool,
    // Findings of files the package only touches in passing, kept until it proves relevant.
    incidental: Vec<Diagnostic>,
}

/// Plan `unit`'s package files for the host; `render` is `None` for an excluded plugin.
pub(in crate::compile) fn plan_plugin_files<'a>(
    run: &HostRun<'_>,
    built: &mut Built,
    unit: Unit<'a>,
    render: Option<&UnitRender<'a>>,
    artifact_anchor: bool,
) -> miette::Result<()> {
    let host = run.host();
    let Some(plugin) = unit.plugin else {
        return Ok(());
    };
    let name = plugin.name.as_str();
    let has_workflows = !plugin.root_files.workflows.is_empty();
    let ships_workflows = host.package.is_some_and(|spec| spec.workflows);
    let support_spec = host
        .package
        .filter(|_| artifact_anchor || (ships_workflows && has_workflows));
    if !has_workflows && support_spec.is_none() {
        return Ok(());
    }
    let root = package_root(name);
    let mut planner = PluginFiles {
        run,
        built,
        unit,
        render,
        included: run.input.filter.includes(Some(name)),
        incidental: Vec::new(),
    };
    let mut skipped = Vec::new();
    planner.plan_workflows(&root, ships_workflows, &mut skipped)?;
    if let Some(spec) = support_spec {
        planner.plan_support_files(&root, spec, &mut skipped)?;
    }
    let PluginFiles {
        built, incidental, ..
    } = planner;
    if built.is_token_relevant(name) || render.is_some_and(|r| r.attempted_dependency(name)) {
        built.diags.extend(incidental);
    }
    if !skipped.is_empty() {
        built
            .diags
            .push(diags::plugin_files_skipped(host.id, name, skipped));
    }
    Ok(())
}

pub(in crate::compile) fn plan_declared_files(
    run: &HostRun<'_>,
    built: &mut Built,
    unit: Unit<'_>,
    packaged: bool,
) -> miette::Result<()> {
    let Some(plugin) = unit.plugin else {
        return Ok(());
    };
    let host = run.host();
    let ships_files = host.package.is_some_and(|spec| spec.plugin_files);
    let included = run.input.filter.includes(Some(&plugin.name));
    let mut skipped = Vec::new();
    for file in &plugin.root_files.declared {
        if !file.targets.iter().any(|id| id == host.id) {
            continue;
        }
        if !ships_files || !packaged || included && !declared_owner_present(built, unit, file) {
            if included {
                skipped.push(Path::new(&file.path));
            }
            continue;
        }
        let source = &file.source.authored;
        let source_path = filesystem_member_path(
            source
                .strip_prefix(&unit.project.root)
                .expect("project source"),
        );
        let stream_source = (included && run.mode == CompileMode::Zip).then(|| source.clone());
        let bytes = (included && matches!(run.mode, CompileMode::Build | CompileMode::Lint))
            .then(|| file.source.read_bytes())
            .transpose()?;
        let companion = Companion {
            path: package_root(&plugin.name).join(&file.path),
            plugin: Some(plugin.name.clone()),
            source: SourceEntry {
                artifact: plugin.name.clone(),
                kind: DECLARED_PACKAGE_FILE_KIND.into(),
                source_path,
            },
            bytes,
            stream_source,
            mode: file.mode,
            budget: None,
            icon: false,
            origin: FileOrigin::Local,
            reserved: !included,
        };
        if included {
            built.emissions.push_package_companion(companion);
        } else {
            built.emissions.push_companion(companion);
        }
    }
    if !skipped.is_empty() {
        built
            .diags
            .push(diags::plugin_files_skipped(host.id, &plugin.name, skipped));
    }
    Ok(())
}

fn declared_owner_present(built: &Built, unit: Unit<'_>, file: &DeclaredPackageFile) -> bool {
    file.skill_owner.as_ref().is_none_or(|owner| {
        let source = owner
            .strip_prefix(&unit.project.root)
            .expect("project source");
        let plugin = unit.plugin_name().expect("declared package file owner");
        built
            .emissions
            .has_packaged_skill(plugin, &filesystem_member_path(source))
    })
}

impl<'a> PluginFiles<'_, 'a> {
    fn plan_workflows(
        &mut self,
        root: &Path,
        ships_workflows: bool,
        skipped: &mut Vec<&'a Path>,
    ) -> miette::Result<()> {
        let plugin = self.unit.plugin.expect("plugin package owner");
        for file in &plugin.root_files.workflows {
            let logical = file
                .authored
                .strip_prefix(&plugin.dir)
                .expect("plugin workflow source");
            if ships_workflows {
                self.plan_file(
                    &PackageFile {
                        file,
                        path: &root.join(logical),
                        logical,
                        shared_root: None,
                    },
                    true,
                )?;
            } else if self.included {
                skipped.push(logical);
            }
        }
        Ok(())
    }

    fn plan_support_files(
        &mut self,
        root: &Path,
        spec: PackageSpec,
        skipped: &mut Vec<&'a Path>,
    ) -> miette::Result<()> {
        let host = self.run.host();
        let plugin = self.unit.plugin.expect("plugin package owner");
        for (logical, source, shared_root) in package_file_candidates(self.unit, host.id) {
            let logical = logical.as_ref();
            if let Some(source) = source {
                if spec.plugin_files {
                    self.plan_file(
                        &PackageFile {
                            file: source,
                            path: &root.join(files::destination(logical)),
                            logical,
                            shared_root,
                        },
                        false,
                    )?;
                } else if self.included {
                    let source_base = if shared_root.is_some() {
                        &self.unit.project.root
                    } else {
                        &plugin.dir
                    };
                    skipped.push(
                        source
                            .authored
                            .strip_prefix(source_base)
                            .unwrap_or(&source.authored),
                    );
                }
            } else if self.included && spec.plugin_files {
                self.built
                    .diags
                    .push(diags::missing_variant(host.id, Some(&plugin.name), logical));
            }
        }
        let skipped_icon = self.plan_icon(root, spec.icon_path)?;
        if self.included {
            skipped.extend(skipped_icon);
        }
        Ok(())
    }

    fn plan_icon(
        &mut self,
        root: &Path,
        template: Option<&str>,
    ) -> miette::Result<Option<&'a Path>> {
        let Some(plugin) = self.unit.plugin else {
            return Ok(None);
        };
        let Some(icon) = &plugin.root_files.icon else {
            return Ok(None);
        };
        let Some(template) = template else {
            return Ok(Some(
                icon.source
                    .authored
                    .strip_prefix(&plugin.dir)
                    .expect("plugin icon source"),
            ));
        };
        let logical = icon.destination(template);
        self.plan_file(
            &PackageFile {
                file: &icon.source,
                path: &root.join(&logical),
                logical: &logical,
                shared_root: None,
            },
            false,
        )?;
        Ok(None)
    }

    fn plan_file(
        &mut self,
        package_file: &PackageFile<'_>,
        package_anchor: bool,
    ) -> miette::Result<()> {
        let PackageFile {
            file,
            path,
            logical,
            shared_root,
        } = package_file;
        let unit = self.unit;
        let source = file
            .authored
            .strip_prefix(&unit.project.root)
            .expect("project source");
        let source_path = filesystem_member_path(source);
        let plugin = unit.plugin_name();
        let bytes = match self.render {
            Some(render) if files::renders_markdown(logical) => {
                let Some(bytes) = self.render_markdown(render, package_file, &source_path)? else {
                    return Ok(());
                };
                Some(bytes)
            },
            Some(_) if self.run.mode != CompileMode::Tokens => Some(file.read_bytes()?),
            _ => None,
        };
        let companion = Companion {
            path: path.to_path_buf(),
            plugin: plugin.map(str::to_owned),
            source: SourceEntry {
                artifact: unit
                    .plugin_name()
                    .expect("plugin root file owner")
                    .to_owned(),
                kind: "plugin-file".into(),
                source_path,
            },
            bytes,
            stream_source: None,
            mode: file_mode(logical),
            budget: None,
            origin: if shared_root.is_some() {
                FileOrigin::Shared
            } else {
                FileOrigin::Local
            },
            reserved: self.render.is_none(),
            icon: unit
                .plugin
                .and_then(|plugin| plugin.root_files.icon.as_ref())
                .is_some_and(|icon| icon.source.authored == file.authored),
        };
        if package_anchor && !companion.reserved {
            self.built.emissions.push_package_companion(companion);
        } else {
            self.built.emissions.push_companion(companion);
        }
        Ok(())
    }

    fn render_markdown(
        &mut self,
        render: &UnitRender<'_>,
        package_file: &PackageFile<'_>,
        source_path: &str,
    ) -> miette::Result<Option<Vec<u8>>> {
        let mode = self.run.mode;
        let ctx = &render.ctx;
        let plugin = render.unit.plugin_name();
        let result = match package_file.shared_root {
            Some(root) => render::render_shared_markdown_scoped(package_file.file, root, ctx),
            None => render::render_plugin_markdown_scoped(package_file.file, ctx),
        };
        let incidental = mode == CompileMode::Tokens
            && result.is_err()
            && render.roles().last_requests().is_empty()
            && !result.as_ref().is_err_and(required_companion_error);
        let previous_findings = self.built.diags.len();
        let at = RenderedAt {
            path: package_file.path,
            source_path,
            host: ctx.host.id,
            plugin,
        };
        let rendered =
            handle_companion_render(mode, self.built, result, true, &at).wrap_err_with(|| {
                if let Some(plugin) = plugin.filter(|_| package_file.shared_root.is_some()) {
                    format!(
                        "[{plugin}] {}: render error in `{source_path}`",
                        ctx.host.id
                    )
                } else {
                    format!("{}: render error in `{source_path}`", ctx.host.id)
                }
            })?;
        if incidental {
            self.incidental
                .extend(self.built.diags.drain(previous_findings..));
        }
        Ok(rendered.map(|RenderedCompanion { bytes, findings }| {
            report_plugin_render_findings(&mut self.built.diags, findings, ctx, source_path);
            bytes
        }))
    }
}

fn report_plugin_render_findings(
    diags: &mut Vec<Diagnostic>,
    findings: Vec<CompanionFinding>,
    ctx: &RenderCtx<'_>,
    source_path: &str,
) {
    for finding in findings {
        if let CompanionFinding::EmptyRender { message, .. } = finding {
            diags.push(
                Diagnostic::warning(&rules::WLT003, message)
                    .with_plugin(ctx.plugin.as_ref().map(|plugin| plugin.name))
                    .with_host(ctx.host.id)
                    .with_location(source_path),
            );
        }
    }
}
