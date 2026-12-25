//! Runs the companion rebuild driver script against the built `weaft` and `weaft-lint`.

use std::path::Path;

use std::process::Command;

/// Skips locally when a prerequisite is missing, but fails on CI where it must exist.
#[expect(clippy::print_stderr, reason = "a skipped run names its reason")]
fn skip_or_fail(reason: &str) {
    assert!(
        std::env::var_os("CI").is_none(),
        "companion rebuild check cannot run on CI: {reason}"
    );
    eprintln!("skipping companion rebuild check: {reason}");
}

/// Signed rebuilds drop stale companions, and emitted lint flags the leftovers.
#[test]
fn companion_rebuild_script_passes_against_built_binaries() {
    let weaft = Path::new(env!("CARGO_BIN_EXE_weaft"));
    let lint = weaft.with_file_name(format!("weaft-lint{}", std::env::consts::EXE_SUFFIX));
    if !Command::new("python3")
        .arg("--version")
        .output()
        .is_ok_and(|output| output.status.success())
    {
        skip_or_fail("`python3 --version` cannot run");
        return;
    }
    if !lint.is_file() {
        skip_or_fail(&format!(
            "{} is absent; build weaft-lint first",
            lint.display()
        ));
        return;
    }
    let script =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/companion_rebuild/verify.py");
    let output = Command::new("python3")
        .arg(&script)
        .arg(weaft)
        .arg(&lint)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "verify.py failed with {}\nstdout:\n{}\nstderr:\n{}",
        output.status,
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
}
