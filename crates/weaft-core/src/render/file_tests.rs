use super::render_plugin_markdown;
use crate::diag::WeftError;
use crate::fs::CompanionFile;
use crate::params::ParamValues;
use crate::render::RenderCtx;
use minijinja::ErrorKind;
use weaft_hosts::capability::CLAUDE_CODE;

#[test]
fn plugin_markdown_unknown_function_keeps_template_location() {
    let tree = crate::test_support::Tree::new("plugin-markdown-location", "");
    let loaded = tree.load().unwrap();
    let params = ParamValues::new();
    let ctx = RenderCtx::for_unit(loaded.units()[0], &CLAUDE_CODE, &params);
    let path = loaded.root.join("guide.md");
    let file = CompanionFile {
        authored: path.clone(),
        target: path.clone(),
    };
    std::fs::write(&path, "First line.\n{{ misspelled() }}\n").unwrap();
    let Err(WeftError::Render { source, .. }) = render_plugin_markdown(&file, &ctx) else {
        panic!("expected a template render error");
    };
    assert_eq!(source.kind(), ErrorKind::UnknownFunction);
    assert_eq!(source.line(), Some(2));
    assert!(source.detail().unwrap().contains("misspelled"));
}
