use super::*;

fn assert_reviewer_package_metadata(members: &crate::support::zip::files::Inventory) {
    let manifest: serde_json::Value = serde_json::from_slice(
        members["plugins/reviewer/.claude-plugin/plugin.json"]
            .as_deref()
            .unwrap(),
    )
    .unwrap();
    assert_eq!(manifest["name"], "reviewer");
    let marketplace: serde_json::Value = serde_json::from_slice(
        members[".claude-plugin/marketplace.json"]
            .as_deref()
            .unwrap(),
    )
    .unwrap();
    assert_eq!(marketplace["plugins"][0]["name"], "reviewer");
    assert_eq!(marketplace["plugins"][0]["source"], "./plugins/reviewer");
}

/// Non-Boolean `main_agent` values: null, a quoted Boolean, a number and a list.
const MALFORMED_MAIN_AGENT: [&str; 4] = ["null", "\"true\"", "1", "[true]"];

/// An Antigravity project whose unrestricted `alpha` agent carries only metadata.
fn antigravity_source() -> Scratch {
    let source = Scratch::new();
    write(
        &source.join("weaft.yaml"),
        "name: antigravity-zip\nversion: 0.1.0\ntargets: {supported: [antigravity]}\n",
    );
    write(
        &source.join("agents/alpha.md"),
        antigravity_agent("model: sonnet\nmain_agent: true\n"),
    );
    source
}

fn antigravity_agent(fields: &str) -> String {
    format!("---\nname: alpha\ndescription: Reviews files.\n{fields}---\nReview files.\n")
}

/// Stderr has one `error[<rule> ` line naming `alpha`, its source and `subject`.
fn alpha_error(rule: &'static str, subject: &'static str) -> impl Predicate<str> {
    let prefix = format!("error[{rule} ");
    let source = Path::new("agents").join("alpha.md");
    predicate::function(move |stderr: &str| {
        stderr.lines().any(|line| {
            line.starts_with(&prefix)
                && line.contains("alpha")
                && line.contains(source.to_str().unwrap())
                && line.contains("antigravity")
                && line.contains(subject)
        })
    })
}

fn assert_codex_role_archive(archive: &Path, host_dir: &Path) {
    let members = read_stored_zip(archive);
    assert_eq!(members, regular_files(host_dir));
    let index: serde_json::Value = serde_json::from_slice(
        members[".agents/plugins/marketplace.json"]
            .as_ref()
            .unwrap(),
    )
    .unwrap();
    let names: Vec<_> = index["plugins"]
        .as_array()
        .unwrap()
        .iter()
        .map(|plugin| plugin["name"].as_str().unwrap())
        .collect();
    assert_eq!(names, ["alpha", "delta"]);
    for beneficiary in ["alpha", "delta"] {
        let member = &members[&format!("plugins/{beneficiary}/roles/leaf.md")];
        assert_eq!(member.as_deref(), Some(b"Leaf prompt.\n".as_slice()));
    }
}

#[test]
fn legacy_assets_obey_the_path_mode_in_directory_and_zip() {
    const ASSETS: &[CompanionMember] = &[
        CompanionMember {
            relative: "scripts/legacy-check",
            authored: b"#!/bin/sh\nexit 0\n",
            emitted: b"#!/bin/sh\nexit 0\n",
            mode: 0o755,
        },
        CompanionMember {
            relative: "helpers/legacy-note",
            authored: b"Legacy bytes.\r\n",
            emitted: b"Legacy bytes.\r\n",
            mode: 0o644,
        },
    ];
    let scratch = Scratch::new();
    let project = scratch.join("project");
    let output = scratch.join("out");
    write(
        &project.join("weaft.yaml"),
        "name: fixture\nversion: 0.1.0\ntargets: {supported: [claude-code]}\n",
    );
    write(
        &project.join("skills/scripts/SKILL.md"),
        "---\nname: scripts\ndescription: Reviews files.\n---\nReview files.\n",
    );
    for member in ASSETS {
        write(
            &project.join("assets").join(member.relative),
            member.authored,
        );
    }

    let host_dir = output.join("claude-code");
    build(&project, &output, "claude-code").assert().success();
    #[cfg(unix)]
    assert_directory_modes_after_overwrite(&project, &output, &host_dir, ASSETS);
    build(&project, &output, "claude-code")
        .arg("--zip")
        .assert()
        .success();
    let archive = output.join("claude-code.zip");
    let payloads = read_stored_zip(&archive);
    assert_eq!(payloads, regular_files(&host_dir));
    let modes = zip_external_modes(&fs::read(&archive).unwrap());
    for member in ASSETS {
        let name = format!("skills/scripts/{}", member.relative);
        assert_eq!(payloads[&name].as_deref(), Some(member.emitted), "{name}");
        assert_eq!(modes[&name], 0o100_000 | member.mode, "{name}");
    }
}

