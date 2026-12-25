use super::*;

/// Declare both a native skill and a subagent for a single host.
fn project_with_skill_and_subagent(tag: &str, host: &str) -> crate::support::Scratch {
    let root = project_with_one_skill(tag, host);
    std::fs::create_dir_all(root.join("agents")).unwrap();
    std::fs::write(
        root.join("agents/reviewer.md"),
        "---\nname: reviewer\ndescription: A demo subagent.\n---\nReview the diff.\n",
    )
    .unwrap();
    root
}

/// A dry-run render failure should appear once alongside findings already collected by lint.
fn assert_lint_render_count(tag: &str, path: &str) {
    let root = tmp_dir(tag);
    let artifact = root.join(path);
    std::fs::create_dir_all(artifact.parent().unwrap()).unwrap();
    std::fs::write(
        root.join("weaft.yaml"),
        "name: render-abort\nversion: 0.1.0\ntargets:\n  supported:\n    - claude-code\n",
    )
    .unwrap();
    // An undefined host field fails rendering, and an unknown target adds a separate finding.
    std::fs::write(
        artifact,
        "---\nname: rev\ndescription: render fixture.\ntargets:\n  supported:\n    - claude-code\n    - nonexistent-host\n---\nUses {{ host.does_not_exist }}.\n",
    )
    .unwrap();

    weaft()
        .args(["lint", "--manifest-path"])
        .arg(&root)
        .assert()
        .failure()
        // The non-render finding survives (proves the report was not aborted)...
        .stderr(predicate::str::contains("nonexistent-host"))
        // ...and the render failure is itself surfaced as a collected diagnostic.
        .stderr(predicate::str::contains("error[WLT001 render]:").count(1));

    drop(std::fs::remove_dir_all(&root));
}

// --- ADR-0007: directory-based skill layout, end-to-end through the CLI ---
//
// These integration tests exercise the full directory-layout pipeline (parse → per-skill loader →
// render → emit → lint) against temp-dir projects, so the committed quickstart and its snapshots
// stay untouched (the snapshot oracle remains flat-only, ADR §11).

/// Write a directory-layout project targeting `host` with one `skills/greeter/SKILL.md` whose body
/// includes a sibling phase file, returning the project root. Mirrors the temp-dir convention used
/// by the other CLI fixtures (`tmp_dir(tag)` + per-test tag).
fn directory_skill_project(tag: &str, host: &str) -> crate::support::Scratch {
    let root = tmp_dir(tag);
    std::fs::create_dir_all(root.join("skills/greeter/phases")).unwrap();
    std::fs::write(
        root.join("weaft.yaml"),
        format!("name: {tag}\nversion: 0.1.0\ntargets:\n  supported:\n    - {host}\n"),
    )
    .unwrap();
    std::fs::write(
        root.join("skills/greeter/SKILL.md"),
        "---\nname: greeter\ndescription: a directory-layout skill.\n---\n{% include \"phases/intro.md\" %}\n",
    )
    .unwrap();
    std::fs::write(
        root.join("skills/greeter/phases/intro.md"),
        "Greet the user warmly.\n",
    )
    .unwrap();
    root
}

/// Check every emitted finding against the registry and return the IDs for coverage assertions.
fn strict_fixture_rule_ids(root: &std::path::Path, strict: bool) -> Vec<&'static str> {
    let mut command = weaft();
    command.arg("lint");
    if strict {
        command.arg("--strict");
    }
    let assertion = command.arg("--manifest-path").arg(root).assert();
    let assertion = if strict {
        assertion.failure()
    } else {
        assertion.success()
    };
    let stderr = std::str::from_utf8(&assertion.get_output().stderr).unwrap();
    stderr
        .lines()
        .filter(|line| line.starts_with("warning[") || line.starts_with("error["))
        .map(|line| {
            let (severity, rest) = line.split_once('[').unwrap();
            let (label, _) = rest.split_once("]: ").unwrap();
            let (code, name) = label
                .split_once(' ')
                .unwrap_or_else(|| panic!("missing rule name in {line}"));
            let rule = weaft_hosts::rules::by_code(code).unwrap();
            assert_eq!(name, rule.name());
            assert_eq!(
                severity,
                if strict && rule.owner() == weaft_hosts::rules::Owner::Weaft && rule.escalates() {
                    "error"
                } else {
                    "warning"
                }
            );
            rule.code()
        })
        .collect()
}

