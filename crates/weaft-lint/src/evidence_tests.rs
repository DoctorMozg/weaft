use std::collections::{BTreeMap, BTreeSet};

use super::{AssetEvidence, CompiledEvidence, Evidence};

fn compiled(marketplace: Option<&str>) -> Evidence {
    Evidence::Compiled(CompiledEvidence {
        paths: BTreeSet::from(["a.md".to_owned()]),
        assets: BTreeMap::from([(
            "run.sh".to_owned(),
            AssetEvidence {
                contents: None,
                executable: Some(true),
            },
        )]),
        marketplace: marketplace.map(str::to_owned),
        plugins: BTreeMap::from([
            ("ready".to_owned(), Some(true)),
            ("unproven".to_owned(), None),
        ]),
    })
}

#[test]
fn disk_evidence_knows_nothing_about_the_compiler() {
    let disk = Evidence::Disk;
    assert!(!disk.is_compiled());
    assert!(disk.compiled().is_none());
    assert_eq!(disk.marketplace(), None);
    assert!(!disk.knows_plugin("ready"));
}

#[test]
fn compiled_evidence_answers_from_the_plan() {
    let evidence = compiled(Some("market"));
    assert!(evidence.is_compiled());
    assert_eq!(evidence.marketplace(), Some("market"));
    assert!(evidence.knows_plugin("unproven"));
    assert!(!evidence.knows_plugin("other"));
}

#[test]
fn plugin_availability_table() {
    let rows = [
        ("proven sibling", Some("m"), "ready", false, Some(true)),
        ("sibling without proof", None, "unproven", true, None),
        (
            "unknown with marketplace",
            Some("m"),
            "other",
            false,
            Some(false),
        ),
        (
            "unknown with caller marketplace",
            None,
            "other",
            true,
            Some(false),
        ),
        ("unknown without marketplace", None, "other", false, None),
    ];
    for (case, marketplace, name, market_known, expected) in rows {
        let evidence = compiled(marketplace);
        let compiled = evidence.compiled().expect("compiled evidence");
        assert_eq!(
            compiled.plugin_availability(name, market_known),
            expected,
            "{case}"
        );
    }
}
