use super::write_file;
use std::path::Path;

#[test]
fn write_file_rejects_parent_dir_component() {
    // The path never touches the filesystem — the guard fires before `base.join()`.
    let tmp = std::env::temp_dir();
    let result = write_file(tmp.as_path(), Path::new("subdir/../../../etc/passwd"), b"x");
    assert!(result.is_err(), "write_file must refuse a path with `..`");
    let msg = format!("{result:?}");
    assert!(
        msg.contains(".."),
        "the error message must mention the `..` component; got: {msg}",
    );
}

#[test]
fn write_file_rejects_absolute_path() {
    let tmp = std::env::temp_dir();
    let result = write_file(tmp.as_path(), Path::new("/etc/passwd"), b"x");
    assert!(result.is_err(), "write_file must refuse an absolute path");
    let msg = format!("{result:?}");
    assert!(
        msg.contains("relative"),
        "the error message must state the path must be relative; got: {msg}",
    );
}
