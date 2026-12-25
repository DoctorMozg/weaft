use crate::discovery::{FileKind, tests::FIXTURES};
use crate::run::{Options, build_context, execute};
use crate::test_tree::Tree;
use std::collections::BTreeSet;
use std::fs;
use std::io::ErrorKind;
use std::path::PathBuf;

const BODY: &str = "Fixture contents\n";

fn options(paths: &[&str]) -> Options {
    Options {
        paths: paths.iter().map(PathBuf::from).collect(),
        root: None,
        profiles: Vec::new(),
        allow_empty: false,
        strict: false,
    }
}

#[test]
fn inventory_is_sorted_and_excludes_non_host_subtrees_from_any_cwd() {
    let tree = Tree::new();
    tree.git_dir(".");
    tree.file(".gitignore", ".claude/\n");
    for (path, kind, _, _) in FIXTURES.iter().rev() {
        let contents = if *kind == FileKind::ClaudeSubagent {
            concat!(
                "---\nname: review\ndescription: Inventory fixture\n---\n",
                "Fixture contents\n"
            )
        } else {
            BODY
        };
        tree.file(path, contents);
        for excluded in [".git", "node_modules", "target", "vendor", ".venv", "dist"] {
            tree.file(&format!("{excluded}/{path}"), BODY);
        }
    }
    tree.file("notes/random.md", BODY);
    let expected: Vec<_> = FIXTURES
        .iter()
        .map(|(path, kind, _, _)| ((*path).to_owned(), *kind))
        .collect();

    for cwd in [tree.path().to_path_buf(), tree.path().join("some/dir")] {
        let result = execute(&options(&[]), &cwd).unwrap();
        assert_eq!(result.files_checked, expected);
        let [root, nested] = result.findings.as_slice() else {
            panic!("expected exactly two OpenCode instruction shadowing findings");
        };
        for (finding, path) in [(root, "CLAUDE.md"), (nested, "pkg/CLAUDE.md")] {
            assert_eq!(finding.rule(), &crate::hosts::rules::WLX004);
            assert_eq!(finding.severity, crate::finding::Severity::Warning);
            assert_eq!(finding.host, Some("opencode"));
            assert_eq!(finding.path, path);
        }
        assert!(result.skipped.is_empty());
    }
}

#[test]
fn root_detection_uses_git_files_and_stops_at_nested_git_markers() {
    let tree = Tree::new();
    tree.git_file(".");
    tree.file("AGENTS.md", BODY);
    tree.dir("pkg/src");
    tree.git_dir("pkg/nested-dir");
    tree.file("pkg/nested-dir/CLAUDE.md", BODY);
    tree.dir("pkg/nested-dir/child");
    tree.git_file("pkg/nested-file");
    tree.file("pkg/nested-file/AGENTS.override.md", BODY);
    tree.dir("pkg/nested-file/child");

    let outer = execute(&options(&[]), &tree.path().join("pkg/src")).unwrap();
    assert_eq!(
        outer.files_checked,
        [("AGENTS.md".to_owned(), FileKind::AgentsMd)]
    );

    let inner = execute(&options(&[]), &tree.path().join("pkg/nested-dir/child")).unwrap();
    assert_eq!(
        inner.files_checked,
        [("CLAUDE.md".to_owned(), FileKind::ClaudeMemory)]
    );

    let inner = execute(&options(&[]), &tree.path().join("pkg/nested-file/child")).unwrap();
    assert_eq!(
        inner.files_checked,
        [("AGENTS.override.md".to_owned(), FileKind::AgentsOverride)]
    );
}

#[test]
fn cwd_parent_components_are_resolved_before_selecting_a_git_root() {
    let tree = Tree::new();
    tree.git_dir(".");
    tree.file("AGENTS.md", BODY);
    tree.git_dir("outer/nested");
    tree.file("outer/nested/CLAUDE.md", BODY);

    let ctx = build_context(&options(&[]), &tree.path().join("outer/nested/..")).unwrap();
    assert_eq!(ctx.root, tree.path());
    let [file] = ctx.files.as_slice() else {
        panic!("expected exactly one file");
    };
    assert_eq!(file.rel, "AGENTS.md");
}

#[test]
fn explicit_prompt_ignores_host_directories_above_its_checkout() {
    let tree = Tree::new();
    let checkout = ".claude/agents/checkout";
    tree.git_dir(checkout);
    tree.file(&format!("{checkout}/prompts/x.md"), BODY);

    let ctx = build_context(&options(&["prompts/x.md"]), &tree.path().join(checkout)).unwrap();
    let [file] = ctx.files.as_slice() else {
        panic!("expected exactly one file");
    };
    assert_eq!(file.kind, FileKind::Prompt);
    assert!(ctx.hosts.is_empty());
}

