//! The path is resolved purely from the cell's `path_template` (`{name}` substituted — no
//! hardcoded `format!`), `merge` is read off the layout, and `contents` is the framed body
//! carried through unchanged. The artifact *name* is passed explicitly.

use super::{EmittedSpec, emit};
use crate::pipeline::resolve::{Resolved, Scope, resolve};
use crate::test_support::artifact;
use std::path::Path;
use weaft_hosts::capability;
use weaft_hosts::kind::ArtifactKind;

#[test]
fn claude_skill_path_comes_from_the_matrix_template() {
    // A claude-code Skill named "demo" must emit to `skills/demo/SKILL.md` with merge=false
    // and the framed body carried through unchanged. The path is produced purely by
    // substituting `{name}` into the cell's `path_template` — no hardcoded `format!`.
    let host = capability::by_id("claude-code").expect("claude-code host must exist");
    let art = artifact(ArtifactKind::Skill, "demo");
    let resolved: Resolved = resolve(&art, host, Scope::Project);

    let spec: EmittedSpec = emit(&resolved, &art.frontmatter.name, "framed".to_string());

    assert_eq!(
        spec.relative_path,
        Path::new("skills/demo/SKILL.md"),
        "claude Skill path must come from the `skills/{{name}}/SKILL.md` template",
    );
    assert!(
        !spec.merge,
        "a claude Skill is its own file (merge=false), not part of a merged document",
    );
    assert_eq!(
        spec.contents, "framed",
        "emit carries the framed body through unchanged (no reframing)",
    );
}

#[test]
fn agents_md_skill_is_a_merged_agents_md_section() {
    // An agents-md Skill folds into the single merged `AGENTS.md`, so its path is `AGENTS.md`
    // and merge=true (multiple artifacts concatenate into that one file downstream).
    let host = capability::by_id("agents-md").expect("agents-md host must exist");
    let art = artifact(ArtifactKind::Skill, "demo");
    let resolved = resolve(&art, host, Scope::Project);

    let spec = emit(&resolved, &art.frontmatter.name, "section body".to_string());

    assert_eq!(
        spec.relative_path,
        Path::new("AGENTS.md"),
        "agents-md Skill must emit to the merged AGENTS.md",
    );
    assert!(
        spec.merge,
        "agents-md Skill sections must merge into one AGENTS.md (merge=true)",
    );
}

#[test]
fn path_template_substitutes_the_artifact_name_not_a_hardcoded_format() {
    // The `{name}` placeholder must be replaced by the *artifact's* name, proving the path is
    // templated from matrix data rather than a backend `format!("skills/{}/SKILL.md", ...)`.
    // Two different names through the same cell must yield two correspondingly different paths.
    let host = capability::by_id("claude-code").expect("claude-code host must exist");

    let alpha = artifact(ArtifactKind::Skill, "alpha-skill");
    let beta = artifact(ArtifactKind::Skill, "beta-skill");
    let r_alpha = resolve(&alpha, host, Scope::Project);
    let r_beta = resolve(&beta, host, Scope::Project);

    let s_alpha = emit(&r_alpha, &alpha.frontmatter.name, "a".to_string());
    let s_beta = emit(&r_beta, &beta.frontmatter.name, "b".to_string());

    assert_eq!(
        s_alpha.relative_path,
        Path::new("skills/alpha-skill/SKILL.md")
    );
    assert_eq!(
        s_beta.relative_path,
        Path::new("skills/beta-skill/SKILL.md")
    );
    assert_ne!(
        s_alpha.relative_path, s_beta.relative_path,
        "distinct artifact names must template to distinct paths (no hardcoded constant path)",
    );
    // And no stray `{name}` placeholder may survive substitution.
    assert!(
        !s_alpha.relative_path.to_string_lossy().contains("{name}"),
        "the `{{name}}` placeholder must be fully substituted",
    );
}

#[test]
fn subagent_path_comes_from_the_matrix_template() {
    // A second native, non-merged kind to prove the templating is general: a claude-code
    // Subagent named "code-reviewer" emits to `agents/code-reviewer.md`, merge=false.
    let host = capability::by_id("claude-code").expect("claude-code host must exist");
    let art = artifact(ArtifactKind::Subagent, "code-reviewer");
    let resolved = resolve(&art, host, Scope::Project);

    let spec = emit(&resolved, &art.frontmatter.name, "body".to_string());

    assert_eq!(
        spec.relative_path,
        Path::new("agents/code-reviewer.md"),
        "claude Subagent path must come from the `agents/{{name}}.md` template",
    );
    assert!(
        !spec.merge,
        "a claude Subagent is its own file (merge=false)"
    );
}

#[test]
fn output_path_prefixes_package_root() {
    let pkg = Scope::Package {
        plugin: Some("alpha"),
    };

    let claude = capability::by_id("claude-code").unwrap();
    let skill = artifact(ArtifactKind::Skill, "x");
    let r_skill = resolve(&skill, claude, pkg);
    assert_eq!(
        super::output_path(&r_skill, "x"),
        Path::new("plugins/alpha/skills/x/SKILL.md")
    );
    let spec_skill = emit(&r_skill, "x", "body".to_string());
    assert_eq!(
        spec_skill.relative_path,
        Path::new("plugins/alpha/skills/x/SKILL.md")
    );
    assert_eq!(spec_skill.plugin.as_deref(), Some("alpha"));

    let codex = capability::by_id("codex").unwrap();
    let agent = artifact(ArtifactKind::Subagent, "x");
    let r_agent = resolve(&agent, codex, pkg);
    assert_eq!(
        super::output_path(&r_agent, "x"),
        Path::new("plugins/alpha/roles/x.md")
    );
    let spec_agent = emit(&r_agent, "x", "body".to_string());
    assert_eq!(
        spec_agent.relative_path,
        Path::new("plugins/alpha/roles/x.md")
    );
    assert_eq!(spec_agent.plugin.as_deref(), Some("alpha"));
}
