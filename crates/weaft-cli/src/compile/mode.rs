//! What one host compile runs against: the input, the target and which command asked for it.

use super::input::CompileInput;
use weaft_hosts::capability::HostCapabilities;
use weaft_targets::Target;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum CompileMode {
    Build,
    Zip,
    Lint,
    Tokens,
}

impl CompileMode {
    pub(super) fn collects_render_errors(self) -> bool {
        matches!(self, Self::Lint | Self::Tokens)
    }
}

/// The read-only side of a host compile; what it builds is kept apart in `Built`.
pub(super) struct HostRun<'a> {
    pub(super) input: &'a CompileInput<'a>,
    pub(super) target: &'a dyn Target,
    pub(super) mode: CompileMode,
}

impl HostRun<'_> {
    pub(super) fn host(&self) -> &'static HostCapabilities {
        self.target.capabilities()
    }
}
