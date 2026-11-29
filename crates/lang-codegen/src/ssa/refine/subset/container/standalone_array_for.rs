//! Admission for a standalone temporary Array provider.
use super::Checker;
use crate::ssa::refine::RefineBody;
use lang_frontend::{
    ast::StatementId,
    ownership_checking::{
        LoanKind, UnitDropPoint, UnitDropTarget, UnitIterationCleanupAction as Action,
        UnitIterationExitKind::{Break, Continue, Exhaustion, Fallthrough, Return},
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

#[derive(Clone, Copy)]
enum TemporaryArrayEdges {
    Normal,
    MixedJumps,
    UnitReturn,
    ContinueAndUnitReturn,
}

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
        let normal_edges = matches!(plan.exits(), [first, second]
            if matches!((first.kind(), second.kind()),
                (Fallthrough, Exhaustion) | (Exhaustion, Fallthrough)));
        let exact_unit_return = || {
            self.unit(self.inputs.return_type)
                && self.standalone_temporary_array_edges(
                    statement,
                    plan,
                    TemporaryArrayEdges::UnitReturn,
                )
        };
        let exact_continue_and_unit_return = || {
            self.unit(self.inputs.return_type)
                && self.standalone_temporary_array_edges(
                    statement,
                    plan,
                    TemporaryArrayEdges::ContinueAndUnitReturn,
                )
        };
        if literal_source {
            return normal_edges
                || self.standalone_temporary_array_edges(
                    statement,
                    plan,
                    TemporaryArrayEdges::MixedJumps,
                )
                || exact_unit_return()
                || exact_continue_and_unit_return();
        }
        if !self.standalone_array_owned_call(
            source,
            plan.descriptor().source_type(),
            arguments.len(),
        ) {
            return false;
        }
        // The factory's short argument loans must already be closed before
        // iteration opens. This is a separate proof from retiring its returned
        // temporary on Return, so neither receipt can stand in for the other.
        let explicit_edges = !normal_edges
            && (self.standalone_temporary_array_edges(
                statement,
                plan,
                TemporaryArrayEdges::MixedJumps,
            ) || exact_unit_return()
                // Two retained temporary arguments are still checked individually
                // below; no sibling proof is inferred from the factory's result.
                || (matches!(arguments.len(), 1 | 2) && exact_continue_and_unit_return()));
        (normal_edges || explicit_edges)
            && (arguments.is_empty()
                || ((explicit_edges || self.standalone_temporary_array_cleanup(statement, plan))
                    && self.standalone_array_scalar_borrow_arguments(source, arguments)))
    }

    fn standalone_temporary_array_cleanup(
        &self,
        statement: StatementId,
        plan: &UnitIterationOwnershipPlan,
    ) -> bool {
        self.standalone_temporary_array_edges(statement, plan, TemporaryArrayEdges::Normal)
    }

    fn standalone_temporary_array_edges(
        &self,
        statement: StatementId,
        plan: &UnitIterationOwnershipPlan,
        permitted: TemporaryArrayEdges,
    ) -> bool {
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
        let body_end =
            UnitDropPoint::AfterStatement(UnitStatementId::new(self.inputs.source_unit, *body));
        let close_provider = |point, actions: &[_]| {
            matches!(actions, [Action::FinishProvider(provider), Action::EndSource(owner), Action::Drop(drop)]
                if *provider == id && *owner == id
                    && drop.point() == point && drop.target() == UnitDropTarget::Temporary(source)
                    && !drop.is_conditional_temporary())
        };
        let mut fallthrough = false;
        let mut exhaustion = false;
        let mut jumps = std::collections::HashSet::new();
        let mut continuing = false;
        let mut returning = false;
        let mut breaking = false;
        for exit in plan.exits() {
            let point = exit.point();
            match exit.kind() {
                Fallthrough
                    if !fallthrough
                        && point == body_end
                        && matches!(strip_element_binding(id, *binding, exit.actions()), [Action::EndElement(provider)] if *provider == id) =>
                {
                    fallthrough = true
                }
                Exhaustion
                    if !exhaustion
                        && point == UnitDropPoint::LoopExit(id)
                        && close_provider(point, exit.actions()) =>
                {
                    exhaustion = true
                }
                Break(jump)
                    if (matches!(permitted, TemporaryArrayEdges::MixedJumps)
                        || matches!(permitted, TemporaryArrayEdges::ContinueAndUnitReturn)
                            && !breaking
                            && self.inputs.owned.iteration_cleanup_at(point)
                                == Some(exit.actions()))
                        && jump.source_unit() == self.inputs.source_unit
                        && point == UnitDropPoint::ControlTransfer(jump)
                        && jumps.insert(jump) =>
                {
                    let [Action::EndElement(provider), tail @ ..] =
                        strip_element_binding(id, *binding, exit.actions())
                    else {
                        return false;
                    };
                    if *provider != id || !close_provider(point, tail) {
                        return false;
                    }
                    breaking = true;
                }
                // Continue closes the current element, not the provider. The
                // ordinary jump executor advances the cursor on this same edge
                // and preserves the temporary and its source loan on the backedge.
                Continue(jump)
                    if matches!(permitted, TemporaryArrayEdges::MixedJumps)
                        && jump.source_unit() == self.inputs.source_unit
                        && point == UnitDropPoint::ControlTransfer(jump)
                        && jumps.insert(jump)
                        && matches!(strip_element_binding(id, *binding, exit.actions()),
                            [Action::EndElement(provider)] if *provider == id) => {}
                Continue(jump)
                    if matches!(permitted, TemporaryArrayEdges::ContinueAndUnitReturn)
                        && !continuing
                        && jump.source_unit() == self.inputs.source_unit
                        && point == UnitDropPoint::ControlTransfer(jump)
                        && jumps.insert(jump)
                        && self.inputs.owned.iteration_cleanup_at(point)
                            == Some(exit.actions())
                        && matches!(strip_element_binding(id, *binding, exit.actions()),
                            [Action::EndElement(provider)] if *provider == id) =>
                {
                    continuing = true;
                }
                // A bare Unit return needs no operand ownership work, but still
                // closes the current element and this exact temporary Array. The
                // common return emitter consumes the point-indexed cleanup row.
                Return(jump)
                    if (matches!(permitted, TemporaryArrayEdges::UnitReturn)
                        && jumps.is_empty()
                        || matches!(permitted, TemporaryArrayEdges::ContinueAndUnitReturn)
                            && !returning)
                        && !jumps.contains(&jump)
                        && jump.source_unit() == self.inputs.source_unit
                        && point == UnitDropPoint::ControlTransfer(jump)
                        && self
                            .inputs
                            .parsed
                            .ast()
                            .expressions()
                            .get(jump.expression())
                            .is_ok_and(|node| {
                                matches!(node.payload(), Expression::Return { value: None, .. })
                            })
                        && self.inputs.owned.iteration_cleanup_at(point)
                            == Some(exit.actions()) =>
                {
                    let [Action::EndElement(provider), tail @ ..] =
                        strip_element_binding(id, *binding, exit.actions())
                    else {
                        return false;
                    };
                    if *provider != id || !close_provider(point, tail) {
                        return false;
                    }
                    jumps.insert(jump);
                    returning = true;
                }
                _ => return false,
            }
        }
        exhaustion
            && match permitted {
                TemporaryArrayEdges::Normal => fallthrough,
                TemporaryArrayEdges::MixedJumps | TemporaryArrayEdges::UnitReturn => {
                    !jumps.is_empty()
                }
                TemporaryArrayEdges::ContinueAndUnitReturn => {
                    fallthrough && continuing && returning
                }
            }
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

fn strip_element_binding(
    id: UnitStatementId,
    binding: lang_frontend::name_resolution::UnitSymbolId,
    actions: &[Action],
) -> &[Action] {
    match actions {
        [Action::EndBinding { statement, symbol }, rest @ ..]
            if *statement == id && *symbol == binding =>
        {
            rest
        }
        _ => actions,
    }
}
