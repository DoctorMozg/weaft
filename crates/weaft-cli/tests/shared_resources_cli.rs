//! Shared package resources through the public build, preview, lint, tokens and bundle commands.

#[expect(dead_code, reason = "this suite uses only part of the fixture support")]
mod shared_resources_support;
#[expect(dead_code, reason = "this suite uses only the scratch fixture")]
mod zip_support;

use shared_resources_support::{Member, Project, rule_lines, stderr, zip_members};
use std::collections::BTreeMap;
use std::process::Output;
use zip_support::files::{Inventory, Scratch, inventory, materialize};

const MALFORMED: &str = "malformed-variant-name";
const SKIPPED: &str = "plugin-files-skipped";
const ADAPTED: &str = r#"{"hooks":{"SessionStart":[{"matcher":"startup","hooks":[
    {"type":"command","command":"\"${CLAUDE_PLUGIN_ROOT}\"/scripts/start.sh","targets":{"codex":{"adapt":true}}}
]}]}}"#;

fn tail(plugins: &str) -> String {
    format!("shared_resources:\n  - from: resources/common\n    plugins: [{plugins}]\n")
}

/// A collection of anchored plugins where `recipients` receive `resources/common`.
fn collection(hosts: &str, plugins: &[&str], recipients: &str) -> Project {
    let project = Project::new(hosts, &tail(recipients));
    for plugin in plugins {
        project.plugin(plugin, true, "");
    }
    project
}

fn expect(project: &Project, sub: &str, args: &[&str], code: i32) -> String {
    let out = project.run(sub, args);
    let log = stderr(&out);
    assert_eq!(out.status.code(), Some(code), "{sub} {args:?}: {log}");
    log
}

fn files(project: &Project, rel: &str) -> BTreeMap<String, Vec<u8>> {
    inventory(&project.path().join(rel))
        .into_iter()
        .filter_map(|(path, bytes)| bytes.map(|bytes| (path, bytes)))
        .collect()
}

fn text(project: &Project, rel: &str) -> String {
    String::from_utf8(std::fs::read(project.path().join(rel)).unwrap()).unwrap()
}

#[test]
fn includes_resolve_from_the_shared_root_only() {
    let project = collection("claude-code", &["alpha"], "alpha");
    project.write("resources/common/part.md", "Part.\n");
    project.write("resources/common/who.md", "{% include \"part.md\" %}\n");
    expect(
        &project,
        "build",
        &["--target", "claude-code", "--out", "out"],
        0,
    );
    assert!(
        text(&project, "out/claude-code/plugins/alpha/shared/who.md").contains("Part."),
        "a local include resolves inside the declared source root"
    );
    assert_eq!(
        text(&project, "out/claude-code/plugins/alpha/shared/part.md"),
        "Part.\n",
        "an included visible file still ships"
    );

    project.write(
        "resources/common/who.md",
        "{% include \"shared/part.md\" %}\n",
    );
    let log = expect(
        &project,
        "build",
        &["--target", "claude-code", "--out", "out"],
        1,
    );
    assert!(
        log.contains("resources/common/who.md") && log.contains("shared/part.md"),
        "{log}"
    );
}

#[test]
fn project_fragments_remain_available_to_shared_markdown() {
    let project = collection("claude-code", &["alpha", "beta"], "alpha, beta");
    project.write(
        "fragments/h.j2",
        "{% macro tag(v) %}<{{ v }}>{% endmacro %}",
    );
    project.write(
        "resources/common/who.md",
        "{%- import \"fragments/h.j2\" as h -%}\n{{ h.tag(plugin.name) }} {{ params.t3 }}\n",
    );
    for (t3, value) in [("false", "false"), ("true", "true")] {
        let out = format!("out-{t3}");
        expect(
            &project,
            "build",
            &[
                "--target",
                "claude-code",
                "--param",
                &format!("t3={t3}"),
                "--out",
                &out,
            ],
            0,
        );
        for plugin in ["alpha", "beta"] {
            let body = text(
                &project,
                &format!("{out}/claude-code/plugins/{plugin}/shared/who.md"),
            );
            assert!(
                body.contains(&format!("<{plugin}>")) && body.to_lowercase().contains(value),
                "{plugin} t3={t3}: {body}"
            );
        }
    }
}

