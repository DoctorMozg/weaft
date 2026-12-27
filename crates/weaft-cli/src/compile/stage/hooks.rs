//! Translating a Hook artifact for the host, plus the adapter script it may need.

use crate::compile::hook_publish;
use crate::compile::locations::source_entry;
use crate::compile::mode::{CompileMode, HostRun};
use crate::compile::output::Companion;
use crate::compile::site::ArtifactSite;
use crate::compile::state::Built;
use crate::output::archive::inventory::FileOrigin;
use crate::paths::file_mode;
use std::collections::BTreeSet;
use std::path::Path;
use weaft_core::ir::{Unit, package_root};
use weaft_hosts::rules;
use weaft_hosts::sourcemap::SourceEntry;

const ADAPTER: &str = "scripts/weaft-adapter.py";

/// Translate a Hook artifact for this host; only a non-empty result emits a file.
pub(in crate::compile) fn publish_hooks(
    run: &HostRun<'_>,
    built: &mut Built,
    site: &ArtifactSite<'_>,
) -> miette::Result<()> {
    let ArtifactSite {
        unit,
        artifact,
        resolved,
    } = site;
    let source = source_entry(artifact, &unit.project.root)?;
    let published =
        hook_publish::publish(artifact, run.host(), resolved.plugin, &source.source_path)?;
    if let Some(tokens) = &mut built.tokens {
        tokens.extend_hook_errors(
            published
                .diags
                .into_iter()
                .filter(|d| d.rule() == &rules::WLH006 && d.is_error()),
        );
    } else {
        built.diags.extend(published.diags);
    }
    if let Some(output) = published.output {
        if output.needs_adapter() {
            let with_bytes = run.mode != CompileMode::Tokens;
            let companion = adapter_companion(
                *unit,
                resolved.host_id,
                output.adapter_scripts(),
                source.clone(),
                with_bytes,
            )?;
            built.emissions.push_companion(companion);
        }
        let json = output.to_json();
        let file = run
            .target
            .emit_artifact(resolved, &artifact.frontmatter.name, json);
        built.emissions.push_emitted(resolved, file, source);
    }
    Ok(())
}

/// The adapter script a plugin's adapted hooks run through, once its scripts are all present.
fn adapter_companion(
    unit: Unit<'_>,
    host: &'static str,
    scripts: &[String],
    source: SourceEntry,
    with_bytes: bool,
) -> miette::Result<Companion> {
    let plugin = unit.plugin.expect("adapted hooks require a plugin");
    let adapter = Path::new(ADAPTER);
    let members: BTreeSet<_> = plugin
        .root_files
        .files
        .select(host)
        .filter_map(|(path, file)| file.map(|_| path))
        .chain(
            plugin
                .root_files
                .declared
                .iter()
                .filter(|file| file.targets.iter().any(|target| target == host))
                .map(|file| Path::new(&file.path)),
        )
        .collect();
    if members.contains(adapter) {
        miette::bail!(
            "{}: {} is reserved for adapted hooks",
            plugin.name,
            adapter.display()
        );
    }
    for script in scripts {
        if !members.contains(Path::new(script)) {
            miette::bail!("{}: missing {host} hook script {script}", plugin.name);
        }
    }
    Ok(Companion {
        path: package_root(&plugin.name).join(adapter),
        plugin: Some(plugin.name.clone()),
        source,
        bytes: with_bytes.then(|| weaft_targets::portable_hooks::COMMAND_ADAPTER.to_vec()),
        stream_source: None,
        mode: file_mode(adapter),
        budget: None,
        icon: false,
        origin: FileOrigin::Local,
        reserved: false,
    })
}
