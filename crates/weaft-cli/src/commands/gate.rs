//! Collision gate (`WLP002 clash` / `WLP015 duplicate`) over a target's full inventory.
//!
//! Runs as the first step of [`super::pipeline::finish_target`] in package mode only, on the
//! unfiltered inventory (every unit's entries, every emitted spec including manifests/indexes,
//! every unrendered path of excluded plugins, and every planned asset destination). Diagnostics
//! are untagged errors so `--plugin` can never hide a collision.

use super::build::normalize_separators;
use super::pipeline::CompileOutput;
use std::collections::{BTreeMap, BTreeSet};
use weaft_core::diag::Diagnostic;
use weaft_core::pipeline::resolve::Placement;
use weaft_hosts::kind::ArtifactKind;
use weaft_hosts::rules;

/// One resolved artifact entry recorded for the collision gate (every unit, every artifact that
/// targets the host).
pub(crate) struct GateEntry {
    pub plugin: Option<String>,
    pub kind: ArtifactKind,
    pub name: String,
    pub placement: Placement,
}

/// Check all four package-mode collision rules on `out` and return untagged errors in a
/// deterministic order (each colliding pair reported once).
pub(crate) fn check(out: &CompileOutput) -> Vec<Diagnostic> {
    let mut diags = Vec::new();
    let host_id = out.host.id;

    check_unnamespaced_packages(out, host_id, &mut diags);
    check_path_collisions(out, host_id, &mut diags);
    check_ancestor_conflicts(out, host_id, &mut diags);

    diags
}

type KindKey<'a> = (usize, &'a str);
type KindGroup<'a> = (ArtifactKind, BTreeSet<&'a str>);
type PathPair<'a> = (&'a str, Option<&'a str>, Option<&'a str>);

/// Rule (a): `Package` entries of different plugins sharing `(kind, name)` when the host's plugin
/// cell has `namespaced == false`. `Inline` entries are excluded (weaft prefixes opencode ids).
fn check_unnamespaced_packages(out: &CompileOutput, host_id: &str, diags: &mut Vec<Diagnostic>) {
    let mut by_key: BTreeMap<KindKey<'_>, KindGroup<'_>> = BTreeMap::new();
    for entry in &out.entries {
        if entry.placement != Placement::Package {
            continue;
        }
        let Some(plugin) = entry.plugin.as_deref() else {
            continue;
        };
        if out.host.kinds.get(entry.kind).plugin.namespaced {
            continue;
        }
        by_key
            .entry((entry.kind.index(), entry.name.as_str()))
            .or_insert_with(|| (entry.kind, BTreeSet::new()))
            .1
            .insert(plugin);
    }

    for ((_, name), (kind, plugins)) in by_key {
        let names: Vec<&str> = plugins.into_iter().collect();
        for i in 0..names.len() {
            for j in (i + 1)..names.len() {
                let (a, b) = (names[i], names[j]);
                diags.push(Diagnostic::error(
                    &rules::WLP002,
                    format!(
                        "{} `{name}` is emitted by plugins `{a}` and `{b}`, and `{host_id}` does \
                         not namespace this kind inside plugins",
                        kind.serde_name()
                    ),
                ));
            }
        }
    }
}

/// Rules (b) and (c): exact path collisions among non-merged specs, `unrendered` paths of excluded
/// plugins, and planned asset destinations. Same owner → `WLP015 duplicate`; different owners →
/// `WLP002 clash`.
fn check_path_collisions(out: &CompileOutput, host_id: &str, diags: &mut Vec<Diagnostic>) {
    let mut by_path: BTreeMap<String, Vec<Option<&str>>> = BTreeMap::new();

    for tagged in &out.specs {
        if !tagged.spec.merge {
            let path = normalize_separators(&tagged.spec.relative_path);
            by_path
                .entry(path)
                .or_default()
                .push(tagged.spec.plugin.as_deref());
        }
    }
    for (plugin, path) in &out.unrendered {
        let norm = normalize_separators(path);
        by_path.entry(norm).or_default().push(plugin.as_deref());
    }
    for asset in &out.assets {
        let norm = normalize_separators(&asset.dest);
        by_path
            .entry(norm)
            .or_default()
            .push(asset.plugin.as_deref());
    }

    let mut pairs: BTreeSet<PathPair<'_>> = BTreeSet::new();
    for (path, owners) in &by_path {
        if owners.len() < 2 {
            continue;
        }
        for i in 0..owners.len() {
            for j in (i + 1)..owners.len() {
                let (a, b) = if owners[i] <= owners[j] {
                    (owners[i], owners[j])
                } else {
                    (owners[j], owners[i])
                };
                pairs.insert((path.as_str(), a, b));
            }
        }
    }

    for (path, a, b) in pairs {
        if a == b {
            let msg = match a {
                Some(p) => format!("plugin `{p}` writes `{path}` twice on `{host_id}`"),
                None => format!("weaft.yaml writes `{path}` twice on `{host_id}`"),
            };
            diags.push(Diagnostic::error(&rules::WLP015, msg));
        } else {
            let msg = match (a, b) {
                (Some(p1), Some(p2)) => {
                    format!("plugins `{p1}` and `{p2}` both write `{path}` on `{host_id}`")
                },
                (None, Some(p)) | (Some(p), None) => {
                    format!("weaft.yaml and plugin `{p}` both write `{path}` on `{host_id}`")
                },
                (None, None) => unreachable!("a != b"),
            };
            diags.push(Diagnostic::error(&rules::WLP002, msg));
        }
    }
}

