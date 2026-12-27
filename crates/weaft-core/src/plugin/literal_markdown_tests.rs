use crate::companions::{
    discover,
    fixtures::{candidate, emitted, owner},
};
use crate::diag::WeftError;
use crate::params::ParamValues;
use crate::pipeline::guards::{GuardCheckInput, check_guards};
use crate::pipeline::overrides::{select, select_claude_activation_candidates};
use crate::pipeline::resolve::{Scope, resolve};
use crate::render::{RenderCtx, render, render_companion, render_plugin_markdown};
use crate::test_support::Tree;
use std::path::Path;
use weaft_hosts::capability::{CLAUDE_CODE, CODEX, CURSOR};
use weaft_hosts::rules::WLC019;

const MANIFEST: &str = "plugins/alpha/plugin.yaml";
const SKILL: &str = "plugins/alpha/skills/translate/SKILL.md";
const GUIDE: &str = "plugins/alpha/skills/translate/guide.md";
const BODY: &str = "\r\n{{ undefined }}\r\n{% endraw %}\r\n";
const COMPANION: &str = "\u{feff}---\r\nwhen: [native, yaml]\r\n---\r\n{% endraw %}";

#[test]
fn literal_artifact_body_retains_normal_guard_classification() {
    let tree = Tree::collection("literal-artifact", "");
    tree.file(MANIFEST, "literal_markdown: [skills/translate/SKILL.md]\n");
    tree.file(SKILL, &format!(
        "---\r\nname: translate\r\ndescription: Translate.\r\ndisable_model_invocation: true\r\n---\r\n{BODY}"
    ));
    tree.file(
        "plugins/alpha/skills/other.md",
        "---\nname: other\ndescription: Other.\n---\n{{ host.id }}\n",
    );
    let project = tree.load().unwrap();
    let unit = project.units()[1];
    let skill = owner(unit);
    let params = ParamValues::new();
    let ctx = RenderCtx::for_unit(unit, &CURSOR, &params);
    assert_eq!(render(skill, &ctx).unwrap(), BODY.replace("\r\n", "\n"));
    let other = unit
        .skills()
        .find(|a| a.frontmatter.name == "other")
        .unwrap();
    assert_eq!(render(other, &ctx).unwrap(), "cursor\n");
    let declared = &unit.info().parameters;
    let findings = check_guards(&GuardCheckInput {
        resolved: &resolve(skill, &CURSOR, Scope::for_unit(unit)),
        host: &CURSOR,
        artifact: skill,
        view: &select(skill, CURSOR.id, declared, &params).unwrap(),
        claude_activation: &select_claude_activation_candidates(
            skill,
            declared,
            &params,
            &Default::default(),
        ),
        root: &project.root,
    });
    assert!(findings.iter().any(|finding| finding.rule() == &WLC019));
}

#[test]
fn literal_companions_keep_bytes_and_do_not_affect_include_discovery() {
    let tree = Tree::collection("literal-companions", "");
    tree.file(
        MANIFEST,
        concat!(
            "literal_markdown:\n",
            "  - skills/translate/SKILL.md\n",
            "  - skills/translate/guide.md\n",
            "  - references/root.md\n",
        ),
    );
    tree.file(
        SKILL,
        concat!(
            "---\nname: translate\ndescription: Translate.\n---\n",
            "{% include 'guide.md' %}\n",
        ),
    );
    let guide = format!("{COMPANION}\r\n{{% include 'other.md' %}}");
    tree.file(GUIDE, &guide);
    tree.file("plugins/alpha/skills/translate/other.md", "{{ host.id }}\n");
    tree.file("plugins/alpha/references/root.md", COMPANION);
    let project = tree.load().unwrap();
    let unit = project.units()[1];
    let skill = owner(unit);
    let params = ParamValues::new();
    let ctx = RenderCtx::for_unit(unit, &CODEX, &params);
    let discovery = discover(skill, unit).unwrap();
    let root_files = &unit.plugin.unwrap().root_files;
    let root_file = root_files
        .files
        .select(CODEX.id)
        .find_map(|(path, file)| {
            (path == Path::new("references/root.md"))
                .then_some(file)
                .flatten()
        })
        .unwrap();
    assert_eq!(
        emitted(render_plugin_markdown(root_file, &ctx).unwrap()).0,
        COMPANION.as_bytes()
    );
    for (path, expected) in [
        ("guide.md", guide.as_bytes()),
        ("other.md", b"codex\n".as_slice()),
    ] {
        let (bytes, findings) =
            emitted(render_companion(skill, candidate(&discovery, path), &ctx).unwrap());
        assert_eq!(bytes, expected);
        assert!(findings.is_empty());
    }
}