#[test]
fn build_antigravity_only_warns_once_per_declared_artifact() {
    let root = project_with_antigravity_drops("antigravity-warns-per-artifact");
    let out = root.join("dist");

    weaft()
        .args(["build", "--target", "antigravity", "--manifest-path"])
        .arg(&root)
        .arg("--out")
        .arg(&out)
        .assert()
        .success()
        .stderr(predicate::str::contains("WLC001 dropped").count(2))
        .stderr(predicate::str::contains("cleanup"))
        .stderr(predicate::str::contains("settings"))
        .stderr(predicate::str::contains("error[").not());

    drop(std::fs::remove_dir_all(&root));
}

#[test]
fn init_default_targets_are_registry_derived() {
    // `weaft init` with NO `--target` must prefill `targets.supported` from the registry's
    // init-default set (`capability::init_default_ids()` == [claude-code, cursor]), not a hardcoded
    // literal. Asserting against the registry helper (not a `["claude-code","cursor"]` constant in
    // the test) keeps this a single-source guard: if the init-default flags change, the expectation
    // tracks them. `init_then_build_roundtrips` independently pins that hello.md/reviewer.md still
    // scaffold and build, so this case focuses on the manifest's supported set.
    let parent = tmp_dir("init-registry-default");
    std::fs::create_dir_all(&parent).unwrap();

    weaft()
        .args(["init", "demo", "--path"])
        .arg(&parent)
        .assert()
        .success();

    let manifest = std::fs::read_to_string(parent.join("demo/weaft.yaml"))
        .expect("init must write demo/weaft.yaml");

    // Every init-default host id (from the registry) must appear as a supported target...
    let defaults = weaft_hosts::capability::init_default_ids();
    assert!(
        !defaults.is_empty(),
        "the registry must declare at least one init-default host",
    );
    for id in &defaults {
        assert!(
            manifest.contains(&format!("- {id}")),
            "init weaft.yaml must list the registry init-default `{id}` as a supported target; \
             got:\n{manifest}",
        );
    }

    // ...and no NON-default known host id may leak into the scaffolded supported set (proves the
    // default set is exactly the registry init-default set, not an over-broad literal).
    for host in weaft_hosts::capability::all() {
        if !host.init_default {
            assert!(
                !manifest.contains(&format!("- {}", host.id)),
                "init must not scaffold the non-default host `{}` into targets.supported; got:\n{manifest}",
                host.id,
            );
        }
    }

    drop(std::fs::remove_dir_all(&parent));
}

#[test]
fn targets_lists_all_hosts_with_honesty_footer() {
    // The `targets` table must list every registered host id and keep the honesty footer verbatim
    // (C-BUDGET-HONESTY: budgets are weaft heuristics; token counts are approximate).
    let mut cmd = weaft();
    let assert = cmd.arg("targets").assert().success();
    let assert = [
        "claude-code",
        "cursor",
        "agents-md",
        "opencode",
        "codex",
        "antigravity",
        "pi",
    ]
    .into_iter()
    .fold(assert, |a, id| a.stdout(predicate::str::contains(id)));
    // Match the load-bearing word stems
    // ("heuristic"/"approximat") rather than the exact sentence, so a reworded-but-honest footer
    // still passes while a removed disclaimer fails.
    assert
        .stdout(predicate::str::contains("heuristic"))
        .stdout(predicate::str::contains("approximat"));
}

#[test]
fn targets_surfaces_per_kind_disposition() {
    // Several kind cells are `Drop` (agents-md subagents and Cursor config kinds),
    // so a disposition-aware table must surface "drop" somewhere.
    weaft()
        .arg("targets")
        .assert()
        .success()
        .stdout(predicate::str::contains("drop").or(predicate::str::contains("Drop")));
}

#[test]
fn tokens_preserves_honesty_and_reports_a_supported_skill_budget() {
    // The claude-code Skill cell is non-Drop, so its 8000-token budget is reported alongside the
    // "approximations" honesty note (C-BUDGET-HONESTY).
    weaft()
        .args(["tokens", "--manifest-path"])
        .arg(quickstart())
        .assert()
        .success()
        .stdout(predicate::str::contains("/8000"))
        .stdout(predicate::str::contains("approximat"));
}