#[test]
fn explicit_nested_checkout_classifies_against_its_own_root() {
    let tree = Tree::new();
    tree.git_dir(".");
    let checkout = ".claude/agents/checkout";
    tree.git_file(checkout);
    tree.file(&format!("{checkout}/CLAUDE.md"), BODY);
    tree.file(&format!("{checkout}/prompts/x.md"), BODY);

    let ctx = build_context(&options(&[checkout]), tree.path()).unwrap();
    let [memory] = ctx.files.as_slice() else {
        panic!("expected only the checkout's memory file");
    };
    assert_eq!(memory.rel, format!("{checkout}/CLAUDE.md"));
    assert_eq!(memory.kind, FileKind::ClaudeMemory);
    assert!(
        memory
            .entry
            .unwrap()
            .readers
            .iter()
            .any(|reader| reader.host == "opencode")
    );

    let ctx = build_context(
        &options(&[&format!("{checkout}/prompts/x.md"), checkout]),
        tree.path(),
    )
    .unwrap();
    assert_eq!(ctx.files.len(), 2);
    assert_eq!(ctx.files[1].kind, FileKind::Prompt);
}

#[test]
fn overlapping_inputs_use_the_invocation_root_for_its_files() {
    let tree = Tree::new();
    tree.git_dir(".");
    let selected = ".claude/agents/sub";
    let file = ".claude/agents/sub/a.md";
    tree.file(file, BODY);

    for inputs in [[".", file], [file, "."]] {
        let mut opts = options(&inputs);
        opts.root = Some(selected.into());
        let ctx = build_context(&opts, tree.path()).unwrap();
        assert!(ctx.hosts.is_empty());
        assert_eq!(ctx.files.len(), 1);
        assert_eq!(ctx.files[0].kind, FileKind::Prompt);
        assert_eq!(ctx.files[0].rel, "a.md");
    }
}

#[test]
fn ancestor_walk_resets_host_exemptions_inside_the_invocation_root() {
    let tree = Tree::new();
    tree.git_dir(".");
    tree.file(".claude/agents/sub/AGENTS.md", BODY);
    tree.file(".claude/agents/sub/dist/AGENTS.md", BODY);

    for inputs in [&[][..], &[".claude/agents/sub"][..], &["."][..]] {
        let mut opts = options(inputs);
        opts.root = Some(".claude/agents/sub".into());
        let outcome = execute(&opts, tree.path()).unwrap();
        assert_eq!(
            outcome.files_checked,
            [("AGENTS.md".to_owned(), FileKind::AgentsMd)]
        );
    }
}

#[test]
fn overlapping_markerless_inputs_use_the_installed_layout() {
    let tree = Tree::new();
    tree.git_dir("caller");
    tree.file("external/.claude/agents/pkg/.cursor/agents/a.md", BODY);
    let directory = "../external/.claude/agents";
    let file = "../external/.claude/agents/pkg/.cursor/agents/a.md";

    for inputs in [[directory, file], [file, directory]] {
        let ctx = build_context(&options(&inputs), &tree.path().join("caller")).unwrap();
        assert_eq!(ctx.hosts, BTreeSet::from(["cursor"]));
        assert_eq!(ctx.files.len(), 1);
        assert_eq!(ctx.files[0].kind, FileKind::CursorAgent);
    }
}

#[test]
fn markerless_inputs_preserve_matching_layouts_above_unmatched_host_directories() {
    let tree = Tree::new();
    tree.git_dir("caller");
    let fixtures = [
        (".claude/agents/team/.claude/a.md", FileKind::ClaudeSubagent),
        (
            ".claude/agents/team/.cursor/rules/b.md",
            FileKind::ClaudeSubagent,
        ),
        (
            ".claude/agents/team/.opencode/agent/.cursor/rules/c.md",
            FileKind::ClaudeSubagent,
        ),
        (".claude/skills/.cursor/SKILL.md", FileKind::ClaudeSkill),
        (".cursor/rules/sub/.claude/a.mdc", FileKind::CursorRule),
    ];
    let cwd = tree.path().join("caller");
    let expected: Vec<_> = fixtures
        .into_iter()
        .map(|(path, kind)| {
            tree.file(&format!("external/{path}"), BODY);
            (format!("../external/{path}"), kind)
        })
        .collect();
    let walked = execute(&options(&["../external"]), &cwd).unwrap();
    assert_eq!(walked.files_checked, expected);

    let inputs: Vec<_> = expected.iter().map(|(path, _)| path.as_str()).collect();
    let explicit = execute(&options(&inputs), &cwd).unwrap();
    assert_eq!(explicit.files_checked, expected);
}

