//! Markdown companions and host-native dispatch share the role lookup without evaluating guards.

use super::dispatch_fixtures::{CollectionFixture, alpha, entry, package_codex};
use super::fixtures::{defaults, describe_dispatch_error, find_artifact, newline_fixture};
use crate::render::{CompanionRender, RoleLookup};
use crate::{companions, params, render};
use weaft_hosts::capability::{self, AGENTS_MD};
use weaft_hosts::kind::ArtifactKind;
use weaft_hosts::rules::WLC001;

#[test]
fn markdown_guards_cannot_dispatch_roles_or_evaluate_prompts() {
    let fixture = CollectionFixture::new();
    fixture.skill("Primary skill.\n");
    fixture.role(
        "alpha",
        "guard-role",
        "targets: {codex: {model: ' rejected-model '}}\n",
        "Guard prompt.\n",
    );
    fixture.role("alpha", "broken-role", "", "{{ unevaluated_prompt }}");
    fixture.file(
        "plugins/alpha/plugin.yaml",
        "parameters: {show: {type: bool, default: false}}\n",
    );
    let host = package_codex();
    for (guard, omitted) in [
        ("host.id == 'codex' and params.show", true),
        (
            "weaft_codex_dispatch is defined and weaft_codex_dispatch('guard-role') is none",
            true,
        ),
        ("weaft_codex_dispatch('broken-role') is none", false),
    ] {
        let source = format!("---\nwhen: {guard}\n---\n{{{{ dispatch('broken-role') }}}}\n");
        fixture.file("plugins/alpha/skills/entry/references/guard.md", &source);
        fixture.file("plugins/alpha/shared/guard.md", &source);
        let project = fixture.load();
        let unit = alpha(&project);
        let params = params::resolve(&unit.info().parameters, &[]).unwrap();
        let lookup = RoleLookup::new(unit, &host, &params, &[]);
        let ctx = lookup.ctx();
        let owner = entry(unit);
        let companions = companions::discover(owner, unit).unwrap();
        let (_, companion) = companions.variants.select(host.id).next().unwrap();
        let plugin_files = &unit.plugin.unwrap().root_files.files;
        let (_, plugin_file) = plugin_files.select(host.id).next().unwrap();
        for result in [
            render::render_companion_scoped(owner, companion.unwrap(), &ctx),
            render::render_plugin_markdown_scoped(plugin_file.unwrap(), &ctx),
        ] {
            if omitted {
                assert!(
                    matches!(result.unwrap(), CompanionRender::Omitted { when } if when == guard)
                );
            } else {
                let message = describe_dispatch_error(&result.unwrap_err());
                assert!(
                    message.contains("weaft_codex_dispatch is unknown"),
                    "{message}"
                );
                assert!(!message.contains("unevaluated_prompt"), "{message}");
            }
        }
        assert!(lookup.reached().is_empty(), "{guard}");
        assert!(lookup.findings().is_empty(), "{guard}");
    }
}

#[test]
fn native_dispatch_keeps_host_tools_and_unsupported_dispatch_keeps_drop_diagnostic() {
    let (_tree, project) = newline_fixture(
        "{{ dispatch('reviewer') }}\n",
        &[(
            "agents/reviewer.md",
            "---\nname: reviewer\ndescription: Test role.\n---\nReview prompt.\n",
        )],
    );
    let unit = project.units()[0];
    let params = defaults(&project);
    let skill = find_artifact(&project, ArtifactKind::Skill, "newlines");

    for (host, expected) in [
        (
            &capability::CLAUDE_CODE,
            "Use `Task` to delegate the task to the `reviewer` subagent.",
        ),
        (
            &capability::ANTIGRAVITY,
            "Use `invoke_subagent` to delegate the task to the `reviewer` subagent.",
        ),
    ] {
        let lookup = RoleLookup::new(unit, host, &params, &[]);
        let ctx = lookup.ctx();
        let rendered = render::render_scoped(skill, &ctx).unwrap();
        assert_eq!(rendered.trim_end_matches('\n'), expected);
    }

    let lookup = RoleLookup::new(unit, &AGENTS_MD, &params, &[]);
    let ctx = lookup.ctx();
    let rendered = render::render_scoped(skill, &ctx).unwrap();
    assert_eq!(
        rendered.trim_end_matches('\n'),
        "Subagent dispatch is unavailable on agents-md."
    );
    assert!(
        crate::lint::run(&project, false, &|_| true)
            .iter()
            .any(|diag| diag.rule() == &WLC001
                && diag.message.contains(AGENTS_MD.id)
                && diag
                    .artifact
                    .as_ref()
                    .is_some_and(|artifact| artifact.name == "reviewer"))
    );
}
