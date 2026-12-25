//! The `serialize` stage: combine mapped fields + rendered body into the final
//! emitted string per [`SerFormat`].
//!
//! Framing lives in `weaft-targets` because it pulls in serializer dependencies (`toml`,
//! `serde_json`) that ADR-0006 confines to the emission layer; core owns only the
//! [`SerFormat`] selector. The public entry point is `frame(format, fields, body)`, a
//! dispatcher over the per-format framing helpers in [`yaml`] and [`toml_json`].
//!
//! The framing must be byte-deterministic: the ordered `fields` slice (the `map` stage's
//! `MappedFields` output) drives emission order, so identical input yields identical output.

pub mod toml_json;
pub mod yaml;

use weaft_hosts::serfmt::SerFormat;
use yaml_serde::Value;

/// Frame ordered mapped fields plus a rendered body into the final emitted string for one
/// [`SerFormat`].
///
/// `fields` is the `map` stage's ordered output (`MappedFields` =
/// `Vec<(String, yaml_serde::Value)>`); its order is the emission order, so identical
/// input yields byte-identical output (C-DETERMINISM). The body's role depends on the format:
/// the YAML/`Mdc` framings append it after the frontmatter fence, `PlainMarkdown` emits it
/// alone, `Toml` carries it in a body-carrier field, and `Json` ignores it (the document is
/// the fields).
#[must_use]
pub fn frame(format: SerFormat, fields: &[(String, Value)], body: &str) -> String {
    let serializer: &dyn Serializer = match format {
        SerFormat::YamlFrontmatterMarkdown | SerFormat::Mdc => &yaml::YamlFrontmatter,
        SerFormat::PlainMarkdown => &yaml::PlainMarkdown,
        SerFormat::Toml => &toml_json::TomlDocument,
        SerFormat::Json => &toml_json::JsonDocument,
    };
    serializer.frame(fields, body)
}

/// A per-format framing strategy. Implementors own the rule for combining the ordered mapped
/// fields with the rendered body into the emitted bytes.
///
/// The trait lives in `weaft-targets` (not core) because framing is emission and the `Toml` /
/// `Json` impls pull in the `toml` / `serde_json` deps that ADR-0006 confines to this layer.
/// The selector — [`SerFormat`] — stays in core; [`frame`] maps each variant to its impl.
pub trait Serializer {
    /// Combine the ordered `fields` and the rendered `body` into the final emitted string.
    fn frame(&self, fields: &[(String, Value)], body: &str) -> String;
}

#[cfg(test)]
mod tests {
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
}