#[test]
fn tokens_omits_a_subagent_on_base_pi() {
    let root = project_with_skill_and_subagent("tokens-pi-drop", "pi");

    weaft()
        .args(["tokens", "--manifest-path"])
        .arg(&root)
        .assert()
        .success()
        .stdout(predicate::str::contains("cleaner"))
        .stdout(predicate::str::contains("reviewer").not())
        // Honesty disclaimer is preserved regardless of which artifacts report.
        .stdout(predicate::str::contains("approximat"));

    drop(std::fs::remove_dir_all(&root));
}

#[test]
fn unknown_target_help_is_registry_derived_listing_antigravity() {
    // The help lists `capability::known_ids()`; seeing the newest host (antigravity) proves it is
    // registry-derived. The miette diagnostic renders to stderr.
    let root = project_with_one_skill("unknown-target-help", "claude-code");

    weaft()
        .args(["build", "--target", "bogus", "--manifest-path"])
        .arg(&root)
        .assert()
        .failure()
        // The diagnostic still names the offending id...
        .stderr(predicate::str::contains("bogus"))
        // ...and the registry-derived help must list antigravity (absent from the old literal).
        .stderr(predicate::str::contains("antigravity"));

    drop(std::fs::remove_dir_all(&root));
}

#[test]
fn build_refuses_an_unknown_declared_target_id() {
    // A typo in weaft.yaml `targets.supported` (no `--target` given) must FAIL the build with the
    // unknown-target error — not silently select zero targets and exit 0 (a success-reporting
    // no-op). `lint` reports the same typo via the `targets` lint, but `build` must refuse outright.
    let root = project_with_one_skill("build-bad-declared-target", "claud-code");

    weaft()
        .args(["build", "--manifest-path"])
        .arg(&root)
        .arg("--out")
        .arg(root.join("dist"))
        .assert()
        .failure()
        .stderr(predicate::str::contains("unknown target"))
        .stderr(predicate::str::contains("claud-code"));

    drop(std::fs::remove_dir_all(&root));
}

#[test]
fn lint_reports_findings_even_when_a_render_fails() {
    assert_lint_render_count("lint-render-no-abort", "agents/rev.md");
}

#[test]
fn lint_deduplicates_a_render_failure_seen_by_the_budget_pass() {
    assert_lint_render_count("lint-render-dedup", "skills/rev.md");
}

#[test]
fn build_directory_layout_skill_emits_file() {
    // End-to-end (ADR §1, §2, §14): a directory skill must parse, resolve its phase include from
    // its own dir, render, and emit to claude-code's `skills/<name>/SKILL.md` layout — with the
    // rendered phase text in the emitted file.
    let root = directory_skill_project("dir-build", "claude-code");
    let out = root.join("dist");

    weaft()
        .args(["build", "--manifest-path"])
        .arg(&root)
        .arg("--out")
        .arg(&out)
        .assert()
        .success();

    let emitted = out.join("claude-code/skills/greeter/SKILL.md");
    assert!(
        emitted.is_file(),
        "a directory-layout skill must emit claude-code/skills/greeter/SKILL.md",
    );
    let text = std::fs::read_to_string(&emitted).expect("read emitted SKILL.md");
    assert!(
        text.contains("Greet the user warmly."),
        "the emitted file must carry the rendered phase include content; got:\n{text}",
    );

    drop(std::fs::remove_dir_all(&root));
}

#[test]
fn build_mixed_flat_and_directory_skills() {
    // A project may mix forms (ADR §2): a flat `skills/flat.md` and a directory `skills/dir/SKILL.md`
    // must both build and emit for claude-code.
    let root = tmp_dir("mixed-build");
    std::fs::create_dir_all(root.join("skills/dir")).unwrap();
    std::fs::write(
        root.join("weaft.yaml"),
        "name: mixed-build\nversion: 0.1.0\ntargets:\n  supported:\n    - claude-code\n",
    )
    .unwrap();
    std::fs::write(
        root.join("skills/flat.md"),
        "---\nname: flat\ndescription: a flat skill.\n---\nFlat body.\n",
    )
    .unwrap();
    std::fs::write(
        root.join("skills/dir/SKILL.md"),
        "---\nname: dir\ndescription: a directory skill.\n---\nDir body.\n",
    )
    .unwrap();
    let out = root.join("dist");

    weaft()
        .args(["build", "--manifest-path"])
        .arg(&root)
        .arg("--out")
        .arg(&out)
        .assert()
        .success();

    assert!(
        out.join("claude-code/skills/flat/SKILL.md").is_file(),
        "the flat skill must emit claude-code/skills/flat/SKILL.md",
    );
    assert!(
        out.join("claude-code/skills/dir/SKILL.md").is_file(),
        "the directory skill must emit claude-code/skills/dir/SKILL.md",
    );

    drop(std::fs::remove_dir_all(&root));
}

