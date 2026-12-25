use super::discover;
use super::fixtures::{candidate, emitted, error_chain, owner, paths, tree};
use crate::params::ParamValues;
use crate::parse::load_project;
use crate::render::{RenderCtx, render_companion};
use std::path::Path;
use std::process::Command;
use weaft_hosts::capability::{CLAUDE_CODE, CODEX};
use weaft_hosts::kind::ArtifactKind;

#[test]
fn discovery_preserves_relative_paths_for_default_manifest() {
    const CHILD: &str = "WEAFT_TEST_DEFAULT_MANIFEST_CHILD";
    if std::env::var_os(CHILD).is_some() {
        for manifest in ["weaft.yaml", "./weaft.yaml", "."] {
            let project = load_project(Path::new(manifest)).unwrap();
            let unit = project.units()[0];
            let discovery =
                discover(owner(unit), unit).unwrap_or_else(|error| panic!("{manifest}: {error:?}"));
            assert!(discovery.findings.is_empty(), "{manifest}");
            assert_eq!(paths(&discovery), ["references/guide.md"], "{manifest}");
            let file = candidate(&discovery, "references/guide.md");
            assert_eq!(
                file.source_path,
                Path::new("skills/translate/references/guide.md")
            );
            assert_eq!(
                file.owner_source_path,
                Path::new("skills/translate/SKILL.md")
            );
        }
        return;
    }

    let tree = tree("companion-default-manifest", "Directory skill.");
    tree.file("skills/translate/references/guide.md", "Guide.");
    let output = Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            concat!(
                module_path!(),
                "::discovery_preserves_relative_paths_for_default_manifest"
            )
            .split_once("::")
            .unwrap()
            .1,
        ])
        .env(CHILD, "1")
        .current_dir(tree.root())
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
}

#[test]
fn discovery_uses_actual_directory_skill_classification() {
    let tree = tree("companion-classification", "directory");
    tree.file("skills/translate/references/ok.md", "eligible")
        .prose("skills/translate.md")
        .prose("skills/flat.md")
        .file("skills/flat/references/stray.md", "flat has no source tree")
        .file(
            "skills/reclassified/SKILL.md",
            "---\nkind: subagent\nname: reclassified\ndescription: Agent.\n---\nAgent",
        )
        .file("skills/reclassified/sibling.md", "{{ inert")
        .file(
            "instructions/SKILL.md",
            "---\nkind: skill\nname: pseudo\ndescription: Flat.\n---\nFlat",
        )
        .file("instructions/subdir/sibling.md", "{{ inert");
    let project = tree.load().unwrap();
    let unit = project.units()[0];
    let actual: Vec<_> = unit
        .artifacts()
        .iter()
        .map(|artifact| {
            let inventory = discover(artifact, unit).unwrap();
            (
                artifact.frontmatter.name.as_str(),
                artifact.kind,
                paths(&inventory).len(),
            )
        })
        .collect();
    for row in [
        ("translate", ArtifactKind::Skill, 1),
        ("flat", ArtifactKind::Skill, 0),
        ("reclassified", ArtifactKind::Subagent, 0),
        ("pseudo", ArtifactKind::Skill, 0),
    ] {
        assert!(actual.contains(&row), "{actual:?}");
    }
    assert_eq!(actual.len(), 4);
    assert_eq!(
        owner(unit).source_path,
        tree.root().join("skills/translate/SKILL.md")
    );
}

#[test]
fn discovery_sorts_visible_candidates_and_preserves_raw_bytes_and_provenance() {
    let tree = tree("companion-sorted-raw", "directory");
    let raw = "---\r\nwhen: false\r\n---\r\n{{ host.id }}\r\n";
    tree.file("skills/translate/scripts/run.sh", "${#arr[@]}\n")
        .file("skills/translate/references/z.md.j2", raw)
        .file("skills/translate/references/y.MD", raw)
        .file("skills/translate/references/a.md", "{{ host.id }}\n")
        .file("skills/translate/.hidden.md", "hidden")
        .file("skills/translate/.private/hidden.md", "hidden")
        .dir("skills/translate/data");
    let blob = [0, 255, b'\r', b'\n', b'{'];
    std::fs::write(tree.root().join("skills/translate/data/blob.bin"), blob).unwrap();

    let project = tree.load().unwrap();
    let unit = project.units()[0];
    let owner = owner(unit);
    let discovery = discover(owner, unit).unwrap();
    assert_eq!(
        paths(&discovery),
        [
            "data/blob.bin",
            "references/a.md",
            "references/y.MD",
            "references/z.md.j2",
            "scripts/run.sh",
        ],
    );
    assert!(discovery.findings.is_empty());
    let params = ParamValues::new();
    for host in [&CODEX, &CLAUDE_CODE] {
        let context = RenderCtx::for_unit(unit, host, &params);
        for (path, bytes) in [
            ("data/blob.bin", blob.as_slice()),
            ("references/y.MD", raw.as_bytes()),
            ("references/z.md.j2", raw.as_bytes()),
            ("scripts/run.sh", b"${#arr[@]}\n"),
        ] {
            let file = candidate(&discovery, path);
            assert!(!file.is_markdown(), "{path} was classified as Markdown");
            assert_eq!(file.read_bytes().unwrap(), bytes);
            assert_eq!(file.source_path, Path::new("skills/translate").join(path));
            assert_eq!(
                file.owner_source_path,
                Path::new("skills/translate/SKILL.md")
            );
            let (output, findings) = emitted(render_companion(owner, file, &context).unwrap());
            assert_eq!(output, bytes, "{path}");
            assert!(findings.is_empty());
        }
    }
    let markdown = candidate(&discovery, "references/a.md");
    assert!(markdown.is_markdown());
    assert_eq!(markdown.read_bytes().unwrap(), b"{{ host.id }}\n");
}

