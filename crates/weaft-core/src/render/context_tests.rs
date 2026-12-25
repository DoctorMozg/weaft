//! Per-unit render context: `{{ plugin.* }}` only inside plugin units, `{{ project.* }}` is the
//! whole project, flat sources load from the plugin directory and fragments from the project root.

use crate::diag::WeftError;
use crate::ir::{Artifact, Unit};
use crate::params::ParamValues;
use crate::render::{RenderCtx, render};
use crate::test_support::{Tree, collection_project, prose};
use std::path::{Path, PathBuf};
use weaft_hosts::capability::{ANTIGRAVITY, CLAUDE_CODE};
use weaft_hosts::kind::ArtifactKind;

fn render_in(unit: Unit<'_>, artifact: &Artifact) -> Result<String, WeftError> {
    let params = ParamValues::new();
    render(artifact, &RenderCtx::for_unit(unit, &CLAUDE_CODE, &params))
}

#[test]
fn plugin_var_in_plugin_unit() {
    let skill = prose(
        ArtifactKind::Skill,
        "s",
        "",
        "{{ plugin.name }}/{{ plugin.version }}/{{ plugin.description }}",
    );
    let mut project = collection_project(Path::new("/r"), &[("alpha", vec![skill.clone()])]);
    let manifest = &mut project.collection.as_mut().unwrap().plugins[0].manifest;
    manifest.description = Some("Alpha tools.".into());
    manifest.version = Some("1.0.0".into());
    let unit = project.units()[1];
    assert_eq!(render_in(unit, &skill).unwrap(), "alpha/1.0.0/Alpha tools.");
}

#[test]
fn plugin_var_absent_in_flat_project() {
    let tree = Tree::new("flat-plugin-var", "plugin:\n  name: x\n");
    let project = tree.load().unwrap();
    let unit = project.units()[0];
    let probe = prose(ArtifactKind::Skill, "s", "", "{{ plugin.name }}");
    assert!(
        matches!(render_in(unit, &probe), Err(WeftError::Render { .. })),
        "a flat project has no `plugin` template variable"
    );
    let name = prose(ArtifactKind::Skill, "s", "", "{{ project.name }}");
    assert_eq!(render_in(unit, &name).unwrap(), "d");
}

#[test]
fn project_var_is_whole_project_inside_plugin() {
    let skill = prose(ArtifactKind::Skill, "s", "", "{{ project.name }}");
    let project = collection_project(Path::new("/r"), &[("alpha", vec![skill.clone()])]);
    assert_eq!(render_in(project.units()[1], &skill).unwrap(), "fx");
}

#[test]
fn plugin_flat_source_loader_root_is_plugin_dir() {
    let tree = Tree::collection("loader-root", "");
    tree.file(
        "plugins/alpha/agents/a.md",
        "---\nname: a\ndescription: A.\n---\n{% include \"partials/x.md\" %}\n",
    )
    .file("plugins/alpha/partials/x.md", "ALPHA PARTIAL")
    .file(
        "plugins/beta/agents/b.md",
        "---\nname: b\ndescription: B.\n---\n{% include \"partials/y.md\" %}\n",
    )
    .file("partials/y.md", "ROOT PARTIAL");
    let project = tree.load().unwrap();
    let units = project.units();
    let (alpha, beta) = (units[1], units[2]);
    let out = render_in(alpha, &alpha.artifacts()[0]).unwrap();
    assert!(out.contains("ALPHA PARTIAL"), "got: {out:?}");
    assert!(
        matches!(
            render_in(beta, &beta.artifacts()[0]),
            Err(WeftError::Render { .. })
        ),
        "a plugin's flat sources must not load from the project root"
    );
}

#[test]
fn fragments_resolve_from_project_root_in_plugins() {
    let tree = Tree::collection("plugin-fragments", "");
    tree.file("fragments/footer.md.j2", "FOOTER\n").file(
        "plugins/alpha/skills/s/SKILL.md",
        "---\nname: s\ndescription: S.\n---\n{% include \"fragments/footer.md.j2\" %}\n",
    );
    let project = tree.load().unwrap();
    let alpha = project.units()[1];
    let skill = &alpha.artifacts()[0];
    assert_eq!(
        skill.source_path,
        PathBuf::from(tree.root()).join("plugins/alpha/skills/s/SKILL.md")
    );
    assert!(render_in(alpha, skill).unwrap().contains("FOOTER"));
}

/// The Antigravity subagent's `mainAgent` row reads the top-level `main_agent` source field.
#[test]
fn antigravity_subagent_field_map_reads_main_agent_from_the_top_level() {
    let tree = Tree::new("antigravity-field-map", "");
    let project = tree.load().unwrap();
    let params = ParamValues::new();
    let artifact = prose(
        ArtifactKind::Subagent,
        "ctx",
        "",
        "{% for row in host.kind.field_map %}{% if row.emitted == \"mainAgent\" %}{{ row.canonical }};{% endif %}{% endfor %}",
    );
    let ctx = RenderCtx::for_unit(project.units()[0], &ANTIGRAVITY, &params);
    let rendered = render(&artifact, &ctx).unwrap();
    assert_eq!(rendered.trim(), r#"{"top_level": "main_agent"};"#);
}
