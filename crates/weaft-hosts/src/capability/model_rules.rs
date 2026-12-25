//! Which models and efforts a subagent may ask a host for (ADR-0048).

/// How a host reads and checks a subagent's model.
#[derive(Debug, Clone, Copy)]
pub struct ModelRules {
    pub names: ModelNames,
    /// Whether the role's own `model` applies without a tier.
    pub reads_role_model: bool,
    /// Whether an inherited model is written as `inherit` or left out.
    pub writes_inherit: bool,
    /// A model that counts as flagship without a project mapping.
    pub flagship: Option<&'static str>,
    /// `None` where a subagent can't set its reasoning effort.
    pub effort: Option<EffortRules>,
}

/// The model names a host accepts. An empty name or one with whitespace never passes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ModelNames {
    Any,
    AnyButInherit,
    /// `provider/model` with an optional `#variant`.
    ProviderPath,
    /// The host's override values in `model_aliases.rs`.
    DatedTable,
}

#[derive(Debug, Clone, Copy)]
pub struct EffortRules {
    /// The host's frontmatter field.
    pub field: &'static str,
    pub values: EffortValues,
    /// Whether a role's older `effort` field also counts.
    pub reads_legacy_field: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EffortValues {
    Listed(&'static [&'static str]),
    /// The host's override values in `model_aliases.rs`.
    DatedTable,
}
