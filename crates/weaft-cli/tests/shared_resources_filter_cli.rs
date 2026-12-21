//! Reservations of an excluded shared-resource recipient across directory, archive and preview output.

#[expect(dead_code, reason = "this suite uses only part of the fixture support")]
mod shared_resources_support;
#[expect(dead_code, reason = "this suite uses only the scratch fixture")]
mod zip_support;

use shared_resources_support::{Project, rule_lines, stderr, zip_members};
use std::collections::BTreeMap;
use zip_support::files::inventory;

/// Local and shared spellings that claim one installed path, as `(local, shared, local out, shared out)`.
const SHAPES: [(&str, &str, &str, &str); 3] = [
    ("shared/a.md", "a.md", "shared/a.md", "shared/a.md"),
    (
        "shared/Notes.md",
        "notes.md",
        "shared/Notes.md",
        "shared/notes.md",
    ),
    (
        "shared/n.md",
        "n.md/x.md",
        "shared/n.md",
        "shared/n.md/x.md",
    ),
];
const LOCAL: &str = "Local p.\n";
const SHARED: &str = "Shared p.\n";

#[derive(Clone, Copy, Debug)]
enum Surface {
    Directory,
    Archive,
    Preview,
}

const SURFACES: [Surface; 3] = [Surface::Directory, Surface::Archive, Surface::Preview];

/// Plugins `p` and `q` on claude-code; only `p` receives `resources/common`.
fn project(local: &str, local_body: &str, shared: &str, shared_body: &str) -> Project {
    let project = Project::new(
        "claude-code",
        "shared_resources:\n  - from: resources/common\n    plugins: [p]\n",
    );
    project.plugin("p", true, "");
    project.plugin("q", true, "");
    project.write("plugins/q/shared/own.md", "Own q.\n");
    project.write(&format!("plugins/p/{local}"), local_body);
    project.write(&format!("resources/common/{shared}"), shared_body);
    project
}

fn guarded(when: &str, body: &str) -> String {
    format!("---\nwhen: {when}\n---\n{body}")
}

fn preview_sections(stdout: &str) -> BTreeMap<String, String> {
    let mut sections = BTreeMap::new();
    let mut current: Option<(String, String)> = None;
    for line in stdout.lines() {
        if let Some(header) = line
            .strip_prefix("# === ")
            .and_then(|h| h.strip_suffix(" ==="))
        {
            sections.extend(current.take());
            if header.contains(" (omitted: when ") {
                continue;
            }
            let path = header.split_once(" (").map_or(header, |(path, _)| path);
            current = Some((path.to_owned(), String::new()));
        } else if let Some((_, body)) = current.as_mut() {
            body.push_str(line);
            body.push('\n');
        }
    }
    sections.extend(current);
    sections
}

/// Run one surface and return its exit code, stderr and installed `path -> bytes` view.
fn run(
    project: &Project,
    surface: Surface,
    selection: &[&str],
    t3: Option<&str>,
    out: &str,
) -> (Option<i32>, String, BTreeMap<String, Vec<u8>>) {
    let param = t3.map(|v| format!("t3={v}"));
    let mut args = vec!["--target", "claude-code"];
    args.extend_from_slice(selection);
    if let Some(param) = &param {
        args.extend(["--param", param.as_str()]);
    }
    match surface {
        Surface::Directory => args.extend(["--out", out]),
        Surface::Archive => args.extend(["--zip", "--out", out]),
        Surface::Preview => {},
    }
    let sub = if matches!(surface, Surface::Preview) {
        "preview"
    } else {
        "build"
    };
    let output = project.run(sub, &args);
    let code = output.status.code();
    let log = stderr(&output);
    if code != Some(0) {
        return (code, log, BTreeMap::new());
    }
    let view = match surface {
        Surface::Directory => inventory(&project.path().join(out).join("claude-code"))
            .into_iter()
            .filter_map(|(path, bytes)| bytes.map(|bytes| (path, bytes)))
            .collect(),
        Surface::Archive => zip_members(&project.path().join(out).join("claude-code.zip"))
            .into_iter()
            .map(|(path, member)| (path, member.payload.into_bytes()))
            .collect(),
        Surface::Preview => preview_sections(&String::from_utf8_lossy(&output.stdout))
            .into_iter()
            .map(|(path, body)| (path, body.into_bytes()))
            .collect(),
    };
    (code, log, view)
}

fn portion(view: &BTreeMap<String, Vec<u8>>, plugin: &str) -> BTreeMap<String, Vec<u8>> {
    let prefix = format!("plugins/{plugin}/");
    view.iter()
        .filter(|(path, _)| path.starts_with(&prefix))
        .map(|(path, bytes)| (path.clone(), bytes.clone()))
        .collect()
}

fn contains(haystack: &[u8], needle: &str) -> bool {
    String::from_utf8_lossy(haystack).contains(needle)
}