#[test]
fn raw_shared_variant_include_is_rejected() {
    let project = collection("claude-code", &["alpha"], "alpha");
    project.write("resources/common/bin/tool##claude-code.sh", "#!/bin/sh\n");
    project.write(
        "resources/common/who.md",
        "{% include \"bin/tool##claude-code.sh\" %}\n",
    );
    let log = expect(
        &project,
        "build",
        &["--target", "claude-code", "--out", "out"],
        1,
    );
    assert!(
        log.contains("use a separate include path for raw variant templates"),
        "{log}"
    );
}

#[test]
fn hidden_entries_are_not_shipped_or_includable() {
    let project = collection("claude-code", &["alpha"], "alpha");
    project.write("resources/common/a.md", "Visible.\n");
    project.write("resources/common/.draft.md", "Draft.\n");
    project.write("resources/common/.cache/x.md", "Cached.\n");
    expect(
        &project,
        "build",
        &["--target", "claude-code", "--out", "out"],
        0,
    );
    let output = files(&project, "out/claude-code");
    assert_eq!(
        output.get("plugins/alpha/shared/a.md").map(Vec::as_slice),
        Some(b"Visible.\n".as_slice()),
        "{:?}",
        output.keys()
    );
    assert!(
        !output
            .keys()
            .any(|path| path.contains(".draft") || path.contains(".cache")),
        "{:?}",
        output.keys()
    );

    for hidden in [".draft.md", ".cache/x.md"] {
        project.write(
            "resources/common/a.md",
            format!("{{% include \"{hidden}\" %}}\n"),
        );
        let log = expect(
            &project,
            "build",
            &["--target", "claude-code", "--out", "out"],
            1,
        );
        assert!(log.contains(hidden), "{hidden}: {log}");
    }
}

/// Every loading command, filtered or not, rejects the declaration before doing any work.
fn assert_rejected_everywhere(project: &Project, case: &str, needle: &str, filter: bool) {
    let mut runs: Vec<(&str, Vec<&str>)> = vec![
        ("build", vec!["--target", "claude-code", "--out", "out"]),
        ("preview", vec!["--target", "claude-code"]),
        ("tokens", vec!["--target", "claude-code"]),
        ("lint", vec![]),
    ];
    if filter {
        runs.push((
            "build",
            vec![
                "--target",
                "claude-code",
                "--plugin",
                "delta",
                "--out",
                "out",
            ],
        ));
        runs.push(("lint", vec!["--plugin", "delta"]));
    }
    for (sub, args) in runs {
        let log = expect(project, sub, &args, 1);
        assert!(
            log.contains(needle),
            "{case}: {sub} {args:?}: expected {needle:?} in {log}"
        );
    }
    assert!(!project.path().join("out/claude-code").exists());
}

/// Case name, manifest tail, extra files and expected message of one invalid declaration.
type Invalid = (
    &'static str,
    &'static str,
    &'static [(&'static str, &'static str)],
    &'static str,
);

const INVALID: &[Invalid] = &[
    (
        "unknown recipient",
        "shared_resources:\n  - {from: resources/common, plugins: [alpha, zeta]}\n",
        &[("resources/common/a.md", "A.\n")],
        "unknown plugin `zeta`",
    ),
    (
        "repeated recipient",
        "shared_resources:\n  - {from: resources/common, plugins: [alpha, alpha]}\n",
        &[("resources/common/a.md", "A.\n")],
        "plugin `alpha` is listed twice",
    ),
    (
        "no recipients",
        "shared_resources:\n  - {from: resources/common, plugins: []}\n",
        &[("resources/common/a.md", "A.\n")],
        "`plugins` must list at least one plugin",
    ),
    (
        "reserved root",
        "shared_resources:\n  - {from: fragments/common, plugins: [alpha]}\n",
        &[("fragments/common/a.md", "A.\n")],
        "overlaps reserved path `fragments`",
    ),
    (
        "inside plugins_dir",
        "shared_resources:\n  - {from: plugins/alpha/shared, plugins: [alpha]}\n",
        &[("plugins/alpha/shared/a.md", "A.\n")],
        "overlaps reserved path `plugins`",
    ),
    (
        "traversal",
        "shared_resources:\n  - {from: ../outside, plugins: [alpha]}\n",
        &[],
        "must be a project-relative path",
    ),
    (
        "hidden component",
        "shared_resources:\n  - {from: .hidden/common, plugins: [alpha]}\n",
        &[(".hidden/common/a.md", "A.\n")],
        "must be a project-relative path",
    ),
    (
        "overlapping entries",
        "shared_resources:\n  - {from: resources/common, plugins: [alpha]}\n  - {from: resources/common/sub, plugins: [delta]}\n",
        &[
            ("resources/common/a.md", "A.\n"),
            ("resources/common/sub/b.md", "B.\n"),
        ],
        "overlaps shared_resources entry `resources/common`; combine recipients into one entry",
    ),
    (
        "missing source",
        "shared_resources:\n  - {from: resources/missing, plugins: [alpha]}\n",
        &[],
        "does not exist or is not a directory",
    ),
    (
        "hidden-only tree",
        "shared_resources:\n  - {from: resources/common, plugins: [alpha]}\n",
        &[
            ("resources/common/.x.md", "Hidden.\n"),
            ("resources/common/.cache/y.md", "Hidden.\n"),
        ],
        "contains no visible files",
    ),
    (
        "unknown entry key",
        "shared_resources:\n  - {from: resources/common, plugins: [alpha], dest: x}\n",
        &[("resources/common/a.md", "A.\n")],
        "dest",
    ),
];

