//! Check whether each target preserves the project's authored frontmatter.

use super::unknown_field::edit_distance;
use super::{
    Conditions, FieldPosition, HostView, artifact_hosts, authored_position, is_set, known_fields,
    top_level_known,
};
use crate::diag::{Diagnostic, FieldPath};
use crate::ir::{Artifact, Unit};
use crate::overrides::{self, AuthoredLeaf};
use crate::params::ParamValues;
use crate::pipeline::resolve::{Placement, Resolved, Scope, resolve};
use crate::profiles;
use std::collections::BTreeSet;
use std::path::Path;
use weaft_hosts::capability::{
    self, CLAUDE_CODE, CLAUDE_NON_WRITING_TOOLS, CLAUDE_WRITE_TOOLS, FieldSource, HostCapabilities,
    KindCapabilities,
};
use weaft_hosts::kind::ArtifactKind;
use weaft_hosts::rules::{WLC003, WLC004, WLC005};
use weaft_hosts::serfmt::SerFormat;
use yaml_serde::Value;

/// Top-level fields that one host reads; other hosts never report them (ADR-0035).
const SCOPED_FIELDS: &[(ArtifactKind, &str)] = &[(ArtifactKind::Subagent, "main_agent")];

/// Check the fields read by each effective host and the limits of Claude Code's denylist.
pub(super) fn check_artifact_for_hosts(
    unit: Unit<'_>,
    artifact: &Artifact,
    (host_view, conditions): (HostView<'_>, &Conditions<'_>),
    includes: impl Fn(&HostCapabilities) -> bool,
) -> Vec<Diagnostic> {
    let mut findings = Vec::new();
    let scope = Scope::for_unit(unit);
    let known = known_fields(artifact.kind);
    if !known.is_empty() {
        let top_level = top_level_known(artifact.kind);
        for host in artifact_hosts(unit, &artifact.frontmatter.targets)
            .into_iter()
            .map(host_view)
            .filter(|host| includes(host) && conditions.includes(artifact, host))
        {
            let resolved = resolve(artifact, host, scope);
            if !matches!(
                resolved.placement,
                Placement::Project | Placement::Package | Placement::Inline
            ) || resolved.layout.merge
                || resolved.cell.format == SerFormat::Json
            {
                continue;
            }
            findings.extend(folded_role_description_finding(unit, artifact, &resolved));
            check_host_fields(
                artifact,
                (host, resolved.cell),
                &top_level,
                &unit.project.root,
                &mut findings,
            );
            if host.id == CLAUDE_CODE.id && artifact.kind == ArtifactKind::Subagent {
                check_claude_readonly(unit, artifact, &mut findings);
            }
        }
    }
    check_override_leaves(
        unit,
        artifact,
        &known,
        &mut findings,
        (host_view, conditions),
    );
    check_scoped_fields(unit, artifact, &mut findings, (host_view, conditions));
    findings
}

/// Check top-level fields against one host's cell.
fn check_host_fields(
    artifact: &Artifact,
    (host, cell): (&HostCapabilities, &KindCapabilities),
    known: &BTreeSet<&str>,
    root: &Path,
    findings: &mut Vec<Diagnostic>,
) {
    for (key, value) in &artifact.frontmatter.fields {
        let key = key.as_str();
        if !known.contains(key)
            || !is_set(value)
            || SCOPED_FIELDS.contains(&(artifact.kind, key))
            || emits_at(cell, FieldPosition::TopLevel, key)
            || (artifact.kind == ArtifactKind::Subagent && profiles::PROFILE_FIELDS.contains(&key))
            || (key == "model" && profiles::opted_in(artifact))
            || (host.id == "pi"
                && host.agent_supports_tools
                && artifact.kind == ArtifactKind::Subagent
                && key == "readonly")
            || cell.omitted_on_purpose.iter().any(|field| field.key == key)
        {
            continue;
        }
        let mut finding = Diagnostic::warning(
            &WLC003,
            format!(
                "weaft does not emit the authored `{key}` field for `{}`",
                host.id
            ),
        )
        .with_artifact(artifact.kind, &artifact.frontmatter.name)
        .with_field(Some(host.id), key)
        .with_leaf(FieldPath::top_level(key))
        .with_source_identity(&artifact.source_path, root);

        if artifact.kind == ArtifactKind::Subagent && matches!(key, "readonly" | "tools") {
            finding = finding.with_help(restriction_help(artifact, cell, key));
        }
        findings.push(finding);
    }
}

