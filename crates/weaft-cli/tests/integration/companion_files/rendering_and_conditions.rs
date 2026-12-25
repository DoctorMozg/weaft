use super::*;

#[test]
fn build_maps_rendered_and_raw_companion_bytes_to_their_own_sources() {
    let project = Project::new(TWO_HOSTS);
    project.skill("skills/authored/SKILL.md", "review", "Review the files.");
    fs::remove_file(project.scratch.join(SKILL)).unwrap();
    project.write(
        "skills/authored/references/guide.md",
        "Guide for {{ host.id }}.\n",
    );
    project.write("skills/authored/data/blob.bin", [0, 255, b'\r', b'\n']);
    project.write(
        "skills/authored/data/raw.yaml",
        b"---\r\nwhen: false\r\n---\r\n{{ host.id }}\r\n",
    );
    project.write(
        "skills/authored/references/fence.md",
        "---\n---\n---\ntitle: Literal\n---\n",
    );

    project.cmd("build").arg("--sourcemap").assert().success();
    for (host, prefix) in [
        ("claude-code", "skills/review"),
        ("codex", ".agents/skills/review"),
    ] {
        let map = project.sidecar(host);
        assert_eq!(map["version"], 1);
        assert!(map.get("omitted").is_none(), "{map}");
        for (relative, contents) in [
            (
                "references/guide.md",
                format!("Guide for {host}.\n").into_bytes(),
            ),
            ("data/blob.bin", vec![0, 255, b'\r', b'\n']),
            (
                "data/raw.yaml",
                b"---\r\nwhen: false\r\n---\r\n{{ host.id }}\r\n".to_vec(),
            ),
            (
                "references/fence.md",
                b"---\ntitle: Literal\n---\n".to_vec(),
            ),
        ] {
            let path = format!("{prefix}/{relative}");
            assert_eq!(
                project.read(&format!("out/{host}/{path}")),
                contents,
                "{path}"
            );
            assert!(
                map["files"].as_array().unwrap().contains(&json!({
                    "path": path,
                    "fnv1a64": fnv1a64_hex(&contents),
                    "sources": [{
                        "artifact": "review",
                        "kind": "companion",
                        "source_path": format!("skills/authored/{relative}"),
                    }],
                })),
                "{map}"
            );
        }
    }
}

#[test]
fn unsupported_placement_warns_without_rendering_and_an_ineligible_parent_does_not_warn() {
    let project = Project::new("targets: {supported: [claude-code, cursor, opencode]}\n");
    project.write(COMPANION, when("params.undefined", "{{ broken"));
    project.write("skills/review/data/raw.txt", "raw");
    project.write(
        "skills/private/SKILL.md",
        "---\nname: private\ndescription: Reviews files.\ntargets: {supported: [claude-code]}\n---\nPrivate.\n",
    );
    project.write("skills/private/hidden.md", "{{ broken");

    for host in ["cursor", "opencode"] {
        let result = project
            .cmd("build")
            .args(["--target", host, "--sourcemap"])
            .assert()
            .success();
        let output = stderr(result.get_output());
        let warnings: Vec<_> = output
            .lines()
            .filter(|line| line.contains("companion-skipped"))
            .collect();
        assert_eq!(warnings.len(), 1, "{output}");
        assert_eq!(
            warnings[0],
            format!(
                "warning[WLC015 companion-skipped]: skill `review`: host `{host}` skipped 2 companion file(s) (review → {host})"
            ),
            "{output}"
        );
        let map = project.sidecar(host);
        let files = map["files"].as_array().unwrap();
        assert_eq!(files.len(), 1, "{map}");
        assert_eq!(files[0]["sources"][0]["artifact"], "review");
        assert!(map.get("omitted").is_none(), "{map}");
    }
}

#[test]
fn literal_includes_still_inline_without_a_standalone_member() {
    let project = Project::new(CLAUDE);
    project.skill(SKILL, "review", "{% include 'phases/inline.md' %}");
    project.write(
        "skills/review/phases/inline.md",
        "Inlined for {{ host.id }}.\n",
    );
    project.cmd("build").arg("--sourcemap").assert().success();
    assert!(
        String::from_utf8(project.read(&format!("out/claude-code/{SKILL}")))
            .unwrap()
            .contains("Inlined for claude-code.")
    );
    let map = project.sidecar("claude-code");
    assert_eq!(map["files"].as_array().unwrap().len(), 1, "{map}");
    assert!(!project.exists("out/claude-code/skills/review/phases/inline.md"));
    assert!(map.get("omitted").is_none(), "{map}");
}

