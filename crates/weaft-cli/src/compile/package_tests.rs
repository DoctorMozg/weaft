use crate::compile::driver::compile_target;
use crate::compile::finish::finish_target;
use crate::compile::input::CompileInput;
use crate::compile::plugin_filter::PluginFilter;
use std::path::Path;
use weaft_core::diag::Diagnostic;
use weaft_core::parse;
use weaft_hosts::rules;
use weaft_targets::opencode::Opencode;

#[test]
fn opencode_index_goldens_forced_on() {
    let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/plugin-collection");
    let project = parse::load_project(&fixture).expect("load install fixture");
    let filter = PluginFilter::All;
    let input = CompileInput::new(&project, &[], false, &filter);
    let out = compile_target(&input, &Opencode).expect("compile opencode");
    let (merged, diags) = finish_target(out, &filter);

    let inline_assets: Vec<&Diagnostic> = diags
        .iter()
        .filter(|d| d.rule() == &rules::WLP014)
        .collect();
    assert_eq!(
        inline_assets.len(),
        1,
        "expected one WLP014 inline-assets warning for greet; got: {diags:#?}"
    );
    assert_eq!(inline_assets[0].plugin.as_deref(), Some("greeter"));
    assert!(inline_assets[0].message.contains("skill `greet`"));

    let greeter = merged
        .get(Path::new("plugins/greeter/index.ts"))
        .expect("plugins/greeter/index.ts must be emitted");
    let reviewer = merged
        .get(Path::new("plugins/reviewer-kit/index.ts"))
        .expect("plugins/reviewer-kit/index.ts must be emitted");

    insta::assert_snapshot!(
        "opencode_index_greeter",
        String::from_utf8(greeter.contents.clone()).unwrap()
    );
    insta::assert_snapshot!(
        "opencode_index_reviewer_kit",
        String::from_utf8(reviewer.contents.clone()).unwrap()
    );
}
