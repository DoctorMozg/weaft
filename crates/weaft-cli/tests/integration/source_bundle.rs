//! End-to-end checks for curated source archives.

use assert_cmd::Command;

use predicates::prelude::*;

use std::fs;

use std::path::{Path, PathBuf};

use crate::support::Scratch;
use crate::support::template_imports::flat_stderr;
use crate::support::zip::files::{inventory, materialize, write};

use crate::support::weaft;
use crate::support::zip::{build, example, read_stored_zip};

/// The message can wrap anywhere, because its length depends on the temporary directory.
fn assert_rejected(command: &mut Command, message: &str) {
    let result = command.assert().code(1);
    let stderr = flat_stderr(result.get_output());
    assert!(stderr.contains(message), "{stderr}");
}

fn bundle(source: &Path, out: &Path) -> Command {
    let mut command = weaft();
    command
        .arg("bundle-source")
        .arg(source)
        .arg("--out")
        .arg(out);
    command
}

#[test]
fn source_bundle_preserves_every_path_and_rebuilds_for_two_hosts() {
    let scratch = Scratch::new();
    let project = scratch.join("project");
    let unpacked = scratch.join("unpacked");
    let archive = scratch.join("source.zip");
    materialize(&project, &inventory(&example("quickstart")));
    write(&project.join("assets/raw.bin"), [0, 255]);
    write(&project.join("templates/local.j2"), b"app-owned template\n");
    fs::create_dir(project.join("empty")).unwrap();

    bundle(&project, &archive).assert().success();

    let members = read_stored_zip(&archive);
    assert_eq!(members, inventory(&project));
    assert_eq!(members["empty/"], None);
    assert_eq!(
        members["assets/raw.bin"].as_deref(),
        Some([0, 255].as_slice())
    );
    assert!(members["templates/local.j2"].is_some());
    assert!(members["fragments/footer.md.j2"].is_some());
    assert!(members["weaft.yaml"].is_some());

    materialize(&unpacked, &members);
    for (host, param) in [
        ("claude-code", "reviewer_focus=security"),
        ("cursor", "reviewer_focus=performance"),
    ] {
        let direct = scratch.join("direct");
        let rebuilt = scratch.join("rebuilt");
        build(&project, &direct, host)
            .args(["--param", param])
            .assert()
            .success();
        build(&unpacked, &rebuilt, host)
            .args(["--param", param])
            .assert()
            .success();
        assert_eq!(
            inventory(&direct.join(host)),
            inventory(&rebuilt.join(host))
        );
    }
}

#[cfg(unix)]
#[test]
fn oversized_host_and_source_zips_fail_before_creating_output() {
    let scratch = Scratch::new();
    let project = scratch.join("project");
    let output = scratch.join("existing");
    let source_zip = output.join("source.zip");
    materialize(&project, &inventory(&example("quickstart")));
    bundle(&project, &source_zip).assert().success();
    build(&project, &output, "claude-code")
        .arg("--zip")
        .assert()
        .success();
    let previous = inventory(&output);

    let oversized = project.join("assets/oversized.bin");
    fs::create_dir_all(oversized.parent().unwrap()).unwrap();
    // The sparse payload fits its entry field, but the local records push the offset over.
    fs::File::create(oversized)
        .unwrap()
        .set_len(u64::from(u32::MAX) - 1)
        .unwrap();

    let fresh = scratch.join("fresh");
    for dir in [&fresh, &output] {
        let diagnostic = "classic ZIP central directory offset";
        assert_rejected(&mut bundle(&project, &dir.join("source.zip")), diagnostic);
        assert_rejected(build(&project, dir, "claude-code").arg("--zip"), diagnostic);
        assert!(!fresh.exists());
        assert_eq!(inventory(&output), previous);
    }
}

#[test]
fn bundle_source_requires_a_source_directory_argument() {
    let scratch = Scratch::new();
    weaft()
        .args(["bundle-source", "--out"])
        .arg(scratch.join("source.zip"))
        .assert()
        .code(2)
        .stderr(predicate::str::contains("required"))
        .stderr(predicate::str::contains("SOURCE"));
    assert!(!scratch.join("source.zip").exists());
}