#[test]
fn overlapping_markerless_inputs_do_not_change_claude_memory_readers() {
    let tree = Tree::new();
    tree.git_dir("caller");
    tree.file("external/pkg/CLAUDE.md", BODY);
    tree.file("external/.opencode/agent/a.md", BODY);
    let directory = "../external";
    let file = "../external/pkg/CLAUDE.md";

    for inputs in [[directory, file], [file, directory]] {
        let ctx = build_context(&options(&inputs), &tree.path().join("caller")).unwrap();
        assert!(ctx.hosts.contains("opencode"));
        let memory = ctx
            .files
            .iter()
            .find(|candidate| candidate.rel == file)
            .unwrap();
        assert_eq!(memory.kind, FileKind::ClaudeMemory);
        assert!(ctx.host_reads("opencode", memory));
    }
}

#[test]
fn root_defaults_to_cwd_when_no_git_marker_exists() {
    let bases = [
        std::env::temp_dir(),
        #[cfg(unix)]
        PathBuf::from("/tmp"),
    ];
    let tree = bases
        .iter()
        .find_map(|base| {
            let base = base.canonicalize().ok()?;
            let markerless = base.ancestors().all(|ancestor| {
                fs::symlink_metadata(ancestor.join(".git"))
                    .is_err_and(|error| error.kind() == ErrorKind::NotFound)
            });
            if markerless {
                Tree::new_in(&base).ok()
            } else {
                None
            }
        })
        .unwrap_or_else(|| panic!("no writable fixture base without a .git ancestor: {bases:?}"));
    tree.file("CLAUDE.md", BODY);
    tree.file("pkg/AGENTS.md", BODY);
    let result = execute(&options(&[]), &tree.path().join("pkg")).unwrap();
    assert_eq!(
        result.files_checked,
        [("AGENTS.md".to_owned(), FileKind::AgentsMd)]
    );
}

#[test]
fn explicit_files_are_checked_by_suffix_or_as_prompts() {
    let tree = Tree::new();
    tree.git_dir(".");
    tree.file("AGENTS.md", BODY);
    tree.file("some/dir/.cursor/rules/a.mdc", BODY);
    tree.file("prompts/x.md", BODY);

    let result = execute(
        &options(&["some/dir/.cursor/rules/a.mdc", "prompts/x.md"]),
        tree.path(),
    )
    .unwrap();
    assert_eq!(
        result.files_checked,
        [
            ("prompts/x.md".to_owned(), FileKind::Prompt),
            (
                "some/dir/.cursor/rules/a.mdc".to_owned(),
                FileKind::CursorRule
            ),
        ]
    );

    let result = execute(
        &options(&["./.cursor/rules/a.mdc", ".cursor"]),
        &tree.path().join("some/dir"),
    )
    .unwrap();
    assert_eq!(
        result.files_checked,
        [(
            "some/dir/.cursor/rules/a.mdc".to_owned(),
            FileKind::CursorRule
        )]
    );
}

#[test]
fn root_override_controls_inventory_but_relative_inputs_use_cwd() {
    let tree = Tree::new();
    tree.git_dir(".");
    tree.file("AGENTS.md", BODY);
    tree.file("some/dir/.cursor/rules/a.mdc", BODY);
    for paths in [&[][..], &["some/dir/.cursor/rules/a.mdc"][..]] {
        let mut opts = options(paths);
        opts.root = Some("some/dir".into());
        let result = execute(&opts, tree.path()).unwrap();
        assert_eq!(
            result.files_checked,
            [(".cursor/rules/a.mdc".to_owned(), FileKind::CursorRule)]
        );
    }
}

#[test]
fn explicit_directories_respect_walk_exclusions_but_explicit_files_bypass_them() {
    let tree = Tree::new();
    tree.git_dir(".");
    tree.file("dist/pkg/AGENTS.md", BODY);
    tree.file(".claude/rules/dist/vendor/a.md", BODY);

    let result = execute(&options(&["dist/pkg", ".claude/rules/dist"]), tree.path()).unwrap();
    assert_eq!(
        result.files_checked,
        [(
            ".claude/rules/dist/vendor/a.md".to_owned(),
            FileKind::ClaudeRule
        )]
    );

    let result = execute(&options(&["dist/pkg/AGENTS.md"]), tree.path()).unwrap();
    assert_eq!(
        result.files_checked,
        [("dist/pkg/AGENTS.md".to_owned(), FileKind::AgentsMd)]
    );
}