#[test]
fn invalid_declarations_fail_every_command_before_filtering() {
    for (name, tail, extra, needle) in INVALID {
        let project = Project::new("claude-code", tail);
        project.plugin("alpha", true, "");
        project.plugin("delta", true, "");
        for (path, body) in *extra {
            project.write(path, body);
        }
        assert_rejected_everywhere(&project, name, needle, true);
    }
}

#[test]
fn flat_project_rejects_a_declaration_and_accepts_an_empty_list() {
    let project = Project(Scratch::new());
    let manifest = "name: flat\nversion: 0.1.0\ntargets: {supported: [claude-code]}\n";
    project.write(
        "skills/entry/SKILL.md",
        "---\nname: entry\ndescription: Entry skill.\n---\nEntry body.\n",
    );
    project.write("resources/common/a.md", "A.\n");
    project.write(
        "weaft.yaml",
        format!("{manifest}shared_resources:\n  - {{from: resources/common, plugins: [alpha]}}\n"),
    );
    assert_rejected_everywhere(&project, "flat project", "requires `plugins_dir`", false);

    project.write("weaft.yaml", format!("{manifest}shared_resources: []\n"));
    expect(
        &project,
        "build",
        &["--target", "claude-code", "--out", "out"],
        0,
    );
}

#[test]
fn empty_declaration_list_matches_omission() {
    let project = Project::new("claude-code, codex", "");
    project.plugin("alpha", true, "");
    project.write("resources/common/a.md", "A.\n");
    for host in ["claude-code", "codex"] {
        expect(&project, "build", &["--target", host, "--out", "plain"], 0);
    }
    let lint = project.run("lint", &[]);
    let manifest = std::fs::read_to_string(project.path().join("weaft.yaml")).unwrap();
    project.write("weaft.yaml", format!("{manifest}shared_resources: []\n"));
    for host in ["claude-code", "codex"] {
        expect(&project, "build", &["--target", host, "--out", "empty"], 0);
        assert_eq!(
            files(&project, &format!("plain/{host}")),
            files(&project, &format!("empty/{host}")),
            "{host}"
        );
    }
    let again = project.run("lint", &[]);
    assert_eq!(lint.status.code(), again.status.code());
    assert_eq!(lint.stderr, again.stderr);
}

