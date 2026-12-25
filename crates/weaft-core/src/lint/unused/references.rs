//! The template text in which `params.<name>` references are searched, including the fragments
//! that the bodies include.

use crate::fragments::{check_fragment_root, fragment_variants};
use crate::ir::Project;
use crate::source_text::template_tags::{Blocks, literal_name, split_tag};
use crate::template_imports::fragment_closure;
use crate::variants::{VariantInventory, variant_for_host};
use minijinja::Environment;
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use weaft_hosts::variants::has_variant_marker;

pub(super) struct References {
    pub(super) bodies: String,
    pub(super) fragments: Option<FragmentReferences>,
}

impl References {
    pub(super) fn new(project: &Project) -> Self {
        Self {
            bodies: String::new(),
            fragments: FragmentReferences::new(project),
        }
    }

    pub(super) fn follow_fragments(
        &mut self,
        body: &str,
        hosts: impl IntoIterator<Item = &'static str>,
    ) {
        if let Some(fragments) = &mut self.fragments {
            for host in hosts {
                fragments.follow(body, host, &mut self.bodies);
            }
        }
    }
}

pub(super) struct FragmentReferences {
    inventory: VariantInventory<PathBuf>,
    seen: BTreeSet<(&'static str, PathBuf)>,
    expressions: Environment<'static>,
}

impl FragmentReferences {
    fn new(project: &Project) -> Option<Self> {
        check_fragment_root(&project.root, project.is_collection()).ok()?;
        let inventory = fragment_variants(&project.root).ok()?;
        if !inventory
            .authored_members()
            .any(|path| path.file_name().is_some_and(has_variant_marker))
        {
            return None;
        }
        Some(Self {
            inventory,
            seen: BTreeSet::new(),
            expressions: Environment::new(),
        })
    }

    fn follow(&mut self, body: &str, host: &'static str, bodies: &mut String) {
        for block in Blocks::for_inventory(body) {
            let (tag, argument) = split_tag(&body[block]);
            if !matches!(tag, "include" | "import" | "from" | "extends") {
                continue;
            }
            let Some(name) = literal_name(&self.expressions, tag, argument) else {
                continue;
            };
            let Some(family) = self.inventory.family(Path::new(&name)) else {
                continue;
            };
            let Some(path) = variant_for_host(family, host) else {
                continue;
            };
            if !self.seen.insert((host, path.clone())) {
                continue;
            }
            let Ok(source) = std::fs::read_to_string(path) else {
                continue;
            };
            // Unvaried fragments can lead to variants without changing legacy lint findings.
            if family.keys().any(Option::is_some) {
                add_text(&source, bodies);
            }
            self.follow(&source, host, bodies);
        }
    }
}

/// Declared fragments render into every body, so their closure counts as referencing code.
pub(super) fn add_declared_fragments(project: &Project, bodies: &mut String) {
    // load_project rejects closure errors.
    let Ok(closure) = fragment_closure(&project.root, &project.info.template_imports) else {
        return;
    };
    for (_, path) in closure {
        let Ok(text) = std::fs::read_to_string(&path) else {
            continue;
        };
        add_text(&text, bodies);
    }
}

pub(super) fn add_text(text: &str, bodies: &mut String) {
    bodies.push_str(text);
    bodies.push('\n');
}
