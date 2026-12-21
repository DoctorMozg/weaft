//! Required-field lint: the project and every *prose* artifact must carry non-empty identifying
//! metadata. Hard errors.
//!
//! The lint iterates the generic `project.artifacts` and is **kind-aware**: prose kinds
//! (instructions / skills / subagents / commands / hooks) require a non-empty `name` and
//! `description`, while manifest-only config singletons (settings / mcp_server / plugin / ignore)
//! are exempt — their payload is the document, so an empty description is legitimate (permissive
//! per-kind validity, C-OPEN-QUESTIONS).

use crate::diag::Diagnostic;
use crate::ir::{Artifact, Project, Unit};
use std::collections::HashMap;
use weaft_hosts::kind::ArtifactKind;
use weaft_hosts::rules;

pub fn check(project: &Project) -> Vec<Diagnostic> {
    check_with_overrides(project, &[])
}

/// [`check`] where conditional duplicates are selected with `--param` overrides.
pub(super) fn check_with_overrides(
    project: &Project,
    overrides: &[(String, String)],
) -> Vec<Diagnostic> {
    let mut out = Vec::new();

    if project.info.name.trim().is_empty() {
        out.push(Diagnostic::error(
            &rules::WLS001,
            "project `name` is empty in weaft.yaml",
        ));
    }
    if project.info.version.trim().is_empty() {
        out.push(Diagnostic::error(
            &rules::WLS001,
            "project `version` is empty in weaft.yaml",
        ));
    }

    out.extend(super::per_unit(project, |unit| check_unit(unit, overrides)));
    out
}

/// Prose and duplicate checks for one unit: a name may repeat across plugins, not within one.
fn check_unit(unit: Unit<'_>, overrides: &[(String, String)]) -> Vec<Diagnostic> {
    let mut out = Vec::new();

    for artifact in unit.artifacts() {
        if is_prose(artifact.kind) {
            check_prose(artifact, &mut out);
            check_name_format(artifact, &mut out);
        }
    }
    for (first, artifact) in duplicates(unit, &super::unit_hosts(unit), overrides) {
        let first_path = first.source_path.display();
        out.push(
            Diagnostic::error(
                &rules::WLX001,
                format!(
                    "{} `{}` is declared more than once",
                    artifact.kind.serde_name(),
                    artifact.frontmatter.name,
                ),
            )
            .with_artifact(artifact.kind, &artifact.frontmatter.name)
            .with_help(format!("first declaration at {first_path}")),
        );
    }

    out
}

/// Two conditional declarations conflict only if a selected host can see both.
pub fn duplicates<'a>(
    unit: Unit<'a>,
    hosts: &[&weaft_hosts::capability::HostCapabilities],
    overrides: &[(String, String)],
) -> Vec<(&'a Artifact, &'a Artifact)> {
    let mut seen: HashMap<_, Vec<&Artifact>> = HashMap::new();
    let mut conflicts = Vec::new();
    let params = std::cell::OnceCell::new();
    for artifact in unit.artifacts() {
        let key = (artifact.kind, &artifact.frontmatter.name);
        let previous = seen.entry(key).or_default();
        if let Some(&first) = previous.iter().find(|first| {
            if first.frontmatter.when.is_none() && artifact.frontmatter.when.is_none() {
                return true;
            }
            let values = params.get_or_init(|| {
                crate::params::resolve_for_selection(&unit.info().parameters, overrides)
            });
            // Invalid conditions have their own diagnostics.
            hosts.iter().any(|host| {
                unit.info().targets.supports(host.id)
                    && [*first, artifact].iter().all(|item| {
                        matches!(
                            crate::compile::lint_artifact_enabled_for(item, host, values),
                            Ok(Some(true))
                        )
                    })
            })
        }) {
            conflicts.push((first, artifact));
        }
        previous.push(artifact);
    }
    conflicts
}

/// Does this kind carry author-facing prose metadata that hosts route on? The four Markdown kinds
/// do; hooks.json and the manifest-only singletons (their payload *is* the document) do not.
fn is_prose(kind: ArtifactKind) -> bool {
    matches!(
        kind,
        ArtifactKind::Instruction
            | ArtifactKind::Skill
            | ArtifactKind::Subagent
            | ArtifactKind::Command
    )
}

