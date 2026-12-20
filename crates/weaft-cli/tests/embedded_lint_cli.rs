//! Embedded lint through the compiler CLI's normal build, preview, and lint entry points.

use assert_cmd::Command;
use serde_json::{Value, json};
use std::ffi::{OsStr, OsString};
use std::fs;
use std::path::PathBuf;

const PROJECT: &str = "name: fixture\nversion: 0.1.0\ntargets: {supported: [claude-code]}\n";
const COLLECTION: &str = concat!(
    "name: collection\nversion: 0.1.0\n",
    "targets: {supported: [claude-code, cursor, codex]}\nplugins_dir: plugins\n",
    "marketplace: {name: fixture-market, owner: {name: Fixture}}\n"
);

const PACKAGE_INFO: &str = "version: 1.0.0\ndescription: Reviews files.\nauthor: {name: Fixture}\n";

struct Fixture {
    root: PathBuf,
}

impl Fixture {
    fn new(tag: impl AsRef<OsStr>, manifest: &str) -> Self {
        let mut directory = OsString::from("weaft-embedded-");
        directory.push(tag);
        directory.push(format!("-{}", std::process::id()));
        let root = std::env::temp_dir().join(directory);
        drop(fs::remove_dir_all(&root));
        let fixture = Self { root };
        fixture.write("weaft.yaml", manifest);
        fixture
    }

    fn write(&self, path: &str, text: &str) {
        let path = self.root.join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }

    fn prompt(&self, path: &str, name: &str, fields: &str, body: &str) {
        self.write(
            path,
            &format!("---\nname: {name}\ndescription: Reviews files.\n{fields}---\n{body}\n"),
        );
    }

    fn cmd(&self, subcommand: &str) -> Command {
        let mut command = Command::cargo_bin("weaft").unwrap();
        command
            .current_dir(&self.root)
            .arg(subcommand)
            .arg("--manifest-path")
            .arg(self.root.join("weaft.yaml"));
        if subcommand == "build" {
            command.arg("--out").arg(self.root.join("output"));
        }
        command
    }

    fn lint(&self, args: &[&str], code: i32) -> String {
        let result = self.cmd("lint").args(args).assert().code(code);
        String::from_utf8(result.get_output().stderr.clone()).unwrap()
    }

    fn installed_json(&self, path: &str) -> Value {
        let bytes = fs::read(self.root.join("output").join(path)).unwrap();
        serde_json::from_slice(&bytes).unwrap()
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        drop(fs::remove_dir_all(&self.root));
    }
}

fn rule_lines<'a>(result: &'a str, rule: &str) -> Vec<&'a str> {
    let marker = format!("[{rule} ");
    result
        .lines()
        .filter(|line| line.contains(&marker))
        .collect()
}

fn message_and_context(line: &str) -> (&str, &str) {
    let (_, diagnostic) = line.split_once("]: ").expect("diagnostic rule prefix");
    let (message, context) = diagnostic.rsplit_once(" (").expect("diagnostic context");
    (message, context.strip_suffix(')').expect("closing context"))
}

fn has_warning(result: &str, rule: &str) -> bool {
    rule_lines(result, rule)
        .iter()
        .any(|line| line.starts_with("warning["))
}

#[test]
fn embedded_warnings_use_compiler_strictness_and_selector_precedence() {
    let fixture = Fixture::new("selectors", PROJECT);
    fixture.prompt(
        "skills/review.md",
        "review",
        "targets:\n  claude-code:\n    allowed_tools: [Read, Bash]\n",
        "Review files.",
    );
    fixture.prompt("agents/long.md", &"a".repeat(257), "", "Review files.");
    let strict = fixture.lint(&["--strict"], 0);
    for rule in ["WLC014", "WLS007"] {
        assert!(has_warning(&strict, rule), "missing {rule}\n{strict}");
    }
    assert!(!fixture.root.join("dist").exists());

    fixture.write(
        "weaft.yaml",
        &format!("{PROJECT}lint: {{rules: {{WLC: off, WLC014: error, WLS007: off}}}}\n"),
    );
    let promoted = fixture.lint(&[], 1);
    assert!(
        rule_lines(&promoted, "WLC014")
            .iter()
            .any(|line| line.starts_with("error[")),
        "{promoted}"
    );
    assert!(rule_lines(&promoted, "WLS007").is_empty(), "{promoted}");

    fixture.write(
        "weaft.yaml",
        &format!(
            "{PROJECT}lint:\n  rules: {{WLC014: error, WLS007: off}}\n  allow: {{WLC014: [skill:review]}}\n"
        ),
    );
    let allowed = fixture.lint(&["--strict"], 0);
    assert!(rule_lines(&allowed, "WLC014").is_empty(), "{allowed}");
    assert!(rule_lines(&allowed, "WLF001").is_empty(), "{allowed}");
}

