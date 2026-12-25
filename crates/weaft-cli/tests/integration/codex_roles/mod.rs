//! Codex role inventory through the public CLI.

mod companion_discovery_tokens;
mod companion_role_lookup;
mod dependency_only_roles;
mod description_and_shadowed_roles;
mod failed_entry_anchors;
mod hook_only_roles;
mod package_gates;
mod package_roles;
mod reached_role_lint;
mod reached_role_overrides;
mod unreachable_and_rejected_roles;

use crate::support::weaft;

use std::collections::BTreeMap;

use std::fs;

use std::path::{Path, PathBuf};

use std::process::Output;

use weaft_hosts::capability::CODEX;

use weaft_hosts::tokens;

fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/port_codex_roles")
        .join(name)
}

fn run(project: &Path, args: &[&str]) -> Output {
    weaft()
        .args(args)
        .arg("--manifest-path")
        .arg(project)
        .output()
        .unwrap()
}

fn stderr(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).replace('\\', "/")
}

fn copy_tree(source: &Path, dest: &Path) {
    fs::create_dir_all(dest).unwrap();
    for entry in fs::read_dir(source).unwrap() {
        let entry = entry.unwrap();
        let target = dest.join(entry.file_name());
        if entry.file_type().unwrap().is_dir() {
            copy_tree(&entry.path(), &target);
        } else {
            fs::copy(entry.path(), target).unwrap();
        }
    }
}

fn tree_bytes(root: &Path) -> BTreeMap<PathBuf, Vec<u8>> {
    fn collect(root: &Path, dir: &Path, files: &mut BTreeMap<PathBuf, Vec<u8>>) {
        for entry in fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                collect(root, &path, files);
            } else {
                files.insert(
                    path.strip_prefix(root).unwrap().to_path_buf(),
                    fs::read(&path).unwrap(),
                );
            }
        }
    }

    let mut files = BTreeMap::new();
    collect(root, root, &mut files);
    files
}

const INVALID_ROLE_SOURCE: &str = "plugins/beta/agents/reviewer.md";

fn prepare_token_role_errors(project: &Path) {
    copy_tree(&fixture("inventory"), project);
    let local = project.join("plugins/alpha/agents/local.md");
    let body = fs::read_to_string(&local).unwrap().replace(
        "description: Test local prompt.\n",
        "description: Test local prompt.\ntargets: {codex: {model: ' own pin '}}\n",
    );
    fs::write(local, body).unwrap();
    let reviewer = project.join(INVALID_ROLE_SOURCE);
    let body = fs::read_to_string(&reviewer)
        .unwrap()
        .replace("model: default-model", "model: ' reached pin '")
        .replace(
            "deep: {model: selected-model, model_reasoning_effort: high}",
            "deep: {model_reasoning_effort: high}",
        );
    fs::write(reviewer, body).unwrap();
    let unused = project.join("plugins/unused");
    fs::create_dir_all(unused.join("agents")).unwrap();
    fs::write(
        unused.join("agents/orphan.md"),
        "---\nname: orphan\ndescription: Unused role.\n---\nUnused role.\n",
    )
    .unwrap();
    fs::write(
        unused.join("plugin.yaml"),
        "parameters: {flag: {type: bool, default: false}}\n",
    )
    .unwrap();
    // Delta remains an independent beneficiary if Alpha's reach fails.
    fs::write(
        project.join("plugins/delta/skills/other/SKILL.md"),
        "---\nname: other\ndescription: Independent skill.\n---\nIndependent skill.\n",
    )
    .unwrap();
    fs::create_dir(project.join("plugins/delta/agents")).unwrap();
    fs::write(
        project.join("plugins/delta/agents/independent.md"),
        "---\nname: independent\ndescription: Independent role.\n---\nIndependent role.\n",
    )
    .unwrap();
}

fn assert_same_token_query(output: &Output, control: &Output) {
    assert_eq!(output.stdout, control.stdout);
    assert_eq!(
        output.status.code(),
        control.status.code(),
        "{}",
        stderr(output)
    );
    assert_eq!(output.stderr, control.stderr);
}

const TOKEN_QUERY: [&str; 5] = ["tokens", "--target", "codex", "--plugin", "alpha"];

const TOKEN_PREVIEW: [&str; 5] = ["preview", "--target", "codex", "--plugin", "alpha"];

const ENTRY: &str = "plugins/alpha/skills/entry/SKILL.md";

const STEP: &str = "plugins/alpha/skills/entry/references/step.md";

const PROCEDURE: &str = "plugins/alpha/shared/procedure.md";

const ENTRY_BODY: &str = "---\nname: entry\ndescription: Entry skill.\n---\nEntry body.\n";

const ROLE_CALL: &str = "{{ dispatch('beta:reviewer') }}\n";