/// Artifact names must match `[a-z0-9][a-z0-9._-]*`: lowercase alphanumeric start, then any
/// combination of lowercase alphanumeric, `.`, `_`, `-`. No path separators or whitespace.
/// The pattern mirrors file-system–safe slug conventions used by every host.
fn is_valid_name(name: &str) -> bool {
    let mut chars = name.chars();
    let Some(first) = chars.next() else {
        return false;
    };
    (first.is_ascii_lowercase() || first.is_ascii_digit())
        && chars
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, '.' | '_' | '-'))
}

/// Flag a prose artifact whose `name` violates the slug convention.
fn check_name_format(artifact: &Artifact, out: &mut Vec<Diagnostic>) {
    let name = &artifact.frontmatter.name;
    if !name.trim().is_empty() && !is_valid_name(name) {
        out.push(
            Diagnostic::error(
                &rules::WLS002,
                format!(
                    "{} name `{name}` is not a valid slug",
                    artifact.kind.serde_name(),
                ),
            )
            .with_location(artifact.source_path.display().to_string())
            .with_help(
                "names must match [a-z0-9][a-z0-9._-]* (lowercase, no spaces or path separators)",
            ),
        );
    }
}

/// Require a non-empty `name`/`description` on one prose artifact. The diagnostic names the kind
/// (`skill`/`subagent`/…) so the existing skill/subagent messages are preserved verbatim.
pub fn check_prose(artifact: &Artifact, out: &mut Vec<Diagnostic>) {
    let kind = artifact.kind.serde_name();
    if artifact.frontmatter.name.trim().is_empty() {
        out.push(
            Diagnostic::error(&rules::WLS001, format!("{kind} `name` is empty"))
                .with_location(artifact.source_path.display().to_string()),
        );
    }
    if artifact.frontmatter.description.trim().is_empty() {
        out.push(
            Diagnostic::error(&rules::WLS001, format!("{kind} `description` is empty"))
                .with_artifact(artifact.kind, &artifact.frontmatter.name)
                .with_help("a description is required so hosts can route to the artifact"),
        );
    }
}

/// Kind-aware required-field lint: `check` requires non-empty `name`/`description` on **prose**
/// kinds (skills/subagents/…) and skips config singletons (C-OPEN-QUESTIONS). A `Settings`
/// singleton legitimately has an empty description, so it must NOT be flagged, while an
/// empty-description skill is still a hard error. Both are asserted on the SAME project.
#[cfg(test)]
mod kind_aware_required_tests {
    use super::{check, rules};
    use crate::ir::{Artifact, ArtifactMeta, Meta, Project, ProjectInfo, Targets};
    use std::collections::BTreeMap;
    use std::path::PathBuf;
    use weaft_hosts::kind::ArtifactKind;

    /// A file-backed prose artifact of `kind` with the supplied name/description (either may be
    /// empty to exercise the required-field rule).
    fn prose(kind: ArtifactKind, name: &str, description: &str) -> Artifact {
        Artifact {
            kind,
            frontmatter: ArtifactMeta {
                name: name.into(),
                description: description.into(),
                targets: Targets::default(),
                when: None,
                kind_override: None,
                fields: BTreeMap::new(),
            },
            body: "body".into(),
            source_path: PathBuf::from(format!("{}/{name}.md", kind.as_str())),
        }
    }

    fn project(artifacts: Vec<Artifact>) -> Project {
        Project {
            info: ProjectInfo {
                name: "p".into(),
                version: "0.1.0".into(),
                description: String::new(),
                meta: Meta::default(),
                targets: Targets::default(),
                parameters: BTreeMap::new(),
                model_profiles: BTreeMap::new(),
                template_imports: Vec::new(),
                shared_resources: Vec::new(),
                settings: None,
                mcp_servers: BTreeMap::new(),
                ignore: Vec::new(),
                plugin: None,
                lint: None,
                plugins_dir: None,
                marketplace: None,
            },
            artifacts,
            root: PathBuf::from("/weaft-nonexistent-root"),
            collection: None,
            warnings: Vec::new(),
        }
    }