#[test]
fn embedded_links_use_rendered_bytes_and_surviving_assets() {
    let fixture = Fixture::new("assets", PROJECT);
    fixture.prompt(
        "skills/review/SKILL.md",
        "review",
        "",
        "{% include 'fragments/review-links.md' %}",
    );
    fixture.write(
        "fragments/review-links.md",
        "[Included guide](./references/present.md) and [Missing guide](./references/absent.md).\n",
    );
    fixture.write("assets/references/present.md", "# Guide\n");
    let rendered = fixture.lint(&[], 0);
    let matches = rule_lines(&rendered, "WLX006");
    assert_eq!(matches.len(), 1, "{rendered}");
    assert!(matches[0].contains("absent.md"), "{rendered}");

    fixture.write(
        "assets/SKILL.md",
        "---\nname: review\ndescription: Reviews files.\n---\n[Included guide](./references/present.md).\n",
    );
    fixture.cmd("build").assert().success();
    let installed = fs::read_to_string(
        fixture
            .root
            .join("output/claude-code/skills/review/SKILL.md"),
    )
    .unwrap();
    assert!(installed.contains("present.md") && !installed.contains("absent.md"));
    let overwritten = fixture.lint(&[], 0);
    assert!(
        rule_lines(&overwritten, "WLX006").is_empty(),
        "{overwritten}"
    );
}

#[test]
fn authored_duplicates_can_be_suppressed_only_when_the_parser_accepts_them() {
    let fixture = Fixture::new("duplicate", PROJECT);
    let path = "skills/review.md";
    fixture.prompt(
        path,
        "review",
        "metadata: first\n'metadata': second\n",
        "Review files.",
    );
    let loaded = fixture.lint(&["--strict"], 0);
    assert!(has_warning(&loaded, "WLS010"), "{loaded}");
    assert!(
        loaded.contains("metadata") && loaded.contains(path),
        "{loaded}"
    );

    fixture.write(
        "weaft.yaml",
        &format!("{PROJECT}lint: {{rules: {{WLS010: off}}}}\n"),
    );
    let hidden = fixture.lint(&[], 0);
    assert!(rule_lines(&hidden, "WLS010").is_empty(), "{hidden}");
    fixture.cmd("build").assert().success();
    fixture.cmd("preview").assert().success();

    fixture.prompt(path, "review", "description: Duplicate.\n", "Review files.");
    let fatal = fixture.lint(&[], 1);
    assert!(
        fatal
            .replace("\n  │ ", "")
            .replace('\\', "/")
            .contains(path)
            && fatal.contains("duplicate field"),
        "{fatal}"
    );
    assert!(rule_lines(&fatal, "WLS010").is_empty(), "{fatal}");
}

#[cfg(unix)]
fn assert_literal_frontmatter_location(tag: &OsStr, skill: &str) {
    let fixture = Fixture::new(tag, PROJECT);
    fixture.prompt(
        skill,
        "review",
        "metadata: first\n'metadata': second\n",
        "Review files.",
    );

    let result = fixture.lint(&[], 0);
    let findings = rule_lines(&result, "WLS010");
    assert_eq!(findings.len(), 1, "{result}");
    assert_eq!(
        message_and_context(findings[0]).1,
        format!("review, {skill}:5:1"),
        "{result}"
    );
}

