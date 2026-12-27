//! Conservative source checks for templates that opt in to portable operations.

use super::hosts::{artifact_hosts, per_unit};
use crate::diag::Diagnostic;
use crate::ir::{Artifact, Project, Unit};
use crate::params;
use crate::pipeline::overrides;
use crate::pipeline::resolve::{Placement, Scope, resolve};
use crate::profiles;
use crate::template_imports::{OPS_MODULE, calls_public_operation};
use std::collections::BTreeSet;
use weaft_hosts::capability::{self, HostCapabilities};
use weaft_hosts::kind::ArtifactKind;
use weaft_hosts::{operations, rules};

#[cfg(test)]
fn check(project: &Project) -> Vec<Diagnostic> {
    check_with_overrides(project, &[])
}

pub(super) fn check_with_overrides(
    project: &Project,
    overrides: &[(String, String)],
) -> Vec<Diagnostic> {
    per_unit(project, |unit| {
        unit.artifacts()
            .iter()
            .filter(|artifact| !unit.is_literal_markdown(&artifact.source_path))
            .flat_map(|artifact| check_artifact(unit, artifact, overrides))
            .collect()
    })
}

#[derive(Clone, Copy)]
enum Part<'a> {
    Text(&'a str),
    Statement(&'a str),
    Expression(&'a str),
    Opaque,
}

fn parts(mut body: &str) -> impl Iterator<Item = Part<'_>> {
    std::iter::from_fn(move || {
        if body.is_empty() {
            return None;
        }
        let Some((start, opening, closing)) = [("{%", "%}"), ("{{", "}}"), ("{#", "#}")]
            .into_iter()
            .filter_map(|(open, close)| body.find(open).map(|start| (start, open, close)))
            .min()
        else {
            return Some(Part::Text(std::mem::take(&mut body)));
        };
        if start > 0 {
            let (plain, rest) = body.split_at(start);
            body = rest;
            return Some(Part::Text(plain));
        }
        let (tag, rest) = body[opening.len()..].split_once(closing)?;
        body = rest;
        let tag = tag.trim_matches('-').trim();
        Some(match opening {
            "{#" => Part::Opaque,
            "{{" => Part::Expression(tag),
            "{%" if tag == "raw" => {
                while let Some((_, candidate)) = body.split_once("{%") {
                    let Some((tag, rest)) = candidate.split_once("%}") else {
                        break;
                    };
                    body = rest;
                    if tag.trim_matches('-').trim() == "endraw" {
                        return Some(Part::Opaque);
                    }
                }
                body = "";
                Part::Opaque
            },
            _ => Part::Statement(tag),
        })
    })
}

fn ops_import(part: &Part<'_>) -> bool {
    let Part::Statement(statement) = part else {
        return false;
    };
    let mut words = statement.split_whitespace();
    matches!(words.next(), Some("from" | "import"))
        && words.next().and_then(literal) == Some(OPS_MODULE)
}

fn literal(value: &str) -> Option<&str> {
    let value = value.trim();
    let quote = value.chars().next()?;
    if !matches!(quote, '\'' | '"') {
        return None;
    }
    let value = value.strip_prefix(quote)?.strip_suffix(quote)?;
    (!value.contains([quote, '\\'])).then_some(value)
}

fn host_test(condition: &str) -> Option<&str> {
    let (left, right) = condition.split_once("==")?;
    (left.trim() == "host.id").then_some(())?;
    let host = literal(right)?;
    capability::by_id(host).map(|known| known.id)
}

struct LiteralSwitch<'a> {
    host: &'a str,
    yes: &'a str,
    no: &'a str,
}

impl<'a> LiteralSwitch<'a> {
    fn expression(expr: &'a str) -> Option<Self> {
        let (yes, rest) = expr.split_once(" if ")?;
        let (condition, no) = rest.split_once(" else ")?;
        Some(Self {
            host: host_test(condition)?,
            yes: literal(yes)?,
            no: literal(no)?,
        })
    }

    fn block(parts: &[Part<'a>]) -> Option<Self> {
        let [
            Part::Statement(condition),
            Part::Text(yes),
            Part::Statement("else"),
            Part::Text(no),
            Part::Statement("endif"),
        ] = parts
        else {
            return None;
        };
        Some(Self {
            host: host_test(condition.strip_prefix("if ")?)?,
            yes: code_span(yes.trim())?,
            no: code_span(no.trim())?,
        })
    }

    fn value(&self, host: &HostCapabilities) -> &str {
        if host.id == self.host {
            self.yes
        } else {
            self.no
        }
    }
}

fn code_span(value: &str) -> Option<&str> {
    let value = value.strip_prefix('`')?.strip_suffix('`')?;
    (!value.is_empty() && !value.contains('`')).then_some(value)
}

fn verified_tool(host: &HostCapabilities, name: &str, in_agent: bool) -> Option<&'static str> {
    operations::support(host, name, in_agent)
        .filter(|support| support.verified())
        .and_then(|_| operations::tool_name(host, name))
}

