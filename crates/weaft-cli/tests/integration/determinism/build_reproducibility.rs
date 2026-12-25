use super::*;

/// The quickstart project that every determinism check builds (the `cli_tests.rs` /
/// `compile_tests.rs` convention: `CARGO_MANIFEST_DIR` + `../../examples/quickstart`).
fn example_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../examples/quickstart")
}

/// Build the quickstart into `out` via the `weaft` binary, asserting success. Exercising the real
/// binary (not the in-process pipeline) is deliberate: it covers `run()`'s file-writing path, which
/// is where any separator/EOL normalization must finally hold.
fn build_quickstart_into(out: &Path) {
    weaft()
        .args(["build", "--manifest-path"])
        .arg(example_root())
        .arg("--out")
        .arg(out)
        .assert()
        .success();
}

#[test]
fn two_builds_produce_byte_identical_trees() {
    // The keystone C-DETERMINISM guarantee: building the same source twice, into two independent
    // output directories, yields the same set of relative paths AND byte-identical contents for
    // every file. Comparing the two whole `(relpath -> bytes)` maps proves both the file SET and
    // each file's BYTES match — and transitively rules out any run-varying input (timestamps,
    // hash-map iteration order, directory read order) reaching the emitted output.
    let out_a = unique_out("identity-a");
    let out_b = unique_out("identity-b");

    build_quickstart_into(&out_a);
    build_quickstart_into(&out_b);

    let tree_a = collect_tree(&out_a);
    let tree_b = collect_tree(&out_b);

    // A non-empty build is a precondition: an empty tree would let this test pass vacuously.
    assert!(
        !tree_a.is_empty(),
        "the quickstart build must emit at least one file (else the identity check is vacuous)",
    );

    // Compare the path SETS first so a divergence surfaces as a readable path diff rather than an
    // opaque "byte maps differ".
    let paths_a: Vec<&String> = tree_a.keys().collect();
    let paths_b: Vec<&String> = tree_b.keys().collect();
    assert_eq!(
        paths_a, paths_b,
        "two builds must emit the identical set of relative file paths",
    );

    // Then assert byte-for-byte equality of the full maps (paths + contents together).
    assert!(
        tree_a == tree_b,
        "two builds of the same source must be byte-identical; the following paths differ: {:?}",
        tree_a
            .iter()
            .filter(|(k, v)| tree_b.get(*k) != Some(*v))
            .map(|(k, _)| k)
            .collect::<Vec<_>>(),
    );

    drop(std::fs::remove_dir_all(&out_a));
    drop(std::fs::remove_dir_all(&out_b));
}

#[test]
fn emitted_contents_contain_no_absolute_paths_or_windows_separators() {
    // C-DETERMINISM "no absolute filesystem paths": emitted CONTENTS must not embed a build-machine
    // path, a Windows drive letter, or a backslash path separator — any of those would make output
    // vary by host or OS. This is a regression guard: today's quickstart is clean, so it may pass
    // vacuously; it bites if a future change interpolates an absolute path into emitted bytes.
    let out = unique_out("no-abs-paths");
    build_quickstart_into(&out);

    let tree = collect_tree(&out);
    assert!(
        !tree.is_empty(),
        "the build must emit files for the no-absolute-path guard to be meaningful",
    );

    for (rel, bytes) in &tree {
        let text = String::from_utf8(bytes.clone())
            .unwrap_or_else(|_| panic!("emitted file `{rel}` must be valid utf-8 text"));

        assert!(
            !text.contains("/home/"),
            "emitted `{rel}` must not embed an absolute `/home/...` path (host-path leak)",
        );
        // A literal temp-dir leak (e.g. the `--out` path interpolated into a file) would also be a
        // host-specific path; assert the output directory's own path never appears in contents.
        assert!(
            !text.contains(&out.to_string_lossy().to_string()),
            "emitted `{rel}` must not embed the build output directory path (host-path leak)",
        );
        assert!(
            !contains_windows_drive_letter(&text),
            "emitted `{rel}` must not embed a `C:\\`-style Windows drive letter (host-path leak)",
        );
        // The merge stage normalizes path separators to `/`; emitted contents likewise carry no
        // backslash path separators (the quickstart authors none). Guards against a Windows path
        // (or an unnormalized separator) leaking into a file body.
        assert!(
            !text.contains('\\'),
            "emitted `{rel}` must not embed a backslash path separator (separators normalize to /)",
        );
    }

    drop(std::fs::remove_dir_all(&out));
}

#[test]
fn emitted_contents_contain_no_wall_clock_dates() {
    // Light run-invariance guard: emitted contents must not embed an obvious `YYYY-MM-DD` calendar
    // date, which would vary run-to-run and break reproducibility. The two-build-identical test is
    // the stronger proof of run-invariance; this catches a date string directly so a regression is
    // diagnosed at its source rather than as a mysterious byte diff.
    let out = unique_out("no-timestamps");
    build_quickstart_into(&out);

    let tree = collect_tree(&out);
    assert!(
        !tree.is_empty(),
        "the build must emit files for the no-timestamp guard to be meaningful",
    );

    for (rel, bytes) in &tree {
        let text = String::from_utf8(bytes.clone())
            .unwrap_or_else(|_| panic!("emitted file `{rel}` must be valid utf-8 text"));
        if let Some(found) = first_iso_date(&text) {
            panic!(
                "emitted `{rel}` embeds a wall-clock date `{found}` that would vary run-to-run; \
                 builds must be timestamp-free",
            );
        }
    }

    drop(std::fs::remove_dir_all(&out));
}

#[test]
fn sourcemaps_are_byte_identical_for_different_output_directories() {
    let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/sourcemap");
    let out_a = unique_out("sourcemap-a");
    let out_b = unique_out("sourcemap-b");
    for out in [&out_a, &out_b] {
        weaft()
            .args(["build", "--sourcemap", "--manifest-path"])
            .arg(&fixture)
            .arg("--out")
            .arg(out)
            .assert()
            .success();
    }

    for host in ["codex", "claude-code"] {
        let relative = format!(".weaft/{host}.sourcemap.json");
        let first = std::fs::read_to_string(out_a.join(&relative)).unwrap();
        let second = std::fs::read_to_string(out_b.join(&relative)).unwrap();
        assert_eq!(first, second, "{host} sidecar changed with --out");
        for out in [&out_a, &out_b] {
            assert!(!first.contains(out.file_name().unwrap().to_str().unwrap()));
        }
    }

    drop(std::fs::remove_dir_all(&out_a));
    drop(std::fs::remove_dir_all(&out_b));
}
