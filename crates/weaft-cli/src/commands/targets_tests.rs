use super::plugin_disposition_cell;
use weaft_hosts::capability::{CODEX, PluginCell};
use weaft_hosts::kind::ArtifactKind;

#[test]
fn reference_file_disposition_uses_fold_label() {
    let mut cell = *CODEX.kinds.get(ArtifactKind::Subagent);
    cell.plugin = PluginCell::reference_file("roles/{name}.md");
    assert_eq!(plugin_disposition_cell(&cell), "fold→reference-file");
}
