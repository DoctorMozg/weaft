//! Skill guard-loss checks for `WLC019`.

use super::{GuardChecker, GuardSource, REMEDY_EXCLUDE, REMEDY_INVALID};
use crate::pipeline::denylist::{self, FallbackRead};
use crate::pipeline::overrides::{ActivationStatus, ClaudeActivationCandidate};
use weaft_hosts::capability::{CLAUDE_CODE, CLAUDE_SKILL_CONTEXTS};
use weaft_hosts::kind::ArtifactKind;
use yaml_serde::Value;

#[derive(Clone, Copy)]
struct ActivationSpec<'a> {
    canonical: &'static str,
    restrictive_bool: bool,
    candidate: Option<&'a ClaudeActivationCandidate>,
    enforced: bool,
}

pub(super) fn check_skill_guards(checker: &mut GuardChecker<'_>) {
    let enforced = checker.is_claude_native(ArtifactKind::Skill);
    let claude = checker.input.claude_activation;
    check_activation(
        checker,
        ActivationSpec {
            canonical: "disable_model_invocation",
            restrictive_bool: true,
            candidate: claude.disable_model_invocation.as_ref(),
            enforced,
        },
    );
    check_activation(
        checker,
        ActivationSpec {
            canonical: "user_invocable",
            restrictive_bool: false,
            candidate: claude.user_invocable.as_ref(),
            enforced,
        },
    );
    checker.check_string_list_guard(
        ArtifactKind::Skill,
        "disallowed_tools",
        Some("disallowed-tools"),
        enforced,
    );
    checker.check_string_list_guard(ArtifactKind::Skill, "paths", None, enforced);
    checker.check_hooks_guard(ArtifactKind::Skill, enforced, REMEDY_EXCLUDE);
    check_skill_context(checker, enforced);
}

fn check_activation(checker: &mut GuardChecker<'_>, spec: ActivationSpec<'_>) {
    let is_claude = checker.is_claude();
    if is_claude {
        if let Some(candidate) = spec.candidate {
            report_activation_candidate(checker, candidate, spec.enforced);
            return;
        }
    }
    match denylist::read_top_level_fallback(
        checker.input.artifact,
        CLAUDE_CODE.id,
        ArtifactKind::Skill,
        spec.canonical,
    ) {
        FallbackRead::Conflict { first_key } => checker.push(
            format!("`{first_key}` has invalid conflicting alias values"),
            REMEDY_INVALID,
        ),
        FallbackRead::Single { key, value } => {
            check_top_level_activation(checker, key, value, spec.restrictive_bool, spec.enforced);
        },
        FallbackRead::Absent => {
            if !is_claude {
                if let Some(candidate) = spec.candidate {
                    report_activation_candidate(checker, candidate, false);
                }
            }
        },
    }
}

fn check_top_level_activation(
    checker: &mut GuardChecker<'_>,
    key: &str,
    value: &Value,
    restrictive_bool: bool,
    enforced: bool,
) {
    match value {
        Value::Bool(b) if *b == restrictive_bool => {
            if !enforced {
                let host = checker.host_id();
                checker.push(
                    format!("`{host}` cannot enforce the authored activation guard `{key}`"),
                    REMEDY_EXCLUDE,
                );
            }
        },
        Value::Null | Value::Bool(_) => {},
        _ => checker.push(
            format!("`{key}` has an invalid activation guard value: must be a Boolean"),
            REMEDY_INVALID,
        ),
    }
}

fn report_activation_candidate(
    checker: &mut GuardChecker<'_>,
    candidate: &ClaudeActivationCandidate,
    enforced_on_claude: bool,
) {
    let path = &candidate.path;
    match candidate.status {
        ActivationStatus::NonRestrictive => {},
        ActivationStatus::Invalid(reason) => checker.push(
            format!("`{path}` has an invalid activation guard value: {reason}"),
            REMEDY_INVALID,
        ),
        ActivationStatus::Restrictive => {
            if enforced_on_claude && candidate.read_by_claude {
                return;
            }
            let host = checker.host_id();
            let reason = if checker.is_claude() && !candidate.read_by_claude {
                format!("`{host}` does not read `{path}`, so the activation guard is not enforced")
            } else {
                format!("`{host}` cannot enforce the authored activation guard `{path}`")
            };
            checker.push(reason, REMEDY_EXCLUDE);
        },
    }
}

fn check_skill_context(checker: &mut GuardChecker<'_>, enforced: bool) {
    let GuardSource::Value { path, value } =
        checker.select_claude_or_top(ArtifactKind::Skill, "context")
    else {
        return;
    };
    match value.as_str() {
        Some(ctx) if CLAUDE_SKILL_CONTEXTS.items.contains(&ctx) => {
            if !enforced {
                let agent = checker
                    .input
                    .artifact
                    .frontmatter
                    .fields
                    .get("agent")
                    .and_then(Value::as_str);
                let detail = match agent {
                    Some(name) => format!(" (with `agent: {name}`)"),
                    None => String::new(),
                };
                let host = checker.host_id();
                checker.push(
                    format!("`{host}` cannot enforce `{path}` (`{ctx}`){detail}"),
                    REMEDY_EXCLUDE,
                );
            }
        },
        _ => checker.push(
            format!("`{path}` has an invalid context value: expected `fork`"),
            REMEDY_INVALID,
        ),
    }
}
