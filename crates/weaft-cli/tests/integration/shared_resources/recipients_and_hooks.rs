use super::*;

const SKIPPED: &str = "plugin-files-skipped";

const ADAPTED: &str = r#"{"hooks":{"SessionStart":[{"matcher":"startup","hooks":[
    {"type":"command","command":"\"${CLAUDE_PLUGIN_ROOT}\"/scripts/start.sh","targets":{"codex":{"adapt":true}}}
]}]}}"#;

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
        include_str!("../../fixtures/port_codex_roles/hook-prerequisites/valid.json"),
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
    let output = files(&project, "out/claude-code");
    assert!(
        output.contains_key("plugins/alpha/shared/a.md"),
        "{:?}",
        output.keys()
    );
    assert!(
        !output.keys().any(|path| path.starts_with("plugins/bare/")),
        "{:?}",
        output.keys()
    );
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
    assert_eq!(plain.status.code(), Some(1), "{}", stderr(&plain));
    assert_eq!(
        hook_lines(&plain),
        ["alpha: missing codex hook script scripts/start.sh"],
        "{}",
        stderr(&plain)
    );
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
    let archive = scratch.join("source.zip");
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