const ENTRY_ROW: &str = "[alpha] entry";

const REVIEWER_ROW: &str = "[beta] reviewer (subagent)";

const OTHER_ROW: &str = "[delta] other";

const INDEPENDENT_ROW: &str = "[delta] independent (subagent)";

fn write_token_fixture(project: &Path, path: &str, body: impl AsRef<[u8]>) {
    let path = project.join(path);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, body).unwrap();
}

fn token_probe() -> tempfile::TempDir {
    let project = tempfile::tempdir().unwrap();
    for (path, body) in [
        (
            "weaft.yaml",
            "name: token-probe\nversion: 0.1.0\nplugins_dir: plugins\ntargets: {supported: [codex]}\n",
        ),
        (
            "plugins/alpha/plugin.yaml",
            "description: Alpha package.\nversion: 1.0.0\nauthor: {name: Test}\ndependencies: [beta, gamma]\n",
        ),
        ("plugins/beta/plugin.yaml", "description: Beta source.\n"),
        ("plugins/gamma/plugin.yaml", "description: Gamma source.\n"),
        (ENTRY, ENTRY_BODY),
    ] {
        write_token_fixture(project.path(), path, body);
    }
    project
}

fn token_probe_role(project: &Path, owner: &str, fields: &str) {
    write_token_fixture(
        project,
        &format!("plugins/{owner}/agents/reviewer.md"),
        format!("---\nname: reviewer\ndescription: Test role.\n{fields}---\nRole body.\n"),
    );
}

fn assert_token_rows(output: &Output, expected: &[&str]) {
    let report = std::str::from_utf8(&output.stdout).unwrap();
    assert!(report.starts_with("OpenAI Codex (codex):\n"), "{report}");
    let rows = token_row_labels(report);
    let mut expected = expected.to_vec();
    expected.sort_unstable();
    assert_eq!(rows, expected, "{report}\n{}", stderr(output));
}

fn token_row_labels(report: &str) -> Vec<&str> {
    let mut rows: Vec<_> = report
        .lines()
        .filter_map(|line| line.strip_prefix("  "))
        .map(|row| {
            let (label, value) = row.split_once(": ").expect("token count row");
            let value = value.split_whitespace().next().unwrap();
            let (count, budget) = value
                .split_once('/')
                .map_or((value, None), |(count, budget)| (count, Some(budget)));
            assert!(count.parse::<usize>().is_ok(), "{row}");
            assert!(
                budget.is_none_or(|budget| budget.parse::<usize>().is_ok()),
                "{row}"
            );
            label
        })
        .collect();
    rows.sort_unstable();
    rows
}

fn token_output_row<'a>(output: &'a Output, label: &str) -> &'a str {
    let report = std::str::from_utf8(&output.stdout).unwrap();
    let prefix = format!("  {label}: ");
    report
        .lines()
        .find(|line| line.starts_with(&prefix))
        .unwrap_or_else(|| panic!("missing {label}: {report}"))
}

fn assert_surviving_token_rows(affected: &Output, clean: &Output, rows: &[&str]) {
    for row in rows {
        assert_eq!(
            token_output_row(affected, row),
            token_output_row(clean, row)
        );
    }
}

fn assert_clean_tokens(output: &Output, rows: &[&str]) {
    assert_token_rows(output, rows);
    assert_eq!(output.status.code(), Some(0), "{}", stderr(output));
    assert!(output.stderr.is_empty(), "{}", stderr(output));
}

fn assert_token_diagnostic(diagnostics: &str, code: &str, parts: &[&str]) {
    let matches: Vec<_> = diagnostics
        .lines()
        .filter(|line| line.starts_with(code))
        .collect();
    assert_eq!(matches.len(), 1, "{code}: {diagnostics}");
    for part in parts {
        assert!(matches[0].contains(part), "missing {part:?}: {diagnostics}");
    }
}

#[cfg(unix)]
fn non_utf8_companion() -> &'static Path {
    use std::ffi::OsStr;
    use std::os::unix::ffi::OsStrExt;

    Path::new(OsStr::from_bytes(b"ordinary-\xff.md"))
}

fn write_independent_beneficiary(project: &Path, parameters: &str) {
    write_token_fixture(
        project,
        "plugins/delta/plugin.yaml",
        format!(
            "description: Independent package.\nversion: 1.0.0\nauthor: {{name: Test}}\n{parameters}"
        ),
    );
    write_token_fixture(
        project,
        "plugins/delta/skills/other.md",
        "---\nname: other\ndescription: Independent skill.\n---\nIndependent body.\n",
    );
}

const ALL_CODEX: [&str; 3] = ["tokens", "--target", "codex"];