#[cfg(unix)]
#[test]
fn links_and_special_members_are_rejected_even_beneath_hidden_directories() {
    use std::os::unix::fs::symlink;
    use std::os::unix::net::UnixListener;

    let fresh = || {
        let project = collection("claude-code", &["alpha", "delta"], "alpha");
        project.write("resources/common/a.md", "A.\n");
        project
    };

    let project = fresh();
    symlink("a.md", project.path().join("resources/common/x.md")).unwrap();
    assert_rejected_everywhere(
        &project,
        "visible link",
        "has a link at `resources/common/x.md`",
        true,
    );

    let project = fresh();
    project.write("resources/common/.cache/keep.md", "Hidden.\n");
    symlink(
        "../a.md",
        project.path().join("resources/common/.cache/link.md"),
    )
    .unwrap();
    assert_rejected_everywhere(
        &project,
        "hidden link",
        "has a link at `resources/common/.cache/link.md`",
        true,
    );

    let project = fresh();
    project.write("resources/common/.cache/keep.md", "Hidden.\n");
    let socket = project.path().join("resources/common/.cache/sock");
    let _listener = UnixListener::bind(&socket).unwrap();
    assert_rejected_everywhere(
        &project,
        "hidden socket",
        "has a non-regular member at `resources/common/.cache/sock`",
        true,
    );

    let project = collection("claude-code", &["alpha", "delta"], "alpha");
    project.write("real/common/a.md", "A.\n");
    symlink("real", project.path().join("resources")).unwrap();
    assert_rejected_everywhere(
        &project,
        "linked ancestor",
        "has a link at `resources`",
        true,
    );
}

#[test]
fn malformed_shared_variant_is_reported_once() {
    let project = collection("claude-code", &["alpha", "beta", "delta"], "alpha, beta");
    project.write("resources/common/a.md", "A.\n");
    project.write("resources/common/x##typo.sh", "#!/bin/sh\n");
    let check = |log: &str, context: &str| {
        let lines: Vec<_> = log
            .lines()
            .filter(|line| line.contains(MALFORMED))
            .collect();
        assert_eq!(lines.len(), 1, "{context}: {log}");
        let line = lines[0];
        assert!(
            line.contains("resources/common/x##typo.sh"),
            "{context}: {line}"
        );
        assert!(
            !line.contains("[alpha]") && !line.contains("[beta]"),
            "{context}: {line}"
        );
        line.to_owned()
    };
    for (sub, args) in [
        ("build", &["--target", "claude-code", "--out", "out"][..]),
        (
            "build",
            &[
                "--target",
                "claude-code",
                "--plugin",
                "delta",
                "--out",
                "out",
            ][..],
        ),
        ("preview", &["--target", "claude-code"][..]),
        (
            "preview",
            &["--target", "claude-code", "--plugin", "delta"][..],
        ),
        ("tokens", &["--target", "claude-code"][..]),
        (
            "tokens",
            &["--target", "claude-code", "--plugin", "delta"][..],
        ),
        ("lint", &[][..]),
        ("lint", &["--plugin", "delta"][..]),
    ] {
        let context = format!("{sub} {args:?}");
        let line = check(&expect(&project, sub, args, 1), &context);
        assert!(line.contains("claude-code"), "{context}: {line}");
    }

    let scratch = Scratch::new();
    let archive = scratch.0.join("s.zip");
    let log = expect(
        &project,
        "bundle-source",
        &["--out", archive.to_str().unwrap()],
        1,
    );
    check(&log, "bundle-source");
    assert!(!archive.exists());
}

#[test]
fn missing_shared_fallback_warns_per_recipient() {
    let project = collection("claude-code, codex", &["alpha"], "alpha");
    project.write("resources/common/a.md", "A.\n");
    project.write("resources/common/only##codex.sh", "#!/bin/sh\necho codex\n");
    let log = expect(
        &project,
        "build",
        &["--target", "claude-code", "--out", "out"],
        0,
    );
    let warnings: Vec<_> = log
        .lines()
        .filter(|line| line.contains("missing-variant-fallback"))
        .collect();
    assert_eq!(warnings.len(), 1, "{log}");
    assert!(
        warnings[0].contains("[alpha]") && warnings[0].contains("shared/only.sh"),
        "{log}"
    );
    let output = files(&project, "out/claude-code");
    assert!(
        output.contains_key("plugins/alpha/shared/a.md"),
        "{:?}",
        output.keys()
    );
    assert!(!output.contains_key("plugins/alpha/shared/only.sh"));

    expect(
        &project,
        "build",
        &["--zip", "--target", "codex", "--out", "zip"],
        0,
    );
    let members = zip_members(&project.path().join("zip/codex.zip"));
    assert_eq!(
        members.get("plugins/alpha/shared/only.sh"),
        Some(&Member {
            mode: 0o755,
            payload: "#!/bin/sh\necho codex\n".to_owned()
        })
    );
}

