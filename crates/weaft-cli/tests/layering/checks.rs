//! The checks over the workspace sources.

use std::collections::BTreeSet;
use std::path::Path;
use std::{fs, io};

use crate::scanner::{code_only, inline_modules, is_ident, violations};
use crate::source::production_files;
use crate::tables::{CRATES, NESTED};

const MAX_FILE_LINES: usize = 400;

#[test]
fn modules_only_name_lower_layers() -> io::Result<()> {
    let mut found = Vec::new();
    for (crate_name, layers) in CRATES {
        for file in production_files(crate_name)? {
            if matches!(file.module.as_slice(), [name] if name == "lib" || name == "main") {
                continue;
            }
            for violation in violations(&file.module, &file.text, &[], layers) {
                found.push(format!("{crate_name}: {violation}"));
            }
        }
    }
    assert!(found.is_empty(), "module layering broken: {found:#?}");
    Ok(())
}

/// These files hold rules over host facts; the facts live in `capability/hosts/` (ADR-0048).
#[test]
fn operation_and_model_rules_name_no_host() {
    const RULES: &[&str] = &[
        "weaft-hosts/src/operations.rs",
        "weaft-core/src/profiles.rs",
        "weaft-core/src/render/operations/register.rs",
    ];
    let crates = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    for file in RULES {
        let text = fs::read_to_string(crates.join(file)).unwrap();
        for host in weaft_hosts::capability::all() {
            let constant = host.id.replace('-', "_").to_uppercase();
            let variant = format!("{constant}_");
            assert!(
                !text.contains(&format!("\"{}\"", host.id))
                    && !code_only(&text)
                        .split(|c| !is_ident(c))
                        .any(|word| word == constant || word.starts_with(&variant)),
                "{file} names {}",
                host.id
            );
        }
    }
}

#[test]
fn nested_modules_only_name_lower_layers() -> io::Result<()> {
    let mut found = Vec::new();
    for (crate_name, parent, layers) in NESTED {
        let mut checked = BTreeSet::new();
        for file in production_files(crate_name)? {
            let below = file.module.len() > parent.len();
            if below && file.module.iter().zip(*parent).all(|(a, b)| a == b) {
                checked.insert(file.module[parent.len()].clone());
                found.extend(violations(&file.module, &file.text, parent, layers));
            }
        }
        let listed: BTreeSet<_> = layers.iter().map(|(name, _)| (*name).to_owned()).collect();
        assert_eq!(checked, listed, "modules with files under {parent:?}");
    }
    assert!(found.is_empty(), "module layering broken: {found:#?}");
    Ok(())
}

/// The checks read a file as one module, so a module inside it would escape them.
#[test]
fn production_modules_live_in_their_own_files() -> io::Result<()> {
    let mut found = Vec::new();
    for (crate_name, _) in CRATES {
        for file in production_files(crate_name)? {
            for name in inline_modules(&file.text) {
                found.push(format!("{} declares {name} inline", file.path.display()));
            }
        }
    }
    assert!(found.is_empty(), "inline modules: {found:#?}");
    Ok(())
}

#[test]
fn layer_tables_only_point_down() {
    let nested = NESTED
        .iter()
        .map(|(_, parent, layers)| (parent[parent.len() - 1], layers));
    for (crate_name, layers) in CRATES
        .iter()
        .map(|(name, layers)| (*name, layers))
        .chain(nested)
    {
        let mut lower = BTreeSet::new();
        for (module, allowed) in *layers {
            for name in *allowed {
                assert!(
                    lower.contains(name),
                    "{crate_name}: {module} may name {name}, which is not listed below it"
                );
            }
            assert!(
                lower.insert(module),
                "{crate_name}: {module} is listed twice"
            );
        }
    }
}

#[test]
fn production_files_stay_within_the_size_cap() -> io::Result<()> {
    let mut oversized = Vec::new();
    for (crate_name, _) in CRATES {
        for file in production_files(crate_name)? {
            let lines = file.text.lines().count();
            if lines > MAX_FILE_LINES {
                oversized.push(format!("{} has {lines} lines", file.path.display()));
            }
        }
    }
    assert!(
        oversized.is_empty(),
        "files over {MAX_FILE_LINES} lines: {oversized:#?}"
    );
    Ok(())
}