fn check_artifact(
    unit: Unit<'_>,
    artifact: &Artifact,
    overrides: &[(String, String)],
) -> Vec<Diagnostic> {
    // A direct manifest import of the ops module opts every body in; wrapper-only ones do not.
    let imports = &unit.info().template_imports;
    let declared = imports.iter().any(|import| import.from == OPS_MODULE);
    let parts: Vec<_> = parts(&artifact.body).collect();
    if !declared
        && !parts.iter().any(ops_import)
        && !calls_public_operation(&artifact.body, imports)
    {
        return Vec::new();
    }
    let hosts: Vec<_> = artifact_hosts(unit, &artifact.frontmatter.targets)
        .into_iter()
        .filter(|host| {
            !matches!(
                resolve(artifact, host, Scope::for_unit(unit)).placement,
                Placement::Drop | Placement::Pending
            )
        })
        .collect();
    if hosts.len() < 2 {
        return Vec::new();
    }

    let mut suggestions = switch_suggestions(unit, artifact, (&hosts, &parts), overrides);
    suggestions.extend(tool_name_suggestions(&hosts, artifact.kind, &parts));
    suggestions
        .into_iter()
        .map(|(message, help)| {
            Diagnostic::warning(&rules::WLT007, message)
                .with_artifact(artifact.kind, &artifact.frontmatter.name)
                .with_help(help)
        })
        .collect()
}

fn switch_suggestions(
    unit: Unit<'_>,
    artifact: &Artifact,
    (hosts, parts): (&[&HostCapabilities], &[Part<'_>]),
    overrides: &[(String, String)],
) -> BTreeSet<(String, String)> {
    let declared = &unit.info().parameters;
    let selection = params::resolve_for_selection(declared, overrides);
    let in_agent = artifact.kind == ArtifactKind::Subagent;
    let mut suggestions = BTreeSet::new();
    let switches = parts
        .iter()
        .filter_map(|part| match part {
            Part::Expression(expr) => LiteralSwitch::expression(expr),
            _ => None,
        })
        .chain(parts.windows(5).filter_map(LiteralSwitch::block));
    for switch in switches {
        if switch.yes == switch.no || !hosts.iter().any(|host| host.id == switch.host) {
            continue;
        }
        if let Some(operation) = operations::OPERATIONS.iter().find(|operation| {
            hosts
                .iter()
                .all(|host| verified_tool(host, operation, in_agent) == Some(switch.value(host)))
        }) {
            suggestions.insert(tool_suggestion(switch.yes, operation));
        } else if profiles::opted_in(artifact)
            && hosts.iter().all(|host| {
                let Ok(view) = overrides::select_known(
                    artifact,
                    host.id,
                    declared,
                    &selection.values,
                    &selection.unresolved,
                ) else {
                    return false;
                };
                if view
                    .leaves()
                    .iter()
                    .any(|leaf| leaf.param.is_some() && leaf.key == "model")
                {
                    return false;
                }
                profiles::resolve(artifact, unit.info(), host, &view)
                    .ok()
                    .flatten()
                    .is_some_and(|profile| profile.model.as_deref() == Some(switch.value(host)))
            })
        {
            suggestions.insert((
                format!(
                    "model switch for `{}` duplicates its resolved profile",
                    switch.host
                ),
                "use `{{ model() }}`".to_owned(),
            ));
        }
    }

    suggestions
}

fn tool_name_suggestions(
    hosts: &[&HostCapabilities],
    kind: ArtifactKind,
    parts: &[Part<'_>],
) -> BTreeSet<(String, String)> {
    let mut suggestions = BTreeSet::new();
    let in_agent = kind == ArtifactKind::Subagent;
    let mut branch_depth = 0usize;
    for part in parts {
        match part {
            Part::Statement(tag) if tag.starts_with("if ") => branch_depth += 1,
            Part::Statement("endif") => branch_depth = branch_depth.saturating_sub(1),
            Part::Text(text) if branch_depth == 0 => {
                let Some((complete, _)) = text.rsplit_once('`') else {
                    continue;
                };
                for vendor in complete.split('`').skip(1).step_by(2) {
                    let mut matches = operations::OPERATIONS.iter().filter(|operation| {
                        let names: Option<BTreeSet<_>> = hosts
                            .iter()
                            .map(|host| verified_tool(host, operation, in_agent))
                            .collect();
                        names.is_some_and(|names| names.len() > 1 && names.contains(vendor))
                    });
                    if let (Some(operation), None) = (matches.next(), matches.next()) {
                        suggestions.insert(tool_suggestion(vendor, operation));
                    }
                }
            },
            _ => {},
        }
    }

    suggestions
}

fn tool_suggestion(vendor: &str, operation: &str) -> (String, String) {
    (
        format!("tool name `{vendor}` varies across the selected hosts"),
        format!("use `{{{{ tool(\"{operation}\") }}}}`"),
    )
}

#[cfg(test)]
#[path = "portable_tests.rs"]
mod tests;
