use crate::serialize::frame;
use weaft_hosts::serfmt::SerFormat;
use yaml_serde::Value;

fn s(value: &str) -> Value {
    Value::String(value.to_string())
}

fn seq(items: &[&str]) -> Value {
    Value::Sequence(items.iter().map(|i| s(i)).collect())
}

#[test]
fn frame_routes_each_format_to_its_exact_framing() {
    let fields = vec![
        ("name".to_string(), s("x")),
        ("allowed-tools".to_string(), seq(&["Read", "Bash"])),
    ];
    let yaml = "---\nname: x\nallowed-tools:\n- Read\n- Bash\n---\n\nBODY";
    for (format, expected) in [
        (SerFormat::YamlFrontmatterMarkdown, yaml),
        (SerFormat::Mdc, yaml),
        (SerFormat::PlainMarkdown, "BODY"),
        (
            SerFormat::Toml,
            "allowed-tools = [\"Read\", \"Bash\"]\ndeveloper_instructions = \"BODY\"\nname = \"x\"\n",
        ),
        (
            SerFormat::Json,
            "{\n  \"allowed-tools\": [\n    \"Read\",\n    \"Bash\"\n  ],\n  \"name\": \"x\"\n}",
        ),
    ] {
        assert_eq!(frame(format, &fields, "BODY"), expected, "{format:?}");
    }
}