/// Report every authored override leaf, active or not, that its host's scoped cell does not read
/// at the override position (ADR-0032 D6). Malformed branches leave sibling advisories intact.
fn check_override_leaves(
    unit: Unit<'_>,
    artifact: &Artifact,
    known: &BTreeSet<&str>,
    findings: &mut Vec<Diagnostic>,
    (host_view, conditions): (HostView<'_>, &Conditions<'_>),
) {
    let scope = Scope::for_unit(unit);
    let declared = &unit.info().parameters;
    for id in artifact.frontmatter.targets.overrides.keys() {
        let Some(host) = unit.info().targets.host(id) else {
            continue;
        };
        let host = host_view(host);
        if !conditions.includes(artifact, host) {
            continue;
        }
        let resolved = resolve(artifact, host, scope);
        let field_mapped = matches!(
            resolved.placement,
            Placement::Project | Placement::Package | Placement::Inline
        );
        let reads_mapped = overrides::reads_mapped_overrides(artifact.kind, &resolved);
        for leaf in overrides::structurally_valid_leaves(artifact, host.id, declared) {
            let role_description = resolved.is_reference_file() && leaf.key == "description";
            if !role_description
                && ((field_mapped
                    && reads_mapped
                    && reads_override(resolved.cell, host.id, &leaf.key))
                    || resolved
                        .cell
                        .omitted_on_purpose
                        .iter()
                        .any(|field| field.key == leaf.key))
            {
                continue;
            }
            let finding = unread_override(artifact, &resolved, &leaf, known, reads_mapped)
                .with_project_source(&artifact.source_path, &unit.project.root);
            findings.push(finding);
        }
    }
}

/// Top-level description unused by a body-only package role.
fn folded_role_description_finding(
    unit: Unit<'_>,
    artifact: &Artifact,
    resolved: &Resolved<'_>,
) -> Option<Diagnostic> {
    if !resolved.is_reference_file() || artifact.frontmatter.description.trim().is_empty() {
        return None;
    }
    let host = resolved.host_id;
    Some(
        Diagnostic::warning(
            &WLC003,
            format!("weaft does not emit the authored `description` field for `{host}`"),
        )
        .with_artifact(artifact.kind, &artifact.frontmatter.name)
        .with_field(Some(host), "description")
        .with_leaf(FieldPath::top_level("description"))
        .with_source_identity(&artifact.source_path, &unit.project.root)
        .with_plugin(unit.plugin_name()),
    )
}

/// A WLC003 for a key known elsewhere in the registry, else a WLC005 with migration help.
fn unread_override(
    artifact: &Artifact,
    resolved: &Resolved<'_>,
    leaf: &AuthoredLeaf,
    known: &BTreeSet<&str>,
    reads_mapped: bool,
) -> Diagnostic {
    let host = resolved.host_id;
    let cell = resolved.cell;
    let key = leaf.key.as_str();
    let path = leaf.field_path();
    let mut finding = if known.contains(key) {
        let finding = Diagnostic::warning(
            &WLC003,
            format!("weaft does not emit the authored `{path}` field for `{host}`"),
        );
        if artifact.kind == ArtifactKind::Subagent && matches!(key, "readonly" | "tools") {
            finding.with_help(restriction_help(artifact, cell, key))
        } else {
            finding
        }
    } else {
        let finding = Diagnostic::warning(&WLC005, format!("unknown field `{path}`"));
        match reads_mapped
            .then(|| override_help(cell, host, key))
            .flatten()
        {
            Some(help) => finding.with_help(help),
            None => finding,
        }
    };
    finding = finding
        .with_artifact(artifact.kind, &artifact.frontmatter.name)
        .with_host(host)
        .with_field(Some(host), key)
        .with_leaf(path);
    finding
}

/// Name the canonical key for a native-cased key, else the closest key the host reads there.
fn override_help(cell: &KindCapabilities, host: &str, key: &str) -> Option<String> {
    if let Some(rule) = cell.field_map.0.iter().find(|rule| {
        rule.emitted == Some(key)
            && rule.canonical.key() != key
            && authored_position(rule).is_some()
    }) {
        return Some(format!(
            "`{host}` reads `{}` and emits it as `{key}`.",
            rule.canonical.key()
        ));
    }
    override_keys(cell, host)
        .filter_map(|candidate| edit_distance(key, candidate).map(|distance| (distance, candidate)))
        .min()
        .map(|(_, candidate)| format!("Did you mean `{candidate}`?"))
}

/// The keys a cell reads at the override position: override rows and override-first rows.
fn override_keys<'a>(
    cell: &'a KindCapabilities,
    host: &'a str,
) -> impl Iterator<Item = &'static str> + 'a {
    cell.field_map
        .0
        .iter()
        .filter(|rule| rule.emitted.is_some())
        .filter_map(move |rule| match rule.canonical {
            FieldSource::TargetOverride(key) => Some(key),
            source if capability::reads_override_first(host, cell.kind, source.key()) => {
                Some(source.key())
            },
            _ => None,
        })
}