#[test]
fn bundle_source_requires_an_explicit_output() {
    weaft()
        .arg("bundle-source")
        .arg(example("quickstart"))
        .assert()
        .code(2)
        .stderr(predicate::str::contains("required"))
        .stderr(predicate::str::contains("--out"));
}

struct SourceFixture {
    scratch: Scratch,
    project: PathBuf,
    archive: PathBuf,
    previous: Vec<u8>,
}

impl SourceFixture {
    fn new() -> Self {
        let scratch = Scratch::new();
        let project = scratch.join("project");
        let archive = scratch.join("source.zip");
        materialize(&project, &inventory(&example("quickstart")));
        bundle(&project, &archive).assert().success();
        let previous = fs::read(&archive).unwrap();
        Self {
            scratch,
            project,
            archive,
            previous,
        }
    }

    fn assert_preserved(&self) {
        assert_eq!(fs::read(&self.archive).unwrap(), self.previous);
    }
}

#[test]
fn successful_repack_replaces_the_previous_source_archive() {
    let fixture = SourceFixture::new();
    write(&fixture.project.join("assets/added.bin"), [1, 255]);
    bundle(&fixture.project, &fixture.archive)
        .assert()
        .success();
    assert_ne!(fs::read(&fixture.archive).unwrap(), fixture.previous);
    assert_eq!(
        read_stored_zip(&fixture.archive)["assets/added.bin"].as_deref(),
        Some([1, 255].as_slice())
    );
}

#[test]
fn manifest_file_cannot_stand_in_for_a_source_directory() {
    let fixture = SourceFixture::new();
    assert_rejected(
        &mut bundle(&fixture.project.join("weaft.yaml"), &fixture.archive),
        "must be a real directory",
    );
    fixture.assert_preserved();
}

#[test]
fn invalid_manifest_preserves_existing_source_archive() {
    let fixture = SourceFixture::new();
    write(&fixture.project.join("weaft.yaml"), b"name: [\n");
    bundle(&fixture.project, &fixture.archive)
        .assert()
        .code(1)
        .stderr(predicate::str::contains("invalid weaft.yaml"));
    fixture.assert_preserved();
}

#[test]
fn manifest_spelling_is_exact_on_every_filesystem() {
    let fixture = SourceFixture::new();
    let wrong_case = fixture.scratch.join("wrong-case");
    write(
        &wrong_case.join("WEAFT.yaml"),
        fs::read(fixture.project.join("weaft.yaml")).unwrap(),
    );
    bundle(&wrong_case, &fixture.archive)
        .assert()
        .code(1)
        .stderr(predicate::str::contains("weaft.yaml"));
    fixture.assert_preserved();
}

#[test]
fn aliased_loader_ignored_files_preserve_existing_archive() {
    let fixture = SourceFixture::new();
    write(&fixture.project.join("Straße.txt"), b"one");
    write(&fixture.project.join("STRASSE.txt"), b"two");
    // A case-insensitive filesystem (default APFS) stores both writes as one file.
    let aliases = fs::read_dir(&fixture.project)
        .unwrap()
        .map(|entry| entry.unwrap().file_name())
        .filter(|name| name == "Straße.txt" || name == "STRASSE.txt")
        .count();
    if aliases < 2 {
        return;
    }
    bundle(&fixture.project, &fixture.archive)
        .assert()
        .code(1)
        .stderr(predicate::str::contains("Straße.txt"))
        .stderr(predicate::str::contains("STRASSE.txt"));
    fixture.assert_preserved();
}

#[test]
fn destination_inside_source_is_rejected_before_creating_any_directory() {
    let fixture = SourceFixture::new();
    let missing = fixture.project.join("missing");
    bundle(&fixture.project, &missing.join("out.zip"))
        .assert()
        .code(1)
        .stderr(predicate::str::contains("outside"));
    assert!(!missing.exists());
}