#[test]
#[cfg(unix)]
fn authored_frontmatter_keeps_literal_unix_path_components() {
    for (tag, skill) in [
        ("frontmatter-literal-skill", "skills/team\\review/SKILL.md"),
        ("frontmatter-literal\\checkout", "skills/review.md"),
    ] {
        assert_literal_frontmatter_location(OsStr::new(tag), skill);
    }
}

// APFS rejects non-UTF-8 file names with EILSEQ, so the tree cannot be built on macOS.
#[cfg(all(unix, not(target_os = "macos")))]
#[test]
fn authored_frontmatter_keeps_literal_path_in_non_utf8_checkout() {
    use std::os::unix::ffi::OsStrExt;

    assert_literal_frontmatter_location(
        OsStr::from_bytes(b"frontmatter-literal\\checkout\xff"),
        "skills/team\\review/SKILL.md",
    );
}

#[test]
fn authoring_can_check_source_names_and_representable_agent_fields() {
    let fixture = Fixture::new("authoring", PROJECT);
    fixture.prompt(
        "agents/source-stem.md",
        "emitted-name",
        "tools: [Read]\nmodel: sonnet\neffort: medium\nmaxTurns: 10\n",
        "Review files.",
    );
    fixture.write(
        "skills/review.md",
        "---\nname: review\ndescription: 'Reviews <files>.'\n---\nReview files.\n",
    );
    let defaults = fixture.lint(&[], 0);
    assert!(rule_lines(&defaults, "WLS012").is_empty(), "{defaults}");
    assert!(rule_lines(&defaults, "WLG007").is_empty(), "{defaults}");

    fixture.write(
        "weaft.yaml",
        &format!("{PROJECT}lint: {{profiles: [authoring]}}\n"),
    );
    let authoring = fixture.lint(&[], 0);
    for rule in ["WLS012", "WLG007"] {
        assert!(has_warning(&authoring, rule), "missing {rule}\n{authoring}");
    }
    assert!(rule_lines(&authoring, "WLG002").is_empty(), "{authoring}");
    assert!(authoring.contains("source-stem.md"), "{authoring}");

    fixture.prompt(
        "agents/contract-gap.md",
        "contract-gap",
        "tools: [Read]\neffort: medium\nmaxTurns: 10\n",
        "Review files.",
    );
    let incomplete = fixture.lint(&[], 0);
    let matches = rule_lines(&incomplete, "WLG002");
    assert_eq!(matches.len(), 1, "{incomplete}");
    assert!(
        matches[0].contains("contract-gap") && matches[0].contains("model"),
        "{incomplete}"
    );
}

#[test]
fn compiler_authoring_checks_the_effective_claude_agent_contract() {
    let fixture = Fixture::new(
        "authoring-effective",
        &format!("{PROJECT}lint: {{profiles: [authoring]}}\n"),
    );
    fixture.prompt(
        "agents/review.md",
        "review",
        "tools: [Agent]\nmodel: inherit\ntargets: {claude-code: {tools: [Read], model: sonnet}}\n",
        "Review files.",
    );
    let result = fixture.lint(&[], 0);
    let contract = rule_lines(&result, "WLG002");
    // ADR-0031 §3: Claude Code emits the `[Read]` override, so the base `[Agent]` grant is not checked.
    assert_eq!(contract.len(), 1, "{result}");
    assert!(
        contract.iter().any(|line| line.contains("inheriting")),
        "{result}"
    );
    assert!(
        !contract.iter().any(|line| line.contains("scoped")),
        "{result}"
    );
}

#[test]
fn filtered_lint_drops_merged_findings_with_a_known_excluded_owner() {
    let fixture = Fixture::new(
        "merge-filter",
        "name: collection\nversion: 0.1.0\ntargets: {supported: [codex]}\nplugins_dir: plugins\nmarketplace: {name: fixture-market, owner: {name: Fixture}}\nlint: {rules: {WLS014: error}}\n",
    );
    fixture.write("plugins/included/plugin.yaml", PACKAGE_INFO);
    fixture.prompt(
        "plugins/included/skills/guide.md",
        "guide",
        "",
        "Review files.",
    );
    fixture.prompt(
        "plugins/excluded/instructions/guide.md",
        "guide",
        "",
        "~~~text\nUnclosed.",
    );
    let all = fixture.lint(&[], 1);
    assert!(
        rule_lines(&all, "WLS014")[0].contains("[excluded]"),
        "{all}"
    );
    let filtered = fixture.lint(&["--plugin", "included"], 0);
    assert!(rule_lines(&filtered, "WLS014").is_empty(), "{filtered}");
}