/// Rule (d): file/directory conflicts over D = all spec paths (merged ones once) ∪ `unrendered` ∪
/// asset destinations. Checked via `BTreeSet` lookup per proper `/`-separated ancestor so a sibling
/// like `a/b-x` never matches `a/b`.
fn check_ancestor_conflicts(out: &CompileOutput, host_id: &str, diags: &mut Vec<Diagnostic>) {
    let mut dest_owners: BTreeMap<String, BTreeSet<Option<&str>>> = BTreeMap::new();
    for tagged in &out.specs {
        let path = normalize_separators(&tagged.spec.relative_path);
        dest_owners
            .entry(path)
            .or_default()
            .insert(tagged.spec.plugin.as_deref());
    }
    for (plugin, path) in &out.unrendered {
        let norm = normalize_separators(path);
        dest_owners
            .entry(norm)
            .or_default()
            .insert(plugin.as_deref());
    }
    for asset in &out.assets {
        let norm = normalize_separators(&asset.dest);
        dest_owners
            .entry(norm)
            .or_default()
            .insert(asset.plugin.as_deref());
    }

    let dest_set: BTreeSet<&str> = dest_owners.keys().map(String::as_str).collect();
    let mut conflicts: BTreeSet<(&str, &str)> = BTreeSet::new();

    for path in dest_owners.keys() {
        let mut start = 0;
        while let Some(offset) = path[start..].find('/') {
            let slash = start + offset;
            let ancestor = &path[..slash];
            if !ancestor.is_empty() && dest_set.contains(ancestor) {
                conflicts.insert((ancestor, path.as_str()));
            }
            start = slash + 1;
        }
    }

    for (ancestor, child) in conflicts {
        let anc_owners = &dest_owners[ancestor];
        let child_owners = &dest_owners[child];
        let same_owner = anc_owners.len() == 1 && anc_owners == child_owners;
        let rule = if same_owner {
            &rules::WLP015
        } else {
            &rules::WLP002
        };
        diags.push(Diagnostic::error(
            rule,
            format!(
                "`{ancestor}` is written as a file on `{host_id}`, but `{child}` needs it as a \
                 directory"
            ),
        ));
    }
}

#[cfg(test)]
mod tests {
    use super::{GateEntry, check};
    use crate::commands::pipeline::{AssetCopy, CompileOutput, TaggedSpec};
    use std::collections::BTreeMap;
    use std::path::PathBuf;
    use weaft_core::pipeline::emit::EmittedSpec;
    use weaft_core::pipeline::resolve::Placement;
    use weaft_hosts::capability::{self, HostCapabilities};
    use weaft_hosts::kind::ArtifactKind;
    use weaft_hosts::rules;

    fn empty_out(host: &'static HostCapabilities) -> CompileOutput {
        CompileOutput {
            is_collection: true,
            host,
            specs: Vec::new(),
            diags: Vec::new(),
            assets: Vec::new(),
            inline: BTreeMap::new(),
            package_paths: BTreeMap::new(),
            unrendered: Vec::new(),
            entries: Vec::new(),
        }
    }

    fn spec(path: &str, plugin: Option<&str>, merge: bool) -> TaggedSpec {
        TaggedSpec {
            spec: EmittedSpec {
                relative_path: PathBuf::from(path),
                contents: String::new(),
                merge,
                plugin: plugin.map(str::to_owned),
            },
            budget: None,
            host_id: "cursor",
            source: None,
        }
    }

    fn asset(dest: &str, plugin: Option<&str>) -> AssetCopy {
        AssetCopy {
            plugin: plugin.map(str::to_owned),
            source: PathBuf::from("src"),
            dest: PathBuf::from(dest),
        }
    }

    fn entry(plugin: &str, kind: ArtifactKind, name: &str, placement: Placement) -> GateEntry {
        GateEntry {
            plugin: Some(plugin.to_owned()),
            kind,
            name: name.to_owned(),
            placement,
        }
    }

    #[test]
    fn gate_unit_rules() {
        check_rule_a_cases();
        check_rule_b_and_c_cases();
        check_rule_d_and_unrendered_cases();
    }