#[test]
fn lint_strict_escalates_only_registered_rules() {
    // ADR-0016's strict test lives here because weaft-hosts cannot run weaft's passes without a cycle.
    let root = strict_lint_project_at("strict-lint-rules");
    for strict in [false, true] {
        let mut ids = strict_fixture_rule_ids(&root, strict);
        ids.sort_unstable();
        assert_eq!(ids, ["WLB001", "WLB002", "WLX002"]);
    }
    drop(std::fs::remove_dir_all(&root));
}

#[test]
fn lint_corpus_uses_live_weaft_rules() {
    use weaft_hosts::rules::Owner;

    let strict_fixture = strict_lint_project_at("lint-rule-corpus");
    for root in [quickstart(), strict_fixture.to_path_buf()] {
        let project = weaft_core::parse::load_project(&root).unwrap();
        let findings = weaft_core::lint::run(&project, false, &|_| true);
        assert!(!findings.is_empty(), "expected lint findings in {root:?}");
        for finding in findings {
            let rule = finding.rule();
            assert_eq!(rule.owner(), Owner::Weaft, "{rule}");
            assert!(rule.is_live(), "{rule}");
        }
    }
    drop(std::fs::remove_dir_all(strict_fixture));
}

#[test]
fn lint_warns_on_duplicate_skill_forms() {
    // ADR §6: both `skills/dup.md` and `skills/dup/SKILL.md` present → `weaft lint` exits 0 with a
    // `duplicate_skill` warning, and `weaft lint --strict` exits non-zero (the warning escalates).
    let root = tmp_dir("dup-lint");
    std::fs::create_dir_all(root.join("skills/dup")).unwrap();
    std::fs::write(
        root.join("weaft.yaml"),
        "name: dup-lint\nversion: 0.1.0\ntargets:\n  supported:\n    - claude-code\n",
    )
    .unwrap();
    std::fs::write(
        root.join("skills/dup.md"),
        "---\nname: dup\ndescription: flat form.\n---\nFlat body.\n",
    )
    .unwrap();
    std::fs::write(
        root.join("skills/dup/SKILL.md"),
        "---\nname: dup\ndescription: directory form.\n---\nDir body.\n",
    )
    .unwrap();

    weaft()
        .args(["lint", "--manifest-path"])
        .arg(&root)
        .assert()
        .success()
        .stderr(predicate::str::contains("WLX002 duplicate-skill"));

    weaft()
        .args(["lint", "--strict", "--manifest-path"])
        .arg(&root)
        .assert()
        .failure()
        .stderr(predicate::str::contains("WLX002 duplicate-skill"));

    drop(std::fs::remove_dir_all(&root));
}

#[test]
fn lint_warns_on_directory_without_skill_md() {
    // ADR §7: a `skills/x/` with `.md` files but no SKILL.md → `weaft lint` exits 0 with a
    // `missing_skill_md` warning naming the ignored directory.
    let root = tmp_dir("missing-skillmd-lint");
    std::fs::create_dir_all(root.join("skills/x")).unwrap();
    std::fs::write(
        root.join("weaft.yaml"),
        "name: missing-skillmd-lint\nversion: 0.1.0\ntargets:\n  supported:\n    - claude-code\n",
    )
    .unwrap();
    std::fs::write(
        root.join("skills/x/notes.md"),
        "loose notes, not a SKILL.md\n",
    )
    .unwrap();

    weaft()
        .args(["lint", "--manifest-path"])
        .arg(&root)
        .assert()
        .success()
        .stderr(predicate::str::contains("WLS003 missing-skill-md"));

    drop(std::fs::remove_dir_all(&root));
}