#[test]
fn merged_findings_are_located_in_the_output_and_ignore_source_allowances() {
    let fixture = Fixture::new(
        "merge",
        concat!(
            "name: fixture\nversion: 0.1.0\ntargets: {supported: [codex]}\n",
            "lint: {allow: {WLS014: ['instruction:first', 'instruction:second']}}\n"
        ),
    );
    fixture.prompt("instructions/first.md", "first", "", "Review files.");
    fixture.prompt("instructions/second.md", "second", "", "~~~text\nUnclosed.");
    let merged = fixture.lint(&[], 0);
    let matches = rule_lines(&merged, "WLS014");
    assert_eq!(matches.len(), 1, "{merged}");
    assert!(
        matches[0].contains("AGENTS.md") && matches[0].contains("codex"),
        "{merged}"
    );
}

#[test]
fn render_failure_leaves_other_hosts_lintable() {
    let fixture = Fixture::new(
        "failed-host",
        "name: fixture\nversion: 0.1.0\ntargets: {supported: [cursor, claude-code]}\n",
    );
    fixture.prompt(
        "skills/review.md",
        "review",
        "",
        "{% if host.id == 'cursor' %}{{ absent }}{% else %}\n~~~text\nUnclosed.{% endif %}",
    );
    let result = fixture.lint(&[], 1);
    assert!(!rule_lines(&result, "WLT001").is_empty(), "{result}");
    assert!(has_warning(&result, "WLS014"), "{result}");
}

#[test]
fn compiler_can_lint_generated_hook_settings() {
    let fixture = Fixture::new(
        "hooks",
        &format!(
            "{PROJECT}settings:\n  hooks:\n    PreToolUse:\n      - matcher: '['\n        hooks: [{{type: command, command: 'true'}}]\n"
        ),
    );
    let linted = fixture.lint(&["--strict"], 0);
    assert!(has_warning(&linted, "WLH001"), "{linted}");
    fixture.cmd("preview").assert().success();
    fixture.cmd("build").assert().success();
}

fn collection(tag: &str) -> Fixture {
    let fixture = Fixture::new(tag, COLLECTION);
    for plugin in ["caller", "audit", "other"] {
        fixture.write(&format!("plugins/{plugin}/plugin.yaml"), PACKAGE_INFO);
    }
    fixture.prompt(
        "plugins/caller/agents/dispatch.md",
        "dispatch",
        "tools: ['Agent(audit:check)']\n",
        "Delegate file review.",
    );
    fixture.prompt(
        "plugins/caller/skills/guide.md",
        "guide",
        "",
        "Review files.",
    );
    fixture.prompt(
        "plugins/audit/agents/check.md",
        "check",
        "",
        "Review files.",
    );
    fixture.prompt(
        "plugins/other/agents/misc.md",
        "misc",
        "tools: [Bash]\n",
        "Review files.",
    );
    fixture
}

#[test]
fn a_known_sibling_stays_visible_to_filtered_lint_and_error_selection_is_lint_only() {
    let fixture = collection("dependency-finding");
    let caller = fixture.lint(&["--plugin", "caller"], 0);
    assert!(has_warning(&caller, "WLP016"), "{caller}");
    assert!(rule_lines(&caller, "WLC014").is_empty(), "{caller}");

    let other = fixture.lint(&["--plugin", "other"], 0);
    assert!(has_warning(&other, "WLC014"), "{other}");
    assert!(rule_lines(&other, "WLP016").is_empty(), "{other}");

    fixture.write(
        "weaft.yaml",
        &format!("{COLLECTION}lint: {{rules: {{WLP016: error}}}}\n"),
    );
    let promoted = fixture.lint(&["--plugin", "caller"], 1);
    assert!(
        rule_lines(&promoted, "WLP016")[0].starts_with("error["),
        "{promoted}"
    );
    fixture
        .cmd("preview")
        .args(["--plugin", "caller", "--target", "claude-code"])
        .assert()
        .success();
    fixture
        .cmd("build")
        .args(["--plugin", "caller"])
        .assert()
        .success();
}