fn reads_override(cell: &KindCapabilities, host: &str, key: &str) -> bool {
    override_keys(cell, host).any(|read| read == key)
}

/// A scoped field whose only readers are excluded everywhere the artifact could emit gets one
/// WLC003 per reader; an eligible reader, even an unselected one, keeps it silent.
fn check_scoped_fields(
    unit: Unit<'_>,
    artifact: &Artifact,
    findings: &mut Vec<Diagnostic>,
    (host_view, conditions): (HostView<'_>, &Conditions<'_>),
) {
    let scope = Scope::for_unit(unit);
    let hosts = artifact_hosts(unit, &artifact.frontmatter.targets);
    if artifact.frontmatter.when.is_some()
        && !hosts
            .iter()
            .copied()
            .map(host_view)
            .any(|host| conditions.includes(artifact, host))
    {
        return;
    }
    for &(kind, key) in SCOPED_FIELDS {
        if artifact.kind != kind || !artifact.frontmatter.fields.contains_key(key) {
            continue;
        }
        let readers: Vec<&'static str> = capability::all()
            .iter()
            .filter(|host| emits_at(host.kinds.get(kind), FieldPosition::TopLevel, key))
            .map(|host| host.id)
            .collect();
        let eligible = hosts
            .iter()
            .copied()
            .map(host_view)
            .filter(|host| conditions.includes(artifact, host))
            .any(|host| {
                readers.contains(&host.id)
                    && matches!(
                        resolve(artifact, host, scope).placement,
                        Placement::Project | Placement::Package | Placement::Inline
                    )
            });
        if eligible {
            continue;
        }
        for reader in readers {
            findings.push(
                Diagnostic::warning(
                    &WLC003,
                    format!(
                        "weaft does not emit the authored `{key}` field: only `{reader}` reads it, and no `{reader}` placement compiles this {}",
                        kind.serde_name()
                    ),
                )
                .with_artifact(artifact.kind, &artifact.frontmatter.name)
                .with_host(reader)
                .with_field(Some(reader), key)
                .with_leaf(FieldPath::top_level(key))
                .with_project_source(&artifact.source_path, &unit.project.root),
            );
        }
    }
}

/// A mapping preserves an authored field only at the position the host actually reads.
fn emits_at(cell: &KindCapabilities, position: FieldPosition, key: &str) -> bool {
    cell.field_map
        .0
        .iter()
        .any(|rule| rule.canonical.key() == key && authored_position(rule) == Some(position))
}

/// Describe the effective restrictions, including a valid top-level setting beside an unused override.
fn restriction_help(artifact: &Artifact, cell: &KindCapabilities, key: &str) -> String {
    let fields = &artifact.frontmatter.fields;
    let top_level_tools = fields.get("tools").filter(|value| !value.is_null());
    let tools = match (
        top_level_tools.is_some_and(is_set),
        emits_at(cell, FieldPosition::TopLevel, "tools"),
    ) {
        (true, true) => "The host keeps the top-level tool allowlist.",
        (true, false) => {
            "The host uses its default tools. The authored tool allowlist is not enforced."
        },
        (false, true) if top_level_tools.is_some() => "The host uses its top-level tools setting.",
        (false, _) if key == "tools" => {
            "The host uses its default tools. The authored tool allowlist is not enforced."
        },
        (false, _) => "The host uses its default tools.",
    };
    let readonly = if fields.get("readonly").and_then(Value::as_bool) == Some(true) {
        if cell.field_map.0.iter().any(|rule| {
            authored_position(rule) == Some(FieldPosition::TopLevel)
                && matches!(
                    rule.canonical,
                    FieldSource::TopLevelFlag {
                        key: "readonly",
                        ..
                    }
                )
        }) {
            " The top-level read-only setting denies known write tools."
        } else if emits_at(cell, FieldPosition::TopLevel, "readonly") {
            " Read-only mode remains active."
        } else {
            " The read-only restriction is not enforced."
        }
    } else if key == "readonly" {
        " The authored read-only restriction is not enforced."
    } else {
        ""
    };
    format!("{tools}{readonly}")
}

