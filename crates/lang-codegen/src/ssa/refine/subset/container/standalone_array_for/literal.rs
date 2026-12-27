//! Admission for list-form arrays independent of surrounding statements.
use super::*;

impl Checker<'_, '_> {
    pub(in crate::ssa::refine::subset::container) fn literal_array_for(
        &self,
        statement: StatementId,
        plan: &UnitIterationOwnershipPlan,
        element: UnitTypeId,
    ) -> bool {
        // List-form arrays have no initializer callback. Check the complete
        // provider cleanup on every exit independently of siblings.
        let source = plan.descriptor().source();
        plan.source_access() == UnitIterationSourceAccess::Temporary
            && plan.source() == Some(&UnitLoanTarget::Temporary(source))
            && plan.descriptor().provider()
                == IterationProvider::Sequential(SequentialContainerKind::Array)
            && self
                .inputs
                .typed
                .container_construction(source)
                .is_some_and(|c| {
                    c.kind() == ContainerConstructionKind::ListForm
                        && c.container() == SequentialContainerKind::Array
                        && c.parameter_modes()
                            .iter()
                            .all(|m| *m == ParameterMode::Value)
                })
            && (self.enum_type(element) && self.standalone_temporary_array_cleanup(statement, plan)
                || self.string(element)
                    && self.string(self.inputs.return_type)
                    && self.standalone_temporary_array_edges(
                        statement,
                        plan,
                        TemporaryArrayEdges::LiteralStringReturn,
                    ))
    }
}