#[test]
fn dependencies_only_emit_in_claude_and_filtered_lint_retains_available_siblings() {
    let fixture = collection("dependency-declaration");
    fixture.write(
        "plugins/caller/plugin.yaml",
        &format!("{PACKAGE_INFO}dependencies: [audit, external@shared-tools]\n"),
    );
    fixture.write(
        "plugins/other/plugin.yaml",
        &format!("{PACKAGE_INFO}dependencies: []\n"),
    );
    fixture.write("plugins/deps-only/plugin.yaml", "dependencies: [audit]\n");
    fixture.cmd("build").assert().success();
    let claude = "claude-code/plugins/caller/.claude-plugin/plugin.json";
    assert_eq!(
        fixture.installed_json(claude)["dependencies"],
        json!(["audit", "external@shared-tools"])
    );
    for path in [
        "claude-code/plugins/audit/.claude-plugin/plugin.json",
        "claude-code/plugins/other/.claude-plugin/plugin.json",
        "cursor/plugins/caller/.cursor-plugin/plugin.json",
        "codex/plugins/caller/.codex-plugin/plugin.json",
    ] {
        assert!(
            fixture.installed_json(path).get("dependencies").is_none(),
            "{path}"
        );
    }
    assert!(
        !fixture
            .root
            .join("output/claude-code/plugins/deps-only/.claude-plugin/plugin.json")
            .exists()
    );
    let filtered = fixture.lint(&["--plugin", "caller"], 0);
    assert!(rule_lines(&filtered, "WLP016").is_empty(), "{filtered}");

    fixture.write(
        "plugins/audit/plugin.yaml",
        &format!("{PACKAGE_INFO}targets: {{supported: [cursor]}}\n"),
    );
    let excluded = fixture.lint(&["--plugin", "caller"], 0);
    assert!(has_warning(&excluded, "WLP016"), "{excluded}");
}

#[test]
fn portable_skill_checks_require_opt_in_and_keep_compiler_warning_severity() {
    let fixture = Fixture::new("portable", PROJECT);
    fixture.write(
        "skills/review.md",
        &format!(
            "---\nname: review\ndescription: {}\n---\nReview files.\n",
            "Reviews files. ".repeat(70).trim_end()
        ),
    );
    let defaults = fixture.lint(&["--strict"], 0);
    assert!(rule_lines(&defaults, "WLA005").is_empty(), "{defaults}");

    fixture.write(
        "weaft.yaml",
        &format!("{PROJECT}lint: {{profiles: [portable]}}\n"),
    );
    let portable = fixture.lint(&["--strict"], 0);
    assert!(has_warning(&portable, "WLA005"), "{portable}");
    assert!(rule_lines(&portable, "WLS009").is_empty(), "{portable}");
}

#[test]
fn disabling_the_compiler_token_budget_does_not_unmask_the_same_native_budget() {
    let fixture = Fixture::new("budget-dedup", PROJECT);
    fixture.prompt("skills/review.md", "review", "", &" a".repeat(8_100));
    let defaults = fixture.lint(&[], 0);
    assert!(has_warning(&defaults, "WLB001"), "{defaults}");
    assert!(rule_lines(&defaults, "WLB005").is_empty(), "{defaults}");

    fixture.write(
        "weaft.yaml",
        &format!("{PROJECT}lint: {{rules: {{WLB001: off}}}}\n"),
    );
    let hidden = fixture.lint(&["--strict"], 0);
    for rule in ["WLB001", "WLB005"] {
        assert!(rule_lines(&hidden, rule).is_empty(), "{hidden}");
    }
}

