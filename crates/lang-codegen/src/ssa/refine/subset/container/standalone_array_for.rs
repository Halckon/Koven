//! Admission for a standalone temporary Array provider.
use super::Checker;
use crate::ssa::refine::RefineBody;
use lang_frontend::{
    ast::StatementId,
    ownership_checking::{
        LoanKind, UnitDropPoint, UnitDropTarget, UnitIterationCleanupAction as Action,
        UnitIterationExitKind::{Exhaustion, Fallthrough},
        UnitIterationOwnershipPlan, UnitIterationSourceAccess, UnitLoanTarget,
    },
    parser::{CallArgument, Expression, LiteralKind, Statement, StringPart},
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
                && self.standalone_temporary_array_cleanup(statement, plan);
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
            || (self.standalone_array_owned_call(
                source,
                plan.descriptor().source_type(),
                arguments.len(),
            ) && (arguments.is_empty()
                || (self.standalone_temporary_array_cleanup(statement, plan)
                    && self.standalone_array_scalar_borrow_arguments(source, arguments)))))
            && matches!(
                (first.kind(), second.kind()),
                (Fallthrough, Exhaustion) | (Exhaustion, Fallthrough)
            )
    }

    fn standalone_temporary_array_cleanup(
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

    /// Ordinary call lowering already owns argument evaluation and cleanup.
    /// This route proof requires a real short shared loan of each distinct
    /// scalar temporary; it does not infer an end from its Copyable type.
    fn standalone_array_scalar_borrow_arguments(
        &self,
        source: UnitExpressionId,
        arguments: &[CallArgument],
    ) -> bool {
        let inputs = self.inputs;
        let Some(index) = inputs.drop_index else {
            return false;
        };
        let Some(call) = inputs.typed.call(source) else {
            return false;
        };
        if arguments.len() != call.arguments().len() || arguments.is_empty() {
            return false;
        }
        let point = UnitDropPoint::CallReturn(source);
        let end_facts = inputs.owned.direct_call_loan_ends();
        let rows = index.direct_call_end_rows(point, end_facts);
        let mut exact_ends = std::collections::HashMap::with_capacity(rows.len());
        for &row in rows {
            let Some(end) = end_facts.get(row) else {
                return false;
            };
            if end.point() != point
                || end.loan().call() != source
                || exact_ends.insert(end.loan().argument(), end).is_some()
            {
                return false;
            }
        }
        if exact_ends.len() != arguments.len() {
            return false;
        }
        for (ordinal, actual) in arguments.iter().enumerate() {
            let id = self.id(actual.value);
            let Some(argument) = call.arguments().get(ordinal) else {
                return false;
            };
            let ty = self.c(argument.parameter_type());
            if actual.named_prefix.is_some()
                || !matches!(
                    actual.mode_marker,
                    None | Some(lang_frontend::parser::ParameterModeMarker::Borrow(_))
                )
                || argument.mode() != ParameterMode::Borrow
                || argument.argument_index() != ordinal
                || argument.parameter_index() != ordinal
                || argument.category() != ExpressionCategory::Temporary
                || argument.crosses_thread()
                || inputs.typed.expression_type(id).map(|ty| self.c(ty)) != Some(ty)
                || inputs.typed.expression_falls_through(id) != Some(true)
                || !matches!(
                    self.kind(ty),
                    Some(UnitTypeKind::Builtin(
                        BuiltinType::Boolean | BuiltinType::Int
                    ))
                )
            {
                return false;
            }
            let Some(loan) = index.exact_call_loan(source, id, inputs.owned.loans()) else {
                return false;
            };
            let Some(end) = exact_ends.remove(&id) else {
                return false;
            };
            if loan.kind() != LoanKind::Shared
                || loan.target() != &UnitLoanTarget::Temporary(id)
                || end.loan() != loan
                || end.preceding_drops() != 0
            {
                return false;
            }
        }
        exact_ends.is_empty()
    }

    fn standalone_array_owned_call(
        &self,
        source: UnitExpressionId,
        source_type: UnitTypeId,
        source_arguments: usize,
    ) -> bool {
        let inputs = self.inputs;
        let Some(call) = inputs.typed.call(source) else {
            return false;
        };
        matches!(call.target(), UnitCallTarget::Declaration(_))
            && call.receiver().is_none()
            && call.arguments().len() == source_arguments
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