/// Claude Code's denylist removes known write tools while leaving unclassified tools available.
/// Each tool list a parameter selection can reach is checked at its authored path.
fn check_claude_readonly(unit: Unit<'_>, artifact: &Artifact, findings: &mut Vec<Diagnostic>) {
    let fields = &artifact.frontmatter.fields;
    if fields.get("readonly").and_then(Value::as_bool) != Some(true) {
        return;
    }
    // An invalid block is a WLC016 error that withholds the host.
    let Ok(view) = overrides::select(
        artifact,
        CLAUDE_CODE.id,
        &unit.info().parameters,
        &ParamValues::new(),
    ) else {
        return;
    };
    let host_lists: Vec<&AuthoredLeaf> = view
        .leaves()
        .iter()
        .filter(|leaf| leaf.key == "tools")
        .collect();
    let direct = host_lists.iter().any(|leaf| leaf.param.is_none());
    let top_level = fields.get("tools").filter(|value| !value.is_null());

    let finding = |detail| {
        Diagnostic::warning(&WLC004, detail)
            .with_artifact(artifact.kind, &artifact.frontmatter.name)
            .with_field(Some(CLAUDE_CODE.id), "readonly")
    };
    // With every condition false, the direct list wins, then the top-level one, then host defaults.
    let mut lists = Vec::new();
    if !direct {
        match top_level {
            Some(tools) => lists.push((FieldPath::top_level("tools"), tools)),
            None => findings.push(finding(
                "`claude-code` applies `readonly` to known write tools only. Without an explicit `tools` list, other default tools may still write.".to_owned(),
            )),
        }
    }
    for leaf in host_lists {
        let path = FieldPath::override_leaf(CLAUDE_CODE.id, leaf.param.as_deref(), &leaf.key);
        lists.push((path, &leaf.value));
    }

    for (path, tools) in lists {
        if let Some(tools) = tools.as_sequence() {
            findings.extend(denylist_gaps(&path, tools).into_iter().map(|detail| {
                finding(detail)
                    .with_host(CLAUDE_CODE.id)
                    .with_project_source(&artifact.source_path, &unit.project.root)
            }));
        }
    }
}

/// What the write-tool denylist does to one explicit list: removed tools, then unclassified ones.
fn denylist_gaps(path: &FieldPath, tools: &[Value]) -> Vec<String> {
    let mut gaps = Vec::new();
    let from = format!(" from `{path}`");
    let (removed, remaining): (Vec<_>, Vec<_>) = tools
        .iter()
        .filter_map(Value::as_str)
        .partition(|tool| CLAUDE_WRITE_TOOLS.items.contains(tool));
    if !removed.is_empty() {
        let launch = if removed.len() == tools.len() {
            " No tools remain. Claude Code may refuse to launch the subagent."
        } else {
            ""
        };
        gaps.push(format!(
            "`claude-code` removes {}{from} because `readonly` is true.{launch}",
            removed.join(", "),
        ));
    }

    let unclassified: Vec<_> = remaining
        .into_iter()
        .filter(|tool| !CLAUDE_NON_WRITING_TOOLS.items.contains(tool))
        .collect();
    if !unclassified.is_empty() {
        gaps.push(format!(
            "`claude-code` leaves these tools{from} available with `readonly`: {}. These tools may still write.",
            unclassified.join(", "),
        ));
    }
    gaps
}

#[cfg(test)]
mod tests {
    use crate::diag::{Diagnostic, FieldPath};
    use crate::lint::drop_guarded_advisories;
    use crate::lint::field_test_support::{findings, project};
    use weaft_hosts::kind::ArtifactKind::{Skill, Subagent};
    use weaft_hosts::rules::{Rule, WLC003, WLC004, WLC018};

    const AGENT_HOSTS: &[&str] = &["claude-code", "cursor", "opencode", "codex"];

    fn subagent_findings(fields: &str, hosts: &[&str]) -> Vec<Diagnostic> {
        findings(&project(Subagent, fields, hosts), false)
    }

    fn assert_finding(finding: &Diagnostic, rule: &Rule, terms: &[&str]) {
        assert_eq!(finding.rule(), rule, "{finding:?}");
        for term in terms {
            assert!(
                finding.message.contains(term),
                "missing {term:?}: {finding:?}"
            );
        }
    }

    #[test]
    fn warns_where_subagent_tools_are_unrepresented() {
        for fields in ["tools: [Read]", "tools: [Read]\nreadonly: false"] {
            let actual = subagent_findings(fields, AGENT_HOSTS);
            assert_eq!(actual.len(), 3, "{fields}: {actual:?}");
            for host in ["cursor", "opencode", "codex"] {
                assert!(
                    actual.iter().any(|finding| {
                        finding.rule() == &WLC003
                            && finding.message.contains("tools")
                            && finding.message.contains(host)
                    }),
                    "missing tools warning for {host}: {actual:?}"
                );
            }
        }
    }

    #[test]
    fn recognizes_model_from_hosts_outside_the_project() {
        let actual = subagent_findings("model: inherit", &["codex"]);
        assert_eq!(actual.len(), 1, "{actual:?}");
        assert_finding(&actual[0], &WLC003, &["model", "codex"]);
    }

