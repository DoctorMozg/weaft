//! Ask-user lints. Flag artifacts that rely on a structured "ask the user" primitive on a
//! host where it is unavailable: inside a subagent (e.g. Claude's `AskUserQuestion`, which
//! is filtered out of subagents) or on a host with no question primitive at all. Both are
//! warnings — the built-in `ask` macro degrades to prose, but the author should know the
//! structured experience is lost for that target.

use super::conditions::{Conditions, LintScope};
use super::hosts::{artifact_hosts, per_unit, registered_host};
use crate::diag::Diagnostic;
use crate::ir::{Project, Unit};
use weaft_hosts::capability::AskUserSupport;
use weaft_hosts::rules;

pub fn check(project: &Project) -> Vec<Diagnostic> {
    let conditions = Conditions::evaluate(project, &registered_host, &|_| true);
    let lint = LintScope {
        host_view: &registered_host,
        conditions: &conditions,
    };
    check_with_scope(project, lint)
}

pub(super) fn check_with_scope(project: &Project, lint: LintScope<'_>) -> Vec<Diagnostic> {
    per_unit(project, |unit| check_unit(unit, lint))
}

/// The pass for one unit; [`per_unit`] tags each finding with the unit's plugin.
fn check_unit(unit: Unit<'_>, lint: LintScope<'_>) -> Vec<Diagnostic> {
    let mut out = Vec::new();

    // (a) A subagent asks via a primitive its host cannot use inside a subagent.
    for agent in unit.agents() {
        if !uses_ask(&agent.body) {
            continue;
        }
        for host in artifact_hosts(unit, &agent.frontmatter.targets) {
            if lint.includes(agent, host)
                && host.ask_user_support != AskUserSupport::None
                && !host.ask_user_in_subagents
            {
                out.push(
                    Diagnostic::warning(
                        &rules::WLC007,
                        format!(
                            "subagent `{}` asks the user, but `{}` cannot use its question tool inside a subagent",
                            agent.frontmatter.name, host.id
                        ),
                    )
                    .with_artifact(agent.kind, &agent.frontmatter.name)
                    .with_help(
                        "weaft's `ask` macro auto-degrades to prose here; confirm the fallback reads well",
                    ),
                );
            }
        }
    }

    // (b) Any artifact asks on a host that has no structured question primitive at all.
    for artifact in unit.skills().chain(unit.agents()) {
        if !uses_ask(&artifact.body) {
            continue;
        }
        let name = &artifact.frontmatter.name;
        for host in artifact_hosts(unit, &artifact.frontmatter.targets) {
            if lint.includes(artifact, host) && host.ask_user_support == AskUserSupport::None {
                out.push(
                    Diagnostic::warning(
                        &rules::WLC006,
                        format!(
                            "`{name}` asks the user, but `{}` has no structured question primitive",
                            host.id
                        ),
                    )
                    .with_artifact(artifact.kind, name)
                    .with_help(
                        "the `ask` macro degrades to `host.ask_user_syntax` prose for this target",
                    ),
                );
            }
        }
    }

    out
}

/// Does the raw body rely on the ask-user primitive — via the built-in macro import or a
/// direct `host.ask_user_primitive` reference?
fn uses_ask(body: &str) -> bool {
    body.contains("weaft/ask.j2") || body.contains("ask_user_primitive") || calls_ask(body)
}

/// Does an expression tag open with an `ask(...)` call, whatever its spacing or trim marker?
fn calls_ask(body: &str) -> bool {
    body.split("{{").skip(1).any(|tag| {
        tag.strip_prefix(['-', '+'])
            .unwrap_or(tag)
            .trim_start()
            .strip_prefix("ask")
            .is_some_and(|rest| rest.trim_start().starts_with('('))
    })
}

#[cfg(test)]
#[path = "ask_user_tests.rs"]
mod tests;