#[test]
fn companion_collision_preserves_the_existing_archive() {
    let fixture = BuildFixture::new("claude-code", &example("plugin-collection"));
    let companion = "plugins/greeter/skills/authored-companion/references/guide.md";
    let asset = "plugins/greeter/assets/references/guide.md";
    fixture.write(
        "plugins/greeter/skills/authored-companion/SKILL.md",
        "---\nname: companion\ndescription: Reviews files.\n---\nReview files.\n",
    );
    fixture.write(companion, "Companion author.\n");
    fixture.write(asset, "Asset author.\n");

    let result = fixture.command().assert().code(1);
    let stderr = String::from_utf8_lossy(&result.get_output().stderr).replace('\\', "/");
    assert!(
        stderr.lines().any(|line| line.contains(companion)
            && line.contains(asset)
            && line.contains("claude-code")),
        "{stderr}"
    );
    fixture.assert_preserved();
}

#[test]
fn flat_companion_collision_preserves_the_existing_archive() {
    let fixture = BuildFixture::new("claude-code", &example("quickstart"));
    let companion = "skills/authored-companion/references/guide.md";
    let asset = "assets/references/guide.md";
    fixture.write(
        "skills/authored-companion/SKILL.md",
        "---\nname: companion\ndescription: Reviews files.\n---\nReview files.\n",
    );
    fixture.write(companion, "Companion author.\n");
    fixture.write(asset, "Asset author.\n");

    let result = fixture.command().assert().code(1);
    let stderr = String::from_utf8_lossy(&result.get_output().stderr).replace('\\', "/");
    assert!(
        stderr.lines().any(|line| line.contains(companion)
            && line.contains(asset)
            && line.contains("claude-code")),
        "{stderr}"
    );
    fixture.assert_preserved();
}

#[test]
fn collection_keeps_skill_manifest_and_marketplace_when_only_companion_is_false() {
    let scratch = Scratch::new();
    let project = scratch.join("project");
    let output = scratch.join("out");
    write(
        &project.join("weaft.yaml"),
        "name: fixture\nversion: 0.1.0\ntargets: {supported: [claude-code]}\nplugins_dir: plugins\nmarketplace: {name: fixture-market, owner: {name: Fixture}}\n",
    );
    write(
        &project.join("plugins/reviewer/plugin.yaml"),
        "version: 1.0.0\ndescription: Reviews files.\nauthor: {name: Fixture}\n",
    );
    let skill = "plugins/reviewer/skills/review/SKILL.md";
    let companion = "plugins/reviewer/skills/review/references/conditional.md";
    write(
        &project.join(skill),
        "---\nname: review\ndescription: Reviews files.\n---\nReview files.\n",
    );
    write(
        &project.join(companion),
        "---\nwhen: 'host_is(\"codex\")'\n---\nNever publish me for Claude.\n",
    );

    build(&project, &output, "claude-code")
        .arg("--sourcemap")
        .assert()
        .success();
    build(&project, &output, "claude-code")
        .arg("--zip")
        .assert()
        .success();
    let members = read_stored_zip(&output.join("claude-code.zip"));
    assert_eq!(members, regular_files(&output.join("claude-code")));
    assert!(!members.contains_key(companion), "{members:?}");
    let skill_bytes = members[skill].as_deref().unwrap();
    assert!(
        std::str::from_utf8(skill_bytes)
            .unwrap()
            .contains("Review files.")
    );
    assert_reviewer_package_metadata(&members);
    let sidecar: serde_json::Value = serde_json::from_slice(
        &fs::read(output.join(".weaft/claude-code.sourcemap.json")).unwrap(),
    )
    .unwrap();
    assert_eq!(
        sidecar["omitted"],
        serde_json::json!([{
            "path": companion,
            "source_path": companion,
            "when": "host_is(\"codex\")",
        }])
    );
}

