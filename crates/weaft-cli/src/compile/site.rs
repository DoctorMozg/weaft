//! The artifact and unit a stage works on, with what its render needs.

use weaft_core::ir::{Artifact, Unit};
use weaft_core::pipeline::resolve::Resolved;
use weaft_core::render::{RoleLookup, ScopedCtx};

/// One artifact of a unit with its resolution on the host.
#[derive(Clone, Copy)]
pub(super) struct ArtifactSite<'a> {
    pub(super) unit: Unit<'a>,
    pub(super) artifact: &'a Artifact,
    pub(super) resolved: Resolved<'a>,
}

/// A unit's position in `Project::units` and the render context its artifacts share.
pub(super) struct UnitRender<'a> {
    pub(super) index: usize,
    pub(super) unit: Unit<'a>,
    pub(super) ctx: ScopedCtx<'a>,
}

impl<'a> UnitRender<'a> {
    pub(super) fn attempted_dependency(&self, name: &str) -> bool {
        self.roles()
            .attempted()
            .iter()
            .any(|role| role.owner != Some(name))
    }

    pub(super) fn roles(&self) -> &RoleLookup<'a> {
        self.ctx.lookup()
    }

    pub(super) fn scoped(&self, isolated: bool) -> ScopedCtx<'a> {
        if isolated {
            self.ctx.isolated()
        } else {
            self.ctx.clone()
        }
    }
}

/// How a rendered artifact's companions are planned.
#[derive(Clone, Copy)]
pub(super) enum CompanionPlan<'a, 'ctx> {
    Reserve,
    Select(&'a UnitRender<'ctx>),
    Diagnose(&'a UnitRender<'ctx>),
}
