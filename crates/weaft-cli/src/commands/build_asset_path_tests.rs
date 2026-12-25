//! Asset placement follows the matrix skill layout, not a hardcoded `skills/<name>/`.
//!
//! `copy_assets` itself does filesystem I/O, but the bug it had was purely in *where* it computed
//! the destination — so these tests pin the extracted [`super::skill_asset_dir`] path computation
//! directly. Before the fix every host's assets went to `skills/<name>/`; codex's `SKILL.md` lives
//! at `.agents/skills/<name>/SKILL.md`, so its assets were landing in the wrong directory.

use super::super::pipeline::skill_asset_dir;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use weaft_core::ir::{Artifact, ArtifactMeta, Targets};
use weaft_core::pipeline::resolve::{Scope, resolve};
use weaft_hosts::capability;
use weaft_hosts::kind::ArtifactKind;

fn skill(name: &str) -> Artifact {
    Artifact {
        kind: ArtifactKind::Skill,
        frontmatter: ArtifactMeta {
            name: name.to_string(),
            description: "d".to_string(),
            targets: Targets::default(),
            when: None,
            kind_override: None,
            fields: BTreeMap::new(),
        },
        body: String::new(),
        source_path: PathBuf::from(format!("skills/{name}.md")),
    }
}

#[test]
fn claude_assets_land_in_the_skill_md_parent_dir() {
    let host = capability::by_id("claude-code").expect("claude-code host");
    let resolved = resolve(&skill("safe-deleter"), host, Scope::Project);
    assert_eq!(
        skill_asset_dir(&resolved, "safe-deleter"),
        Path::new("skills/safe-deleter"),
        "claude assets must sit beside SKILL.md in `skills/<name>/`",
    );
}

#[test]
fn codex_assets_follow_the_agents_skills_layout_not_a_hardcoded_skills_dir() {
    // Codex's SKILL.md is at `.agents/skills/<name>/SKILL.md`, so its
    // assets must follow into `.agents/skills/<name>/` — not the pre-fix hardcoded
    // `skills/<name>/` that applied claude's layout to every host.
    let host = capability::by_id("codex").expect("codex host");
    let resolved = resolve(&skill("safe-deleter"), host, Scope::Project);
    assert_eq!(
        skill_asset_dir(&resolved, "safe-deleter"),
        Path::new(".agents/skills/safe-deleter"),
        "codex assets must follow the `.agents/skills/<name>/` matrix layout",
    );
}