    fn check_rule_a_cases() {
        let cursor = capability::by_id("cursor").unwrap();
        let claude = capability::by_id("claude-code").unwrap();

        // (a) namespaced == false, two plugins -> one clash; each pair reported once.
        let mut out = empty_out(cursor);
        out.entries = vec![
            entry("beta", ArtifactKind::Skill, "shared", Placement::Package),
            entry("alpha", ArtifactKind::Skill, "shared", Placement::Package),
            entry("alpha", ArtifactKind::Skill, "shared", Placement::Package),
        ];
        let diags = check(&out);
        assert_eq!(diags.len(), 1, "got: {diags:#?}");
        assert_eq!(diags[0].rule(), &rules::WLP002);
        assert!(diags[0].plugin.is_none());
        assert!(diags[0].message.contains("skill `shared`"));
        assert!(diags[0].message.contains("`alpha` and `beta`"));

        // (a) namespaced == true (claude-code skills) -> none.
        let mut out = empty_out(claude);
        out.entries = vec![
            entry("alpha", ArtifactKind::Skill, "shared", Placement::Package),
            entry("beta", ArtifactKind::Skill, "shared", Placement::Package),
        ];
        assert!(check(&out).is_empty());

        // (a) Inline pair -> none (weaft prefixes opencode ids).
        let mut out = empty_out(cursor);
        out.entries = vec![
            entry("alpha", ArtifactKind::Skill, "shared", Placement::Inline),
            entry("beta", ArtifactKind::Skill, "shared", Placement::Inline),
        ];
        assert!(check(&out).is_empty());
    }

    fn check_rule_b_and_c_cases() {
        let cursor = capability::by_id("cursor").unwrap();
        let claude = capability::by_id("claude-code").unwrap();

        // (b) same path two plugins -> clash; same plugin -> duplicate; `a\b` vs `a/b` collide.
        let mut out = empty_out(cursor);
        out.specs = vec![
            spec(r"a\b", Some("alpha"), false),
            spec("a/b", Some("beta"), false),
            spec("dup/file.md", Some("alpha"), false),
            spec("dup/file.md", Some("alpha"), false),
            spec("dup/file.md", Some("alpha"), false),
        ];
        let diags = check(&out);
        assert_eq!(diags.len(), 2, "each pair once; got: {diags:#?}");
        assert_eq!(diags[0].rule(), &rules::WLP002);
        assert!(diags[0].message.contains("`a/b`"));
        assert_eq!(diags[1].rule(), &rules::WLP015);
        assert!(diags[1].message.contains("`dup/file.md`"));

        // (c) asset dest equal to a spec path -> duplicate.
        let mut out = empty_out(claude);
        out.specs = vec![spec("p/s/SKILL.md", Some("alpha"), false)];
        out.assets = vec![asset("p/s/SKILL.md", Some("alpha"))];
        let diags = check(&out);
        assert_eq!(diags.len(), 1, "got: {diags:#?}");
        assert_eq!(diags[0].rule(), &rules::WLP015);
        assert!(diags[0].message.contains("`p/s/SKILL.md`"));
    }

    fn check_rule_d_and_unrendered_cases() {
        let cursor = capability::by_id("cursor").unwrap();
        let claude = capability::by_id("claude-code").unwrap();

        // (d) file/dir conflict: same owner -> duplicate; different owner -> clash; sibling -> none.
        let mut out = empty_out(claude);
        out.specs = vec![spec("p/s/SKILL.md", Some("alpha"), false)];
        out.assets = vec![
            asset("p/s/SKILL.md/n.txt", Some("alpha")),
            asset("p/s/SKILL.md-x/n.txt", Some("alpha")),
        ];
        let diags = check(&out);
        assert_eq!(diags.len(), 1, "sibling must not match; got: {diags:#?}");
        assert_eq!(diags[0].rule(), &rules::WLP015);
        assert!(diags[0].message.contains("`p/s/SKILL.md`"));
        assert!(diags[0].message.contains("`p/s/SKILL.md/n.txt`"));

        let mut out = empty_out(claude);
        out.specs = vec![spec("p/s/SKILL.md", Some("alpha"), false)];
        out.assets = vec![asset("p/s/SKILL.md/n.txt", Some("beta"))];
        let diags = check(&out);
        assert_eq!(diags.len(), 1, "got: {diags:#?}");
        assert_eq!(diags[0].rule(), &rules::WLP002);

        // unrendered path equal to another plugin's spec -> clash.
        let mut out = empty_out(cursor);
        out.specs = vec![spec(".codex/agents/r.toml", Some("alpha"), false)];
        out.unrendered = vec![(Some("beta".into()), PathBuf::from(".codex/agents/r.toml"))];
        let diags = check(&out);
        assert_eq!(diags.len(), 1, "got: {diags:#?}");
        assert_eq!(diags[0].rule(), &rules::WLP002);
        assert!(diags[0].message.contains("`.codex/agents/r.toml`"));
    }
}