#[test]
fn dependency_references_must_be_well_formed_and_unique_in_the_home_marketplace() {
    let fixture = collection("dependency-reference");
    for (entries, error) in [
        ("audit@two@three", "invalid dependency"),
        ("audit, audit@fixture-market", "duplicate dependency"),
    ] {
        fixture.write(
            "plugins/caller/plugin.yaml",
            &format!("{PACKAGE_INFO}dependencies: [{entries}]\n"),
        );
        let stderr = fixture.lint(&["--plugin", "other"], 1);
        assert!(stderr.contains(error), "{stderr}");
    }
}

#[test]
fn links_to_unclassified_files_use_the_complete_emitted_inventory() {
    let fixture = Fixture::new(
        "unclassified-link",
        &format!(
            "{PROJECT}mcp_servers: {{demo: {{command: echo}}}}\nlint: {{rules: {{WLX006: error}}}}\n"
        ),
    );
    fixture.prompt(
        "instructions/link.md",
        "link",
        "",
        "[MCP settings](.mcp.json)",
    );
    fixture.cmd("build").assert().success();
    assert!(fixture.root.join("output/claude-code/.mcp.json").is_file());
    let result = fixture.lint(&[], 0);
    assert!(rule_lines(&result, "WLX006").is_empty(), "{result}");
}

#[test]
fn authoring_checks_a_directory_skills_source_phases_before_rendering() {
    let fixture = Fixture::new(
        "source-phases",
        &format!("{PROJECT}lint: {{profiles: [authoring]}}\n"),
    );
    fixture.prompt(
        "skills/review/SKILL.md",
        "review",
        "",
        "{% include 'phases/review.md' %}",
    );
    fixture.write("skills/review/phases/review.md", &"A line.\n".repeat(401));
    let oversized = fixture.lint(&[], 0);
    assert!(
        rule_lines(&oversized, "WLG005")
            .iter()
            .any(|line| { line.contains("phases/review.md") && line.contains("400 lines") }),
        "{oversized}"
    );

    fixture.write("skills/review/phases/review.md", &"A line.\n".repeat(400));
    let within_limit = fixture.lint(&[], 0);
    assert!(
        rule_lines(&within_limit, "WLG005").is_empty(),
        "{within_limit}"
    );
}

fn companion_hook(tag: &str, relative: &str) -> Fixture {
    let member = format!("skills/review/{relative}");
    let fixture = Fixture::new(
        tag,
        &format!(
            "{PROJECT}settings:\n  hooks:\n    PreToolUse:\n      - matcher: Bash\n        hooks:\n          - type: command\n            shell: bash\n            command: '\"${{CLAUDE_PROJECT_DIR}}/{member}\"'\n"
        ),
    );
    fixture.prompt("skills/authored/SKILL.md", "review", "", "Review files.");
    fixture.write(
        &format!("skills/authored/{relative}"),
        "#!/bin/sh\nexit 0\n",
    );
    fixture
}

#[test]
fn directly_invoked_executable_companion_has_no_embedded_hook_warning() {
    let fixture = companion_hook("companion-hook-executable", "scripts/check");
    let result = fixture.lint(&[], 0);
    assert!(rule_lines(&result, "WLH002").is_empty(), "{result}");
    fixture.cmd("build").assert().success();
    assert!(
        fixture
            .root
            .join("output/claude-code/skills/review/scripts/check")
            .is_file()
    );
    assert_eq!(
        fixture.installed_json("claude-code/.claude/settings.json")["hooks"]["PreToolUse"][0]["hooks"]
            [0]["command"],
        "\"${CLAUDE_PROJECT_DIR}/skills/review/scripts/check\""
    );
}

#[test]
fn non_executable_companion_keeps_settings_primary_and_identifies_related_authored_file() {
    let fixture = companion_hook("companion-hook-0644", "helpers/check");
    let result = fixture.lint(&[], 0);
    let lines = rule_lines(&result, "WLH002");
    assert_eq!(lines.len(), 1, "{result}");
    let (message, location) = message_and_context(lines[0]);
    assert_eq!(location, "settings → claude-code, weaft.yaml", "{result}");
    assert_eq!(
        message,
        "PreToolUse[0].hooks[0]: direct hook script `skills/review/helpers/check` has no Unix execute bit",
        "{result}"
    );
    let related = result
        .lines()
        .skip_while(|line| *line != lines[0])
        .nth(1)
        .and_then(|line| line.strip_prefix("  help: "))
        .expect("separate help attached to the hook finding");
    for path in [
        "skills/review/helpers/check",
        "skills/authored/helpers/check",
    ] {
        assert!(
            related
                .split(|c: char| !(c.is_ascii_alphanumeric() || "/._-".contains(c)))
                .any(|token| token == path),
            "{result}"
        );
    }
}