#[cfg(unix)]
#[test]
fn a_symlink_to_the_source_root_is_rejected() {
    let fixture = SourceFixture::new();
    let alias = fixture.scratch.join("alias");
    std::os::unix::fs::symlink(&fixture.project, &alias).unwrap();
    assert_rejected(
        &mut bundle(&alias, &fixture.archive),
        "must be a real directory",
    );
    fixture.assert_preserved();
}

#[cfg(unix)]
#[test]
fn a_symlink_inside_source_is_rejected_even_if_the_loader_ignores_it() {
    let fixture = SourceFixture::new();
    std::os::unix::fs::symlink("weaft.yaml", fixture.project.join("linked.yaml")).unwrap();
    assert_rejected(
        &mut bundle(&fixture.project, &fixture.archive),
        "linked.yaml is a",
    );
    fixture.assert_preserved();
}

#[cfg(unix)]
#[test]
fn a_socket_inside_source_is_rejected_even_if_the_loader_ignores_it() {
    let fixture = SourceFixture::new();
    let socket = fixture.project.join("runtime.sock");
    let _listener = std::os::unix::net::UnixListener::bind(socket).unwrap();
    assert_rejected(
        &mut bundle(&fixture.project, &fixture.archive),
        "regular file or directory",
    );
    fixture.assert_preserved();
}

#[cfg(unix)]
#[test]
fn destination_alias_inside_source_is_rejected_before_creating_any_directory() {
    let fixture = SourceFixture::new();
    let alias = fixture.scratch.join("alias");
    std::os::unix::fs::symlink(&fixture.project, &alias).unwrap();
    bundle(&fixture.project, &alias.join("missing/out.zip"))
        .assert()
        .code(1)
        .stderr(predicate::str::contains("outside"));
    assert!(!fixture.project.join("missing").exists());
}

#[test]
fn source_bundle_keeps_plugin_manifests() {
    let scratch = Scratch::new();
    let project = example("plugin-collection");
    let archive = scratch.join("collection.zip");
    bundle(&project, &archive).assert().success();
    let members = read_stored_zip(&archive);
    assert_eq!(members, inventory(&project));
    for plugin in ["greeter", "reviewer-kit"] {
        assert!(members[&format!("plugins/{plugin}/plugin.yaml")].is_some());
    }
}

#[test]
fn source_bundle_keeps_variant_source_names_and_uses_class_relative_modes() {
    let scratch = Scratch::new();
    let project = scratch.join("project");
    let archive = scratch.join("source.zip");
    materialize(&project, &inventory(&example("plugin-collection")));
    write(
        &project.join("plugins/greeter/skills/scripts/SKILL.md"),
        "---\nname: scripts\ndescription: Reviews files.\n---\nReview files.\n",
    );
    let members = [
        (
            "plugins/greeter/scripts/prepare",
            b"base\n".as_slice(),
            0o755,
        ),
        (
            "plugins/greeter/scripts/prepare##codex",
            b"codex\r\n",
            0o755,
        ),
        ("plugins/greeter/shared/scripts/tool", b"nested\n", 0o755),
        (
            "plugins/greeter/skills/scripts/helpers/readme.txt",
            b"data\n",
            0o644,
        ),
        (
            "plugins/greeter/skills/scripts/helpers/actual.sh",
            b"#!/bin/sh\n",
            0o755,
        ),
    ];
    for (path, bytes, mode) in members {
        let path = project.join(path);
        write(&path, bytes);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(path, fs::Permissions::from_mode(mode ^ 0o111)).unwrap();
        }
        #[cfg(not(unix))]
        let _ = mode;
    }

    bundle(&project, &archive).assert().success();
    let payloads = read_stored_zip(&archive);
    let attributes = zip_posix_attributes(&fs::read(&archive).unwrap());
    for (path, data, mode) in members {
        assert_eq!(payloads[path].as_deref(), Some(data), "{path}");
        assert_eq!(attributes[path], 0o100_000 | mode, "{path}");
    }
}