#[test]
fn read_companion_copies_literal_text_on_hosts_without_companion_files() {
    let tree = Tree::collection("literal-copied-companion", "");
    tree.file(MANIFEST, "literal_markdown: [skills/translate/guide.md]\n");
    tree.file(
        SKILL,
        "---\nname: translate\ndescription: Translate.\n---\n{{ read_companion('guide.md') }}",
    );
    tree.file(GUIDE, COMPANION);
    let project = tree.load().unwrap();
    let unit = project.units()[1];
    let params = ParamValues::new();
    let skill = owner(unit);
    for (host, expected) in [
        (&CURSOR, COMPANION),
        (&CLAUDE_CODE, "Read `guide.md` in this skill's directory."),
    ] {
        let ctx = RenderCtx::for_unit(unit, host, &params);
        assert_eq!(render(skill, &ctx).unwrap(), expected);
    }
}

#[test]
fn literal_primary_still_requires_valid_frontmatter() {
    let tree = Tree::collection("literal-invalid-primary", "");
    tree.file(MANIFEST, "literal_markdown: [skills/translate/SKILL.md]\n");
    tree.file(
        SKILL,
        "---\nname: translate\ndescription: [malformed\n---\n{% endraw %}",
    );
    assert!(matches!(tree.load(), Err(WeftError::Frontmatter { .. })));
}

#[test]
fn literal_paths_must_be_exact_unique_discovered_files() {
    let tree = Tree::collection("literal-invalid-paths", "");
    tree.prose(SKILL).file(GUIDE, "plain");
    tree.file("plugins/alpha/unknown.md", "plain");
    tree.prose("plugins/alpha/skills/translate.md");
    tree.dir("plugins/alpha/skills/translate/directory.md");
    for (list, reason) in [
        ("['/guide.md']", "exact plugin-relative"),
        ("['skills//translate/guide.md']", "exact plugin-relative"),
        (
            "['skills/translate/../translate/guide.md']",
            "exact plugin-relative",
        ),
        (
            "[skills/translate/guide.md, skills/translate/guide.md]",
            "conflicts",
        ),
        (
            "[skills/translate/guide.md, skills/translate/Guide.md]",
            "conflicts",
        ),
        ("[skills/translate/missing.md]", "cannot inspect"),
        ("[skills/translate/directory.md]", "expected a regular file"),
        ("[unknown.md]", "not a discovered Markdown"),
        ("[skills/translate.md]", "not a discovered Markdown"),
    ] {
        tree.file(MANIFEST, &format!("literal_markdown: {list}\n"));
        let Err(WeftError::PluginConfig { message, .. }) = tree.load() else {
            panic!("{list} should fail literal path validation");
        };
        assert!(message.contains(reason), "{message}");
    }
}

#[cfg(unix)]
#[test]
fn literal_paths_reject_symlinks_at_any_component() {
    let tree = Tree::collection("literal-linked-paths", "");
    tree.prose(SKILL).file(GUIDE, "plain");
    let plugin = tree.root().join("plugins/alpha");
    std::os::unix::fs::symlink("guide.md", plugin.join("skills/translate/link.md")).unwrap();
    std::os::unix::fs::symlink("translate", plugin.join("skills/alias")).unwrap();
    for path in ["skills/translate/link.md", "skills/alias/guide.md"] {
        tree.file(MANIFEST, &format!("literal_markdown: [{path}]\n"));
        let Err(WeftError::PluginConfig { message, .. }) = tree.load() else {
            panic!("{path} should fail literal path validation");
        };
        assert!(message.contains("symlink"), "{message}");
    }
}
