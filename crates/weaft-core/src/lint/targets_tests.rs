use super::*;

mod disposition_drop {
    //! A declared artifact gets one drop warning per selected host that cannot represent it; an
    //! undeclared one gets none.

    use super::*;
    use crate::ir::{Artifact, Meta, Project, ProjectInfo, Targets};
    use crate::lint::test_support::artifact;
    use std::collections::BTreeMap;
    use std::path::PathBuf;
    use weaft_hosts::capability;
    use weaft_hosts::kind::ArtifactKind;

    fn targets(supported: &[&str]) -> Targets {
        Targets {
            supported: supported.iter().map(|s| (*s).to_string()).collect(),
            overrides: BTreeMap::new(),
        }
    }

    fn skill(name: &str, supported: &[&str]) -> Artifact {
        artifact(
            ArtifactKind::Skill,
            name,
            "body",
            targets(supported),
            PathBuf::from(format!("skills/{name}.md")),
        )
    }

    fn agent(name: &str, supported: &[&str]) -> Artifact {
        artifact(
            ArtifactKind::Subagent,
            name,
            "body",
            targets(supported),
            PathBuf::from(format!("agents/{name}.md")),
        )
    }

    /// A project from raw kind-tagged artifacts (so a singleton can be included alongside file
    /// artifacts). `root` is a synthetic path with no `assets/` dir, so the legacy asset branch
    /// stays silent and each test isolates the disposition drop rule.
    fn project(artifacts: Vec<Artifact>, supported: &[&str]) -> Project {
        Project {
            info: ProjectInfo {
                name: "p".into(),
                version: "0".into(),
                description: String::new(),
                meta: Meta::default(),
                targets: targets(supported),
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

    /// Drop warnings: warnings that name a host id the project targets, i.e. the
    /// disposition-driven `(present artifact, host) -> Drop` diagnostics (independent of the exact
    /// diagnostic code). The legacy asset branch is silent here (no `assets/` dir), so
    /// the only warnings a populated project produces are drops.
    fn drop_warnings(diags: &[Diagnostic]) -> Vec<&Diagnostic> {
        diags
            .iter()
            .filter(|d| !d.is_error())
            .filter(|d| {
                capability::known_ids()
                    .iter()
                    .any(|id| d.message.contains(id))
            })
            .collect()
    }

    #[test]
    fn agents_md_subagent_drop_uses_the_generic_disposition_rule() {
        // The generic drop warning must name both the artifact and `agents-md`.
        let p = project(vec![agent("code-reviewer", &["agents-md"])], &["agents-md"]);
        let diags = check(&p);

        let drops = drop_warnings(&diags);
        assert_eq!(
            drops.len(),
            1,
            "exactly one drop warning for the agents-md subagent; got: {diags:?}",
        );
        let drop = drops[0];
        assert!(
            drop.message.contains("code-reviewer"),
            "the drop warning must name the artifact `code-reviewer`; got: {:?}",
            drop.message,
        );
        assert!(
            drop.message.contains("agents-md"),
            "the drop warning must name the host `agents-md`; got: {:?}",
            drop.message,
        );

        assert_eq!(drop.rule(), &rules::WLC001);
    }

    #[test]
    fn declared_settings_singleton_targeting_cursor_drops_with_a_warning() {
        // A *declared* config singleton (Settings) whose cell on the target host is Drop (cursor
        // has no Settings cell) must produce exactly one drop warning.
        let settings =
            Artifact::from_singleton(ArtifactKind::Settings, "settings", yaml_serde::Value::Null);
        let p = project(vec![skill("greet", &["cursor"]), settings], &["cursor"]);
        let diags = check(&p);

        let drops = drop_warnings(&diags);
        assert_eq!(
            drops.len(),
            1,
            "a declared Settings singleton targeting cursor must drop with exactly one warning; \
             got: {diags:?}",
        );
        assert!(
            drops[0].message.contains("settings") && drops[0].message.contains("cursor"),
            "the singleton drop warning must name both `settings` and `cursor`; got: {:?}",
            drops[0].message,
        );
        // The natively-supported Skill on cursor must NOT drop — only the singleton does.
        assert!(
            !drops[0].message.contains("greet"),
            "a natively-supported skill must not produce a drop warning; got: {:?}",
            drops[0].message,
        );
    }

    #[test]
    fn undeclared_config_kinds_produce_no_drop_warning_flood() {
        // Scope guard: a project that declares NO plugin/hook/ignore/command/mcp singletons
        // must produce no drop warnings for those kinds, even on claude-code where every one of
        // those cells is Drop. Only *present* artifacts can drop. The project here is a single
        // natively-supported skill, so there must be zero drop warnings at all.
        let p = project(vec![skill("greet", &["claude-code"])], &["claude-code"]);
        let diags = check(&p);

        assert!(
            drop_warnings(&diags).is_empty(),
            "undeclared config kinds must not flood the lint with drop warnings; got: {diags:?}",
        );
        // And specifically none of the always-Drop claude-code config kinds may be named.
        for kind in ["plugin", "hook", "ignore", "command", "mcp_server"] {
            assert!(
                !diags.iter().any(|d| d.message.contains(kind)),
                "no warning may mention the undeclared `{kind}` kind; got: {diags:?}",
            );
        }
    }

    #[test]
    fn one_declared_drop_does_not_drag_in_undeclared_kinds() {
        // Combined scope assertion (flood guard): with a present Settings singleton
        // and a present skill on agents-md, exactly the singleton + the (agents-md) subagent-style
        // drops fire — and crucially NOT the undeclared plugin/hook/ignore kinds. Here only the
        // skill (Native on agents-md) and the settings singleton (Drop on agents-md) are present,
        // so there must be exactly one drop warning (settings), and zero for undeclared kinds.
        let settings =
            Artifact::from_singleton(ArtifactKind::Settings, "settings", yaml_serde::Value::Null);
        let p = project(
            vec![skill("greet", &["agents-md"]), settings],
            &["agents-md"],
        );
        let diags = check(&p);

        let drops = drop_warnings(&diags);
        assert_eq!(
            drops.len(),
            1,
            "only the present Settings singleton drops on agents-md (the skill is Native); \
             undeclared kinds must not appear, got: {diags:?}",
        );
        assert!(
            drops[0].message.contains("settings"),
            "the single drop must be the declared settings singleton; got: {:?}",
            drops[0].message,
        );
        for kind in ["plugin", "hook", "ignore", "command"] {
            assert!(
                !diags.iter().any(|d| d.message.contains(kind)),
                "undeclared `{kind}` must not be dragged into the drop set; got: {diags:?}",
            );
        }
    }

    #[test]
    fn unknown_target_help_is_registry_derived() {
        // C-REGISTRY: the `UnknownTarget` help on the unknown-id error must be derived from
        // `capability::known_ids()`, not a hardcoded literal. Pinning that every known id appears
        // in the help makes a drift between the matrix and the help string fail.
        let p = project(
            vec![skill("greet", &["not-a-real-host"])],
            &["not-a-real-host"],
        );
        let diags = check(&p);

        let unknown = diags
            .iter()
            .find(|d| d.rule() == &rules::WLF002)
            .expect("an unknown target id must raise the UnknownTarget error");
        let help = unknown
            .help
            .as_deref()
            .expect("the unknown-target error must carry a help string");
        for id in capability::known_ids() {
            assert!(
                help.contains(id),
                "the unknown-target help must list every registry id (derived from known_ids()); \
                 `{id}` is missing from: {help:?}",
            );
        }
    }
}

mod empty_intersection {
    use super::*;
    use crate::ir::{Artifact, Meta, Project, ProjectInfo, Targets};
    use crate::lint::test_support::artifact;
    use std::collections::BTreeMap;
    use std::path::PathBuf;
    use weaft_hosts::kind::ArtifactKind;

    fn targets_list(supported: &[&str]) -> Targets {
        Targets {
            supported: supported.iter().map(ToString::to_string).collect(),
            overrides: BTreeMap::new(),
        }
    }

    fn skill_artifact(name: &str, supported: &[&str]) -> Artifact {
        artifact(
            ArtifactKind::Skill,
            name,
            "body",
            targets_list(supported),
            PathBuf::from(format!("skills/{name}.md")),
        )
    }

    fn project_for(artifacts: Vec<Artifact>, project_supported: &[&str]) -> Project {
        Project {
            info: ProjectInfo {
                name: "p".into(),
                version: "0".into(),
                description: String::new(),
                meta: Meta::default(),
                targets: targets_list(project_supported),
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
    fn disjoint_artifact_and_project_targets_warns() {
        // Artifact targets `cursor` but the project only targets `claude-code` — the artifact
        // will never be compiled. This must produce a WLC002 warning.
        let p = project_for(vec![skill_artifact("greet", &["cursor"])], &["claude-code"]);
        let diags = check(&p);

        let warns: Vec<_> = diags
            .iter()
            .filter(|d| d.rule() == &rules::WLC002)
            .collect();
        assert_eq!(
            warns.len(),
            1,
            "one empty-intersection warning for the disjoint artifact; got: {diags:?}",
        );
        assert!(
            warns[0].message.contains("greet"),
            "the warning must name the artifact; got: {:?}",
            warns[0].message,
        );
    }

    #[test]
    fn overlapping_targets_produce_no_warning() {
        let p = project_for(
            vec![skill_artifact("greet", &["claude-code"])],
            &["claude-code"],
        );
        let diags = check(&p);

        assert!(
            diags.iter().all(|d| d.rule() != &rules::WLC002),
            "an artifact that overlaps the project hosts must not warn; got: {diags:?}",
        );
    }

    #[test]
    fn artifact_with_empty_supported_list_does_not_warn() {
        // An empty `supported` list means "all project hosts" — never an empty intersection.
        let p = project_for(vec![skill_artifact("greet", &[])], &["claude-code"]);
        let diags = check(&p);

        assert!(
            diags.iter().all(|d| d.rule() != &rules::WLC002),
            "an artifact with an empty `supported` list must not warn; got: {diags:?}",
        );
    }
}

mod placement_warning {
    use super::*;
    use crate::test_support::Tree;
    use weaft_hosts::capability;
    use weaft_hosts::rules;

    #[test]
    fn lint_inline_assets_forced_on() {
        let with_assets = Tree::collection("inline-assets-yes", "");
        with_assets
            .prose("plugins/alpha/skills/s/SKILL.md")
            .file("plugins/alpha/assets/n.txt", "note\n");
        let project = with_assets.load().unwrap();
        let unit = project.units()[1];
        let skill = &unit.artifacts()[0];

        let diags = placement_warnings(unit, skill, &capability::OPENCODE);
        assert_eq!(diags.len(), 1, "{diags:?}");
        assert_eq!(diags[0].rule(), &rules::WLP014);
        assert_eq!(diags[0].plugin.as_deref(), Some("alpha"));
        assert!(diags[0].message.contains("skill `s`"), "{diags:?}");
        assert!(diags[0].message.contains("opencode"), "{diags:?}");

        let without_assets = Tree::collection("inline-assets-no", "");
        without_assets.prose("plugins/alpha/skills/s/SKILL.md");
        let project = without_assets.load().unwrap();
        let unit = project.units()[1];
        let skill = &unit.artifacts()[0];

        let diags = placement_warnings(unit, skill, &capability::OPENCODE);
        assert!(diags.is_empty(), "{diags:?}");
    }
}
