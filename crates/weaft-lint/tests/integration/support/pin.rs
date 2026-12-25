//! Complete finding listings for characterization suites.

use super::Project;
use serde_json::Value;

/// A directory with a git marker and an instructions file, so scans succeed.
pub fn repo() -> Project {
    let tree = Project::new();
    tree.git_dir(".");
    tree.file("AGENTS.md", "# Project instructions\n");
    tree
}

/// Run the linter with JSON output; return the exit code and parsed report.
pub fn report(tree: &Project, args: &[&str]) -> (i32, Value) {
    let output = tree
        .cmd()
        .args(["--format", "json"])
        .args(args)
        .output()
        .unwrap();
    let stdout = String::from_utf8(output.stdout).unwrap();
    let report = serde_json::from_str(&stdout).unwrap_or_else(|error| {
        panic!("stdout is not JSON ({error}): {stdout}");
    });
    (output.status.code().unwrap(), report)
}

/// One line per finding: `RULE severity host path[:line[:column]]: message`.
pub fn lines(report: &Value) -> Vec<String> {
    report["findings"]
        .as_array()
        .unwrap()
        .iter()
        .map(|finding| {
            let mut place = finding["path"].as_str().unwrap().to_owned();
            for key in ["line", "column"] {
                if let Some(number) = finding[key].as_u64() {
                    place = format!("{place}:{number}");
                }
            }
            format!(
                "{} {} {} {place}: {}",
                finding["rule"].as_str().unwrap(),
                finding["severity"].as_str().unwrap(),
                finding["host"].as_str().unwrap_or("-"),
                finding["message"].as_str().unwrap(),
            )
        })
        .collect()
}

/// Scan a fixture and return its exit code and finding lines.
pub fn scan(tree: &Project, args: &[&str]) -> (i32, Vec<String>) {
    let (code, parsed) = report(tree, args);
    (code, lines(&parsed))
}
