use super::*;

const ASSET: &str = "assets/references/guide.md";

const CODEX_SKILL: &str = "out/codex/.agents/skills/review/SKILL.md";

const AUTHORED_GUIDE: &str = "skills/authored-review/references/guide.md";

#[test]
fn archive_directory_alias_reports_both_authored_members() {
    let project = Project::new(CLAUDE);
    let flags = ["--target", "claude-code", "--zip"];
    project.cmd("build").args(flags).assert().success();
    let before = project.read("out/claude-code.zip");
    let companion = "skills/review/references/guides/intro.md";
    let asset = "assets/references/Guides/appendix.md";
    project.write(companion, "Companion author.\n");
    project.write(asset, "Asset author.\n");
    let result = project
        .cmd("build")
        .args(flags)
        .env("NO_GRAPHICS", "1")
        .assert()
        .code(1);
    let output = stderr(result.get_output()).replace('\\', "/");
    assert!(
        output.contains(&format!(
            "companion archive collision between `{asset}` and `{companion}`"
        )),
        "{output}"
    );
    assert!(
        output.contains("archive path aliases \"Guides\" and \"guides\" collide"),
        "{output}"
    );
    assert_eq!(project.read("out/claude-code.zip"), before);
}

#[cfg(unix)]
#[test]
fn directory_build_preserves_literal_backslash_in_a_legacy_asset() {
    let project = Project::new(CLAUDE);
    let literal = "references\\guide.md";
    project.write(&format!("assets/{literal}"), "Legacy asset.\n");
    project.write(COMPANION, "Standalone guide.\n");

    project.cmd("build").arg("--sourcemap").assert().success();
    assert_eq!(
        project.read(&format!("out/claude-code/skills/review/{literal}")),
        b"Legacy asset.\n"
    );
    assert_eq!(
        project.read(&format!("out/claude-code/{COMPANION}")),
        b"Standalone guide.\n"
    );
    let preview = project
        .cmd("preview")
        .args(["--target", "claude-code"])
        .assert()
        .success();
    let output = std::str::from_utf8(&preview.get_output().stdout).unwrap();
    assert!(
        output.contains(&format!("# === skills/review/{literal} ===\nLegacy asset.")),
        "{output}"
    );
    assert!(
        output.contains(&format!("# === {COMPANION} ===\nStandalone guide.")),
        "{output}"
    );
}

#[cfg(unix)]
#[test]
fn companion_preserves_literal_path_in_output_sidecar_and_lint() {
    let project = Project::new(CLAUDE);
    let literal = "skills/review/references\\guide.md";
    project.write(literal, "Literal.\n");
    project.write(COMPANION, "Nested.\n");
    project.cmd("build").arg("--sourcemap").assert().success();
    let sidecar = project.sidecar("claude-code");
    for (path, bytes) in [
        (literal, b"Literal.\n".as_slice()),
        (COMPANION, b"Nested.\n".as_slice()),
    ] {
        assert_eq!(
            project.read(&format!("out/claude-code/{path}")),
            bytes,
            "{path}"
        );
        let row = sidecar["files"]
            .as_array()
            .unwrap()
            .iter()
            .find(|row| row["path"] == path)
            .unwrap_or_else(|| panic!("{path}: {sidecar}"));
        assert_eq!(row["sources"][0]["source_path"], path, "{row}");
    }
    for path in [literal, COMPANION] {
        project.write(path, when("params.undefined", "Guide.\n"));
    }
    let result = project.cmd("lint").assert().code(1);
    let output = stderr(result.get_output());
    for path in [literal, COMPANION] {
        assert!(
            output.lines().any(|line| line.contains("error[WLT001 ")
                && line.ends_with(&format!("({path} → claude-code)"))),
            "{output}"
        );
    }
}

#[test]
fn later_fatal_render_retains_the_earlier_host_collision_diagnostic() {
    let project = Project::new(TWO_HOSTS);
    project.cmd("build").arg("--sourcemap").assert().success();
    let before = inventory(&project.scratch.join("out"));
    project.write(COMPANION, when("host_is(\"claude-code\")", "Guide.\n"));
    project.write(ASSET, "Asset author.\n");
    project.write(
        "skills/review/references/body.md",
        when("host_is(\"codex\")", "{{ missing_body }}\n"),
    );

    let result = project.cmd("build").arg("--sourcemap").assert().code(1);
    let output = stderr(result.get_output()).replace('\\', "/");
    assert!(
        output.lines().any(|line| line.contains("WLP015")
            && line.contains(COMPANION)
            && line.contains(ASSET)
            && line.contains("claude-code")),
        "{output}"
    );
    assert!(
        output.contains("codex: review/references/body.md"),
        "{output}"
    );
    assert_eq!(inventory(&project.scratch.join("out")), before);
}

