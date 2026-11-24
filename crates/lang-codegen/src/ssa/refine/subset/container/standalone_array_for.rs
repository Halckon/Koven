//! Admission for one standalone, bounded scalar temporary Array provider.
use super::Checker;
use crate::ssa::refine::RefineBody;
use lang_frontend::{
    ast::StatementId,
    ownership_checking::{
        UnitIterationExitKind::{Exhaustion, Fallthrough},
        UnitIterationOwnershipPlan, UnitIterationSourceAccess, UnitLoanTarget,
    },
    parser::{Expression, LiteralKind, Statement},
    type_checking::{
        BuiltinType, ContainerConstructionKind, SequentialContainerKind,
        UnitSequentialIterationBinding, UnitTypeId, UnitTypeKind,
    },
};

impl Checker<'_, '_> {
    pub(super) fn standalone_scalar_array_for(
        &self,
        statement: StatementId,
        plan: &UnitIterationOwnershipPlan,
        element: UnitTypeId,
    ) -> bool {
        let RefineBody::Block(block) = self.inputs.body else {
            return false;
        };
        let ast = self.inputs.parsed.ast();
        if !matches!(
            ast.statements().get(block).ok().map(|node| node.payload()),
            Some(Statement::Block { elements }) if elements.as_slice() == [statement]
        ) || !matches!(
            self.kind(element),
            Some(UnitTypeKind::Builtin(BuiltinType::Int))
        ) || !matches!(
            plan.descriptor().binding(),
            UnitSequentialIterationBinding::Name(_)
        ) || plan.source_access() != UnitIterationSourceAccess::Temporary
        {
            return false;
        }
        let source = plan.descriptor().source();
        if plan.source() != Some(&UnitLoanTarget::Temporary(source))
            || !self
                .inputs
                .typed
                .container_construction(source)
                .is_some_and(|constructor| {
                    constructor.kind() == ContainerConstructionKind::ListForm
                        && constructor.container() == SequentialContainerKind::Array
                })
        {
            return false;
        }
        let Ok(node) = ast.expressions().get(source.expression()) else {
            return false;
        };
        let Expression::Call { arguments, .. } = node.payload() else {
            return false;
        };
        let [first, second] = plan.exits() else {
            return false;
        };
        arguments.iter().all(|argument| {
            ast.expressions()
                .get(argument.value)
                .ok()
                .is_some_and(|node| {
                    matches!(node.payload(), Expression::Literal(LiteralKind::Integer(_)))
                })
        }) && matches!(
            (first.kind(), second.kind()),
            (Fallthrough, Exhaustion) | (Exhaustion, Fallthrough)
        )
    }
}
