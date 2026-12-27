//! Native Claude Code slash commands and their frontmatter.

use crate::capability::{
    Disposition, FieldMap, FieldRule, FieldSource, FrontmatterDialect, KindCapabilities, Layout,
    PluginCell,
};
use crate::kind::ArtifactKind;
use crate::serfmt::SerFormat;

const LAYOUT: Layout = Layout {
    path_template: "commands/{name}.md",
    merge: false,
};

pub(super) const CELL: KindCapabilities = KindCapabilities {
    kind: ArtifactKind::Command,
    disposition: Disposition::Native,
    layout: LAYOUT,
    format: SerFormat::YamlFrontmatterMarkdown,
    frontmatter_dialect: Some(FrontmatterDialect::YamlDashes),
    field_map: FieldMap(FIELDS),
    budget: None,
    omitted_on_purpose: &[],
    plugin: PluginCell::native(LAYOUT.path_template, true),
};

const FIELDS: &[FieldRule] = &[
    field("description"),
    field("when_to_use"),
    field("argument-hint"),
    field("arguments"),
    field("disable-model-invocation"),
    field("user-invocable"),
    field("allowed-tools"),
    field("disallowed-tools"),
    field("model"),
    field("effort"),
    field("context"),
    field("agent"),
    field("background"),
    field("hooks"),
    field("shell"),
    field("metadata"),
    field("license"),
    field("compatibility"),
];

const fn field(key: &'static str) -> FieldRule {
    FieldRule {
        canonical: FieldSource::TopLevel(key),
        emitted: Some(key),
        transform: false,
    }
}