fn zip_posix_attributes(bytes: &[u8]) -> std::collections::BTreeMap<String, u32> {
    let u16_at = |i| u16::from_le_bytes(bytes[i..i + 2].try_into().unwrap()) as usize;
    let u32_at = |i| u32::from_le_bytes(bytes[i..i + 4].try_into().unwrap());
    let end = bytes.len() - 22;
    assert_eq!(&bytes[end..end + 4], b"PK\x05\x06");
    let mut cursor = u32_at(end + 16) as usize;
    let mut entries = std::collections::BTreeMap::new();
    for _ in 0..u16_at(end + 10) {
        assert_eq!(&bytes[cursor..cursor + 4], b"PK\x01\x02");
        assert_eq!(bytes[cursor + 5], 3, "Unix creator");
        let name_len = u16_at(cursor + 28);
        let name = std::str::from_utf8(&bytes[cursor + 46..cursor + 46 + name_len]).unwrap();
        assert!(
            entries
                .insert(name.to_owned(), u32_at(cursor + 38) >> 16)
                .is_none()
        );
        cursor += 46 + name_len + u16_at(cursor + 30) + u16_at(cursor + 32);
    }
    assert_eq!(cursor, end);
    entries
}

#[test]
fn source_bundle_reports_unshipped_entries_and_preserves_previous_zip_on_icon_errors() {
    let scratch = Scratch::new();
    let project = scratch.join("project");
    let archive = scratch.join("source.zip");
    materialize(&project, &inventory(&example("plugin-collection")));
    let greeter = project.join("plugins/greeter");
    write(&greeter.join("docs/x.md"), b"This remains a source file.\n");
    write(&greeter.join("icon.png"), [0x89, b'P', b'N', b'G']);
    let result = bundle(&project, &archive).assert().success();
    let log = String::from_utf8_lossy(&result.get_output().stderr);
    assert!(
        log.lines().any(|line| line.contains("plugin-entry-skipped")
            && line.contains("greeter")
            && line.contains("docs")
            && line.contains("compiled host packages")),
        "{log}"
    );
    assert_eq!(
        read_stored_zip(&archive)["plugins/greeter/docs/x.md"].as_deref(),
        Some(b"This remains a source file.\n".as_slice())
    );
    let previous = fs::read(&archive).unwrap();

    write(&greeter.join("icon.svg"), "<svg/>");
    bundle(&project, &archive)
        .assert()
        .code(1)
        .stderr(predicate::str::contains("icon.png"))
        .stderr(predicate::str::contains("icon.svg"));
    assert_eq!(fs::read(&archive).unwrap(), previous);
    fs::remove_file(greeter.join("icon.svg")).unwrap();
    fs::remove_file(greeter.join("icon.png")).unwrap();
    write(&greeter.join("icon.gif"), b"GIF89a");
    bundle(&project, &archive)
        .assert()
        .code(1)
        .stderr(predicate::str::contains("icon.gif"));
    assert_eq!(fs::read(&archive).unwrap(), previous);
}

const ROUTED_HOOKS: &str = r#"{"hooks":{"Stop":[{"hooks":[{"type":"command","command":"\"${CLAUDE_PLUGIN_ROOT}\"/scripts/handoff-stop.sh","timeout":10,"targets":{"codex":{"drop":true}}}]}]}}"#;

const STRIPPED_HOOKS: &str = "{\n  \"hooks\": {\n    \"Stop\": [\n      {\n        \"hooks\": [\n          {\n            \"type\": \"command\",\n            \"command\": \"\\\"${CLAUDE_PLUGIN_ROOT}\\\"/scripts/handoff-stop.sh\",\n            \"timeout\": 10\n          }\n        ]\n      }\n    ]\n  }\n}\n";

fn hook_collection(project: &Path, hooks: &str) {
    write(
        &project.join("weaft.yaml"),
        "name: hooks\nversion: 0.1.0\ntargets: {supported: [claude-code, codex]}\nplugins_dir: plugins\nmarketplace: {name: fixture-market, owner: {name: Fixture}}\n",
    );
    write(
        &project.join("plugins/handoff/plugin.yaml"),
        "version: 1.0.0\ndescription: Handoff hooks.\nauthor: {name: Fixture}\n",
    );
    write(&project.join("plugins/handoff/hooks/hooks.json"), hooks);
    write(
        &project.join("plugins/handoff/scripts/handoff-stop.sh"),
        "#!/bin/sh\nexit 0\n",
    );
}