#[test]
fn excluded_recipient_guarded_pairs_do_not_block_other_plugins() {
    for (local, shared, local_out, shared_out) in SHAPES {
        let project = project(
            local,
            &guarded("params.t3", LOCAL),
            shared,
            &guarded("not params.t3", SHARED),
        );
        for surface in SURFACES {
            for (t3, active, bytes, other) in [
                ("false", shared_out, SHARED, LOCAL),
                ("true", local_out, LOCAL, SHARED),
            ] {
                let context = format!("{shared} {surface:?} t3={t3}");
                let (code, log, full) =
                    run(&project, surface, &[], Some(t3), &format!("full-{t3}"));
                assert_eq!(code, Some(0), "{context} unfiltered: {log}");
                let (code, log, filtered) = run(
                    &project,
                    surface,
                    &["--plugin", "q"],
                    Some(t3),
                    &format!("only-q-{t3}"),
                );
                assert_eq!(code, Some(0), "{context} --plugin q: {log}");
                assert!(
                    filtered.contains_key("plugins/q/shared/own.md"),
                    "{context}: {:?}",
                    filtered.keys()
                );
                assert_eq!(portion(&filtered, "q"), portion(&full, "q"), "{context}");
                assert!(portion(&filtered, "p").is_empty(), "{context}");

                let (code, log, selected) = run(
                    &project,
                    surface,
                    &["--plugin", "p"],
                    Some(t3),
                    &format!("only-p-{t3}"),
                );
                assert_eq!(code, Some(0), "{context} --plugin p: {log}");
                for (arm, view) in [("unfiltered", &full), ("--plugin p", &selected)] {
                    let path = format!("plugins/p/{active}");
                    assert!(
                        view.get(&path).is_some_and(|body| contains(body, bytes)),
                        "{context} {arm}: {path} lacks {bytes:?}: {:?}",
                        view.keys()
                    );
                    assert!(
                        !portion(view, "p")
                            .values()
                            .any(|body| contains(body, other)),
                        "{context} {arm}: inactive {other:?} shipped"
                    );
                }
            }
        }
    }
}

#[test]
fn excluded_recipient_active_pairs_collide_only_when_selected() {
    for (local, shared, _, _) in SHAPES {
        let project = project(local, LOCAL, shared, SHARED);
        for surface in SURFACES {
            let context = format!("{shared} {surface:?}");
            let (code, log, filtered) = run(&project, surface, &["--plugin", "q"], None, "only-q");
            assert_eq!(code, Some(0), "{context} --plugin q: {log}");
            assert!(
                filtered.contains_key("plugins/q/shared/own.md"),
                "{context}"
            );
            for selection in [&["--plugin", "p"][..], &[][..]] {
                let (code, log, _) = run(&project, surface, selection, None, "selected");
                assert_eq!(code, Some(1), "{context} {selection:?}: {log}");
                assert_collision(&log, local, shared, &format!("{context} {selection:?}"));
            }
        }

        let lint = project.run("lint", &["--plugin", "q"]);
        assert_eq!(
            lint.status.code(),
            Some(0),
            "{shared} lint: {}",
            stderr(&lint)
        );
        for selection in [&["--plugin", "p"][..], &[][..]] {
            let lint = project.run("lint", selection);
            let log = stderr(&lint);
            assert_eq!(
                lint.status.code(),
                Some(1),
                "{shared} lint {selection:?}: {log}"
            );
            assert_collision(&log, local, shared, &format!("{shared} lint {selection:?}"));
        }
    }
}

fn assert_collision(log: &str, local: &str, shared: &str, context: &str) {
    assert!(
        rule_lines(log, "WLP015").iter().any(|line| {
            line.contains(&format!("plugins/p/{local}"))
                && line.contains(&format!("resources/common/{shared}"))
                && line.contains("plugins/p/shared/")
        }),
        "{context}: {log}"
    );
}

#[test]
fn two_entries_claiming_one_path_collide_only_when_selected() {
    let project = Project::new(
        "claude-code",
        "shared_resources:\n  - {from: resources/a, plugins: [p]}\n  - {from: resources/b, plugins: [p]}\n",
    );
    project.plugin("p", true, "");
    project.plugin("q", true, "");
    project.write("resources/a/x.md", "From a.\n");
    project.write("resources/b/x.md", "From b.\n");
    for surface in SURFACES {
        let (code, log, _) = run(&project, surface, &["--plugin", "q"], None, "only-q");
        assert_eq!(code, Some(0), "{surface:?} --plugin q: {log}");
        for selection in [&["--plugin", "p"][..], &[][..]] {
            let (code, log, _) = run(&project, surface, selection, None, "selected");
            assert_eq!(code, Some(1), "{surface:?} {selection:?}: {log}");
            assert!(
                rule_lines(&log, "WLP015").iter().any(|line| {
                    line.contains("resources/a/x.md")
                        && line.contains("resources/b/x.md")
                        && line.contains("plugins/p/shared/x.md")
                }),
                "{surface:?} {selection:?}: {log}"
            );
        }
    }
}
