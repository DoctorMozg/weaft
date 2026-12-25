//! The candidate project, its helpers and the checks on its output.

use super::*;

pub(super) const MANIFEST: &str = "weaft.yaml";
pub(super) const AGENT: &str = "plugins/review-kit/agents/reviewer.md";
pub(super) const SKILL: &str = "plugins/review-kit/skills/review/SKILL.md";
pub(super) const PACKAGE_MANIFEST: &str = "plugins/review-kit/plugin.yaml";
pub(super) const HOOK: &str = "plugins/review-kit/hooks/hooks.json";
pub(super) const SIDECAR: &str = ".weaft/antigravity.sourcemap.json";
pub(super) const HOST_ZIP: &str = "antigravity.zip";

pub(super) struct Fixture {
    _tmp: tempfile::TempDir,
    pub(super) root: PathBuf,
    pub(super) out: PathBuf,
    pub(super) zip: PathBuf,
}

impl Fixture {
    pub(super) fn new() -> Self {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("source");
        let authored =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/antigravity_candidate");
        for (path, bytes) in tree(&authored) {
            write(&root.join(path), bytes);
        }
        Self {
            root,
            out: tmp.path().join("dist"),
            zip: tmp.path().join("archives"),
            _tmp: tmp,
        }
    }

    pub(super) fn edit(&self, path: &str, update: impl FnOnce(String) -> String) {
        let path = self.root.join(path);
        let text = fs::read_to_string(&path).unwrap();
        fs::write(path, update(text)).unwrap();
    }

    pub(super) fn run(&self, args: &[&str]) -> Output {
        invoke(&self.root, args)
    }

    pub(super) fn build(&self, args: &[&str]) -> Output {
        let mut command = vec!["build", "--out", self.out.to_str().unwrap()];
        command.extend_from_slice(args);
        self.run(&command)
    }

    pub(super) fn zip(&self, output: &Path, args: &[&str]) -> Output {
        let mut command = vec![
            "build",
            "--zip",
            "--target",
            CANDIDATE.id,
            "--out",
            output.to_str().unwrap(),
        ];
        command.extend_from_slice(args);
        self.run(&command)
    }

    pub(super) fn lint(&self, lookup: TargetLookup, args: &[&str]) -> (ExitCode, Vec<Diagnostic>) {
        let mut command = vec!["lint"];
        command.extend_from_slice(args);
        let cli = parse(&self.root, &command);
        let Command::Lint(args) = cli.command else {
            unreachable!()
        };
        lint::run_with_targets(&cli.manifest_path, &args, lookup).unwrap()
    }

    pub(super) fn seed(&self) -> Published {
        expect_exit(&self.build(&["--target", CANDIDATE.id, "--sourcemap"]), 0);
        expect_exit(&self.zip(&self.zip, &[]), 0);
        let tree = tree(&self.out.join(CANDIDATE.id));
        let sidecar = fs::read(self.out.join(SIDECAR)).unwrap();
        let zip = fs::read(self.zip.join(HOST_ZIP)).unwrap();
        assert!(tree.contains_key(Path::new("plugins/review-kit/plugin.json")));
        assert!(zip_members(&zip).contains_key("plugins/review-kit/plugin.json"));
        let map: serde_json::Value = serde_json::from_slice(&sidecar).unwrap();
        assert_eq!(map["version"], 1);
        Published { tree, sidecar, zip }
    }
}

pub(super) struct Published {
    pub(super) tree: BTreeMap<PathBuf, Vec<u8>>,
    pub(super) sidecar: Vec<u8>,
    pub(super) zip: Vec<u8>,
}

impl Published {
    pub(super) fn expect_directory_preserved(&self, fixture: &Fixture) {
        assert_eq!(tree(&fixture.out.join(CANDIDATE.id)), self.tree);
        assert_eq!(fs::read(fixture.out.join(SIDECAR)).unwrap(), self.sidecar);
        assert!(fixture.out.join("claude-code").join(SKILL).is_file());
    }