const ALPHA_DELTA: [&str; 7] = [
    "tokens", "--target", "codex", "--plugin", "alpha", "--plugin", "delta",
];

const ALPHA_MANIFEST: &str = "plugins/alpha/plugin.yaml";

const ALPHA_METADATA: &str = "description: Alpha package.\nversion: 1.0.0\nauthor: {name: Test}\ndependencies: [beta, gamma]\n";

const MARKETPLACE: &str = "marketplace: {name: local-market, owner: {name: Test}}\n";

const DELTA_ENTRY: &str = "plugins/delta/skills/other.md";

const DELTA_BODY: &str = "---\nname: other\ndescription: Independent skill.\n---\n";

const LOCAL_ROW: &str = "[alpha] local (subagent)";

const FOLLOWUP_ROW: &str = "[alpha] followup";

const SECOND_ROLE_ROW: &str = "[beta] secondary (subagent)";

const SECOND_CALL: &str = "{{ dispatch('beta:secondary') }}\n";

const MISSING_CALL: &str = "{{ dispatch('beta:absent') }}\n";

const MISSING_ROLE: &str = "unknown role \"beta:absent\"";

const WLT001: &str = "error[WLT001 render]:";

const WLP019: &str = "error[WLP019 ";

fn token_manifest(project: &Path, hosts: &str, index: &str) {
    write_token_fixture(
        project,
        "weaft.yaml",
        format!(
            "name: token-probe\nversion: 0.1.0\nplugins_dir: plugins\ntargets: {{supported: [{hosts}]}}\n{index}"
        ),
    );
}

fn simple_role(project: &Path, owner: &str, name: &str) {
    write_token_fixture(
        project,
        &format!("plugins/{owner}/agents/{name}.md"),
        format!("---\nname: {name}\ndescription: Test role.\n---\n{name} prompt.\n"),
    );
}

fn delta_role(project: &Path, shared: bool) {
    write_independent_beneficiary(project, "dependencies: [beta]\n");
    simple_role(project, "delta", "independent");
    let body = if shared {
        ROLE_CALL
    } else {
        "Independent body.\n"
    };
    write_token_fixture(project, DELTA_ENTRY, format!("{DELTA_BODY}{body}"));
}

fn failing_tokens(output: &Output, rows: &[&str], findings: &[(&str, &[&str])]) {
    let diagnostics = stderr(output);
    assert_eq!(output.status.code(), Some(1), "{diagnostics}");
    assert_token_rows(output, rows);
    let mut lines: Vec<_> = diagnostics
        .lines()
        .filter(|line| !line.starts_with("  help: "))
        .collect();
    for (code, parts) in findings {
        let index = lines
            .iter()
            .position(|line| line.starts_with(code) && parts.iter().all(|part| line.contains(part)))
            .unwrap_or_else(|| panic!("missing {code} {parts:?}: {diagnostics}"));
        lines.remove(index);
    }
    assert!(lines.is_empty(), "unexpected diagnostics: {lines:?}");
}

fn independent_followup(project: &Path) {
    simple_role(project, "beta", "secondary");
    write_token_fixture(
        project,
        "plugins/alpha/skills/followup.md",
        format!("---\nname: followup\ndescription: Independent skill.\n---\n{SECOND_CALL}"),
    );
}

const HOOK: &str = "plugins/alpha/hooks/hooks.json";

const HOOK_SCRIPT: &str = "plugins/alpha/scripts/inert.sh";

const HOOK_MARKER: &str = ".hook-handler-ran";

const HOOK_REJECTED: &str =
    include_str!("../../fixtures/port_codex_roles/hook-prerequisites/rejected.json");

const HOOK_VALID: &str =
    include_str!("../../fixtures/port_codex_roles/hook-prerequisites/valid.json");

const WLH006: &str = "error[WLH006 hook-translation-failed]:";

const HOOK_FINDING: (&str, &[&str]) = (WLH006, &["[alpha] codex:", HOOK, "/hooks/Notification"]);

fn put_hook(project: &Path, body: &str) {
    write_token_fixture(project, HOOK, body);
    let marker = project.join(HOOK_MARKER);
    let destination = marker
        .to_str()
        .expect("scratch fixture path")
        .replace('\'', "'\\''");
    write_token_fixture(
        project,
        HOOK_SCRIPT,
        format!("#!/bin/sh\nprintf ran > '{destination}'\n"),
    );
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;

        fs::set_permissions(project.join(HOOK_SCRIPT), fs::Permissions::from_mode(0o755)).unwrap();
    }
}