    #[test]
    fn distinguishes_absent_tools_from_unrepresented_readonly() {
        let actual = subagent_findings("readonly: true", AGENT_HOSTS);
        assert_eq!(actual.len(), 3, "{actual:?}");
        for host in ["opencode", "codex"] {
            assert!(
                actual.iter().any(|finding| {
                    finding.rule() == &WLC003
                        && finding.message.contains("readonly")
                        && finding.message.contains(host)
                }),
                "missing readonly warning for {host}: {actual:?}"
            );
        }
        assert!(
            actual.iter().any(|finding| {
                finding.rule() == &WLC004
                    && finding.message.contains("readonly")
                    && finding.message.contains("claude-code")
                    && finding.message.contains("default")
                    && finding.message.contains("tools")
            }),
            "missing warning about Claude's default tools: {actual:?}"
        );
    }

    #[test]
    fn warns_about_default_tools_when_project_only_targets_claude_code() {
        for fields in [
            "readonly: true",
            "readonly: true\ntools: null",
            "readonly: true\ntools: # no active entries",
        ] {
            let actual = subagent_findings(fields, &["claude-code"]);
            assert_eq!(actual.len(), 1, "{fields}: {actual:?}");
            assert_finding(&actual[0], &WLC004, &["claude-code", "default", "tools"]);
        }
    }

    #[test]
    fn null_top_level_tools_help_names_default_tools() {
        let actual = subagent_findings(
            "tools: null\ntargets:\n  claude-code:\n    tools: [Read]",
            &["claude-code"],
        );
        // ADR-0031 §3: Claude Code reads `targets.claude-code.tools` before the top-level list.
        assert!(actual.is_empty(), "{actual:?}");
    }

    /// ADR-0032 D6: a guard replaces only its own file's advisory, even when a same-named
    /// subagent elsewhere reports the same top-level leaf with the same short context.
    #[test]
    fn a_guard_replaces_only_the_advisory_from_its_own_source() {
        let mut project = project(Subagent, "readonly: true", &["antigravity"]);
        let mut second = project.artifacts[0].clone();
        second.source_path = project.root.join("second.md");
        project.artifacts.push(second);
        let advisories = findings(&project, false);
        assert_eq!(advisories.len(), 2, "{advisories:?}");
        let guard = |file: &str| {
            Diagnostic::error(
                &WLC018,
                "cannot represent the authored `readonly` restriction",
            )
            .with_artifact(Subagent, "example")
            .with_host("antigravity")
            .guarding(FieldPath::top_level("readonly"))
            .with_project_source(&project.root.join(file), &project.root)
        };
        for (guarded, kept) in [
            (&["example.md"][..], 1),
            (&["second.md"], 1),
            (&["example.md", "second.md"], 0),
        ] {
            let mut all = advisories.clone();
            all.extend(guarded.iter().map(|file| guard(file)));
            drop_guarded_advisories(&mut all);
            let left = all.iter().filter(|d| d.rule() == &WLC003).count();
            assert_eq!(left, kept, "{guarded:?}: {all:?}");
        }
    }

    #[test]
    fn guard_filter_preserves_unmatched_findings_in_order() {
        let root = std::path::Path::new("project");
        let source = root.join("example.md");
        let leaf = FieldPath::override_leaf("antigravity", None, "readonly");
        let advisory = |message| {
            Diagnostic::warning(&WLC003, message)
                .with_artifact(Subagent, "example")
                .with_field(Some("antigravity"), "readonly")
                .with_plugin(Some("checks"))
                .with_source_identity(&source, root)
                .with_leaf(leaf.clone())
        };
        let guard = Diagnostic::error(&WLC018, "guard")
            .with_artifact(Subagent, "example")
            .with_host("antigravity")
            .with_plugin(Some("checks"))
            .with_project_source(&source, root)
            .guarding(leaf.clone());
        let mut relaxed = guard.clone();
        relaxed.severity = crate::diag::Severity::Warning;
        relaxed.message = "relaxed guard".to_owned();
        let messages = |all: &[Diagnostic]| -> Vec<String> {
            all.iter().map(|finding| finding.message.clone()).collect()
        };
        let mut unguarded = vec![advisory("first"), relaxed, advisory("last")];
        let before = messages(&unguarded);
        drop_guarded_advisories(&mut unguarded);
        assert_eq!(messages(&unguarded), before);

        let mut interleaved = vec![
            advisory("other host").with_host("claude-code"),
            advisory("covered before guard"),
            advisory("other plugin").with_plugin(Some("other")),
            advisory("other source").with_source_identity(&root.join("other.md"), root),
            guard,
            advisory("other kind").with_artifact(Skill, "example"),
            advisory("covered after guard"),
            advisory("other artifact").with_artifact(Subagent, "other"),
            advisory("other leaf").with_leaf(FieldPath::override_leaf(
                "antigravity",
                Some("fast"),
                "readonly",
            )),
        ];
        drop_guarded_advisories(&mut interleaved);
        assert_eq!(
            messages(&interleaved),
            [
                "other host",
                "other plugin",
                "other source",
                "guard",
                "other kind",
                "other artifact",
                "other leaf"
            ]
        );
    }