#[test]
fn first_host_collision_preserves_its_previous_tree_and_sidecar_while_later_host_publishes() {
    let project = Project::new(TWO_HOSTS);
    fs::rename(
        project.scratch.join("skills/review"),
        project.scratch.join("skills/authored-review"),
    )
    .unwrap();
    project.write(AUTHORED_GUIDE, "Previous Claude guide.\n");
    project
        .cmd("build")
        .args(["--target", "claude-code", "--sourcemap"])
        .assert()
        .success();
    let before = inventory(&project.scratch.join("out/claude-code"));
    let map = project.read("out/.weaft/claude-code.sourcemap.json");

    project.skill(
        "skills/authored-review/SKILL.md",
        "review",
        "New skill body.",
    );
    project.write(
        AUTHORED_GUIDE,
        when("host_is(\"claude-code\")", "Collision body.\n"),
    );
    project.write(ASSET, "Surviving asset.\n");
    let result = project.cmd("build").arg("--sourcemap").assert().code(1);
    let output = stderr(result.get_output());
    let output = output.replace('\\', "/");
    assert!(
        output.lines().any(|line| line.contains(AUTHORED_GUIDE)
            && line.contains(ASSET)
            && line.contains("claude-code")),
        "{output}"
    );
    assert_eq!(inventory(&project.scratch.join("out/claude-code")), before);
    assert_eq!(project.read("out/.weaft/claude-code.sourcemap.json"), map);
    assert!(
        String::from_utf8(project.read(CODEX_SKILL))
            .unwrap()
            .contains("New skill body.")
    );
    assert_eq!(
        project.read("out/codex/.agents/skills/review/references/guide.md"),
        b"Surviving asset.\n"
    );
    assert_eq!(
        project.sidecar("codex")["omitted"],
        json!([{
            "path": ".agents/skills/review/references/guide.md", "source_path": AUTHORED_GUIDE, "when": "host_is(\"claude-code\")",
        }])
    );
}

#[test]
fn an_ancestor_collision_on_the_second_host_preserves_only_that_hosts_tree_and_sidecar() {
    let project = Project::new(TWO_HOSTS);
    fs::rename(
        project.scratch.join("skills/review"),
        project.scratch.join("skills/authored-review"),
    )
    .unwrap();
    project.write(AUTHORED_GUIDE, "Previous Codex guide.\n");
    project
        .cmd("build")
        .args(["--target", "codex", "--sourcemap"])
        .assert()
        .success();
    let before = inventory(&project.scratch.join("out/codex"));
    let map = project.read("out/.weaft/codex.sourcemap.json");

    project.write(
        AUTHORED_GUIDE,
        when("host_is(\"codex\")", "Conflicting file.\n"),
    );
    let asset = "assets/references/guide.md/child.txt";
    project.write(asset, "Surviving child.\n");
    let result = project.cmd("build").arg("--sourcemap").assert().code(1);
    let output = stderr(result.get_output()).replace('\\', "/");
    assert!(
        output.lines().any(|line| line.contains(AUTHORED_GUIDE)
            && line.contains(asset)
            && line.contains("codex")),
        "{output}"
    );
    assert_eq!(inventory(&project.scratch.join("out/codex")), before);
    assert_eq!(project.read("out/.weaft/codex.sourcemap.json"), map);
    assert_eq!(
        project.read("out/claude-code/skills/review/references/guide.md/child.txt"),
        b"Surviving child.\n"
    );
}

#[test]
fn preview_hides_the_host_body_after_a_companion_collision() {
    let project = Project::new(CLAUDE);
    project.skill(SKILL, "review", "Preview skill sentinel.");
    project.write(COMPANION, "Preview companion sentinel.\n");
    project.write(ASSET, "Conflicting asset.\n");

    let result = project
        .cmd("preview")
        .args(["--target", "claude-code"])
        .assert()
        .code(1);
    let output = stderr(result.get_output());
    assert!(output.contains("WLP015"), "{output}");
    let preview = std::str::from_utf8(&result.get_output().stdout).unwrap();
    assert!(!preview.contains("Preview skill sentinel."), "{preview}");
    assert!(
        !preview.contains("Preview companion sentinel."),
        "{preview}"
    );
}

#[test]
fn ordinary_companion_body_render_error_stops_before_a_later_clean_host() {
    let project = Project::new(TWO_HOSTS);
    project.write(COMPANION, "Before.\n");
    project
        .cmd("build")
        .args(["--target", "claude-code", "--sourcemap"])
        .assert()
        .success();
    let before = inventory(&project.scratch.join("out/claude-code"));
    let map = project.read("out/.weaft/claude-code.sourcemap.json");
    project.write(
        COMPANION,
        "{% if host.id == 'claude-code' %}{{ missing_name }}{% else %}Ready for {{ host.id }}.{% endif %}\n",
    );

    let result = project.cmd("build").arg("--sourcemap").assert().code(1);
    let output = stderr(result.get_output());
    assert!(
        output.contains("claude-code")
            && output.contains("review/references/guide.md")
            && output.contains("undefined value"),
        "{output}"
    );
    assert_eq!(inventory(&project.scratch.join("out/claude-code")), before);
    assert_eq!(project.read("out/.weaft/claude-code.sourcemap.json"), map);
    assert!(!project.exists(CODEX_SKILL));
    assert!(!project.exists("out/.weaft/codex.sourcemap.json"));

    project
        .cmd("build")
        .args(["--target", "codex"])
        .assert()
        .success();
    assert!(project.exists(CODEX_SKILL));
    assert_eq!(
        project.read("out/codex/.agents/skills/review/references/guide.md"),
        b"Ready for codex.\n"
    );
}