#[test]
#[expect(
    clippy::too_many_lines,
    reason = "keeps the authored and emitted archive member matrix with its assertions"
)]
fn package_root_zip_modes_follow_selected_logical_paths() {
    let scratch = Scratch::new();
    let project = scratch.join("project");
    let output = scratch.join("out");
    materialize(&project, &inventory(&example("plugin-collection")));
    let package = project.join("plugins/greeter");
    let members = [
        (
            "scripts/run.sh",
            "scripts/run.sh",
            b"#!/bin/sh\n".as_slice(),
            0o755,
        ),
        (
            "scripts/run##codex.sh",
            "scripts/run.sh",
            b"#!/bin/bash\r\n",
            0o755,
        ),
        (
            "shared/scripts/check##codex",
            "shared/scripts/check",
            b"check\n",
            0o755,
        ),
        (
            "shared/guide.md",
            "shared/guide.md",
            b"Plain guide.\n",
            0o644,
        ),
        (
            "shared/scripts/guide.md",
            "shared/scripts/guide.md",
            b"Executable guide.\n",
            0o755,
        ),
        (
            "shared/journal-artifact.sh",
            "shared/journal-artifact.sh",
            b"#!/bin/sh\r\n",
            0o755,
        ),
        ("icon.SvG", ".claude-plugin/icon.svg", b"<svg/>\n", 0o644),
    ];
    for (authored, _, data, _) in members {
        write(&package.join(authored), data);
    }
    for host in ["claude-code", "codex"] {
        build(&project, &output, host).assert().success();
        build(&project, &output, host)
            .arg("--zip")
            .assert()
            .success();
        let archive = output.join(format!("{host}.zip"));
        let payloads = read_stored_zip(&archive);
        let modes = zip_external_modes(&fs::read(&archive).unwrap());
        assert_eq!(payloads, regular_files(&output.join(host)));
        assert!(!payloads.keys().any(|path| path.contains("##codex")));
        for (index, (_, emitted, data, mode)) in members.into_iter().enumerate() {
            if (host == "claude-code" && matches!(index, 1 | 2))
                || (host == "codex" && matches!(index, 0 | 6))
            {
                continue;
            }
            let key = format!("plugins/greeter/{emitted}");
            assert_eq!(payloads[&key].as_deref(), Some(data), "{host}/{key}");
            assert_eq!(modes[&key], 0o100_000 | mode, "{host}/{key}");
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                let path = output.join(host).join(&key);
                assert_eq!(
                    fs::metadata(path).unwrap().permissions().mode() & 0o777,
                    mode,
                    "{host}/{key}"
                );
            }
        }
    }
}

