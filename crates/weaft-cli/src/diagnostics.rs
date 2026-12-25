//! Printing collected diagnostics to stderr.

use crate::console::errln;
use weaft_core::diag::{Diagnostic, Severity};

/// Tally of reported diagnostics.
#[derive(Debug, Default, Clone, Copy)]
pub struct DiagTally {
    pub errors: usize,
    pub warnings: usize,
}

impl DiagTally {
    pub fn has_errors(self) -> bool {
        self.errors > 0
    }
}

/// Print collected lint/emit diagnostics to stderr and return their tally.
pub fn report(diags: &[Diagnostic]) -> DiagTally {
    let mut tally = DiagTally::default();
    for d in diags {
        match d.severity {
            Severity::Error => tally.errors += 1,
            Severity::Warning => tally.warnings += 1,
        }
        errln!("{}", render_line(d));
        if let Some(help) = &d.help {
            errln!("  help: {help}");
        }
    }
    tally
}

/// Print the errors a host compile retained beside its findings.
pub(crate) fn report_param_errors(errors: &[miette::Report]) {
    for error in errors {
        errln!("{error:?}");
    }
}

/// One diagnostic as printed: `severity[rule]: [plugin] message (context)`. The `[plugin] `
/// prefix appears only on plugin-tagged findings, so flat output is unchanged.
pub(crate) fn render_line(d: &Diagnostic) -> String {
    let plugin = d
        .plugin
        .as_deref()
        .map_or_else(String::new, |p| format!("[{p}] "));
    format!(
        "{}[{}]: {plugin}{}{}",
        d.severity.label(),
        d.rule(),
        d.message,
        d.display_context()
    )
}

#[cfg(test)]
#[path = "diagnostics_tests.rs"]
mod tests;