#[test]
fn rendered_and_authored_companion_findings_use_the_companions_authored_path() {
    let fixture = Fixture::new(
        "prose-companion-attribution",
        &format!("{PROJECT}lint: {{profiles: [authoring]}}\n"),
    );
    fixture.prompt(
        "skills/authored/SKILL.md",
        "review",
        "",
        "Review files.\n{% if false %}\nRead [the guide](references/rendered.md).\n{% endif %}",
    );
    fixture.write(
        "skills/authored/phases/rendered.md",
        "{% for i in range(401) %}Review one file.\n{% endfor %}",
    );
    fixture.write(
        "skills/authored/references/rendered.md",
        "{% for i in range(101) %}Review one file.\n{% endfor %}",
    );
    fixture.write(
        "skills/authored/references/long.md",
        &"Review one file.\n".repeat(101),
    );
    let result = fixture.lint(&[], 0);
    let findings = rule_lines(&result, "WLG005");
    for (expected_message, expected_context) in [
        (
            "Phase `phases/rendered.md` exceeds 400 lines",
            "review → claude-code, skills/authored/phases/rendered.md",
        ),
        (
            "Reference `references/rendered.md` exceeds 100 lines and needs a contents list near the top",
            "review → claude-code, skills/authored/references/rendered.md",
        ),
        (
            "Reference `references/rendered.md` is unreferenced by the skill and its companion files",
            "review → claude-code, skills/authored/references/rendered.md",
        ),
        (
            "Reference `references/long.md` exceeds 100 lines and needs a contents list near the top",
            "review, skills/authored/references/long.md",
        ),
        (
            "Reference `references/long.md` is unreferenced by the skill and its companion files",
            "review, skills/authored/references/long.md",
        ),
    ] {
        assert_eq!(
            findings
                .iter()
                .filter(|line| message_and_context(line) == (expected_message, expected_context))
                .count(),
            1,
            "{expected_message} ({expected_context})\n{result}"
        );
    }
}

#[test]
#[cfg(unix)]
fn authored_companion_location_preserves_literal_unix_backslashes() {
    for (tag, skill) in [
        ("literal-skill-directory", "skills/team\\review"),
        ("literal\\project-directory", "skills/review"),
    ] {
        let fixture = Fixture::new(tag, &format!("{PROJECT}lint: {{profiles: [authoring]}}\n"));
        let companion = format!("{skill}/references/guide.md");
        fixture.prompt(&format!("{skill}/SKILL.md"), "review", "", "Review files.");
        fixture.write(&companion, "Review one file.\n");

        let result = fixture.lint(&[], 0);
        let findings = rule_lines(&result, "WLG005");
        for expected in [
            format!("review, {companion}"),
            format!("review → claude-code, {companion}"),
        ] {
            assert_eq!(
                findings
                    .iter()
                    .filter(|line| message_and_context(line).1 == expected)
                    .count(),
                1,
                "{tag}: {expected}\n{result}"
            );
        }
        assert_eq!(findings.len(), 2, "{tag}\n{result}");
    }
}

