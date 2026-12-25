//! The malformed main agent and the render and flag-order checks.

use super::restriction_tests::check_preview_and_tokens;
use super::*;

#[test]
fn antigravity_candidate_rejects_malformed_main_agent() {
    let fixture = Fixture::new();
    let baseline = fixture.seed();
    let original = fs::read_to_string(fixture.root.join(AGENT)).unwrap();
    let manifest = fs::read_to_string(fixture.root.join(MANIFEST)).unwrap();
    for (value, found) in [
        ("\"true\"", "a string"),
        ("null", "null"),
        ("42", "a number"),
        ("[true]", "a list"),
    ] {
        fixture.edit(AGENT, |_| {
            original.replace("main_agent: false", &format!("main_agent: {value}"))
        });
        let fragments = [
            "review-kit",
            "reviewer",
            CANDIDATE.id,
            AGENT,
            "main_agent",
            found,
        ];
        let run = fixture.build(&["--sourcemap"]);
        expect_exit(&run, 1);
        assert_error(&run, "WLS015", &fragments);
        baseline.expect_directory_preserved(&fixture);
        check_preview_and_tokens(&fixture, &[], "WLS015", &fragments);
        baseline.expect_zip_preserved(&fixture, &[], "WLS015", &fragments);
        for config in [
            "lint: {rules: {WLS015: warn}}",
            "lint: {rules: {WLS015: off}}",
            "lint: {allow: {WLS015: [subagent:reviewer]}}",
        ] {
            fixture.edit(MANIFEST, |_| {
                format!("{}\n{config}\n", manifest.split("\nlint:").next().unwrap())
            });
            let (exit, diags) = fixture.lint(candidate_target, &["--plugin", "review-kit"]);
            assert_eq!(exit, ExitCode::FAILURE, "{diags:#?}");
            assert_lint_error(&diags, &rules::WLS015, AGENT, "reviewer", found);
        }
    }
    check_render_and_flag_order(&fixture, &baseline);
}

fn check_render_and_flag_order(fixture: &Fixture, baseline: &Published) {
    for name in ["a-render", "z-render"] {
        let path = fixture
            .root
            .join(format!("plugins/review-kit/agents/{name}.md"));
        write(
            &path,
            format!(
                "---\nname: {name}\ndescription: Render error.\ntargets: {{supported: [antigravity]}}\n---\n{{{{ host.invalid_candidate_probe }}}}\n"
            ),
        );
        let (exit, diags) = fixture.lint(candidate_target, &["--plugin", "review-kit"]);
        assert_eq!(exit, ExitCode::FAILURE, "{diags:#?}");
        assert_lint_error(&diags, &rules::WLS015, AGENT, "reviewer", "main_agent");
        assert!(
            diags.iter().any(|d| d.rule() == &rules::WLT001
                && d.is_error()
                && d.host.as_deref() == Some(CANDIDATE.id)
                && d.message.contains("invalid_candidate_probe")),
            "{diags:#?}"
        );
        let build = fixture.build(&["--sourcemap"]);
        expect_exit(&build, 1);
        assert_error(
            &build,
            "WLS015",
            &["reviewer", AGENT, "main_agent", "a list"],
        );
        assert!(stderr(&build).contains("undefined value"), "{build:?}");
        baseline.expect_directory_preserved(fixture);

        let run = fixture.run(&["preview", "--target", CANDIDATE.id]);
        expect_exit(&run, 1);
        assert_error(&run, "WLS015", &["reviewer", AGENT, "main_agent", "a list"]);
        assert!(
            stderr(&run).contains(name) && stderr(&run).contains("undefined value"),
            "{run:?}"
        );
        assert!(!stdout(&run).contains("# preview:"), "{run:?}");
        fs::remove_file(path).unwrap();
    }
}