#[cfg(unix)]
#[test]
fn explicit_file_links_keep_the_installed_name() {
    let tree = Tree::new();
    tree.git_dir(".");
    tree.file("prompts/x.md", BODY);
    tree.symlink("AGENTS.md", "prompts/x.md");

    let result = execute(&options(&["AGENTS.md"]), tree.path()).unwrap();
    assert_eq!(
        result.files_checked,
        [("AGENTS.md".to_owned(), FileKind::AgentsMd)]
    );
}

#[cfg(unix)]
#[test]
fn implicit_walk_follows_regular_file_links_but_not_directory_or_dangling_links() {
    let outside = Tree::new();
    outside.git_dir(".");
    outside.file("assets/CLAUDE.md", BODY);

    let tree = Tree::new();
    tree.git_dir(".");
    tree.file("prompts/x.md", BODY);
    tree.symlink("AGENTS.md", "prompts/x.md");
    tree.symlink("CLAUDE.local.md", "missing.md");
    tree.symlink("linked", outside.path().join("assets"));

    let result = execute(&options(&[]), tree.path()).unwrap();
    assert_eq!(
        result.files_checked,
        [("AGENTS.md".to_owned(), FileKind::AgentsMd)]
    );
}

#[cfg(unix)]
#[test]
fn parent_component_follows_the_directory_links_target() {
    let tree = Tree::new();
    tree.git_dir(".");
    tree.file("AGENTS.md", "Wrong file\n");
    tree.file("elsewhere/AGENTS.md", "Linked file\n");
    tree.dir("elsewhere/child");
    tree.symlink("link", "elsewhere/child");

    let ctx = build_context(&options(&["link/../AGENTS.md"]), tree.path()).unwrap();
    let [file] = ctx.files.as_slice() else {
        panic!("expected exactly one file");
    };
    assert_eq!(file.rel, "elsewhere/AGENTS.md");
    assert_eq!(file.contents, "Linked file\n");
}

#[test]
fn real_discovery_selects_primaries_and_enables_selected_readers() {
    let tree = Tree::new();
    tree.git_dir(".");
    tree.file("AGENTS.md", BODY);
    tree.file(".agents/skills/x/SKILL.md", BODY);
    let opts = options(&[]);

    let ctx = build_context(&opts, tree.path()).unwrap();
    assert_eq!(ctx.hosts, BTreeSet::from(["agents-md"]));
    let agents = ctx
        .files
        .iter()
        .find(|file| file.rel == "AGENTS.md")
        .unwrap();
    assert!(ctx.host_reads("agents-md", agents));
    assert!(!ctx.host_reads("codex", agents));

    tree.file(".claude/skills/x/SKILL.md", BODY);
    let ctx = build_context(&opts, tree.path()).unwrap();
    assert_eq!(ctx.hosts, BTreeSet::from(["agents-md", "claude-code"]));

    tree.file("AGENTS.override.md", BODY);
    let ctx = build_context(&opts, tree.path()).unwrap();
    assert_eq!(
        ctx.hosts,
        BTreeSet::from(["agents-md", "claude-code", "codex"])
    );
    let agents = ctx
        .files
        .iter()
        .find(|file| file.rel == "AGENTS.md")
        .unwrap();
    assert!(ctx.host_reads("codex", agents));
    let claude_skill = ctx
        .files
        .iter()
        .find(|file| file.rel == ".claude/skills/x/SKILL.md")
        .unwrap();
    assert!(!ctx.host_reads("codex", claude_skill));

    tree.file("prompts/x.md", BODY);
    let ctx = build_context(&options(&["prompts/x.md"]), tree.path()).unwrap();
    assert!(ctx.hosts.is_empty());

    let ctx = build_context(
        &options(&["prompts/x.md", "AGENTS.override.md"]),
        tree.path(),
    )
    .unwrap();
    assert_eq!(ctx.hosts, BTreeSet::from(["codex"]));
    let prompt = ctx
        .files
        .iter()
        .find(|file| file.kind == FileKind::Prompt)
        .unwrap();
    assert!(!ctx.host_reads("codex", prompt));
}
