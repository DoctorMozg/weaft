//! Keep the host registry behind the linter's host adapter.

use std::ffi::OsStr;

use std::path::Path;

use std::{fs, io};

#[test]
fn only_the_host_adapter_names_the_shared_host_crate() -> io::Result<()> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let adapter = [root.join("hosts.rs"), root.join("hosts_tests.rs")];
    let mut pending = vec![root];
    let mut violations = Vec::new();

    while let Some(dir) = pending.pop() {
        for entry in fs::read_dir(dir)? {
            let entry = entry?;
            let path = entry.path();
            if entry.file_type()?.is_dir() {
                pending.push(path);
            } else if !adapter.contains(&path)
                && path.extension() == Some(OsStr::new("rs"))
                && fs::read_to_string(&path)?.contains("weaft_hosts")
            {
                violations.push(path);
            }
        }
    }

    violations.sort();
    assert!(
        violations.is_empty(),
        "host registry named outside hosts.rs: {violations:?}"
    );
    Ok(())
}