    #[test]
    fn uses_effective_artifact_targets_for_readonly() {
        let actual = subagent_findings(
            "readonly: true\ntargets:\n  supported: [cursor]",
            &["claude-code", "cursor", "opencode"],
        );
        assert!(actual.is_empty(), "{actual:?}");
    }

    fn cursor_keeps_readonly(help: &str) -> bool {
        let help = help.to_ascii_lowercase();
        help.contains("default tools")
            && [
                "keeps read-only",
                "read-only mode stays active",
                "read-only mode remains active",
            ]
            .iter()
            .any(|phrase| help.contains(phrase))
            && ![
                "drops read-only",
                "loses read-only",
                "read-only mode is disabled",
                "read-only mode is inactive",
                "read-only mode is not active",
                "read-only restriction is not enforced",
                "uses the authored tool allowlist",
            ]
            .iter()
            .any(|phrase| help.contains(phrase))
    }

    fn codex_drops_restriction(help: &str, restriction: &str) -> bool {
        let help = help.to_ascii_lowercase();
        let clauses: Vec<_> = help
            .split(['.', ';', '\n'])
            .filter(|clause| clause.contains(restriction))
            .collect();
        clauses.iter().any(|clause| {
            [
                "not enforced",
                "does not enforce",
                "is dropped",
                "drops ",
                "is lost",
            ]
            .iter()
            .any(|phrase| clause.contains(phrase))
        }) && !clauses.iter().any(|clause| {
            [
                "is enforced",
                "is active",
                "still enforced",
                "remains active",
                "keeps ",
                "retains ",
            ]
            .iter()
            .any(|phrase| clause.contains(phrase))
        })
    }

    #[test]
    fn help_checks_allow_rephrasing_and_reject_appended_contradictions() {
        let cursor = "Cursor uses its default tools. Read-only mode remains active.";
        assert!(cursor_keeps_readonly(cursor));
        for contradiction in [
            "Read-only mode is disabled.",
            "Read-only mode is inactive.",
            "Cursor uses the authored tool allowlist.",
        ] {
            assert!(!cursor_keeps_readonly(&format!("{cursor} {contradiction}")));
        }

        let codex = "Codex drops the read-only restriction. The authored tool allowlist is lost.";
        for restriction in ["read-only restriction", "authored tool allowlist"] {
            assert!(codex_drops_restriction(codex, restriction));
            for status in ["enforced", "active"] {
                assert!(!codex_drops_restriction(
                    &format!("{codex} The {restriction} is {status}."),
                    restriction,
                ));
            }
        }
    }

    #[test]
    fn help_describes_the_restrictions_each_host_keeps() {
        let actual = subagent_findings("tools: [Read]\nreadonly: true", &["cursor", "codex"]);
        assert_eq!(actual.len(), 3, "{actual:?}");
        let cursor_tools = actual
            .iter()
            .find(|finding| {
                finding.rule() == &WLC003
                    && finding.message.contains("tools")
                    && finding.message.contains("cursor")
            })
            .expect("cursor tools diagnostic");
        let cursor_help = cursor_tools.help.as_deref().expect("cursor tools help");
        assert!(cursor_keeps_readonly(cursor_help), "{cursor_help}");

        let codex_readonly = actual
            .iter()
            .find(|finding| {
                finding.rule() == &WLC003
                    && finding.message.contains("readonly")
                    && finding.message.contains("codex")
            })
            .expect("codex readonly diagnostic");
        let codex_tools = actual
            .iter()
            .find(|finding| {
                !std::ptr::eq(*finding, codex_readonly)
                    && finding.rule() == &WLC003
                    && finding.message.contains("tools")
                    && finding.message.contains("codex")
            })
            .expect("codex tools diagnostic");
        let tools_help = codex_tools.help.as_deref().expect("codex tools help");
        assert!(
            codex_drops_restriction(tools_help, "authored tool allowlist"),
            "{tools_help}"
        );

        let codex_help = codex_readonly.help.as_deref().expect("codex readonly help");
        for restriction in ["read-only", "authored tool allowlist"] {
            assert!(
                codex_drops_restriction(codex_help, restriction),
                "{codex_help}"
            );
        }
    }

    #[test]
    fn codex_tools_help_explains_the_lost_allowlist_with_tools_only() {
        let actual = subagent_findings("tools: [Read]", &["codex"]);
        assert_eq!(actual.len(), 1, "{actual:?}");
        assert_finding(&actual[0], &WLC003, &["tools", "codex"]);
        let help = actual[0].help.as_deref().expect("codex tools help");
        assert!(
            codex_drops_restriction(help, "authored tool allowlist"),
            "{help}"
        );
    }