    pub(super) fn expect_zip_preserved(
        &self,
        fixture: &Fixture,
        args: &[&str],
        rule: &str,
        fragments: &[&str],
    ) {
        let run = fixture.zip(&fixture.zip, args);
        expect_exit(&run, 1);
        assert_error(&run, rule, fragments);
        assert_eq!(fs::read(fixture.zip.join(HOST_ZIP)).unwrap(), self.zip);
        let fresh = fixture.zip.join("fresh");
        let run = fixture.zip(&fresh, args);
        expect_exit(&run, 1);
        assert_error(&run, rule, fragments);
        assert!(!fresh.join(HOST_ZIP).exists());
    }
}

pub(super) fn write(path: &Path, contents: impl AsRef<[u8]>) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, contents).unwrap();
}

pub(super) fn tree(root: &Path) -> BTreeMap<PathBuf, Vec<u8>> {
    walkdir::WalkDir::new(root)
        .into_iter()
        .map(Result::unwrap)
        .filter(|entry| entry.file_type().is_file())
        .map(|entry| {
            let path = entry.path();
            (
                path.strip_prefix(root).unwrap().to_owned(),
                fs::read(path).unwrap(),
            )
        })
        .collect()
}

/// Inspect the actual stored members, including the permissions recorded in the central directory.
pub(super) fn zip_members(bytes: &[u8]) -> BTreeMap<String, (Vec<u8>, u32)> {
    let archive = rawzip::ZipArchive::from_slice(bytes).unwrap();
    let mut entries = archive.entries();
    let mut members = BTreeMap::new();
    while let Some(entry) = entries.next_entry().unwrap() {
        if entry.is_dir() {
            continue;
        }
        let path = entry
            .file_path()
            .try_normalize()
            .unwrap()
            .as_ref()
            .to_owned();
        assert_eq!(entry.compression_method(), rawzip::CompressionMethod::STORE);
        let data = archive
            .get_entry(entry.wayfinder())
            .unwrap()
            .data()
            .to_vec();
        assert!(
            members
                .insert(path, (data, (entry.external_attributes() >> 16) & 0o777))
                .is_none()
        );
    }
    members
}

pub(super) fn expect_exit(run: &Output, code: i32) {
    assert_eq!(run.status.code(), Some(code), "{run:?}");
}

pub(super) fn stdout(run: &Output) -> &str {
    std::str::from_utf8(&run.stdout).unwrap()
}

pub(super) fn stderr(run: &Output) -> String {
    std::str::from_utf8(&run.stderr).unwrap().replace('\\', "/")
}

pub(super) fn assert_error(run: &Output, rule: &str, fragments: &[&str]) {
    let text = stderr(run);
    let prefix = format!("error[{rule} ");
    let matching: Vec<_> = text
        .lines()
        .filter(|line| {
            line.starts_with(&prefix) && fragments.iter().all(|fragment| line.contains(fragment))
        })
        .collect();
    assert_eq!(matching.len(), 1, "{rule} {fragments:?}\n{text}");
}

pub(super) fn assert_lint_error(
    diags: &[Diagnostic],
    rule: &Rule,
    source: &str,
    artifact: &str,
    subject: &str,
) {
    let matching: Vec<_> = diags
        .iter()
        .filter(|d| d.rule() == rule && d.host.as_deref() == Some(CANDIDATE.id))
        .filter(|d| {
            d.artifact.as_ref().is_some_and(|a| a.name == artifact) && d.message.contains(subject)
        })
        .collect();
    assert_eq!(matching.len(), 1, "{diags:#?}");
    let diag = matching[0];
    assert!(diag.is_error(), "{diag:?}");
    assert_eq!(diag.plugin.as_deref(), Some("review-kit"));
    assert_eq!(diag.location.as_ref().unwrap().replace('\\', "/"), source);
}

pub(super) fn assert_tokens(run: &Output, invalid: bool) {
    expect_exit(run, i32::from(invalid));
    let rows = stdout(run);
    let (_, remainder) = rows.split_once("Antigravity (antigravity):").unwrap();
    let (agy, claude) = remainder.split_once("Claude Code (claude-code):").unwrap();
    assert_eq!(
        agy.contains("[review-kit] reviewer (subagent)"),
        !invalid,
        "{rows}"
    );
    assert!(agy.contains("[review-kit] z-valid (subagent)"), "{rows}");
    assert!(agy.contains("[review-kit] review:"), "{rows}");
    assert!(claude.contains("[review-kit] review:"), "{rows}");
    assert!(
        rows.contains("token counts are tokenizer approximations"),
        "{rows}"
    );
}
