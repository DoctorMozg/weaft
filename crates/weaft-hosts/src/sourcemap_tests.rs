use super::*;

#[test]
fn errors_display_their_reason() {
    assert_eq!(
        SourceMapError::Unreadable.to_string(),
        "unreadable source map JSON"
    );
    assert_eq!(
        SourceMapError::UnsupportedVersion(7).to_string(),
        "unsupported source map version 7"
    );
}