#[test]
fn skipped_package_files_name_shared_sources() {
    let project = collection("cursor", &["alpha"], "alpha");
    // Cursor does not namespace skills, so delta's anchor needs its own name.
    project.plugin("delta", false, "");
    project.write(
        "plugins/delta/skills/other/SKILL.md",
        "---\nname: other\ndescription: Other skill.\n---\nOther body.\n",
    );
    project.write("plugins/alpha/shared/local.md", "Local.\n");
    project.write("resources/common/a.md", "Shared.\n");
    for (sub, args) in [
        ("build", &["--target", "cursor", "--out", "out"][..]),
        ("preview", &["--target", "cursor"][..]),
        ("lint", &[][..]),
    ] {
        let log = expect(&project, sub, args, 0);
        let lines: Vec<_> = log.lines().filter(|line| line.contains(SKIPPED)).collect();
        assert_eq!(lines.len(), 1, "{sub}: {log}");
        let line = lines[0];
        assert!(
            line.contains("[alpha]") && line.contains("cursor"),
            "{sub}: {line}"
        );
        let (_, after) = line
            .split_once("resources/common/a.md")
            .unwrap_or_else(|| panic!("{sub}: shared source missing from {line}"));
        assert!(after.contains("shared/local.md"), "{sub}: unsorted {line}");
    }
    assert!(
        !files(&project, "out/cursor")
            .keys()
            .any(|path| path.ends_with("a.md") || path.ends_with("local.md"))
    );

    let log = expect(
        &project,
        "build",
        &["--target", "cursor", "--plugin", "delta", "--out", "out"],
        0,
    );
    assert!(!log.contains(SKIPPED), "{log}");
}

#[test]
fn recipient_without_anchor_ships_nothing() {
    let project = collection("claude-code", &["alpha"], "alpha, bare");
    project.plugin("bare", false, "");
    project.write("resources/common/a.md", "A.\n");
    expect(
        &project,
        "build",
        &["--target", "claude-code", "--out", "out"],
        0,
    );
    assert!(
        !files(&project, "out/claude-code")
            .keys()
            .any(|path| path.starts_with("plugins/bare/"))
    );
}

/// Local and shared spellings that claim the same installed path, as `(local, shared, local out, shared out)`.
const SHAPES: [(&str, &str, &str, &str); 3] = [
    ("shared/a.md", "a.md", "shared/a.md", "shared/a.md"),
    (
        "shared/Notes.md",
        "notes.md",
        "shared/Notes.md",
        "shared/notes.md",
    ),
    (
        "shared/n.md",
        "n.md/x.md",
        "shared/n.md",
        "shared/n.md/x.md",
    ),
];

fn guarded(when: &str, body: &str) -> String {
    format!("---\nwhen: {when}\n---\n{body}")
}

#[test]
fn selected_recipient_local_and_shared_claims_collide() {
    for shape in SHAPES {
        let (local, shared, _, _) = shape;
        let project = collection("claude-code", &["alpha"], "alpha");
        project.write(&format!("plugins/alpha/{local}"), "Local.\n");
        project.write(&format!("resources/common/{shared}"), "Shared.\n");
        let log = expect(
            &project,
            "build",
            &["--target", "claude-code", "--out", "out"],
            1,
        );
        let lines = rule_lines(&log, "WLP015");
        assert_eq!(lines.len(), 1, "{shared}: {log}");
        assert!(
            lines[0].contains(&format!("plugins/alpha/{local}"))
                && lines[0].contains(&format!("resources/common/{shared}"))
                && lines[0].contains("plugins/alpha/shared/"),
            "{shared}: {log}"
        );

        assert_guarded_pair_ships_active_source(&project, shape);
    }
}

fn assert_guarded_pair_ships_active_source(project: &Project, shape: (&str, &str, &str, &str)) {
    let (local, shared, local_out, shared_out) = shape;
    project.write(
        &format!("plugins/alpha/{local}"),
        guarded("params.t3", "Local.\n"),
    );
    project.write(
        &format!("resources/common/{shared}"),
        guarded("not params.t3", "Shared.\n"),
    );
    for (t3, active, inactive, bytes) in [
        ("false", shared_out, local_out, "Shared.\n"),
        ("true", local_out, shared_out, "Local.\n"),
    ] {
        let out = format!("out-{t3}");
        expect(
            project,
            "build",
            &[
                "--target",
                "claude-code",
                "--param",
                &format!("t3={t3}"),
                "--out",
                &out,
            ],
            0,
        );
        let output = files(project, &format!("{out}/claude-code"));
        assert_eq!(
            output
                .get(&format!("plugins/alpha/{active}"))
                .map(Vec::as_slice),
            Some(bytes.as_bytes()),
            "{shared} t3={t3}: {:?}",
            output.keys()
        );
        if active != inactive {
            assert!(
                !output.contains_key(&format!("plugins/alpha/{inactive}")),
                "{shared} t3={t3}"
            );
        }
    }
}

