use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use weaft_core::companions::SourceDiscovery;
use weaft_core::compile::{CompanionRender, RenderCtx, render_shared_markdown_scoped};
use weaft_core::dispatch::RoleLookup;
use weaft_core::parse::load_project;
use weaft_core::{ParamValue, ParamValues, Project, WeftError, lint};
use weaft_hosts::capability::CODEX;

const PREFIX: &str =
    "name: shared-test\nversion: 0.1.0\ntargets: {supported: [claude-code, codex]}\n";
const COLLECTION: &str = "plugins_dir: plugins\n";
const ONE_RESOURCE: &str = "shared_resources: [{from: resources/common, plugins: [alpha, beta]}]\n";

struct Fixture(PathBuf);

impl Fixture {
    fn new(tail: &str) -> Self {
        static SEQUENCE: AtomicUsize = AtomicUsize::new(0);
        let fixture = loop {
            let index = SEQUENCE.fetch_add(1, Ordering::Relaxed);
            let path =
                std::env::temp_dir().join(format!("weaft-shared-{}-{index}", std::process::id()));
            match fs::create_dir(&path) {
                Ok(()) => break Self(path),
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => (),
                Err(error) => panic!("create {}: {error}", path.display()),
            }
        };
        fixture.write("weaft.yaml", format!("{PREFIX}{tail}"));
        for name in ["alpha", "beta", "bare"] {
            fixture.write(
                &format!("plugins/{name}/plugin.yaml"),
                "version: 1.0.0\ndescription: Reviews files.\nauthor: {name: Fixture}\n",
            );
            if name != "bare" {
                fixture.write(
                    &format!("plugins/{name}/skills/entry/SKILL.md"),
                    "---\nname: entry\ndescription: Entry skill.\n---\nEntry.\n",
                );
            }
        }
        fixture
    }

    fn write(&self, rel: &str, bytes: impl AsRef<[u8]>) {
        let path = self.0.join(rel);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, bytes).unwrap();
    }

    fn load(&self) -> Result<Project, WeftError> {
        load_project(&self.0.join("weaft.yaml"))
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        drop(fs::remove_dir_all(&self.0));
    }
}

fn shared_error(project: &Fixture, expected: &str) {
    let error = project.load().unwrap_err();
    assert!(
        matches!(&error, WeftError::SharedResource { message, .. } if message.contains(expected)),
        "expected {expected:?}, got {error}"
    );
}

#[test]
fn flat_projects_accept_empty_declarations_and_reject_entries() {
    let fixture = Fixture::new("shared_resources: []\n");
    let project = fixture.load().unwrap();
    assert!(project.info.shared_resources.is_empty());
    assert!(project.collection.is_none());
    fixture.write("weaft.yaml", format!("{PREFIX}{ONE_RESOURCE}"));
    shared_error(&fixture, "requires `plugins_dir`");
}

#[test]
fn declaration_keys_are_strict() {
    let fixture = Fixture::new(&format!(
        "{COLLECTION}shared_resources: [{{from: resources/common, plugins: [alpha], into: custom}}]\n"
    ));
    assert!(
        matches!(fixture.load().unwrap_err(), WeftError::Manifest { label, .. } if label.contains("into"))
    );
}

#[test]
fn declaration_requires_distinct_known_recipients() {
    for (recipients, message) in [
        ("[]", "must list at least one plugin"),
        ("[alpha, alpha]", "plugin `alpha` is listed twice"),
        ("[unknown]", "unknown plugin `unknown`"),
    ] {
        let fixture = Fixture::new(&format!(
            "{COLLECTION}shared_resources: [{{from: resources/common, plugins: {recipients}}}]\n"
        ));
        fixture.write("resources/common/file.md", "Visible.\n");
        shared_error(&fixture, message);
    }
}

#[test]
fn shared_sources_must_be_disjoint_project_directories() {
    for from in [
        "resources/common/",
        "resources\\common",
        "resources/./common",
    ] {
        let fixture = Fixture::new(&format!(
            "{COLLECTION}shared_resources: [{{from: '{from}', plugins: [alpha]}}]\n"
        ));
        shared_error(&fixture, "must be a project-relative path");
    }
    let fixture = Fixture::new(
        "plugins_dir: resources/plugins\nshared_resources: [{from: resources, plugins: [alpha]}]\n",
    );
    fixture.write(
        "resources/plugins/alpha/plugin.yaml",
        "version: 1.0.0\ndescription: Alpha.\nauthor: {name: Fixture}\n",
    );
    shared_error(&fixture, "overlaps reserved path");

    let fixture = Fixture::new(&format!(
        "{COLLECTION}shared_resources:\n  - {{from: resources/common, plugins: [alpha]}}\n  - {{from: resources/common/sub, plugins: [beta]}}\n"
    ));
    fixture.write("resources/common/sub/file.md", "Visible.\n");
    shared_error(
        &fixture,
        "overlaps shared_resources entry `resources/common`",
    );
}

#[test]
fn hidden_members_do_not_make_a_source_tree_nonempty() {
    let fixture = Fixture::new(&format!("{COLLECTION}{ONE_RESOURCE}"));
    fixture.write("resources/common/.folder/hidden.md", "Hidden.\n");
    shared_error(&fixture, "contains no visible files");
}

#[cfg(unix)]
#[test]
fn hidden_subtree_is_still_checked_for_links() {
    let fixture = Fixture::new(&format!("{COLLECTION}{ONE_RESOURCE}"));
    fixture.write("resources/common/file.md", "Visible.\n");
    fs::create_dir(fixture.0.join("resources/common/.folder")).unwrap();
    std::os::unix::fs::symlink(
        "../file.md",
        fixture.0.join("resources/common/.folder/alias.md"),
    )
    .unwrap();
    shared_error(&fixture, "resources/common/.folder/alias.md");
}

