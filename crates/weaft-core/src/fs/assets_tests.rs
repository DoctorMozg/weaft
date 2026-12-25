use super::*;

#[test]
fn no_assets_dir_yields_empty() {
    let tmp = std::env::temp_dir().join(format!("weaft-fs-{}", std::process::id()));
    std::fs::create_dir_all(&tmp).unwrap();
    assert!(list_assets(&tmp).unwrap().is_empty());
    drop(std::fs::remove_dir_all(&tmp));
}
