//! What selection decided per unit before any render: override views, parameters and failures.

use std::collections::BTreeMap;
use weaft_core::params::ParamValues;
use weaft_core::pipeline::overrides::OverrideView;

/// A unit's index in `Project::units`, and an artifact's position within that unit.
type UnitIndex = usize;
type ArtifactPosition = usize;

#[derive(Default)]
pub(crate) struct Selection {
    // Valid override views by (unit, artifact) position, selected before any render.
    views: BTreeMap<(UnitIndex, ArtifactPosition), OverrideView>,
    params: BTreeMap<UnitIndex, ParamValues>,
    // Selected units whose parameters failed, kept until the compile loop reaches them.
    param_errors: BTreeMap<UnitIndex, miette::Report>,
}

impl Selection {
    pub(crate) fn insert_view(
        &mut self,
        unit: UnitIndex,
        artifact: ArtifactPosition,
        view: OverrideView,
    ) {
        self.views.insert((unit, artifact), view);
    }

    /// Record how a unit's parameters resolved, replacing any earlier outcome: a unit has either
    /// values or an error, never both.
    pub(crate) fn insert_params(
        &mut self,
        unit: UnitIndex,
        resolved: Result<ParamValues, miette::Report>,
    ) {
        match resolved {
            Ok(values) => {
                self.param_errors.remove(&unit);
                self.params.insert(unit, values);
            },
            Err(error) => {
                self.params.remove(&unit);
                self.param_errors.insert(unit, error);
            },
        }
    }

    pub(crate) fn take_view(
        &mut self,
        unit: UnitIndex,
        artifact: ArtifactPosition,
    ) -> Option<OverrideView> {
        self.views.remove(&(unit, artifact))
    }

    pub(crate) fn take_params(&mut self, unit: UnitIndex) -> Option<ParamValues> {
        self.params.remove(&unit)
    }

    pub(crate) fn take_error(&mut self, unit: UnitIndex) -> Option<miette::Report> {
        self.param_errors.remove(&unit)
    }

    pub(crate) fn has_errors(&self) -> bool {
        !self.param_errors.is_empty()
    }

    /// The failure of the lowest-indexed unit, which a skipped compile loop would have reached first.
    pub(crate) fn pop_first_error(&mut self) -> Option<miette::Report> {
        self.param_errors.pop_first().map(|(_, error)| error)
    }

    /// Every remaining failure in unit order.
    pub(crate) fn take_errors(&mut self) -> Vec<miette::Report> {
        std::mem::take(&mut self.param_errors)
            .into_values()
            .collect()
    }
}
