use super::*;
use crate::compile::merge::MemberKind;

#[test]
fn clean_codex_stage_rejects_competing_root_manifest_members() {
    let member = || Member {
        contents: b"{}".to_vec(),
        sources: Vec::new(),
        mode: 0o644,
        kind: MemberKind::Artifact,
    };
    let mut members = BTreeMap::from([
        (
            PathBuf::from("plugins/review/.codex-plugin/plugin.json"),
            member(),
        ),
        (
            PathBuf::from("plugins/review/skills/review/SKILL.md"),
            member(),
        ),
    ]);
    let inspection = inspect_codex_package_manifests(&members, None);
    assert!(inspection.errors.is_empty());
    assert!(inspection.conflicts.is_empty());
    for competing in [
        "plugins/review/plugin.json",
        "plugins/review/plugin.json/nested",
    ] {
        members.insert(PathBuf::from(competing), member());
        let inspection = inspect_codex_package_manifests(&members, None);
        assert!(inspection.errors.is_empty());
        let findings = inspection.conflicts;
        assert_eq!(findings.len(), 1, "{competing}: {findings:?}");
        assert_eq!(findings[0].severity, weaft_core::diag::Severity::Error);
        assert!(findings[0].message.contains("plugins/review/plugin.json"));
        members.remove(Path::new(competing));
    }
}
