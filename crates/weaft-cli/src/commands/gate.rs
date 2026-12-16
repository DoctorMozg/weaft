//! Collision gate over the selected and conservatively reserved host inventory.

use super::archive::portable_path_key;
use super::build::{filesystem_member_path, normalize_separators};
use super::pipeline::CompileOutput;
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use weaft_core::diag::Diagnostic;
use weaft_core::pipeline::resolve::Placement;
use weaft_hosts::kind::ArtifactKind;
use weaft_hosts::rules;

/// Normalize a relative path for gate comparisons: `/` separators, collapsing `.` and empty
/// segments (so `a//b` and `./a/b` normalize to `a/b`).
fn gate_path(path: &Path) -> String {
    normalize_separators(path)
        .split('/')
        .filter(|seg| !seg.is_empty() && *seg != ".")
        .collect::<Vec<_>>()
        .join("/")
}

/// One resolved artifact entry recorded for the collision gate (every unit, every artifact that
/// targets the host).
pub(crate) struct GateEntry {
    pub plugin: Option<String>,
    pub kind: ArtifactKind,
    pub name: String,
    pub placement: Placement,
}

/// Check all package claims, or collisions involving companions in a flat build.
pub(crate) fn check(out: &CompileOutput) -> Vec<Diagnostic> {
    let mut diags = Vec::new();
    if !out.is_collection && out.companions.is_empty() {
        return diags;
    }
    let host_id = out.host.id;

    if out.is_collection {
        check_unnamespaced_packages(out, host_id, &mut diags);
    }

    if out.is_collection {
        check_collisions(out, false, &mut diags);
    }
    if !out.companions.is_empty() {
        check_collisions(out, true, &mut diags);
    }

    diags
}

fn check_collisions(out: &CompileOutput, companions: bool, diags: &mut Vec<Diagnostic>) {
    let mut paths: BTreeMap<String, Vec<Claim<'_>>> = BTreeMap::new();
    for claim in out.claims() {
        let path = if companions {
            claim.destination_path()
        } else {
            gate_path(claim.path)
        };
        let key = if companions {
            portable_path_key(&path)
        } else {
            path
        };
        paths.entry(key).or_default().push(claim);
    }
    check_path_collisions(&paths, out.host.id, companions, diags);
    check_ancestor_conflicts(&paths, out.host.id, companions, diags);
}

type KindKey<'a> = (usize, &'a str);
type KindGroup<'a> = (ArtifactKind, BTreeSet<&'a str>);
pub(super) struct Claim<'a> {
    pub path: &'a Path,
    plugin: Option<&'a str>,
    pub(super) authored: Option<&'a str>,
    merge: bool,
    legacy_asset: bool,
    pub(super) companion: bool,
}

impl Claim<'_> {
    fn destination_path(&self) -> String {
        if self.legacy_asset || self.companion {
            filesystem_member_path(self.path)
        } else {
            gate_path(self.path)
        }
    }
}

impl CompileOutput {
    pub(super) fn claims(&self) -> impl Iterator<Item = Claim<'_>> {
        self.specs
            .iter()
            .map(|item| Claim {
                path: &item.spec.relative_path,
                plugin: item.spec.plugin.as_deref(),
                authored: item
                    .source
                    .as_ref()
                    .map(|source| source.source_path.as_str()),
                merge: item.spec.merge,
                legacy_asset: false,
                companion: false,
            })
            .chain(self.unrendered.iter().map(|item| {
                Claim {
                    path: &item.path,
                    plugin: item.plugin.as_deref(),
                    authored: item
                        .source
                        .as_ref()
                        .map(|source| source.source_path.as_str()),
                    merge: false,
                    legacy_asset: false,
                    companion: false,
                }
            }))
            .chain(self.assets.iter().map(|item| Claim {
                path: &item.dest,
                plugin: item.plugin.as_deref(),
                authored: Some(&item.source_path),
                merge: false,
                legacy_asset: true,
                companion: false,
            }))
            .chain(self.companions.iter().map(|item| Claim {
                path: &item.path,
                plugin: item.plugin.as_deref(),
                authored: Some(&item.source.source_path),
                merge: false,
                legacy_asset: false,
                companion: true,
            }))
    }
}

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

fn check_path_collisions(
    paths: &BTreeMap<String, Vec<Claim<'_>>>,
    host: &str,
    companions: bool,
    diags: &mut Vec<Diagnostic>,
) {
    for (path, claims) in paths {
        let mut owners = BTreeSet::new();
        for (i, a) in claims.iter().enumerate() {
            for b in &claims[i + 1..] {
                if companions != (a.companion || b.companion) {
                    continue;
                }
                if companions {
                    diags.push(companion_collision(
                        host,
                        a,
                        b,
                        "both write",
                        &a.destination_path(),
                    ));
                } else if !(a.merge && b.merge) {
                    owners.insert((a.plugin.min(b.plugin), a.plugin.max(b.plugin)));
                }
            }
        }
        for (a, b) in owners {
            diags.push(path_collision_diag(path, a, b, host));
        }
    }
}

fn companion_collision(
    host: &str,
    a: &Claim<'_>,
    b: &Claim<'_>,
    reason: &str,
    path: &str,
) -> Diagnostic {
    let rule = if a.plugin == b.plugin {
        &rules::WLP015
    } else {
        &rules::WLP002
    };
    let source_a = a.authored.unwrap_or("generated output");
    let source_b = b.authored.unwrap_or("generated output");
    Diagnostic::error(
        rule,
        format!("`{source_a}` and `{source_b}` {reason} `{path}` on `{host}`"),
    )
}

