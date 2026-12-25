//! Findings about roles a beneficiary reaches in another plugin, reported after the plugin filter.

use crate::compile::findings::same_role_finding;
use weaft_core::diag::Diagnostic;

#[derive(Default)]
pub(crate) struct RoleFindings {
    diags: Vec<Diagnostic>,
}

impl RoleFindings {
    /// Add each finding unless an identical one is already recorded.
    pub(crate) fn record_new(&mut self, findings: impl IntoIterator<Item = Diagnostic>) {
        for finding in findings {
            if !self
                .diags
                .iter()
                .any(|known| same_role_finding(known, &finding))
            {
                self.diags.push(finding);
            }
        }
    }

    pub(crate) fn extend(&mut self, findings: impl IntoIterator<Item = Diagnostic>) {
        self.diags.extend(findings);
    }

    pub(crate) fn take(&mut self) -> Vec<Diagnostic> {
        std::mem::take(&mut self.diags)
    }

    pub(crate) fn into_vec(self) -> Vec<Diagnostic> {
        self.diags
    }
}