#[test]
fn source_bundle_keeps_authored_hook_routes_and_the_extracted_build_strips_them() {
    let scratch = Scratch::new();
    let project = scratch.join("project");
    let unpacked = scratch.join("unpacked");
    let archive = scratch.join("source.zip");
    hook_collection(&project, ROUTED_HOOKS);

    bundle(&project, &archive).assert().success();
    let members = read_stored_zip(&archive);
    assert_eq!(
        members
            .get("plugins/handoff/hooks/hooks.json")
            .cloned()
            .flatten(),
        Some(ROUTED_HOOKS.as_bytes().to_vec())
    );
    materialize(&unpacked, &members);
    let direct = scratch.join("direct");
    let rebuilt = scratch.join("rebuilt");
    build(&project, &direct, "claude-code").assert().success();
    build(&unpacked, &rebuilt, "claude-code").assert().success();
    let emitted = rebuilt.join("claude-code/plugins/handoff/hooks/hooks.json");
    assert_eq!(fs::read_to_string(emitted).unwrap(), STRIPPED_HOOKS);
    assert_eq!(
        inventory(&direct.join("claude-code")),
        inventory(&rebuilt.join("claude-code"))
    );

    // Codex reads the authored `drop` route from the extracted source and withdraws the handler.
    let rebuilt_codex = scratch.join("rebuilt-codex");
    let codex = build(&unpacked, &rebuilt_codex, "codex").assert().success();
    let log = String::from_utf8_lossy(&codex.get_output().stderr).replace('\\', "/");
    let notices: Vec<_> = log
        .lines()
        .filter(|line| line.contains("WLH005 hook-route"))
        .collect();
    assert_eq!(notices.len(), 1, "{log}");
    assert!(
        notices[0].starts_with(
            "warning[WLH005 hook-route]: [handoff] codex: hook `Stop` at /hooks/Stop/0/hooks/0 withdrawn (drop)"
        ) && notices[0].contains("plugins/handoff/hooks/hooks.json"),
        "{log}"
    );
    assert!(
        rebuilt_codex.join("codex").is_dir()
            && rebuilt_codex
                .join("codex/plugins/handoff")
                .symlink_metadata()
                .is_err(),
        "a plugin whose every hook drops ships no Codex package\n{log}"
    );
}

#[test]
fn malformed_hook_source_withholds_the_source_archive() {
    let scratch = Scratch::new();
    let project = scratch.join("project");
    let archive = scratch.join("source.zip");
    hook_collection(&project, ROUTED_HOOKS);
    bundle(&project, &archive).assert().success();
    let previous = fs::read(&archive).unwrap();
    for malformed in [
        r#"{"hooks":{"Stop":[{"hooks":[{"type":"command","command":"x","timeout":1,"timeout":2}]}]}}"#,
        r#"{"hooks":{"Stop":[{"hooks":[{"type":"command""#,
    ] {
        write(&project.join("plugins/handoff/hooks/hooks.json"), malformed);
        bundle(&project, &archive)
            .assert()
            .failure()
            .stderr(predicate::str::contains("hooks.json"));
        assert_eq!(fs::read(&archive).unwrap(), previous, "{malformed}");
    }
}

#[test]
fn output_path_that_names_no_file_is_rejected_without_writing() {
    let fixture = SourceFixture::new();
    let scratch = fixture.project.parent().unwrap();
    for (case, out) in [
        ("parent reference", scratch.join("..")),
        ("trailing dot", scratch.join("out/.")),
        ("root", PathBuf::from("/")),
    ] {
        let assert = bundle(&fixture.project, &out).assert().code(1);
        let stderr = String::from_utf8(assert.get_output().stderr.clone()).unwrap();
        // The report wraps at 80 columns, also inside the path, so compare without line breaks.
        let compact = |text: &str| text.replace([' ', '\n', '│'], "");
        let expected = format!("× output path {} must name a ZIP file", out.display());
        assert_eq!(compact(&stderr), compact(&expected), "{case}");
    }
    assert!(!scratch.join("out").exists());
    fixture.assert_preserved();
}
