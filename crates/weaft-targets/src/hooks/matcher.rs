//! Group matcher translation: pure checks of a source matcher against a destination event rule.

use weaft_hosts::hooks::{HookDialect, HookEventRule, HookGrouping, MatcherDomain};

/// Absent, empty and `*` matchers match every occurrence.
fn is_unscoped(matcher: &str) -> bool {
    matcher.is_empty() || matcher == "*"
}

/// Translate a group matcher for `rule` (rule 6); the error is the reason it cannot reach it.
pub(super) fn translate(
    dialect: &HookDialect,
    host: &str,
    matcher: Option<&str>,
    rule: &HookEventRule,
) -> Result<Option<String>, String> {
    let Some(matcher) = matcher else {
        return Ok(None);
    };
    if is_unscoped(matcher) {
        return Ok(Some(matcher.to_owned()));
    }
    let mapped = match (rule.grouping, rule.matcher) {
        (HookGrouping::Flat, _) | (_, MatcherDomain::Unscoped) => Err(format!(
            "scoped matcher `{matcher}` cannot reach `{}` on {host}, which ignores matchers",
            rule.name
        )),
        (_, MatcherDomain::Native) => Ok(matcher.to_owned()),
        (_, MatcherDomain::Tools(verified)) => map_tokens(matcher, |token| {
            dialect
                .matcher_map
                .iter()
                .find(|(from, _)| *from == token)
                .map(|(_, to)| *to)
                .or_else(|| verified.iter().copied().find(|v| *v == token))
        }),
        (_, MatcherDomain::Values(values)) => map_tokens(matcher, |token| {
            values.iter().copied().find(|v| *v == token)
        }),
    };
    mapped.map(Some)
}

/// A native replacement matcher is emitted verbatim; check it fits `rule`'s domain.
pub(super) fn check_native(
    host: &str,
    matcher: Option<&str>,
    rule: &HookEventRule,
) -> Result<(), String> {
    let Some(matcher) = matcher.filter(|m| !is_unscoped(m)) else {
        return Ok(());
    };
    let admitted = match (rule.grouping, rule.matcher) {
        (HookGrouping::Flat, _) | (_, MatcherDomain::Unscoped) => &[][..],
        (_, MatcherDomain::Native) => return Ok(()),
        (_, MatcherDomain::Tools(list) | MatcherDomain::Values(list)) => list,
    };
    if matcher.split('|').all(|token| admitted.contains(&token)) {
        return Ok(());
    }
    Err(format!(
        "replacement matcher `{matcher}` is not a verified {host} matcher for `{}`",
        rule.name
    ))
}

/// Map an exact `|`/`,` token list; tokens deduplicate in first-seen order and join with `|`.
fn map_tokens(
    matcher: &str,
    mut map: impl FnMut(&str) -> Option<&'static str>,
) -> Result<String, String> {
    let exact = matcher
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | ' ' | ',' | '|'));
    if !exact {
        return Err(format!(
            "matcher `{matcher}` is not an exact list; only `|`- or `,`-separated names translate"
        ));
    }
    let mut out: Vec<&'static str> = Vec::new();
    for token in matcher.split(['|', ',']).map(str::trim) {
        let Some(mapped) = map(token) else {
            return Err(format!(
                "matcher token `{token}` has no verified equivalent"
            ));
        };
        if !out.contains(&mapped) {
            out.push(mapped);
        }
    }
    Ok(out.join("|"))
}

#[cfg(test)]
#[path = "matcher_tests.rs"]
mod tests;