    #[test]
    fn cursor_tools_help_without_readonly_names_only_the_default_tools() {
        for fields in ["tools: [Read]", "tools: [Read]\nreadonly: false"] {
            let actual = subagent_findings(fields, &["cursor"]);
            assert_eq!(actual.len(), 1, "{actual:?}");
            assert_finding(&actual[0], &WLC003, &["tools", "cursor"]);
            let help = actual[0].help.as_deref().expect("cursor tools help");
            assert!(help.contains("default tools"), "{help}");
            assert!(!help.contains("read-only"), "{help}");
        }
    }

    #[test]
    fn explicitly_empty_tools_do_not_warn_even_in_claude_readonly_mode() {
        let actual = subagent_findings("tools: []", AGENT_HOSTS);
        assert!(actual.is_empty(), "{actual:?}");
        let actual = subagent_findings("readonly: true\ntools: []", &["claude-code"]);
        assert!(actual.is_empty(), "{actual:?}");
    }

    #[test]
    fn background_warns_only_for_antigravity() {
        assert!(subagent_findings("is_background: true", &[]).is_empty());
        let actual =
            subagent_findings("is_background: true", &weaft_hosts::capability::known_ids());
        assert_eq!(actual.len(), 1, "{actual:?}");
        assert_finding(&actual[0], &WLC003, &["is_background", "antigravity"]);
    }

    #[test]
    fn warns_about_tools_that_can_break_claude_readonly() {
        for tool in [
            "Agent",
            "mcp__github__create_issue",
            "FutureTool",
            "PowerShell",
        ] {
            let actual = subagent_findings(
                &format!("readonly: true\ntools: [Read, {tool}]"),
                &["claude-code"],
            );
            assert_eq!(actual.len(), 1, "{tool}: {actual:?}");
            assert_finding(&actual[0], &WLC004, &["readonly", "claude-code", tool]);
        }
    }

    #[test]
    fn does_not_warn_about_risky_or_write_tools_without_claude_readonly() {
        for fields in [
            "tools: [Read, Write, Bash]",
            "tools: [Read, Write, Bash]\nreadonly: false",
        ] {
            let actual = subagent_findings(fields, &["claude-code"]);
            assert!(actual.is_empty(), "{fields}: {actual:?}");
        }
    }

    #[test]
    fn claude_readonly_with_only_non_writing_tools_is_silent() {
        let actual = subagent_findings("readonly: true\ntools: [Read, Grep]", &["claude-code"]);
        assert!(actual.is_empty(), "{actual:?}");
    }

    #[test]
    fn warns_when_claude_readonly_empties_the_tool_list() {
        let actual = subagent_findings("readonly: true\ntools: [Write]", &["claude-code"]);
        assert_eq!(actual.len(), 1, "{actual:?}");
        assert_finding(&actual[0], &WLC004, &["Write", "may refuse", "launch"]);
    }

    #[test]
    fn warns_only_about_write_removal_when_remaining_tools_are_non_writing() {
        let actual = subagent_findings("readonly: true\ntools: [Read, Write]", &["claude-code"]);
        assert_eq!(actual.len(), 1, "{actual:?}");
        assert_finding(&actual[0], &WLC004, &["readonly", "remov", "Write"]);
        assert!(!actual[0].message.contains("refuse"), "{actual:?}");
    }

    #[test]
    fn warns_separately_about_write_removal_and_remaining_risky_tools() {
        let actual = subagent_findings(
            "readonly: true\ntools: [Read, NotebookEdit, FutureTool, Write, Bash, Edit, Agent]",
            &["claude-code"],
        );
        assert_eq!(actual.len(), 2, "{actual:?}");
        let removal = actual
            .iter()
            .find(|finding| finding.message.contains("remov"))
            .expect("tool-removal finding");
        assert_finding(removal, &WLC004, &["readonly"]);
        let remaining = actual
            .iter()
            .find(|finding| finding.message.contains("Bash"))
            .expect("remaining-risk finding");
        assert_finding(remaining, &WLC004, &["readonly"]);
        for (finding, expected_tools) in [
            (removal, ["NotebookEdit", "Write", "Edit"]),
            (remaining, ["FutureTool", "Bash", "Agent"]),
        ] {
            let named_tools: Vec<_> = finding
                .message
                .split(|ch: char| !ch.is_ascii_alphanumeric() && ch != '_')
                .filter(|word| {
                    matches!(
                        *word,
                        "Read"
                            | "NotebookEdit"
                            | "Write"
                            | "Edit"
                            | "FutureTool"
                            | "Bash"
                            | "Agent"
                    )
                })
                .collect();
            assert_eq!(named_tools, expected_tools, "{finding:?}");
        }
    }

