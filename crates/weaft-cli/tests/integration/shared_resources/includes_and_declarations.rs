use super::*;

const MALFORMED: &str = "malformed-variant-name";

fn text(project: &Project, rel: &str) -> String {
    String::from_utf8(std::fs::read(project.path().join(rel)).unwrap()).unwrap()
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
        "shared_resources[0]: unknown field `dest`, expected `from` or `plugins`",
    ),
];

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
        log.contains("render error in `resources/common/who.md`")
            && log.contains("tried to include non-existing template \"shared/part.md\""),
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
            assert_eq!(body, format!("<{plugin}> {value}\n"), "{plugin} t3={t3}");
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
        assert!(
            log.contains(&format!(
                "tried to include non-existing template \"{hidden}\""
            )),
            "{hidden}: {log}"
        );
    }
}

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
    let archive = scratch.join("s.zip");
    let log = expect(
        &project,
        "bundle-source",
        &["--out", archive.to_str().unwrap()],
        1,
    );
    check(&log, "bundle-source");
    assert!(!archive.exists());
}
