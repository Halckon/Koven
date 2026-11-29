//! Admission for a standalone temporary Array provider.
use super::Checker;
use crate::ssa::refine::RefineBody;
use lang_frontend::{
    ast::StatementId,
    ownership_checking::{
        UnitDropPoint, UnitDropTarget, UnitIterationCleanupAction as Action,
        UnitIterationExitKind::{Exhaustion, Fallthrough},
        UnitIterationOwnershipPlan, UnitIterationSourceAccess, UnitLoanTarget,
    },
    parser::{Expression, LiteralKind, Statement, StringPart},
    type_checking::{
        BuiltinType, CallableResultSource, ContainerConstructionKind, ExpressionCategory,
        IterationProvider, ParameterMode, SequentialContainerKind, UnitCallTarget,
        UnitExpressionId, UnitSequentialIterationBinding, UnitStatementId, UnitTypeId,
        UnitTypeKind,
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
            plan.descriptor().binding(),
            UnitSequentialIterationBinding::Name(_)
        ) || plan.source_access() != UnitIterationSourceAccess::Temporary
        {
            return false;
        }
        let source = plan.descriptor().source();
        if source.source_unit() != self.inputs.source_unit
            || plan.source() != Some(&UnitLoanTarget::Temporary(source))
            || plan.descriptor().provider()
                != IterationProvider::Sequential(SequentialContainerKind::Array)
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
        if self.kind(element) == Some(&UnitTypeKind::Builtin(BuiltinType::String)) {
            // The ordinary subset has already checked the source expression and
            // entire body. Only lift the route anchor for sealed normal lifetime
            // edges; the body shape, calls, and number of elements are immaterial.
            return self
                .inputs
                .typed
                .container_construction(source)
                .is_some_and(|constructor| {
                    constructor.kind() == ContainerConstructionKind::ListForm
                        && constructor.container() == SequentialContainerKind::Array
                        && constructor
                            .parameter_modes()
                            .iter()
                            .all(|mode| *mode == ParameterMode::Value)
                        && constructor.parameter_modes().len() == arguments.len()
                })
                && arguments.iter().all(|argument| {
                    ast.expressions()
                        .get(argument.value)
                        .ok()
                        .is_some_and(|node| {
                            matches!(node.payload(), Expression::String { parts, .. }
                        if parts.iter().all(|part| matches!(part, StringPart::Text(_))))
                        })
                })
                && self.standalone_string_array_cleanup(statement, plan);
        }
        if self.kind(element) != Some(&UnitTypeKind::Builtin(BuiltinType::Int)) {
            return false;
        }
        let literal_source = self
            .inputs
            .typed
            .container_construction(source)
            .is_some_and(|constructor| {
                constructor.kind() == ContainerConstructionKind::ListForm
                    && constructor.container() == SequentialContainerKind::Array
                    && arguments.iter().all(|argument| {
                        ast.expressions()
                            .get(argument.value)
                            .ok()
                            .is_some_and(|node| {
                                matches!(
                                    node.payload(),
                                    Expression::Literal(LiteralKind::Integer(_))
                                )
                            })
                    })
            });
        (literal_source
            || arguments.is_empty()
                && self.standalone_array_owned_call(source, plan.descriptor().source_type()))
            && matches!(
                (first.kind(), second.kind()),
                (Fallthrough, Exhaustion) | (Exhaustion, Fallthrough)
            )
    }

    fn standalone_string_array_cleanup(
        &self,
        statement: StatementId,
        plan: &UnitIterationOwnershipPlan,
    ) -> bool {
        use lang_frontend::ownership_checking::UnitIterationExitPlan;

        let id = UnitStatementId::new(self.inputs.source_unit, statement);
        let source = plan.descriptor().source();
        let UnitSequentialIterationBinding::Name(binding) = plan.descriptor().binding() else {
            return false;
        };
        let Ok(node) = self.inputs.parsed.ast().statements().get(statement) else {
            return false;
        };
        let Statement::For { body, .. } = node.payload() else {
            return false;
        };
        let [first, second] = plan.exits() else {
            return false;
        };
        let fallthrough = |exit: &UnitIterationExitPlan| {
            exit.kind() == Fallthrough
                && exit.point()
                    == UnitDropPoint::AfterStatement(UnitStatementId::new(
                        self.inputs.source_unit,
                        *body,
                    ))
                && match exit.actions() {
                    [Action::EndElement(provider)] => *provider == id,
                    [
                        Action::EndBinding { statement, symbol },
                        Action::EndElement(provider),
                    ] => *statement == id && *symbol == *binding && *provider == id,
                    _ => false,
                }
        };
        let exhaustion = |exit: &UnitIterationExitPlan| {
            let point = UnitDropPoint::LoopExit(id);
            exit.kind() == Exhaustion
                && exit.point() == point
                && matches!(exit.actions(), [Action::FinishProvider(provider), Action::EndSource(owner), Action::Drop(drop)]
                    if *provider == id && *owner == id
                        && drop.point() == point && drop.target() == UnitDropTarget::Temporary(source)
                        && !drop.is_conditional_temporary())
        };
        fallthrough(first) && exhaustion(second) || fallthrough(second) && exhaustion(first)
    }

    fn standalone_array_owned_call(
        &self,
        source: UnitExpressionId,
        source_type: UnitTypeId,
    ) -> bool {
        let inputs = self.inputs;
        let Some(call) = inputs.typed.call(source) else {
            return false;
        };
        matches!(call.target(), UnitCallTarget::Declaration(_))
            && call.receiver().is_none()
            && call.arguments().is_empty()
            && call.instance().type_arguments().is_empty()
            && call.result_source() == CallableResultSource::Owned
            && !call.aborts()
            && self.c(call.return_type()) == self.c(source_type)
            && inputs.typed.expression_category(source) == Some(ExpressionCategory::Temporary)
            && inputs.owned.call_may_dispatch(source) == Some(true)
            && inputs
                .source_plan
                .call_site(inputs.source_token, source)
                .is_some_and(|site| {
                    site.delegation().is_empty()
                        && site
                            .dispatch_key()
                            .is_some_and(|key| inputs.function_ids.contains_key(key))
                })
    }
}