    #[test]
    fn top_level_skill_allowed_tools_warns_on_claude_but_not_agents_md() {
        let fields = "allowed_tools: [Read]";
        let actual = findings(
            &project(Skill, fields, &["claude-code", "agents-md"]),
            false,
        );
        assert_eq!(actual.len(), 1, "{actual:?}");
        assert_finding(&actual[0], &WLC003, &["allowed_tools", "claude-code"]);
    }

    #[test]
    fn checks_only_the_selected_hosts_override() {
        let fields = "targets:\n  opencode:\n    allowed_tools: [Read]";
        for host in ["cursor", "opencode"] {
            let actual = findings(&project(Skill, fields, &[host]), false);
            assert!(actual.is_empty(), "{host}: {actual:?}");
        }
    }

    #[test]
    fn warns_about_a_known_key_in_an_unsupported_host_override() {
        let fields = "targets:\n  cursor:\n    allowed_tools: [Read]";
        let actual = findings(&project(Skill, fields, &["cursor"]), false);
        assert_eq!(actual.len(), 1, "{actual:?}");
        assert_finding(&actual[0], &WLC003, &["targets.cursor.allowed_tools"]);
    }

    #[test]
    fn claude_subagent_top_level_fields_are_unrepresented_in_an_override() {
        let fields = "targets:\n  claude-code:\n    tools: [Bash]\n    readonly: true";
        let actual = subagent_findings(fields, &["claude-code"]);
        // ADR-0031 §3: the tools override is read; only `readonly` stays unrepresented there.
        assert_eq!(actual.len(), 1, "{actual:?}");
        let path = "targets.claude-code.readonly";
        assert!(
            actual
                .iter()
                .any(|finding| { finding.rule() == &WLC003 && finding.message.contains(path) }),
            "missing override-position warning for {path}: {actual:?}"
        );
    }

    #[test]
    fn dropping_a_subagent_does_not_warn_about_its_fields() {
        let actual = subagent_findings("tools: [Read]\nreadonly: true", &["agents-md"]);
        assert!(actual.is_empty(), "{actual:?}");
    }

    #[test]
    fn represented_runs_per_unit() {
        use crate::plugin::test_support::{collection_project, prose};
        let agent = prose(Subagent, "rev", "tools: [Read]\n", "Review.");
        let mut project = collection_project(
            std::path::Path::new("/tmp/represented-units"),
            &[("alpha", vec![agent])],
        );
        project.info.targets.supported = vec!["cursor".into()];
        for plugin in &mut project.collection.as_mut().unwrap().plugins {
            plugin.info.targets.supported = vec!["cursor".into()];
        }
        let found: Vec<Diagnostic> = super::super::field_findings(
            &project,
            &|_| true,
            (&super::super::registered_host, &Default::default()),
            |unit, artifact| {
                super::check_artifact_for_hosts(
                    unit,
                    artifact,
                    (&super::super::registered_host, &Default::default()),
                    |_| true,
                )
            },
        )
        .into_iter()
        .filter(|d| d.rule() == &WLC003)
        .collect();
        assert_eq!(found.len(), 1, "{found:?}");
        assert_eq!(found[0].plugin.as_deref(), Some("alpha"));
    }

    #[test]
    fn tools_not_enforced_plugin_subagent() {
        use crate::plugin::test_support::{collection_project, prose};
        let agent = prose(Subagent, "rev", "tools: [Read]\n", "Review.");
        let mut project = collection_project(
            std::path::Path::new("/tmp/represented-plugin-subagent"),
            &[("alpha", vec![agent])],
        );
        project.info.targets.supported = vec!["codex".into(), "opencode".into()];
        for plugin in &mut project.collection.as_mut().unwrap().plugins {
            plugin.info.targets.supported = vec!["codex".into(), "opencode".into()];
        }
        let found: Vec<Diagnostic> = super::super::field_findings(
            &project,
            &|_| true,
            (&super::super::registered_host, &Default::default()),
            |unit, artifact| {
                super::check_artifact_for_hosts(
                    unit,
                    artifact,
                    (&super::super::registered_host, &Default::default()),
                    |_| true,
                )
            },
        )
        .into_iter()
        .filter(|d| d.rule() == &WLC003)
        .collect();
        assert!(found.iter().all(|d| d.plugin.as_deref() == Some("alpha")));
        for (host, field) in [
            ("codex", "tools"),
            ("opencode", "tools"),
            ("codex", "description"),
        ] {
            assert_eq!(
                found
                    .iter()
                    .filter(|d| d.field_covers(Some(host), field))
                    .count(),
                1,
                "{host} {field}: {found:?}"
            );
        }
        assert_eq!(found.len(), 3, "{found:?}");
    }
}
