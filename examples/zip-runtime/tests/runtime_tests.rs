//! File-mode runtime tests. The embedded cases run in the native release matrix.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::OnceLock;

fn runtime() -> Command {
    Command::new(env!("CARGO_BIN_EXE_weaft-zip-runtime"))
}

fn workspace() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .unwrap()
}

fn compiler() -> &'static Path {
    static COMPILER: OnceLock<PathBuf> = OnceLock::new();
    COMPILER.get_or_init(|| {
        if let Some(path) = std::env::var_os("WEAFT_TEST_COMPILER") {
            return PathBuf::from(path).canonicalize().unwrap();
        }
        let workspace = workspace();
        let target = workspace.join("target/zip-runtime-test-compiler");
        let output = Command::new(env!("CARGO"))
            .current_dir(workspace)
            .args(["build", "--locked", "-p", "weaft-cli", "--target-dir"])
            .arg(&target)
            .output()
            .unwrap();
        assert_success(&output);
        target
            .join("debug")
            .join(format!("weaft{}", std::env::consts::EXE_SUFFIX))
    })
}

fn assert_success(output: &Output) {
    assert!(
        output.status.success(),
        "exit {}\nstdout: {}\nstderr: {}",
        output.status,
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
}

fn bundle(project: &Path, archive: &Path) {
    let output = Command::new(compiler())
        .arg("bundle-source")
        .arg(project)
        .arg("--out")
        .arg(archive)
        .output()
        .unwrap();
    assert_success(&output);
}

struct ActiveApp {
    app_dir: PathBuf,
    scratch: tempfile::TempDir,
}

impl ActiveApp {
    fn new() -> Self {
        let scratch = tempfile::tempdir().unwrap();
        let app_dir = scratch.path().join("app");
        fs::create_dir_all(app_dir.join("active")).unwrap();
        fs::write(app_dir.join("active/AGENTS.md"), b"previously active").unwrap();
        Self { app_dir, scratch }
    }

    fn assert_failed_without_publishing(&self, output: &Output) -> String {
        let stderr = String::from_utf8(output.stderr.clone()).unwrap();
        assert_eq!(output.status.code(), Some(1), "{stderr}");
        assert!(output.stdout.is_empty(), "stderr: {stderr}");
        assert!(!stderr.trim().is_empty(), "failure must have a diagnostic");
        assert_eq!(names(&self.app_dir), ["active"]);
        assert_eq!(names(&self.app_dir.join("active")), ["AGENTS.md"]);
        assert_eq!(
            fs::read(self.app_dir.join("active/AGENTS.md")).unwrap(),
            b"previously active"
        );
        stderr
    }

    fn run_host(&self, bytes: &[u8]) -> Output {
        let archive = self.scratch.path().join("host.zip");
        fs::write(&archive, bytes).unwrap();
        runtime()
            .arg("host")
            .arg(archive)
            .arg(&self.app_dir)
            .output()
            .unwrap()
    }

    fn assert_host_archive_rejected(&self, bytes: &[u8], member: &str) {
        let output = self.run_host(bytes);
        let stderr = self.assert_failed_without_publishing(&output);
        assert!(stderr.contains(member), "missing member {member}: {stderr}");
    }
}

fn names(path: &Path) -> Vec<String> {
    let mut names: Vec<_> = fs::read_dir(path)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .collect();
    names.sort();
    names
}

#[test]
fn valid_nonempty_host_extracts_siblings_with_a_shared_implicit_parent() {
    let app = ActiveApp::new();
    let output = app.run_host(include_bytes!("fixtures/valid.zip"));
    let host = handed_off_host(&output, &app.app_dir);
    assert_eq!(names(&host), ["rules"]);
    assert_eq!(names(&host.join("rules")), ["a.md", "b.md"]);
    assert_eq!(fs::read(host.join("rules/a.md")).unwrap(), b"first");
    assert_eq!(fs::read(host.join("rules/b.md")).unwrap(), b"second");
}

#[test]
fn duplicate_archive_file_does_not_change_active_tree_or_leave_staging() {
    ActiveApp::new().assert_host_archive_rejected(include_bytes!("fixtures/duplicate.zip"), "a.md");
}

#[test]
fn file_directory_archive_alias_does_not_change_active_tree_or_leave_staging() {
    ActiveApp::new()
        .assert_host_archive_rejected(include_bytes!("fixtures/file-directory-alias.zip"), "rules");
}

#[test]
fn case_aliased_directories_are_rejected_on_case_insensitive_destination() {
    let app = ActiveApp::new();
    let probe = app.app_dir.join("probefile");
    fs::write(&probe, b"probe").unwrap();
    let case_insensitive = app.app_dir.join("PROBEFILE").is_file();
    fs::remove_file(probe).unwrap();
    if case_insensitive {
        app.assert_host_archive_rejected(include_bytes!("fixtures/case-alias.zip"), "Rules");
    }
}

fn handed_off_host(output: &Output, app_dir: &Path) -> PathBuf {
    assert_success(output);
    let stdout = std::str::from_utf8(&output.stdout).unwrap();
    let path = Path::new(stdout.lines().next().unwrap());
    assert_eq!(stdout.lines().count(), 1, "{stdout:?}");
    assert!(path.is_absolute() && path.is_dir(), "{path:?}");
    let path = path.canonicalize().unwrap();
    let app_dir = app_dir.canonicalize().unwrap();
    assert!(path != app_dir && path.starts_with(&app_dir), "{path:?}");
    path
}

fn assert_empty_host(output: &Output, app_dir: &Path) {
    let host = handed_off_host(output, app_dir);
    assert!(names(&host).is_empty(), "the dropped host must be empty");
}

#[test]
fn both_file_modes_handoff_an_empty_directory_when_the_target_drops_everything() {
    let scratch = tempfile::tempdir().unwrap();
    let root = scratch.path();
    let project = workspace().join("crates/weaft-cli/tests/fixtures/zip/antigravity");
    let build_output = Command::new(compiler())
        .args([
            "build",
            "--zip",
            "--target",
            "antigravity",
            "--manifest-path",
        ])
        .arg(&project)
        .arg("--out")
        .arg(root)
        .output()
        .unwrap();
    assert_success(&build_output);
    let host_app = root.join("host-app");
    let source_app = root.join("source-app");
    fs::create_dir(&host_app).unwrap();
    fs::create_dir(&source_app).unwrap();

    let output = runtime()
        .arg("host")
        .arg(root.join("antigravity.zip"))
        .arg(&host_app)
        .output()
        .unwrap();
    assert_empty_host(&output, &host_app);

    let source_archive = root.join("source.zip");
    bundle(&project, &source_archive);
    let output = runtime()
        .arg("source")
        .arg(source_archive)
        .arg(compiler())
        .arg("antigravity")
        .arg(&source_app)
        .output()
        .unwrap();
    assert_empty_host(&output, &source_app);
}

#[test]
fn source_build_failure_surfaces_compiler_diagnostics_and_discards_staging() {
    let app = ActiveApp::new();
    let root = app.scratch.path();
    let project = root.join("project");
    fs::create_dir_all(project.join("instructions")).unwrap();
    fs::write(
        project.join("weaft.yaml"),
        "name: codex-test\nversion: 0.1.0\ntargets: {supported: [codex]}\n",
    )
    .unwrap();
    fs::write(
        project.join("instructions/rules.md"),
        format!(
            "---\nname: rules\ndescription: Test rules.\n---\n{}\n",
            "x".repeat(40_000)
        ),
    )
    .unwrap();
    let archive = root.join("source.zip");
    bundle(&project, &archive);

    let output = runtime()
        .arg("source")
        .arg(archive)
        .arg(compiler())
        .arg("codex")
        .arg(&app.app_dir)
        .output()
        .unwrap();
    let stderr = app.assert_failed_without_publishing(&output);
    assert!(stderr.contains("WLB003"), "{stderr}");
}
