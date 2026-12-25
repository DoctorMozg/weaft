//! Package roles resolve against the unit's own, declared and host-eligible roles only.

use super::dispatch_fixtures::{CollectionFixture, alpha, entry, package_codex};
use super::fixtures::{defaults, describe_dispatch_error};
use crate::render;
use crate::render::RoleLookup;

fn assert_rejected_package_role(fixture: &CollectionFixture, requested: &str, reason: &str) {
    fixture.skill(&format!("{{{{ dispatch('{requested}') }}}}\n"));
    let project = fixture.load();
    let unit = alpha(&project);
    let host = package_codex();
    let params = defaults(&project);
    let lookup = RoleLookup::new(unit, &host, &params, &[]);
    let ctx = lookup.ctx();
    assert!(
        !lookup.claims().is_empty(),
        "{requested}: no eligible roles to check"
    );
    for role in lookup.claims() {
        assert!(
            !matches!(
                role.name,
                "local-only" | "host-only" | "hidden" | "remote-lookalike"
            ),
            "ineligible role {:?} cannot claim a path",
            role.name
        );
    }
    let mut caller = entry(unit).clone();
    caller.frontmatter.name = "lookup-caller".into();
    let error = render::render_scoped(&caller, &ctx)
        .expect_err("unresolved role must fail the dispatch site");
    let message = describe_dispatch_error(&error).replace('\\', "/");
    for detail in ["codex", "skills/entry/SKILL.md", "lookup-caller", requested] {
        assert!(message.contains(detail), "{requested}: {message}");
    }
    assert!(message.contains(reason), "{message}");
    assert!(lookup.reached().is_empty(), "{requested}: {message}");
}

#[test]
fn own_role_wins_but_a_qualified_declared_dependency_can_be_selected() {
    let fixture = CollectionFixture::new();
    fixture.file("plugins/alpha/plugin.yaml", "dependencies: [beta]\n");
    fixture.role("alpha", "reviewer", "", "Own prompt.\n");
    fixture.role("beta", "reviewer", "", "Dependency prompt.\n");
    fixture.role(
        "alpha",
        "fallback-role",
        "targets: {supported: [claude-code]}\n",
        "Excluded own prompt.\n",
    );
    fixture.role("beta", "fallback-role", "", "Fallback prompt.\n");

    for (requested, owner, body) in [
        ("reviewer", "alpha", "Own prompt.\n"),
        ("beta:reviewer", "beta", "Dependency prompt.\n"),
        ("beta@local-market:reviewer", "beta", "Dependency prompt.\n"),
        ("fallback-role", "beta", "Fallback prompt.\n"),
    ] {
        fixture.skill(&format!("{{{{ dispatch('{requested}') }}}}\n"));
        let project = fixture.load();
        let unit = alpha(&project);
        let params = defaults(&project);
        let host = package_codex();
        let lookup = RoleLookup::new(unit, &host, &params, &[]);
        let ctx = lookup.ctx();
        render::render_scoped(entry(unit), &ctx).unwrap();
        let reached = lookup.reached();
        assert_eq!(reached.len(), 1);
        assert_eq!(reached[0].identity.owner, Some(owner));
        assert_eq!(reached[0].body, body);
    }
}

#[test]
fn package_rejects_missing_excluded_undeclared_and_ambiguous_roles() {
    let fixture = CollectionFixture::new();
    fixture.file(
        "plugins/alpha/plugin.yaml",
        "dependencies: [beta, gamma, held, shadow@remote-market]\n",
    );
    fixture.file(
        "plugins/held/plugin.yaml",
        "targets: {supported: [claude-code]}\n",
    );
    fixture.role(
        "alpha",
        "local-only",
        "targets: {supported: [claude-code]}\n",
        "Local.\n",
    );
    fixture.role("beta", "shared-role", "", "Beta prompt.\n");
    fixture.role("gamma", "shared-role", "", "Gamma prompt.\n");
    fixture.role("held", "host-only", "", "Host-excluded prompt.\n");
    fixture.role("undeclared", "hidden", "", "Undeclared prompt.\n");
    fixture.role("shadow", "remote-lookalike", "", "Local namesake prompt.\n");

    let unknown = " in this unit or its declared local dependencies";
    let excluded = " is excluded for codex";
    for (requested, reason, suffix) in [
        ("does-not-exist", "unknown role", unknown),
        ("local-only", "role", excluded),
        ("held:host-only", "role", excluded),
        ("undeclared:hidden", "unknown role", unknown),
        (
            "beta@remote-market:shared-role",
            "role",
            " names a nonlocal marketplace",
        ),
        ("remote-lookalike", "unknown role", unknown),
        ("shadow:remote-lookalike", "unknown role", unknown),
        (
            "shadow@local-market:remote-lookalike",
            "unknown role",
            unknown,
        ),
        (
            "shared-role",
            "ambiguous role",
            ": beta:shared-role, gamma:shared-role",
        ),
    ] {
        assert_rejected_package_role(
            &fixture,
            requested,
            &format!("{reason} {requested:?}{suffix}"),
        );
    }
}

#[test]
fn package_rejects_a_rendered_cycle_with_both_roles_named() {
    let fixture = CollectionFixture::new();
    fixture.file("plugins/alpha/plugin.yaml", "dependencies: [beta]\n");
    fixture.file("plugins/beta/plugin.yaml", "dependencies: [alpha]\n");
    fixture.skill("{{ dispatch('first') }}\n");
    fixture.role("alpha", "first", "", "{{ dispatch('beta:second') }}\n");
    fixture.role("beta", "second", "", "{{ dispatch('alpha:first') }}\n");
    let project = fixture.load();
    let unit = alpha(&project);
    let host = package_codex();
    let params = defaults(&project);
    let lookup = RoleLookup::new(unit, &host, &params, &[]);
    let ctx = lookup.ctx();
    let error = render::render_scoped(entry(unit), &ctx).unwrap_err();
    let message = describe_dispatch_error(&error).replace('\\', "/");
    for detail in ["codex", "cycle", "first", "second", "beta/agents/second.md"] {
        assert!(message.contains(detail), "{message}");
    }
}