    /// Required-field errors that concern the named artifact.
    fn required_errors_for<'a>(diags: &'a [crate::diag::Diagnostic], name: &str) -> Vec<&'a str> {
        diags
            .iter()
            .filter(|d| d.rule() == &rules::WLS001 && d.is_error())
            .filter(|d| {
                d.artifact.as_ref().is_some_and(|a| a.name == name)
                    || d.location
                        .as_deref()
                        .is_some_and(|path| path.contains(name))
                    || d.message.contains(name)
            })
            .map(|d| d.message.as_str())
            .collect()
    }

    #[test]
    fn empty_skill_description_is_flagged_but_a_settings_singleton_is_exempt() {
        // Kind-aware required-field lint on one mixed project:
        //   - the Skill with an empty description IS a hard error (regression-preserving);
        //   - the Settings singleton with an empty description is NOT flagged (permissive config).
        let settings =
            Artifact::from_singleton(ArtifactKind::Settings, "settings", yaml_serde::Value::Null);
        let p = project(vec![prose(ArtifactKind::Skill, "greet", ""), settings]);
        let diags = check(&p);

        assert!(
            !required_errors_for(&diags, "greet").is_empty(),
            "an empty skill description must be a hard required-field error; got: {diags:?}",
        );
        assert!(
            required_errors_for(&diags, "settings").is_empty(),
            "a config singleton with an empty description must be exempt from the required-field \
             lint (permissive per-kind validity); got: {diags:?}",
        );
    }

    #[test]
    fn a_settings_singleton_alone_produces_no_required_field_error() {
        // Isolation: a project whose only non-skill artifact is a Settings singleton (empty name
        // is the from_singleton-supplied name; empty description) must yield zero required-field
        // errors — the singleton is config, not prose. A naive check that requires fields on every
        // artifact would flag the singleton's empty description and fail this.
        let settings =
            Artifact::from_singleton(ArtifactKind::Settings, "settings", yaml_serde::Value::Null);
        let p = project(vec![settings]);
        let diags = check(&p);

        assert!(
            diags.iter().all(|d| d.rule() != &rules::WLS001),
            "a lone config singleton must not trip the required-field lint; got: {diags:?}",
        );
    }
}

#[cfg(test)]
mod duplicate_name_tests {
    use super::{check, rules};
    use crate::ir::{Artifact, ArtifactMeta, Meta, Project, ProjectInfo, Targets};
    use std::collections::BTreeMap;
    use std::path::PathBuf;
    use weaft_hosts::kind::ArtifactKind;

    fn named(kind: ArtifactKind, name: &str) -> Artifact {
        Artifact {
            kind,
            frontmatter: ArtifactMeta {
                name: name.into(),
                description: "d".into(),
                targets: Targets::default(),
                when: None,
                kind_override: None,
                fields: BTreeMap::new(),
            },
            body: "body".into(),
            source_path: PathBuf::from(format!("{}/{name}.md", kind.as_str())),
        }
    }

    fn project(artifacts: Vec<Artifact>) -> Project {
        Project {
            info: ProjectInfo {
                name: "p".into(),
                version: "0.1.0".into(),
                description: String::new(),
                meta: Meta::default(),
                targets: Targets::default(),
                parameters: BTreeMap::new(),
                model_profiles: BTreeMap::new(),
                template_imports: Vec::new(),
                shared_resources: Vec::new(),
                settings: None,
                mcp_servers: BTreeMap::new(),
                ignore: Vec::new(),
                plugin: None,
                lint: None,
                plugins_dir: None,
                marketplace: None,
            },
            artifacts,
            root: PathBuf::from("/weaft-nonexistent-root"),
            collection: None,
            warnings: Vec::new(),
        }
    }

    #[test]
    fn two_skills_with_same_name_is_an_error() {
        let p = project(vec![
            named(ArtifactKind::Skill, "greet"),
            named(ArtifactKind::Skill, "greet"),
        ]);
        let diags = check(&p);

        assert!(
            diags
                .iter()
                .any(|d| d.rule() == &rules::WLX001 && d.message.contains("greet")),
            "two skills with the same name must produce a WLX001 error; got: {diags:?}",
        );
    }

    #[test]
    fn same_name_different_kinds_is_not_a_duplicate() {
        // A skill and a subagent may share a name — they occupy different kind namespaces.
        let p = project(vec![
            named(ArtifactKind::Skill, "greet"),
            named(ArtifactKind::Subagent, "greet"),
        ]);
        let diags = check(&p);

        assert!(
            diags.iter().all(|d| d.rule() != &rules::WLX001),
            "a skill and a subagent sharing a name must not be flagged as duplicate; got: {diags:?}",
        );
    }

