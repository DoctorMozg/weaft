//! Runs the companion rebuild driver script against the built `weaft` and `weaft-lint`.

use std::path::Path;

use std::process::Command;

/// Signed rebuilds drop stale companions, and emitted lint flags the leftovers.
#[test]
#[expect(clippy::print_stderr, reason = "a skipped run names its reason")]
fn companion_rebuild_script_passes_against_built_binaries() {
    let weaft = Path::new(env!("CARGO_BIN_EXE_weaft"));
    let lint = weaft.with_file_name(format!("weaft-lint{}", std::env::consts::EXE_SUFFIX));
    if !Command::new("python3")
        .arg("--version")
        .output()
        .is_ok_and(|output| output.status.success())
    {
        eprintln!("skipping companion rebuild check: `python3 --version` cannot run");
        return;
    }
    if !lint.is_file() {
        eprintln!(
            "skipping companion rebuild check: {} is absent; build weaft-lint first",
            lint.display()
        );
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
