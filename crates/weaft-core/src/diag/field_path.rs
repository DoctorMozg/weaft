use std::fmt;

/// An authored frontmatter position as typed components, like `targets.codex.when.fast.model`.
/// A key that contains a dot displays quoted, so it never reads as the nested position.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct FieldPath(Vec<String>);

impl FieldPath {
    /// A top-level frontmatter key.
    #[must_use]
    pub fn top_level(key: &str) -> Self {
        Self(vec![key.to_owned()])
    }

    /// The whole `targets.<host>` block.
    #[must_use]
    pub fn block(host: &str) -> Self {
        Self(vec!["targets".to_owned(), host.to_owned()])
    }

    /// The `targets.<host>.when` container.
    #[must_use]
    pub fn when_container(host: &str) -> Self {
        Self::override_leaf(host, None, "when")
    }

    /// The `targets.<host>.when.<param>` branch.
    #[must_use]
    pub fn when_branch(host: &str, param: &str) -> Self {
        let mut path = Self::when_container(host);
        path.0.push(param.to_owned());
        path
    }

    /// A direct `targets.<host>.<key>` leaf, or `targets.<host>.when.<param>.<key>` under `param`.
    #[must_use]
    pub fn override_leaf(host: &str, param: Option<&str>, key: &str) -> Self {
        let mut path =
            param.map_or_else(|| Self::block(host), |param| Self::when_branch(host, param));
        path.0.push(key.to_owned());
        path
    }
}

impl fmt::Display for FieldPath {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for (index, segment) in self.0.iter().enumerate() {
            if index > 0 {
                f.write_str(".")?;
            }
            if segment.is_empty() || segment.contains(['.', '"', '`']) {
                write!(f, "{segment:?}")?;
            } else {
                f.write_str(segment)?;
            }
        }
        Ok(())
    }
}