#[test]
fn discovery_rejects_nested_skill_md() {
    let tree = tree("companion-nested-skill", "root");
    tree.file("skills/translate/extra/SKILL.md", "nested");
    let project = tree.load().unwrap();
    let unit = project.units()[0];
    let Err(error) = discover(owner(unit), unit) else {
        panic!("nested SKILL.md registered as a companion");
    };
    let message = error_chain(&error);
    assert!(
        message.contains("extra") && message.contains("SKILL.md"),
        "{message}"
    );
}

#[test]
fn discovery_traverses_a_contained_directory_named_skill_md() {
    let tree = tree("companion-skill-named-directory", "root");
    let path = "examples/SKILL.md/sample.js";
    let body = "const host = '{{ host.id }}';\r\n";
    tree.file(&format!("skills/translate/{path}"), body);

    let project = tree.load().unwrap();
    let unit = project.units()[0];
    let owner = owner(unit);
    let discovery = discover(owner, unit).unwrap();
    assert_eq!(paths(&discovery), [path]);
    let file = candidate(&discovery, path);
    assert_eq!(file.source_path, Path::new("skills/translate").join(path));
    let params = ParamValues::new();
    let context = RenderCtx::for_unit(unit, &CODEX, &params);
    let (bytes, findings) = emitted(render_companion(owner, file, &context).unwrap());
    assert_eq!(bytes, body.as_bytes());
    assert!(findings.is_empty());
}

#[test]
#[cfg(unix)]
fn discovery_dereferences_in_root_aliases_and_skips_hidden_targets() {
    use std::os::unix::fs::symlink;

    let tree = tree("companion-symlink-aliases", "root");
    tree.file("shared/data/value.bin", "shared")
        .file(".internal/private.txt", "private");
    let skill = tree.root().join("skills/translate");
    symlink("../../shared/data/value.bin", skill.join("a.bin")).unwrap();
    symlink("../../shared/data", skill.join("b")).unwrap();
    symlink("../../.internal/private.txt", skill.join("hidden-file.txt")).unwrap();
    symlink("../../.internal", skill.join("hidden-dir")).unwrap();

    let project = tree.load().unwrap();
    let unit = project.units()[0];
    let discovery = discover(owner(unit), unit).unwrap();
    assert_eq!(paths(&discovery), ["a.bin", "b/value.bin"]);
    for file in discovery
        .variants
        .select(CODEX.id)
        .filter_map(|(_, file)| file)
    {
        assert!(!file.is_markdown());
        assert_eq!(file.read_bytes().unwrap(), b"shared");
        assert_eq!(
            file.source_path,
            Path::new("skills/translate").join(&file.relative_path)
        );
    }
}

#[test]
#[cfg(unix)]
fn hidden_directory_alias_does_not_claim_a_variant_marker() {
    use std::os::unix::fs::symlink;

    let tree = tree("companion-hidden-marker-alias", "root");
    tree.file(".internal/private.txt", "private");
    symlink(
        "../../.internal",
        tree.root().join("skills/translate/tools##codex"),
    )
    .unwrap();

    let project = tree.load().unwrap();
    let unit = project.units()[0];
    let variants = discover(owner(unit), unit).unwrap().variants;
    assert!(variants.errors.is_empty(), "{:?}", variants.errors);
    assert!(variants.select(CODEX.id).next().is_none());
}

#[test]
#[cfg(unix)]
fn discovery_rejects_root_escapes_and_symlink_cycles() {
    use crate::test_support::Tree;
    use std::os::unix::fs::symlink;

    let outside = Tree::new("companion-outside-root", "");
    for (tag, name, target) in [
        ("companion-outside-alias", "escape", outside.root()),
        ("companion-cycle", "loop", Path::new(".")),
    ] {
        let tree = tree(tag, "root");
        symlink(target, tree.root().join("skills/translate").join(name)).unwrap();
        let project = tree.load().unwrap();
        let unit = project.units()[0];
        let Err(error) = discover(owner(unit), unit) else {
            panic!("{name} was traversed");
        };
        let message = error_chain(&error);
        assert!(message.contains(name), "{message}");
    }
}