fn path_collision_diag(path: &str, a: Option<&str>, b: Option<&str>, host_id: &str) -> Diagnostic {
    if a == b {
        let msg = match a {
            Some(p) => format!("plugin `{p}` writes `{path}` twice on `{host_id}`"),
            None => format!("weaft.yaml writes `{path}` twice on `{host_id}`"),
        };
        Diagnostic::error(&rules::WLP015, msg)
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
        Diagnostic::error(&rules::WLP002, msg)
    }
}

/// A file may conflict with any proper path ancestor, even if the claims differ in depth.
fn check_ancestor_conflicts(
    paths: &BTreeMap<String, Vec<Claim<'_>>>,
    host: &str,
    companions: bool,
    diags: &mut Vec<Diagnostic>,
) {
    for (path, children) in paths {
        for (slash, _) in path.match_indices('/') {
            let ancestor = &path[..slash];
            let Some(parents) = paths.get(ancestor) else {
                continue;
            };
            let mut legacy_same_owner = None;
            for parent in parents {
                for child in children {
                    if companions != (parent.companion || child.companion) {
                        continue;
                    }
                    if companions {
                        diags.push(companion_collision(
                            host,
                            parent,
                            child,
                            "have a file/directory conflict at",
                            &parent.destination_path(),
                        ));
                    } else {
                        *legacy_same_owner.get_or_insert(true) &= parent.plugin == child.plugin;
                    }
                }
            }
            if let Some(same_owner) = legacy_same_owner {
                let rule = if same_owner {
                    &rules::WLP015
                } else {
                    &rules::WLP002
                };
                diags.push(Diagnostic::error(
                    rule,
                    format!("`{ancestor}` is written as a file on `{host}`, but `{path}` needs it as a directory"),
                ));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{GateEntry, check};
    use crate::commands::pipeline::{AssetCopy, CompileOutput, TaggedSpec, Unrendered};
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
            companions: Vec::new(),
            omitted: Vec::new(),
            incomplete_companion_roots: Vec::new(),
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
            source_path: "src".to_owned(),
            mode: 0o644,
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

        // (c) asset dest equal to a spec path -> duplicate; asset hitting a merged path -> clash;
        // duplicate `/` and leading `./` segments normalize before matching.
        let mut out = empty_out(claude);
        out.specs = vec![
            spec("./p//s/SKILL.md", Some("alpha"), false),
            spec("CLAUDE.md", Some("alpha"), true),
            spec("CLAUDE.md", Some("beta"), true),
        ];
        out.assets = vec![
            asset("p/s/SKILL.md", Some("alpha")),
            asset("CLAUDE.md", Some("beta")),
        ];
        let diags = check(&out);
        assert_eq!(diags.len(), 3, "got: {diags:#?}");
        assert!(
            diags
                .iter()
                .any(|d| d.rule() == &rules::WLP015 && d.message.contains("`p/s/SKILL.md`"))
        );
        assert!(
            diags
                .iter()
                .any(|d| d.rule() == &rules::WLP002 && d.message.contains("`CLAUDE.md`"))
        );
        assert!(
            diags
                .iter()
                .any(|d| d.rule() == &rules::WLP015 && d.message.contains("`CLAUDE.md`"))
        );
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
        out.unrendered = vec![Unrendered {
            plugin: Some("beta".into()),
            path: PathBuf::from(".codex/agents/r.toml"),
            source: None,
        }];
        let diags = check(&out);
        assert_eq!(diags.len(), 1, "got: {diags:#?}");
        assert_eq!(diags[0].rule(), &rules::WLP002);
        assert!(diags[0].message.contains("`.codex/agents/r.toml`"));
    }

    // D4D5 SELECTED VARIANT GATE TEST START
    #[test]
    fn selected_variant_collides_with_an_excluded_reservation_at_the_same_destination() {
        use crate::commands::pipeline::Companion;
        use weaft_hosts::sourcemap::SourceEntry;

        // Valid collection packages have separate roots. Build the shared destination at the gate.
        let destination = "plugins/selected/skills/review/scripts/run.sh";
        let selected = "plugins/selected/skills/review/scripts/run##claude-code.sh";
        let excluded = "plugins/excluded/skills/review/scripts/run##claude-code.sh";
        let mut out = empty_out(capability::by_id("claude-code").unwrap());
        out.companions.push(Companion {
            path: PathBuf::from(destination),
            plugin: Some("selected".into()),
            source: SourceEntry {
                artifact: "review".into(),
                kind: "companion".into(),
                source_path: selected.into(),
            },
            bytes: Some(b"#!/bin/sh\n".to_vec()),
            mode: 0o755,
            budget: None,
            icon: false,
        });
        assert!(check(&out).is_empty());

        out.companions.push(Companion {
            path: PathBuf::from(destination),
            plugin: Some("excluded".into()),
            source: SourceEntry {
                artifact: "review".into(),
                kind: "companion".into(),
                source_path: excluded.into(),
            },
            bytes: None,
            mode: 0o755,
            budget: None,
            icon: false,
        });
        let diags = check(&out);
        assert_eq!(diags.len(), 1, "{diags:#?}");
        assert_eq!(diags[0].rule(), &rules::WLP002);
        assert!(
            [selected, excluded, destination, "claude-code"]
                .iter()
                .all(|text| diags[0].message.contains(text)),
            "{diags:#?}"
        );

        out.companions.last_mut().unwrap().path =
            PathBuf::from("plugins/excluded/skills/review/scripts/run.sh");
        assert!(check(&out).is_empty());
    }
    // D4D5 SELECTED VARIANT GATE TEST END
}
