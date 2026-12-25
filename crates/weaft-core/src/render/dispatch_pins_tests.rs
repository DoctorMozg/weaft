//! Rejected pins and parameters keep the findings of the role that was evaluated.

use super::dispatch_fixtures::{CollectionFixture, alpha, entry, package_codex};
use super::fixtures::{defaults, describe_dispatch_error};
use crate::render::RoleLookup;
use crate::{params, render};
use weaft_hosts::rules::WLC017;

fn conditional_dependency_fixture() -> CollectionFixture {
    let fixture = CollectionFixture::new();
    fixture.file(
            "plugins/alpha/plugin.yaml",
            "dependencies: [beta, unused]\nparameters: {deep: {type: string, default: alpha-default}}\n",
        );
    fixture.file(
        "plugins/beta/plugin.yaml",
        "parameters: {deep: {type: bool, default: false}}\n",
    );
    fixture.file(
        "plugins/unused/plugin.yaml",
        "parameters: {deep: {type: int, default: 0}}\n",
    );
    fixture.role("unused", "unused", "", "{{ undefined_in_unused_role }}");
    fixture.role(
            "beta",
            "reviewer",
            "targets: {codex: {model: default-model, model_reasoning_effort: low, when: {deep: {model: 'flag`model', model_reasoning_effort: high}}}}\n",
            "Source selection: {{ params.deep }}.\n",
        );
    fixture.skill("{{ dispatch('reviewer') }}\n");
    fixture
}

fn assert_pin_finding_after_failed_render(calls: &str, role: &str, reason: &str) {
    let fixture = CollectionFixture::new();
    fixture.file("plugins/alpha/plugin.yaml", "dependencies: [beta]\n");
    fixture.role(
        "beta",
        "completed",
        "targets: {codex: {model: ' rejected-model '}}\n",
        "Renderable prompt.\n",
    );
    fixture.role(
        "beta",
        "broken",
        "targets: {codex: {model: ' rejected-model '}}\n",
        "{% include 'missing-role-fragment.j2' %}\n",
    );
    fixture.skill(calls);
    let project = fixture.load();
    let unit = alpha(&project);
    let host = package_codex();
    let params = defaults(&project);
    let lookup = RoleLookup::new(unit, &host, &params, &[]);
    let ctx = lookup.ctx();
    assert!(lookup.findings().is_empty());
    for _ in 0..2 {
        let error = render::render_scoped(entry(unit), &ctx).unwrap_err();
        let error = describe_dispatch_error(&error);
        assert!(error.contains(reason), "{error}");
        assert!(
            lookup.reached().is_empty(),
            "failed render must withhold role copies"
        );
        assert_beta_model_finding(&lookup, role);
    }
}

fn assert_beta_model_finding(lookup: &RoleLookup<'_>, role: &str) {
    let findings = lookup.findings();
    let [finding] = findings.as_slice() else {
        panic!("expected one evaluated pin finding for {role}, got {findings:?}");
    };
    assert_eq!(finding.beneficiary, Some("alpha"));
    let finding = &finding.diagnostic;
    assert_eq!(finding.rule(), &WLC017);
    assert_eq!(finding.host.as_deref(), Some("codex"));
    assert_eq!(finding.plugin.as_deref(), Some("beta"));
    assert_eq!(finding.artifact.as_ref().unwrap().name, role);
    let source = finding.location.as_ref().unwrap().replace('\\', "/");
    assert_eq!(source, format!("plugins/beta/agents/{role}.md"));
    assert!(finding.message.contains("targets.codex.model"));
    assert!(finding.message.contains(" rejected-model "));
}

#[test]
fn pin_findings_survive_missing_later_dispatch() {
    assert_pin_finding_after_failed_render(
        "{{ dispatch('completed') }}{{ dispatch('unknown-later') }}",
        "completed",
        "unknown role \"unknown-later\"",
    );
}

#[test]
fn pin_findings_survive_reached_body_failure() {
    assert_pin_finding_after_failed_render(
        "{{ dispatch('broken') }}",
        "broken",
        "missing-role-fragment.j2",
    );
}

#[test]
fn rejected_source_parameter_retains_only_independent_pin_finding() {
    let fixture = conditional_dependency_fixture();
    fixture.role(
            "beta",
            "reviewer",
            "targets: {codex: {model: ' rejected-model ', model_reasoning_effort: rejected-effort, when: {deep: {model_reasoning_effort: high}}}}\n",
            "{{ unevaluated_prompt }}",
        );
    let project = fixture.load();
    let unit = alpha(&project);
    let host = package_codex();
    let flags = [params::parse_override("deep=alpha-selected").unwrap()];
    let params = params::resolve(&unit.info().parameters, &flags).unwrap();
    let lookup = RoleLookup::new(unit, &host, &params, &flags);
    let ctx = lookup.ctx();
    let claims = lookup.claims();
    assert!(claims.iter().any(|role| role.name == "reviewer"));
    assert!(lookup.reached().is_empty());
    assert!(lookup.findings().is_empty());

    for _ in 0..2 {
        let error = render::render_scoped(entry(unit), &ctx).unwrap_err();
        let message = describe_dispatch_error(&error);
        for detail in [
            "parameters for beta:reviewer",
            "deep",
            "bool",
            "alpha-selected",
        ] {
            assert!(message.contains(detail), "{message}");
        }
        assert!(!message.contains("unevaluated_prompt"), "{message}");
        assert!(lookup.reached().is_empty());
        assert_eq!(lookup.claims(), claims);
        assert_beta_model_finding(&lookup, "reviewer");
    }
}

#[test]
fn rejected_source_parameter_retains_model_finding_with_conflicting_effort() {
    let fixture = conditional_dependency_fixture();
    fixture.file(
            "plugins/beta/plugin.yaml",
            "parameters:\n  deep: {type: bool, default: false}\n  first: {type: bool, default: true}\n  second: {type: bool, default: false}\n",
        );
    fixture.role("alpha", "completed", "", "Renderable prompt.\n");
    fixture.skill("{{ dispatch('completed') }}{{ dispatch('reviewer') }}");
    fixture.role(
            "beta",
            "reviewer",
            "targets:\n  codex:\n    model: ' rejected-model '\n    when:\n      first: {model_reasoning_effort: low}\n      second: {model_reasoning_effort: rejected-effort}\n",
            "{{ unevaluated_prompt }}",
        );
    let project = fixture.load();
    let unit = alpha(&project);
    let host = package_codex();

    for second in ["second=false", "second=true"] {
        let flags = [
            params::parse_override("deep=alpha-selected").unwrap(),
            params::parse_override(second).unwrap(),
        ];
        let params = params::resolve(&unit.info().parameters, &flags).unwrap();
        let lookup = RoleLookup::new(unit, &host, &params, &flags);
        let ctx = lookup.ctx();

        let error = render::render_scoped(entry(unit), &ctx).unwrap_err();
        let message = describe_dispatch_error(&error);
        for detail in [
            "parameters for beta:reviewer",
            "deep",
            "bool",
            "alpha-selected",
        ] {
            assert!(message.contains(detail), "{second}: {message}");
        }
        assert!(
            !message.contains("unevaluated_prompt"),
            "{second}: {message}"
        );
        assert!(
            lookup.reached().is_empty(),
            "{second}: failed render must withhold even the completed role"
        );
        assert_beta_model_finding(&lookup, "reviewer");
    }
}
