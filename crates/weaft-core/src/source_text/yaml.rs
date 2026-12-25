use serde::de::DeserializeOwned;

pub(crate) fn parse_yaml<T: DeserializeOwned>(src: &str) -> Result<T, yaml_serde::Error> {
    yaml_serde::from_str(src)
}

/// Build a `miette` source span from a `yaml_serde` error location.
pub(crate) fn yaml_span(err: &yaml_serde::Error, src: &str) -> miette::SourceSpan {
    match err.location() {
        Some(loc) => {
            let start = loc.index().min(src.len().saturating_sub(1));
            (start, 1).into()
        },
        None => (0usize, src.len().min(1)).into(),
    }
}

pub(crate) fn yaml_label(err: &yaml_serde::Error) -> String {
    err.to_string()
}