#[test]
fn shared_inventory_uses_installed_logical_paths_and_reports_variants_once() {
    let fixture = Fixture::new(&format!("{COLLECTION}{ONE_RESOURCE}"));
    fixture.write("resources/common/notes.md", "Notes.\n");
    fixture.write("resources/common/bin/tool##codex.sh", "#!/bin/sh\n");
    fixture.write("resources/common/x##typo.sh", "Malformed variant.\n");
    fixture.write("resources/common/.hidden.md", "Hidden.\n");
    let project = fixture.load().unwrap();
    assert_eq!(project.info.shared_resources[0].from, "resources/common");
    let catalog = &project.collection.as_ref().unwrap().shared_resources;
    assert_eq!(catalog.len(), 1);
    let shared = &catalog[0];
    assert!(shared.serves("alpha") && shared.serves("beta") && !shared.serves("bare"));
    let variants: Vec<_> = shared.diagnostics(&project.root, Some("codex")).collect();
    assert_eq!(variants.len(), 1, "{variants:?}");
    assert!(variants[0].plugin.is_none());
    assert!(
        variants[0].message.contains("resources/common/x##typo.sh"),
        "{variants:?}"
    );

    let sources = SourceDiscovery::new(&project);
    for (authored, logical) in [
        ("notes.md", Some(Path::new("shared/notes.md"))),
        ("bin/tool##codex.sh", Some(Path::new("shared/bin/tool.sh"))),
        (".hidden.md", None),
    ] {
        assert_eq!(
            sources
                .logical_path(&fixture.0.join("resources/common").join(authored))
                .as_deref(),
            logical
        );
    }
}

#[test]
fn shared_markdown_uses_each_recipient_and_its_include_root() {
    let fixture = Fixture::new(&format!("{COLLECTION}{ONE_RESOURCE}"));
    fixture.write("resources/common/part.md", "From shared source.\n");
    fixture.write("plugins/alpha/part.md", "Wrong include root.\n");
    fixture.write(
        "resources/common/who.md",
        "{{ plugin.name }}/{{ host.id }}/{{ params.t3 }}\n{% include \"part.md\" %}",
    );
    fixture.write(
        "resources/common/hidden.md",
        "{% include \".private.md\" %}",
    );
    fixture.write(
        "resources/common/gated.md",
        "---\nwhen: params.t3\n---\nT3.\n",
    );
    fixture.write("resources/common/.private.md", "Ordinary hidden file.\n");
    let project = fixture.load().unwrap();
    let shared = &project.collection.as_ref().unwrap().shared_resources[0];
    let params = ParamValues::from([("t3".to_owned(), ParamValue::Bool(false))]);
    for recipient in ["alpha", "beta"] {
        let unit = project
            .units()
            .into_iter()
            .find(|u| u.plugin_name() == Some(recipient))
            .unwrap();
        let ctx = RenderCtx::for_unit(unit, &CODEX, &params);
        let lookup = RoleLookup::new(unit, &CODEX, &params, &[]);
        let render = |name| {
            let (_, file) = shared
                .files
                .select("codex")
                .find(|(path, _)| *path == Path::new(name))
                .unwrap();
            render_shared_markdown_scoped(file.unwrap(), &shared.root, &ctx, &lookup)
        };
        let CompanionRender::Emitted { bytes, .. } = render("who.md").unwrap() else {
            panic!("shared file was omitted");
        };
        assert_eq!(
            String::from_utf8(bytes).unwrap().trim_end(),
            format!("{recipient}/codex/false\nFrom shared source.")
        );
        assert!(matches!(render("hidden.md"), Err(WeftError::Render { .. })));
        assert!(matches!(
            render("gated.md"),
            Ok(CompanionRender::Omitted { .. })
        ));
    }
}

#[test]
fn lint_counts_shared_markdown_only_for_eligible_recipients() {
    for recipient in ["alpha", "bare"] {
        let fixture = Fixture::new(&format!(
            "{COLLECTION}parameters: {{tone: {{type: string, default: calm}}}}\nshared_resources: [{{from: resources/common, plugins: [{recipient}]}}]\n"
        ));
        fixture.write("resources/common/notes.md", "Tone {{ params.tone }}.\n");
        let project = fixture.load().unwrap();
        let findings = lint::run(&project, false, &|_| true);
        assert_eq!(
            findings
                .iter()
                .any(|d| d.rule() == &weaft_hosts::rules::WLT002 && d.message.contains("tone")),
            recipient == "bare",
            "{findings:?}"
        );
    }
}

#[cfg(unix)]
#[test]
fn source_overlapping_a_symlinked_plugins_dir_is_found_after_canonicalising() {
    let fixture = Fixture::new(
        "plugins_dir: link\nshared_resources: [{from: resources/common, plugins: [alpha]}]\n",
    );
    fixture.write(
        "resources/common/alpha/plugin.yaml",
        "version: 1.0.0\ndescription: Alpha.\nauthor: {name: Fixture}\n",
    );
    fixture.write("resources/common/file.md", "Visible.\n");
    std::os::unix::fs::symlink("resources/common", fixture.0.join("link")).unwrap();
    let error = fixture.load().unwrap_err();
    assert_eq!(
        error.to_string(),
        "shared_resources entry `resources/common`: overlaps reserved path `link`"
    );
}
