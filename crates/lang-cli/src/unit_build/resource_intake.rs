//! Native retry policy for explicit user-source provenance.
use super::{SourceId, UnitTypeKind};

#[derive(Clone, Copy)]
pub(super) enum ResourceIntake {
    Disabled,
    Single,
    CrossFile([SourceId; 2]),
}

impl ResourceIntake {
    pub(super) fn allows(
        self,
        view: &lang_frontend::ownership_checking::PreparedResourceRefineView<'_, '_>,
    ) -> bool {
        let Self::CrossFile(user_pair) = self else {
            return matches!(self, Self::Single);
        };
        let mut callers = view.callers().iter();
        let Some((caller, proof)) = callers.next() else {
            return false;
        };
        if callers.next().is_some() || proof.additional_column().is_some() {
            return false;
        }
        let index = view.names().names().index();
        let source = |unit: lang_frontend::name_resolution::SourceUnitId| {
            index
                .source_units()
                .get(unit.index())
                .filter(|row| row.id() == unit)
                .map(|row| row.source_id())
        };
        let declared_in = |declaration| {
            index
                .declarations()
                .iter()
                .find(|row| row.id() == declaration)
                .and_then(|row| source(row.source_unit()))
        };
        let Some(UnitTypeKind::Nominal { declaration, .. }) =
            view.types().types().get(proof.resource())
        else {
            return false;
        };
        let (Some(owner), Some(body), Some(callee)) = (
            declared_in(*declaration),
            source(caller.source_unit()),
            declared_in(proof.callee()),
        ) else {
            return false;
        };
        owner != body
            && user_pair.contains(&owner)
            && user_pair.contains(&body)
            && user_pair.contains(&callee)
    }
}
