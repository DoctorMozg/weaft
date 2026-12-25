use super::render_line;
use weaft_core::diag::Diagnostic;
use weaft_hosts::kind::ArtifactKind;
use weaft_hosts::rules::WLC001;

fn diag() -> Diagnostic {
    Diagnostic::warning(&WLC001, "msg").with_artifact(ArtifactKind::Skill, "art")
}

#[test]
fn render_line_prefixes_plugin() {
    let d = diag().with_plugin(Some("alpha"));
    assert_eq!(
        render_line(&d),
        "warning[WLC001 dropped]: [alpha] msg (art)"
    );
}

#[test]
fn render_line_flat_unchanged() {
    assert_eq!(render_line(&diag()), "warning[WLC001 dropped]: msg (art)");
    assert_eq!(
        render_line(&diag().with_plugin(None)),
        "warning[WLC001 dropped]: msg (art)"
    );
}