fn hook_consumer(procedure: Option<&str>, shared: Option<&str>) -> Project {
    let project = Project::new("codex", &shared.map(|_| tail("alpha")).unwrap_or_default());
    project.plugin("alpha", false, "dependencies: [beta]\n");
    project.plugin("beta", false, "");
    project.write(
        "plugins/alpha/hooks/hooks.json",
        include_str!("fixtures/port_codex_roles/hook-prerequisites/valid.json"),
    );
    project.write("plugins/alpha/scripts/inert.sh", "#!/bin/sh\n");
    project.write(
        "plugins/beta/agents/reviewer.md",
        "---\nname: reviewer\ndescription: Test role.\n---\nReviewer prompt.\n",
    );
    if let Some(body) = procedure {
        project.write("plugins/alpha/shared/procedure.md", body);
    }
    if let Some(body) = shared {
        project.write("resources/common/procedure.md", body);
    }
    project
}

#[test]
fn hook_only_consumer_publishes_roles_from_shared_markdown() {
    const CALL: &str = "{{ dispatch('beta:reviewer') }}\n";
    let local = hook_consumer(Some(CALL), None);
    let shared = hook_consumer(None, Some(CALL));
    let tokens = |project: &Project| project.run("tokens", &["--target", "codex"]);
    let (local_tokens, shared_tokens) = (tokens(&local), tokens(&shared));
    assert_eq!(
        local_tokens.status.code(),
        Some(0),
        "{}",
        stderr(&local_tokens)
    );
    assert!(
        String::from_utf8_lossy(&local_tokens.stdout).contains("[beta] reviewer (subagent)"),
        "{}",
        String::from_utf8_lossy(&local_tokens.stdout)
    );
    assert_eq!(shared_tokens.status.code(), local_tokens.status.code());
    assert_eq!(
        String::from_utf8_lossy(&shared_tokens.stdout),
        String::from_utf8_lossy(&local_tokens.stdout)
    );

    for project in [&local, &shared] {
        expect(project, "build", &["--target", "codex", "--out", "out"], 0);
    }
    let local_files = files(&local, "out/codex");
    assert!(
        local_files.contains_key("plugins/alpha/roles/reviewer.md"),
        "{:?}",
        local_files.keys()
    );
    assert_eq!(files(&shared, "out/codex"), local_files);
}

#[test]
fn hook_adapter_scripts_stay_plugin_local() {
    let arm = |shared: bool| {
        let declaration = if shared { tail("alpha") } else { String::new() };
        let project = Project::new("codex", &declaration);
        project.plugin("alpha", true, "");
        project.write("plugins/alpha/hooks/hooks.json", ADAPTED);
        if shared {
            project.write("resources/common/scripts/start.sh", "#!/bin/sh\n");
        }
        project
    };
    let hook_lines = |out: &Output| -> Vec<String> {
        stderr(out)
            .lines()
            .filter(|line| line.contains("hook script"))
            .map(str::to_owned)
            .collect()
    };
    let plain = arm(false).run("build", &["--target", "codex", "--out", "out"]);
    let shared = arm(true).run("build", &["--target", "codex", "--out", "out"]);
    assert_ne!(plain.status.code(), Some(0), "{}", stderr(&plain));
    assert!(!hook_lines(&plain).is_empty(), "{}", stderr(&plain));
    assert_eq!(
        shared.status.code(),
        plain.status.code(),
        "{}",
        stderr(&shared)
    );
    assert_eq!(hook_lines(&shared), hook_lines(&plain));
}

