use super::*;

const HANDOFF_HOOKS: &str = "plugins/handoff/hooks/hooks.json";

/// One `WLH008` per listed host, each naming that host's leftover `handoff` hook as stale.
fn assert_deleted_source_stale(built: &Output, hosts: &[&str]) {
    let log = stderr(built);
    let lines: Vec<_> = log
        .lines()
        .filter(|line| line.starts_with(UNSAFE))
        .collect();
    assert_eq!(lines.len(), hosts.len(), "one WLH008 per stale host\n{log}");
    for host in hosts {
        let destination = format!("{host}/{HANDOFF_HOOKS}");
        assert!(
            lines
                .iter()
                .any(|line| line.contains(&destination) && has_word(line, "stale")),
            "WLH008 names {destination} as stale\n{log}"
        );
    }
    assert!(!log.contains("[WLH006 "), "{log}");
}

/// Deleting `hooks/` from a plugin that still ships a skill leaves no Hook artifact, yet the old
/// hook in a reused `--out` stays discoverable, so it withholds the host like an explicit drop.
#[test]
fn deleted_hook_source_withholds_every_host_still_holding_its_old_hook() {
    let project = Collection::new(BOTH, "");
    project.plugin("handoff", HANDOFF, &["handoff-stop.sh"]);
    add_skill(&project, "handoff");
    succeeded(&project.run(&["build", "--out", "out"]), "first build");
    for host in HOSTS {
        assert!(
            project.exists(&format!("out/{host}/{HANDOFF_HOOKS}")),
            "{host}: the first build left the hook that becomes stale"
        );
    }
    let trees: Vec<_> = HOSTS
        .iter()
        .map(|host| snapshot(&project.root().join(format!("out/{host}"))))
        .collect();

    fs::remove_dir_all(project.root().join("plugins/handoff/hooks")).unwrap();
    project.write(
        "plugins/handoff/skills/recall.md",
        "---\nname: recall\ndescription: Recalls notes.\n---\nRecall notes, newest first.\n",
    );
    let built = project.run(&["build", "--out", "out"]);
    failed(&built, "build over hooks whose source was deleted");
    assert_deleted_source_stale(&built, &HOSTS);
    for (host, tree) in HOSTS.iter().zip(&trees) {
        assert_eq!(
            &snapshot(&project.root().join(format!("out/{host}"))),
            tree,
            "{host}: the withheld host writes nothing"
        );
    }

    // Once Codex's leftover hook is cleared by hand, Codex publishes while Claude Code stays withheld.
    fs::remove_dir_all(project.root().join("out/codex/plugins/handoff/hooks")).unwrap();
    let built = project.run(&["build", "--out", "out"]);
    failed(&built, "build with one stale host left");
    assert_deleted_source_stale(&built, &["claude-code"]);
    assert_eq!(
        snapshot(&project.root().join("out/claude-code")),
        trees[0],
        "claude-code: the withheld host writes nothing"
    );
    let skill = text(&project.read("out/codex/plugins/handoff/skills/recall/SKILL.md"));
    assert!(
        skill.contains("newest first"),
        "later clean host publishes\n{skill}"
    );
    assert!(!project.exists(&format!("out/codex/{HANDOFF_HOOKS}")));
    let manifest: Value =
        serde_json::from_slice(&project.read(&manifest_path("codex", "handoff"))).unwrap();
    assert!(manifest.get("hooks").is_none(), "{manifest}");
}

#[test]
fn stale_output_of_an_unselected_plugin_does_not_withhold_a_filtered_build() {
    let project = Collection::new(BOTH, "");
    project.plugin("memo", MEMO, &["memory-inject.sh"]);
    project.plugin("handoff", HANDOFF, &["handoff-stop.sh"]);
    succeeded(&project.run(&["build", "--out", "out"]), "first build");
    let memo_tree = snapshot(&project.root().join("out/claude-code/plugins/memo"));

    project.write(MEMO_HOOKS, ROUTED_MEMO);
    project.write(
        "plugins/handoff/hooks/hooks.json",
        HANDOFF.replace("\"timeout\":10", "\"timeout\":15"),
    );
    let built = project.run(&["build", "--plugin", "handoff", "--out", "out"]);
    succeeded(&built, "filtered build");
    assert!(!stderr(&built).contains("WLH008"), "{}", log(&built));
    assert_eq!(
        snapshot(&project.root().join("out/claude-code/plugins/memo")),
        memo_tree,
        "the unselected plugin's stale tree stays as it was"
    );
    for host in HOSTS {
        let handoff = text(&project.read(&format!("out/{host}/plugins/handoff/hooks/hooks.json")));
        assert!(handoff.contains("\"timeout\": 15"), "{host}\n{handoff}");
    }
}
