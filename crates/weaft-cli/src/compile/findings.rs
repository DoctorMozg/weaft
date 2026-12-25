//! Helpers that turn render errors and role lookups into findings.

use std::error::Error as _;
use weaft_core::diag::{Diagnostic, WeftError};
use weaft_core::render::RoleLookup;

pub(super) fn artifact_render_message(error: &WeftError) -> String {
    let WeftError::Render { source, .. } = error else {
        return error.to_string();
    };
    let expression = source
        .range()
        .and_then(|range| source.template_source()?.get(range))
        .filter(|text| {
            !text.is_empty()
                && text
                    .chars()
                    .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '_' | '.'))
        });
    let mut message = match expression {
        Some(expression) => format!("{error}: {source} at `{expression}`"),
        None => format!("{error}: {source}"),
    };
    if let Some(error) = nested_render_error(error) {
        message.push_str(", ");
        message.push_str(&artifact_render_message(error));
    }
    message
}

pub(super) fn nested_render_error(error: &WeftError) -> Option<&WeftError> {
    let WeftError::Render { source, .. } = error else {
        return None;
    };
    let mut cause = source.source();
    while let Some(inner) = cause {
        if let Some(error @ WeftError::Render { .. }) = inner.downcast_ref::<WeftError>() {
            return Some(error);
        }
        cause = inner.source();
    }
    None
}

pub(crate) fn same_role_finding(a: &Diagnostic, b: &Diagnostic) -> bool {
    a.rule() == b.rule() && a.host == b.host && a.location == b.location && a.message == b.message
}

pub(crate) fn for_beneficiary(mut diagnostic: Diagnostic, beneficiary: Option<&str>) -> Diagnostic {
    if let Some(name) = beneficiary {
        diagnostic.message.push_str(" for beneficiary `");
        diagnostic.message.push_str(name);
        diagnostic.message.push('`');
    }
    diagnostic
}

pub(crate) fn dependency_role_findings(
    lookup: &RoleLookup<'_>,
) -> impl Iterator<Item = Diagnostic> {
    lookup.findings().into_iter().filter_map(|finding| {
        (finding.beneficiary != finding.diagnostic.plugin.as_deref())
            .then(|| for_beneficiary(finding.diagnostic, finding.beneficiary))
    })
}
