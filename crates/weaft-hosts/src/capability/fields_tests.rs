//! Field-source key lookups.

use super::*;

#[test]
fn field_source_roundtrips_its_inner_key() {
    // The `key()` accessor exposes the inner field name regardless of source variant.
    let over = FieldSource::TargetOverride("always_apply");
    let top = FieldSource::TopLevel("tools");
    assert_eq!(over.key(), "always_apply");
    assert_eq!(top.key(), "tools");
}

#[test]
fn field_source_top_level_flag_key_is_its_key() {
    // Lint and map look rules up by `key()`, so the flag source must answer with the
    // boolean field it reads, whichever fixed value it emits.
    let list = FieldSource::TopLevelFlag {
        key: "readonly",
        emit: FlagEmit::List(&["Write"]),
    };
    let flag = FieldSource::TopLevelFlag {
        key: "is_background",
        emit: FlagEmit::Bool(true),
    };
    assert_eq!(list.key(), "readonly");
    assert_eq!(flag.key(), "is_background");
}
