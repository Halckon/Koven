use super::*;

pub(super) fn unit_callable_owner(
    typed: &CompilationUnitTypes,
    target: UnitCallableTarget,
) -> Option<(DeclarationId, usize)> {
    match target {
        UnitCallableTarget::Declaration(_) => None,
        UnitCallableTarget::Symbol(_) => typed
            .signatures()
            .declarations()
            .iter()
            .filter_map(|signature| signature.nominal())
            .find(|nominal| {
                nominal
                    .members()
                    .iter()
                    .chain(nominal.companion_members())
                    .any(|callable| callable.target() == target)
            })
            .map(|nominal| (nominal.declaration(), nominal.type_parameters().len())),
    }
}
