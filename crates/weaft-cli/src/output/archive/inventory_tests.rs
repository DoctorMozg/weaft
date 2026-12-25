use super::FileOrigin::{Local, Shared};
use super::{
    ArchiveOrigin, ClaimProvenance, EntryKind, validate_component, validate_inventory,
    validate_inventory_with_origins,
};
use std::ffi::OsStr;
use std::path::Path;

#[test]
fn archive_reservation_exemption_keeps_all_claimants() {
    let local = ArchiveOrigin {
        authored: "plugins/p/shared/local.md",
        companion: true,
        provenance: ClaimProvenance {
            plugin: Some("p"),
            origin: Local,
            reserved: true,
        },
    };
    let shared = ArchiveOrigin {
        authored: "resources/common/shared.md",
        companion: true,
        provenance: ClaimProvenance {
            origin: Shared,
            ..local.provenance
        },
    };
    let selected = ArchiveOrigin {
        authored: "plugins/q/shared/selected.md",
        companion: true,
        provenance: ClaimProvenance {
            plugin: Some("q"),
            origin: Local,
            reserved: false,
        },
    };
    for (local_name, shared_name, selected_name, message) in [
        (
            "plugins/p/shared/Notes.md",
            "plugins/p/shared/notes.md",
            "plugins/p/shared/NOTES.md",
            "archive path aliases",
        ),
        (
            "plugins/p/shared/node.md",
            "plugins/p/shared/node.md/nested.md",
            "plugins/p/shared/node.md",
            "archive file/directory conflict",
        ),
    ] {
        let left = (Path::new(local_name), EntryKind::File, Some(local));
        let right = (Path::new(shared_name), EntryKind::File, Some(shared));
        let third = (Path::new(selected_name), EntryKind::File, Some(selected));
        for [a, b] in [[left, right], [right, left]] {
            validate_inventory_with_origins([a, b]).unwrap();
            let error = validate_inventory_with_origins([a, b, third]).unwrap_err();
            let report = format!("{error:#}");
            assert!(report.contains(message), "{report}");
        }
    }
}

#[test]
fn raw_names_reject_traversal_windows_invalid_names_and_tree_conflicts() {
    for name in [r"a\b", "a:b", "NUL.txt", "trailing.", "trailing "] {
        let error = validate_component(OsStr::new(name)).unwrap_err();
        assert_eq!(
            format!("{error:#}"),
            format!("invalid archive path component {name:?}"),
        );
    }
    for (name, message) in [
        (
            "../x",
            r#"invalid archive member "../x": invalid archive path component "..""#,
        ),
        (
            "/x",
            r#"invalid archive member "/x": invalid archive path component """#,
        ),
    ] {
        let error = validate_inventory([(Path::new(name), EntryKind::File)]).unwrap_err();
        assert_eq!(format!("{error:#}"), message);
    }
    for (pair, message) in [
        (
            ["a", "a/b"],
            r#"archive file/directory conflict at "a" in "a/b""#,
        ),
        (
            ["a/b", "a"],
            r#"archive file/directory conflict at "a" in "a""#,
        ),
    ] {
        let error =
            validate_inventory(pair.map(|name| (Path::new(name), EntryKind::File))).unwrap_err();
        assert_eq!(format!("{error:#}"), message);
    }
}

#[cfg(unix)]
#[test]
fn raw_component_requires_valid_utf8() {
    use std::os::unix::ffi::OsStrExt;

    let invalid = OsStr::from_bytes(b"broken-\xff");
    assert!(validate_component(invalid).is_err());
    assert!(validate_inventory([(Path::new(invalid), EntryKind::File)]).is_err());
}

#[test]
fn canonical_caseless_sibling_aliases_reject_both_spellings_together() {
    for (one, two) in [
        ("café", "cafe\u{301}"),
        ("Straße", "STRASSE"),
        ("\u{16ea0}", "\u{16ebb}"),
    ] {
        assert_eq!(validate_component(OsStr::new(one)).unwrap(), one);
        assert_eq!(validate_component(OsStr::new(two)).unwrap(), two);
        let a = Path::new(one);
        let b = Path::new(two);
        assert!(
            validate_inventory([(a, EntryKind::File)]).is_ok(),
            "{one:?}"
        );
        assert!(
            validate_inventory([(b, EntryKind::File)]).is_ok(),
            "{two:?}"
        );
        assert!(
            validate_inventory([(a, EntryKind::File), (b, EntryKind::File)]).is_err(),
            "{one:?} and {two:?}"
        );
    }
    assert!(
        validate_inventory([
            (Path::new("one/café"), EntryKind::File),
            (Path::new("two/cafe\u{301}"), EntryKind::File),
        ])
        .is_ok()
    );
}