#[test]
fn flat_variant_collision_cannot_replace_an_existing_zip_or_directory() {
    let fixture = BuildFixture::new("claude-code", &example("quickstart"));
    let directory = fixture.out.join("claude-code");
    let sidecar = fixture.out.join(".weaft/claude-code.sourcemap.json");
    build(&fixture.project, &fixture.out, "claude-code")
        .arg("--sourcemap")
        .assert()
        .success();
    let previous = inventory(&directory);
    let previous_map = fs::read(&sidecar).unwrap();
    let variant = "skills/variant-fixture/scripts/check##claude-code";
    let asset = "assets/scripts/check";
    fixture.write(
        "skills/variant-fixture/SKILL.md",
        "---\nname: variant-fixture\ndescription: Reviews files.\n---\nReview files.\n",
    );
    fixture.write(variant, "#!/bin/sh\n");
    fixture.write(asset, "#!/bin/sh\nexit 1\n");
    for zip in [false, true] {
        let mut command = build(&fixture.project, &fixture.out, "claude-code");
        command.arg(if zip { "--zip" } else { "--sourcemap" });
        let run = command.assert().code(1);
        let log = String::from_utf8_lossy(&run.get_output().stderr).replace('\\', "/");
        assert!(
            log.lines().any(|line| line.contains("WLP015")
                && line.contains(variant)
                && line.contains(asset)),
            "{log}"
        );
    }
    fixture.assert_preserved();
    assert_eq!(inventory(&directory), previous);
    assert_eq!(fs::read(sidecar).unwrap(), previous_map);
}

#[test]
fn malformed_main_agent_preserves_the_existing_antigravity_archive() {
    let source = antigravity_source();
    let fixture = BuildFixture::new("antigravity", &source);
    assert!(read_stored_zip(&fixture.archive).contains_key(".agents/agents/alpha.md"));
    for value in MALFORMED_MAIN_AGENT {
        fixture.write(
            "agents/alpha.md",
            antigravity_agent(&format!("main_agent: {value}\n")),
        );
        fixture
            .command()
            .assert()
            .code(1)
            .stderr(alpha_error("WLS015", "main_agent"));
        fixture.assert_preserved();
    }
}

#[test]
fn guard_error_preserves_the_existing_antigravity_archive() {
    let source = antigravity_source();
    let fixture = BuildFixture::new("antigravity", &source);
    for (fields, leaf) in [
        ("tools: [Read]\n", "tools"),
        (
            "targets: {antigravity: {when: false}}\n",
            "targets.antigravity.when",
        ),
        (
            "targets:\n  antigravity:\n    inherit_mcp: false\n",
            "targets.antigravity.inherit_mcp",
        ),
    ] {
        fixture.write("agents/alpha.md", antigravity_agent(fields));
        fixture
            .command()
            .assert()
            .code(1)
            .stderr(alpha_error("WLC018", leaf));
        fixture.assert_preserved();
    }
}

#[test]
fn codex_roles_zip_matches_full_host_and_preserves_prior_archive_on_role_failure() {
    let scratch = Scratch::new();
    let project = scratch.join("project");
    let output = scratch.join("out");
    let source =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/port_codex_roles/inventory");
    materialize(&project, &inventory(&source));

    build(&project, &output, "codex").assert().success();
    build(&project, &output, "codex")
        .arg("--zip")
        .assert()
        .success();
    let archive = output.join("codex.zip");
    assert_codex_role_archive(&archive, &output.join("codex"));

    let role = project.join("plugins/beta/agents/reviewer.md");
    let body = fs::read_to_string(&role)
        .unwrap()
        .replace("model: default-model", "model: ' rejected-model '");
    write(&role, body.as_bytes());
    let mapped = build(&project, &output, "codex")
        .arg("--zip")
        .output()
        .unwrap();
    let diagnostics = String::from_utf8_lossy(&mapped.stderr).replace('\\', "/");
    assert!(mapped.status.success(), "{diagnostics}");
    for beneficiary in ["alpha", "delta"] {
        assert!(
            diagnostics.lines().any(|line| line.contains("WLC017")
                && line.contains("plugins/beta/agents/reviewer.md")
                && line.contains(beneficiary)),
            "{diagnostics}"
        );
    }

    let prior = fs::read(&archive).unwrap();
    let entry = project.join("plugins/alpha/skills/entry/SKILL.md");
    let body = fs::read_to_string(&entry)
        .unwrap()
        .replace("dispatch('local')", "dispatch('missing-role')");
    write(&entry, body.as_bytes());
    build(&project, &output, "codex")
        .arg("--zip")
        .assert()
        .code(1)
        .stderr(predicate::str::contains("missing-role"));
    assert_eq!(fs::read(archive).unwrap(), prior);
}
