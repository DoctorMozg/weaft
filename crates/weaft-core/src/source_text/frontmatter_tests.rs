use super::*;
use std::path::Path;

#[test]
fn splits_frontmatter_and_body() {
    let src = "---\nname: x\ndescription: y\n---\n# Body\nhello\n";
    let (fm, body) = split_frontmatter(Path::new("x.md"), src, false).unwrap();
    assert_eq!(fm, "name: x\ndescription: y\n");
    assert_eq!(body, "# Body\nhello\n");
}

#[test]
fn tolerates_leading_bom() {
    let src = "\u{feff}---\nname: x\n---\nbody\n";
    let (fm, body) = split_frontmatter(Path::new("x.md"), src, false).unwrap();
    assert_eq!(fm, "name: x\n");
    assert_eq!(body, "body\n");
}

#[test]
fn missing_frontmatter_errors() {
    let src = "# just a body\n";
    let err = split_frontmatter(Path::new("x.md"), src, false).unwrap_err();
    assert!(matches!(err, WeftError::NoFrontmatter { .. }));
}