#[test]
#[cfg(unix)]
fn rendered_parent_location_and_sourcemap_preserve_literal_unix_backslashes() {
    let fixture = Fixture::new(
        "literal-parent-provenance",
        &format!("{PROJECT}lint: {{profiles: [authoring]}}\n"),
    );
    let skill = "skills/team\\review/SKILL.md";
    fixture.prompt(skill, "review", "", &"Review one file.\n".repeat(501));

    let result = fixture.lint(&[], 0);
    let findings = rule_lines(&result, "WLG005");
    assert_eq!(findings.len(), 1, "{result}");
    assert_eq!(
        message_and_context(findings[0]).1,
        format!("review → claude-code, {skill}"),
        "{result}"
    );

    fixture.cmd("build").arg("--sourcemap").assert().success();
    let map = fixture.installed_json(".weaft/claude-code.sourcemap.json");
    let entry = map["files"]
        .as_array()
        .unwrap()
        .iter()
        .find(|entry| entry["path"] == "skills/review/SKILL.md")
        .expect("emitted parent skill entry");
    assert_eq!(
        entry["sources"],
        json!([{ "artifact": "review", "kind": "skill", "source_path": skill }])
    );
}

#[test]
fn legacy_asset_finding_keeps_its_emitted_path_without_authored_provenance() {
    let fixture = Fixture::new(
        "legacy-asset-attribution",
        &format!("{PROJECT}lint: {{profiles: [authoring]}}\n"),
    );
    fixture.prompt("skills/authored/SKILL.md", "review", "", "Review files.");
    fixture.write(
        "assets/references/legacy.md",
        &"Review one file.\n".repeat(101),
    );
    let result = fixture.lint(&[], 0);
    let findings = rule_lines(&result, "WLG005");
    assert_eq!(findings.len(), 2, "{result}");
    for expected in [
        "Reference `references/legacy.md` exceeds 100 lines and needs a contents list near the top",
        "Reference `references/legacy.md` is unreferenced by the skill and its companion files",
    ] {
        let location = findings
            .iter()
            .map(|line| message_and_context(line))
            .find_map(|(message, location)| (message == expected).then_some(location))
            .unwrap_or_else(|| panic!("Missing {expected}\n{result}"));
        assert_eq!(
            location, "skills/review/references/legacy.md → claude-code",
            "{result}"
        );
    }
}

#[test]
fn authored_only_collection_companion_retains_plugin_and_skill_context() {
    let fixture = Fixture::new(
        "authored-collection-companion",
        &format!(
            "{}lint: {{profiles: [authoring]}}\n",
            COLLECTION.replace("claude-code, cursor, codex", "claude-code")
        ),
    );
    fixture.write("plugins/package-unit/plugin.yaml", PACKAGE_INFO);
    let source = "plugins/package-unit/skills/input-directory/phases/source-only.md";
    fixture.prompt(
        "plugins/package-unit/skills/input-directory/SKILL.md",
        "logical-skill",
        "",
        "Review files.",
    );
    fixture.write(
        source,
        &format!(
            "{{% if false %}}\n{}{{% endif %}}\nShort phase.\n",
            "Long phase.\n".repeat(401)
        ),
    );

    let result = fixture.lint(&[], 0);
    let findings = rule_lines(&result, "WLG005");
    assert_eq!(findings.len(), 1, "{result}");
    let (message, location) = message_and_context(findings[0]);
    assert_eq!(
        message, "[package-unit] Phase `phases/source-only.md` exceeds 400 lines",
        "{result}"
    );
    assert_eq!(location, format!("logical-skill, {source}"), "{result}");
    let build = fixture
        .cmd("build")
        .args(["--target", "claude-code"])
        .assert()
        .success();
    let member =
        "output/claude-code/plugins/package-unit/skills/logical-skill/phases/source-only.md";
    let contents = fs::read_to_string(fixture.root.join(member)).unwrap();
    assert_eq!(contents.trim(), "Short phase.", "{:?}", build.get_output());
}

#[test]
fn parent_skill_finding_retains_the_parent_authored_path() {
    let fixture = Fixture::new(
        "parent-skill-attribution",
        &format!("{PROJECT}lint: {{profiles: [authoring]}}\n"),
    );
    fixture.prompt(
        "skills/authored/SKILL.md",
        "review",
        "",
        &"Review one file.\n".repeat(501),
    );
    let result = fixture.lint(&[], 0);
    let lines = rule_lines(&result, "WLG005");
    assert!(
        lines.iter().any(|line| {
            let (message, location) = message_and_context(line);
            message.contains("Keep the skill")
                && location == "review → claude-code, skills/authored/SKILL.md"
        }),
        "{result}"
    );
}
