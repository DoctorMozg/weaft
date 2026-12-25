use super::*;

#[test]
fn safe_deleter_claude_code() {
    insta::assert_snapshot!(skill_output("claude-code", "safe-deleter"));
}

#[test]
fn safe_deleter_cursor() {
    insta::assert_snapshot!(skill_output("cursor", "safe-deleter"));
}

#[test]
fn hello_agents_md() {
    insta::assert_snapshot!(skill_output("agents-md", "hello"));
}

#[test]
fn code_reviewer_claude_code() {
    insta::assert_snapshot!(agent_output("claude-code", "code-reviewer"));
}

#[test]
fn code_reviewer_cursor() {
    insta::assert_snapshot!(agent_output("cursor", "code-reviewer"));
}