#[test]
fn literal_includes_still_count_toward_the_skill_token_budget() {
    let project = Project::new(CLAUDE);
    project.skill(SKILL, "review", "{% include 'phases/inline.md' %}");
    project.write("skills/review/phases/inline.md", " word".repeat(8_100));

    let result = project.cmd("lint").arg("--strict").assert().code(1);
    let output = stderr(result.get_output());
    assert!(
        output.lines().any(
            |line| line.starts_with("error[WLB001 ") && line.contains("(review → claude-code)")
        ),
        "{output}"
    );
}

#[test]
fn preview_sorts_selected_text_binary_and_omitted_members_by_path() {
    let project = Project::new(CLAUDE);
    project.write("skills/review/z-guide.md", "Rendered for {{ host.id }}.\n");
    project.write("skills/review/a-blob.bin", [0, 255, b'\r', b'\n']);
    project.write(
        "skills/review/m-absent.md",
        when("host_is(\"codex\")", "DO NOT PRINT {{ broken"),
    );

    let result = project
        .cmd("preview")
        .args(["--target", "claude-code"])
        .assert()
        .success();
    let preview = std::str::from_utf8(&result.get_output().stdout).unwrap();
    let positions = [
        SKILL,
        "skills/review/a-blob.bin",
        "skills/review/m-absent.md",
        "skills/review/z-guide.md",
    ]
    .map(|path| {
        preview
            .find(path)
            .unwrap_or_else(|| panic!("missing {path}:\n{preview}"))
    });
    assert!(
        positions.windows(2).all(|pair| pair[0] < pair[1]),
        "{preview}"
    );
    assert!(
        preview
            .lines()
            .any(|line| line.contains("a-blob.bin") && line.contains("4 bytes")),
        "{preview}"
    );
    assert!(
        preview.contains(
            "# === skills/review/m-absent.md (omitted: when host_is(\"codex\") is false) ==="
        ),
        "{preview}"
    );
    assert!(preview.contains("Rendered for claude-code."), "{preview}");
    assert!(!preview.contains("DO NOT PRINT"), "{preview}");
}

#[test]
fn false_condition_prevents_even_a_malformed_body_from_rendering() {
    let project = Project::new(&format!(
        "{CLAUDE}parameters:\n  flag: {{type: bool, default: false}}\n"
    ));
    project.write(COMPANION, when("params.flag", "{{ broken"));
    let build = project.cmd("build").arg("--sourcemap").assert().success();
    let preview = project
        .cmd("preview")
        .args(["--target", "claude-code"])
        .assert()
        .success();
    for output in [build.get_output(), preview.get_output()] {
        let output = stderr(output);
        assert!(
            !output
                .lines()
                .any(|line| line.trim_start().starts_with("warning")),
            "{output}"
        );
    }
    assert!(!project.exists(&format!("out/claude-code/{COMPANION}")));
    assert_eq!(
        project.sidecar("claude-code")["omitted"],
        json!([{
            "path": COMPANION, "source_path": COMPANION, "when": "params.flag",
        }])
    );

    let error = project
        .cmd("build")
        .args(["--param", "flag=true"])
        .assert()
        .code(1);
    let output = stderr(error.get_output());
    assert!(
        output.contains("review/references/guide.md")
            && output.contains("claude-code")
            && output.contains("syntax error: unexpected end of input"),
        "{output}"
    );
}

#[test]
fn malformed_condition_names_the_companion_and_suppresses_preview_body() {
    let project = Project::new(CLAUDE);
    project.skill(SKILL, "review", "PREVIEW SENTINEL");
    project.write(COMPANION, "---\nwhen: false\n---\nValid body.\n");

    let error = project
        .cmd("preview")
        .args(["--target", "claude-code"])
        .assert()
        .code(1);
    let output = stderr(error.get_output()).replace('\\', "/");
    assert!(
        output.contains("invalid frontmatter in skills/review/references/guide.md")
            && output.contains("`when` must be a YAML string containing an expression"),
        "{output}"
    );
    let preview = String::from_utf8_lossy(&error.get_output().stdout);
    assert!(!preview.contains("PREVIEW SENTINEL"), "{preview}");
}

#[test]
fn non_boolean_and_unknown_host_conditions_are_reported_as_errors() {
    let project = Project::new(CLAUDE);
    let host_hint = "unknown host `codx`; known hosts: claude-code, cursor, agents-md, \
                     opencode, codex, antigravity, pi";
    for (expr, required) in [
        ("'\"text\"'", "type: bool"),
        ("host_is(\"codx\")", host_hint),
    ] {
        project.write(COMPANION, when(expr, "Valid body.\n"));
        let error = project
            .cmd("build")
            .env("NO_GRAPHICS", "1")
            .assert()
            .code(1);
        let output = stderr(error.get_output());
        assert!(
            output.contains("review/references/guide.md")
                && output.contains("claude-code")
                && output.contains(required),
            "{output}"
        );
    }
}
