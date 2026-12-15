//! Native retry policy for explicit user-source provenance.
use super::{SourceId, UnitTypeKind};

#[derive(Clone, Copy)]
pub(super) enum ResourceIntake<'a> {
    Disabled,
    Single,
    Project(&'a crate::project_build::ProjectResourceSources),
}

impl ResourceIntake<'_> {
    pub(super) fn allows(
        self,
        view: &lang_frontend::ownership_checking::PreparedResourceRefineView<'_, '_>,
    ) -> bool {
        let Self::Project(project) = self else {
            return matches!(self, Self::Single);
        };
        if let Some(row) = view.when_resource() {
            let Some(UnitTypeKind::Nominal { declaration, .. }) =
                view.types().types().get(row.resource())
            else {
                return false;
            };
            let index = view.names().names().index();
            return view.callers().is_empty()
                && project.users.as_slice() == [row.original().source_id()]
                && index.declarations().iter().any(|decl| {
                    decl.id() == *declaration && decl.source_unit() == row.callable().source_unit()
                });
        }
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
            match proof.callee() {
                lang_frontend::type_checking::UnitCallableTarget::Declaration(declaration) => {
                    declared_in(declaration)
                }
                lang_frontend::type_checking::UnitCallableTarget::Symbol(symbol) => {
                    source(symbol.source_unit())
                }
            },
        ) else {
            return false;
        };
        if project.standard.contains(&owner) {
            // A standard resource can cross the user boundary only through
            // the exact consuming member on its own validated declaration.
            return owner == callee
                && project.users.contains(&body)
                && proof.propagation().is_some()
                && view
                    .types()
                    .signatures()
                    .declaration(*declaration)
                    .and_then(|item| item.nominal())
                    .is_some_and(|nominal| {
                        nominal.members().iter().any(|member| {
                            member.target() == proof.callee()
                                && member.has_body()
                                && member.receiver().is_some_and(|receiver| {
                                    receiver.ty() == proof.resource()
                                        && receiver.mode()
                                            == lang_frontend::type_checking::ParameterMode::Value
                                })
                        })
                    });
        }
        let Some(user_pair) = project.user_pair else {
            return false;
        };
        let encode = |id: SourceId| -> u32 {
            if id == user_pair[0] {
                0
            } else if id == user_pair[1] {
                1
            } else {
                2
            }
        };
        let body_code = if body == owner {
            encode(owner)
        } else {
            encode(body)
        };
        lang_cli_kernel::resource_intake_policy::allows_cross_file_resource_intake(
            1,
            false,
            true,
            encode(owner),
            body_code,
            encode(callee),
            0,
            if user_pair[0] == user_pair[1] { 0 } else { 1 },
        )
    }
}