fn mixed_hook_pair(
    project: &Path,
    alpha_role: Option<&str>,
    findings: &[(&str, &[&str])],
) -> Output {
    let mut rows = vec![ENTRY_ROW, OTHER_ROW];
    rows.extend(alpha_role);
    let without_delta_role = run(project, &ALPHA_DELTA);
    let assert_query = |output: &Output, expected: &[&str]| {
        if findings.is_empty() {
            assert_clean_tokens(output, expected);
        } else {
            failing_tokens(output, expected, findings);
        }
    };
    assert_query(&without_delta_role, &rows);

    simple_role(project, "delta", "independent");
    let with_delta_role = run(project, &ALPHA_DELTA);
    rows.push(INDEPENDENT_ROW);
    assert_query(&with_delta_role, &rows);
    assert_eq!(with_delta_role.stderr, without_delta_role.stderr);
    assert_delta_role_only_adds_its_row(&with_delta_role, &without_delta_role);
    fs::remove_file(project.join("plugins/delta/agents/independent.md")).unwrap();
    without_delta_role
}

fn assert_delta_role_only_adds_its_row(with_role: &Output, without_role: &Output) {
    let with_delta = std::str::from_utf8(&with_role.stdout).unwrap();
    let without_delta = std::str::from_utf8(&without_role.stdout).unwrap();
    let extra = format!("  {INDEPENDENT_ROW}: ");
    assert!(
        with_delta
            .lines()
            .filter(|line| !line.starts_with(&extra))
            .eq(without_delta.lines()),
        "{with_delta}\n{without_delta}",
    );
}

fn assert_parameter_diagnostic(output: &Output) {
    let report = stderr(output);
    assert_eq!(output.status.code(), Some(1), "{report}");
    let unwrapped = report.replace("\n  │ ", "");
    for text in [
        "weaft::param::type_mismatch",
        "parameter `flag` expects a bool value, got `invalid`",
    ] {
        assert_eq!(unwrapped.matches(text).count(), 1, "{report}");
    }
    assert!(!report.contains("WLH"), "{report}");
    assert_eq!(
        report
            .lines()
            .filter(|line| !line.trim().is_empty() && !line.starts_with("  "))
            .count(),
        1,
        "{report}",
    );
}

const MISSING_DESCRIPTION: (&str, &[&str]) = (
    "error[WLP005 ",
    &["[alpha]", "`codex` manifest", "required `description`"],
);

const BROKEN_ROOT: &str = "{{ missing_after_dispatch }}\n";

const DIRECT_DESCRIPTION: &str = "targets.codex.description";

const INACTIVE_DESCRIPTION: &str = "targets.codex.when.inactive.description";

fn description_findings<'a>(diagnostics: &'a str, field: &str) -> Vec<&'a str> {
    let leaf = format!("`{field}`");
    diagnostics
        .lines()
        .filter(|line| {
            line.starts_with("warning[WLC003 field-not-represented]: ") && line.contains(&leaf)
        })
        .collect()
}

fn shadowed_role_project() -> tempfile::TempDir {
    let scratch = token_probe();
    let project = scratch.path();
    token_manifest(project, "codex", MARKETPLACE);
    simple_role(project, "alpha", "local");
    simple_role(project, "beta", "reviewer");
    simple_role(project, "gamma", "reviewer");
    simple_role(project, "gamma", "dependency-only");
    for (plugin, dependencies) in [("beta", "dependencies: [gamma]\n"), ("gamma", "")] {
        write_token_fixture(
            project,
            &format!("plugins/{plugin}/plugin.yaml"),
            format!(
                "description: {plugin} package.\nversion: 1.0.0\nauthor: {{name: Test}}\n{dependencies}"
            ),
        );
        write_token_fixture(
            project,
            &format!("plugins/{plugin}/skills/entry/SKILL.md"),
            ENTRY_BODY,
        );
    }
    scratch
}

const NESTED_ROLE_CLAIM: &str = "---\nname: dependency-only.md/nested\ndescription: Nested claim.\n---\n{{ excluded_beta_body }}\n";

fn assert_dependency_only_role_collision(output: &Output) -> String {
    let diagnostics = stderr(output);
    assert_eq!(output.status.code(), Some(1), "{diagnostics}");
    let collisions: Vec<_> = diagnostics
        .lines()
        .filter(|line| {
            line.contains("[WLP015 ") && line.contains("`plugins/beta/roles/dependency-only.md`")
        })
        .collect();
    assert_eq!(collisions.len(), 1, "{diagnostics}");
    assert!(
        collisions[0].starts_with("error[WLP015 duplicate]:")
            && collisions[0].contains(
                "`plugins/beta/roles/dependency-only.md` is written as a file on `codex`, \
                 but `plugins/beta/roles/dependency-only.md/nested.md` needs it as a directory",
            ),
        "{diagnostics}"
    );
    assert!(!diagnostics.contains("excluded_beta_body"), "{diagnostics}");
    assert!(output.stdout.is_empty());
    diagnostics
}
