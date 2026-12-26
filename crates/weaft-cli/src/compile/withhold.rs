//! Which findings withhold a host's output.

use weaft_core::diag::Diagnostic;
use weaft_hosts::rules::{self, Category};

/// True when any diagnostic is a plugin or hook error (`WLP*` per ADR-0016 §5, `WLH*` per
/// ADR-0027 D6). These errors withhold the affected host in builds and previews.
pub(crate) fn withholds_host(diags: &[Diagnostic]) -> bool {
    diags
        .iter()
        .any(|d| d.is_error() && matches!(d.rule().category(), Category::Plugin | Category::Hooks))
}

/// A package or hook error, an invalid `targets.<host>` block (WLC016), a host guard error
/// (WLC018, WLS015) or a strict migration guard-loss error (WLC019) withholds the host.
pub(crate) fn withholds_target(diags: &[Diagnostic]) -> bool {
    withholds_host(diags)
        || diags.iter().any(|d| {
            d.is_error()
                && [
                    &rules::WLC016,
                    &rules::WLC018,
                    &rules::WLC019,
                    &rules::WLS015,
                ]
                .contains(&d.rule())
        })
}