    #[test]
    fn unique_names_produce_no_duplicate_error() {
        let p = project(vec![
            named(ArtifactKind::Skill, "greet"),
            named(ArtifactKind::Skill, "farewell"),
        ]);
        let diags = check(&p);

        assert!(
            diags.iter().all(|d| d.rule() != &rules::WLX001),
            "skills with distinct names must not produce a WLX001 error; got: {diags:?}",
        );
    }
}

#[cfg(test)]
mod name_format_tests {
    use super::{check, is_valid_name, rules};
    use crate::ir::{Artifact, ArtifactMeta, Meta, Project, ProjectInfo, Targets};
    use std::collections::BTreeMap;
    use std::path::PathBuf;
    use weaft_hosts::kind::ArtifactKind;

    fn skill_named(name: &str) -> Artifact {
        Artifact {
            kind: ArtifactKind::Skill,
            frontmatter: ArtifactMeta {
                name: name.into(),
                description: "d".into(),
                targets: Targets::default(),
                when: None,
                kind_override: None,
                fields: BTreeMap::new(),
            },
            body: "body".into(),
            source_path: PathBuf::from(format!("skills/{name}.md")),
        }
    }

    fn project(artifacts: Vec<Artifact>) -> Project {
        Project {
            info: ProjectInfo {
                name: "p".into(),
                version: "0.1.0".into(),
                description: String::new(),
                meta: Meta::default(),
                targets: Targets::default(),
                parameters: BTreeMap::new(),
                model_profiles: BTreeMap::new(),
                template_imports: Vec::new(),
                shared_resources: Vec::new(),
                settings: None,
                mcp_servers: BTreeMap::new(),
                ignore: Vec::new(),
                plugin: None,
                lint: None,
                plugins_dir: None,
                marketplace: None,
            },
            artifacts,
            root: PathBuf::from("/weaft-nonexistent-root"),
            collection: None,
            warnings: Vec::new(),
        }
    }

    #[test]
    fn valid_slug_names_pass() {
        for name in [
            "a",
            "z9",
            "my-skill",
            "safe_deleter",
            "foo.bar",
            "code-review-v2",
        ] {
            assert!(is_valid_name(name), "`{name}` should be a valid slug");
        }
    }

    #[test]
    fn invalid_slug_names_fail() {
        for name in [
            "My-Skill", // uppercase
            "my skill", // space
            "../evil",  // path traversal
            "-start",   // starts with dash
            ".start",   // starts with dot
            "",         // empty
            "UPPER",    // uppercase
            "a/b",      // slash
        ] {
            assert!(!is_valid_name(name), "`{name}` should fail slug validation");
        }
    }

    #[test]
    fn skill_with_uppercase_name_produces_invalid_name_error() {
        let p = project(vec![skill_named("MySkill")]);
        let diags = check(&p);

        assert!(
            diags
                .iter()
                .any(|d| d.rule() == &rules::WLS002 && d.message.contains("MySkill")),
            "a skill with an uppercase name must produce WLS002 error; got: {diags:?}",
        );
    }

    #[test]
    fn skill_with_valid_name_produces_no_name_format_error() {
        let p = project(vec![skill_named("my-skill")]);
        let diags = check(&p);

        assert!(
            diags.iter().all(|d| d.rule() != &rules::WLS002),
            "a skill with a valid slug must not produce WLS002 error; got: {diags:?}",
        );
    }

    #[test]
    fn lint_same_name_in_two_plugins_is_not_duplicate() {
        use crate::plugin::test_support::{collection_project, prose};
        let skill = || prose(ArtifactKind::Skill, "dup", "", "Body.");
        let project = collection_project(
            std::path::Path::new("/tmp/req-two"),
            &[("alpha", vec![skill()]), ("beta", vec![skill()])],
        );
        assert!(check(&project).iter().all(|d| d.rule() != &rules::WLX001));
    }

    #[test]
    fn lint_same_name_twice_in_one_plugin_is_duplicate_tagged() {
        use crate::plugin::test_support::{collection_project, prose};
        let skill = || prose(ArtifactKind::Skill, "dup", "", "Body.");
        let project = collection_project(
            std::path::Path::new("/tmp/req-one"),
            &[("alpha", vec![skill(), skill()]), ("beta", vec![])],
        );
        let dups: Vec<_> = check(&project)
            .into_iter()
            .filter(|d| d.rule() == &rules::WLX001)
            .collect();
        assert_eq!(dups.len(), 1);
        assert_eq!(dups[0].plugin.as_deref(), Some("alpha"));
    }
}