#[test]
fn excluded_recipient_skips_conditions_and_rendering() {
    for (file, body) in [
        ("bad-when.md", "---\nwhen: params.undefined_flag\n---\nX\n"),
        ("bad-body.md", "{{ undefined_body }}\n"),
    ] {
        let project = collection("claude-code", &["p", "q"], "p");
        project.write("resources/common/ok.md", "Fine.\n");
        let source = format!("resources/common/{file}");
        project.write(&source, body);
        let commands: [(&str, &[&str]); 4] = [
            ("build", &["--target", "claude-code", "--out", "out"]),
            (
                "build",
                &["--target", "claude-code", "--zip", "--out", "zip"],
            ),
            ("preview", &["--target", "claude-code"]),
            ("lint", &[]),
        ];
        for (sub, args) in commands {
            let filtered = [args, &["--plugin", "q"]].concat();
            let log = expect(&project, sub, &filtered, 0);
            assert!(!log.contains(&source), "{file} {sub} {filtered:?}: {log}");
            for selection in [&["--plugin", "p"][..], &[][..]] {
                let args = [args, selection].concat();
                let log = expect(&project, sub, &args, 1);
                assert!(log.contains(&source), "{file} {sub} {args:?}: {log}");
            }
        }
    }
}

#[test]
#[expect(
    clippy::too_many_lines,
    reason = "keeps the source and rebuilt two-host mode matrix in one fixture"
)]
fn source_bundle_round_trip_keeps_payload_and_modes() {
    let project = Project::new(
        "claude-code, codex",
        "shared_resources:\n  - {from: kit/scripts, plugins: [alpha]}\n",
    );
    project.plugin("alpha", true, "");
    for (path, body) in [
        ("kit/scripts/run.sh", "#!/bin/sh\necho run\n"),
        ("kit/scripts/notes.md", "Notes for {{ plugin.name }}.\n"),
        ("kit/scripts/data.txt", "data\n"),
        ("kit/scripts/scripts/inner.txt", "inner\n"),
        ("kit/scripts/tool##codex.sh", "#!/bin/sh\necho codex\n"),
        (
            "kit/scripts/tool##claude-code.sh",
            "#!/bin/sh\necho claude\n",
        ),
    ] {
        project.write(path, body);
    }

    let scratch = Scratch::new();
    let archive = scratch.0.join("source.zip");
    expect(
        &project,
        "bundle-source",
        &["--out", archive.to_str().unwrap()],
        0,
    );
    let source = zip_members(&archive);
    for (path, mode) in [
        ("kit/scripts/run.sh", 0o755),
        ("kit/scripts/tool##codex.sh", 0o755),
        ("kit/scripts/tool##claude-code.sh", 0o755),
        ("kit/scripts/scripts/inner.txt", 0o755),
        ("kit/scripts/notes.md", 0o644),
        ("kit/scripts/data.txt", 0o644),
    ] {
        assert_eq!(
            source.get(path).map(|member| member.mode),
            Some(mode),
            "{path}: {:?}",
            source.keys()
        );
    }

    let extracted = Project(Scratch::new());
    let entries: Inventory = source
        .into_iter()
        .map(|(path, member)| (path, Some(member.payload.into_bytes())))
        .collect();
    materialize(extracted.path(), &entries);
    for (host, tool) in [("claude-code", "claude"), ("codex", "codex")] {
        let mut built = Vec::new();
        for tree in [&project, &extracted] {
            expect(
                tree,
                "build",
                &["--zip", "--target", host, "--out", "zip"],
                0,
            );
            built.push(zip_members(&tree.path().join(format!("zip/{host}.zip"))));
        }
        assert_eq!(built[0], built[1], "{host}");
        let members = &built[0];
        for (path, mode, payload) in [
            (
                "plugins/alpha/shared/run.sh",
                0o755,
                "#!/bin/sh\necho run\n".to_owned(),
            ),
            (
                "plugins/alpha/shared/notes.md",
                0o644,
                "Notes for alpha.\n".to_owned(),
            ),
            ("plugins/alpha/shared/data.txt", 0o644, "data\n".to_owned()),
            (
                "plugins/alpha/shared/scripts/inner.txt",
                0o755,
                "inner\n".to_owned(),
            ),
            (
                "plugins/alpha/shared/tool.sh",
                0o755,
                format!("#!/bin/sh\necho {tool}\n"),
            ),
        ] {
            assert_eq!(
                members.get(path),
                Some(&Member { mode, payload }),
                "{host} {path}: {:?}",
                members.keys()
            );
        }
    }
}
