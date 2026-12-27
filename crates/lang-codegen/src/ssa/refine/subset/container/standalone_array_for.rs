//! Admission for a standalone temporary Array provider.
mod literal;
mod scalar_surrounding;
use super::Checker;
use crate::ssa::refine::RefineBody;
use lang_frontend::{
    ast::StatementId,
    ownership_checking::{
        LoanKind, UnitCallArgumentOwnershipKind, UnitDropPoint, UnitDropTarget,
        UnitIterationCleanupAction as Action,
        UnitIterationExitKind::{Break, Continue, Exhaustion, Fallthrough, Return},
        UnitIterationOwnershipPlan, UnitIterationSourceAccess, UnitLoanTarget,
        UnitValueDeliveryKind, UnitValueDeliverySource,
    },
    parser::{
        CallArgument, Expression, FunctionBody, FunctionForm, Item, LiteralKind, Statement,
        StringPart,
    },
    type_checking::{
        BuiltinType, CallableResultSource, ContainerConstructionKind, Copyability,
        ExpressionCategory, IterationProvider, ParameterMode, SequentialContainerKind,
        UnitCallTarget, UnitCallableTarget, UnitExpressionId, UnitSequentialIterationBinding,
        UnitStatementId, UnitTypeId, UnitTypeKind,
    },
};

#[derive(Clone, Copy)]
enum TemporaryArrayEdges {
    Normal,
    LiteralStringReturn,
    ConditionalBreak,
    TerminalBreak(UnitExpressionId),
    ConditionalContinue,
    ConditionalUnitReturn,
    ConditionalContinueAndUnitReturn,
    MixedJumps,
    UnitReturn,
    ContinueAndUnitReturn,
    ContinueAndNullableIntReturn,
    ContinueBreakAndIntReturn,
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
        let Ok(block) = ast.statements().get(block) else {
            return false;
        };
        let Statement::Block { elements } = block.payload() else {
            return false;
        };
        let nullable_int_element = matches!(self.kind(element), Some(UnitTypeKind::Nullable(inner))
            if self.kind(*inner) == Some(&UnitTypeKind::Builtin(BuiltinType::Int))
                && self.copyability_of(element) == Copyability::Copyable);
        let (has_int_fallback, has_nullable_fallback, scalar_surrounding) =
            match elements.as_slice() {
                [only] if *only == statement => (false, false, false),
                [first, fallback]
                    if *first == statement
                        && self.kind(self.inputs.return_type)
                            == Some(&UnitTypeKind::Builtin(BuiltinType::Int))
                        && self.is_literal_int_return_statement(*fallback) =>
                {
                    (true, false, false)
                }
                [first, fallback]
                    if *first == statement
                        && nullable_int_element
                        && self.c(self.inputs.return_type) == element
                        && self.is_exact_nullable_parameter_return(*fallback, element) =>
                {
                    (false, true, false)
                }
                [prefix, provider, replacement, returned]
                    if *provider == statement
                        && self.string(element)
                        && self.scalar_slot_around_array(*prefix, *replacement, *returned) =>
                {
                    (false, false, true)
                }
                [held, prefix, provider, observer, replacement, returned]
                    if *provider == statement
                        && self.string(element)
                        && self.scalar_slot_around_array(*prefix, *replacement, *returned)
                        && observed_array_gate!(
                            self,
                            plan.descriptor().source().expression(),
                            "independent-held-string",
                            self.independent_held_string(*held, *observer, statement, plan)
                        ) =>
                {
                    (false, false, true)
                }
                _ => return false,
            };
        if !matches!(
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
            if has_int_fallback {
                return false;
            }
            // The ordinary subset has already checked the source expression and
            // entire body. Only lift the route anchor for sealed lifetime
            // edges, including conditional jumps with exact provider custody.
            let literal = self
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
                });
            // A Copyable scalar slot outlives this literal provider without
            // requiring new owner/loan transport. Keep the extension confined
            // to normal fallthrough and exhaustion; all other edge families
            // still require the original standalone shape.
            if scalar_surrounding {
                return literal && self.standalone_temporary_array_cleanup(statement, plan);
            }
            // A direct factory is an independent provenance for the same
            // owned Array ABI. The callee dispatch and its argument cleanup
            // must be proved before opening the exact String provider.
            let factory = !literal
                && self.standalone_array_owned_call(
                    source,
                    plan.descriptor().source_type(),
                    arguments.len(),
                )
                && (arguments.is_empty()
                    || self.standalone_array_scalar_arguments(source, arguments));
            return (literal || factory)
                && (self.standalone_temporary_array_cleanup(statement, plan)
                    || self.standalone_temporary_array_edges(
                        statement,
                        plan,
                        TemporaryArrayEdges::ConditionalBreak,
                    )
                    || self
                        .direct_terminal_array_break(statement)
                        .is_some_and(|jump| {
                            self.standalone_temporary_array_edges(
                                statement,
                                plan,
                                TemporaryArrayEdges::TerminalBreak(jump),
                            )
                        })
                    || self.standalone_temporary_array_edges(
                        statement,
                        plan,
                        TemporaryArrayEdges::ConditionalContinue,
                    )
                    || (self.unit(self.inputs.return_type)
                        && [
                            TemporaryArrayEdges::ConditionalUnitReturn,
                            TemporaryArrayEdges::ConditionalContinueAndUnitReturn,
                        ]
                        .into_iter()
                        .any(|edges| {
                            self.standalone_temporary_array_edges(statement, plan, edges)
                        })));
        }
        // A borrowed tagged optional scalar is copied from the checked
        // element loan by ordinary condition lowering. The copy is *not* a
        // new owner of the backing storage; require the same sealed Break
        // and independent provider-exhaustion cleanup as for a plain element.
        if nullable_int_element {
            let edges = if has_nullable_fallback {
                TemporaryArrayEdges::ContinueAndNullableIntReturn
            } else if self.unit(self.inputs.return_type) {
                TemporaryArrayEdges::ConditionalBreak
            } else {
                return false;
            };
            let factory = self.inputs.typed.call(source);
            return factory.is_some_and(|call| {
                matches!(
                    call.arguments(),
                    [argument] if argument.mode() == ParameterMode::Value
                        && self.kind(self.c(argument.parameter_type()))
                            == Some(&UnitTypeKind::Builtin(BuiltinType::Boolean))
                )
            }) && self.standalone_array_owned_call(
                source,
                plan.descriptor().source_type(),
                arguments.len(),
            ) && self.standalone_array_scalar_arguments(source, arguments)
                && self.standalone_temporary_array_edges(statement, plan, edges);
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
        let exact_mixed_int_return =
            |edges| self.standalone_temporary_array_edges(statement, plan, edges);
        if has_int_fallback && literal_source {
            return exact_mixed_int_return(TemporaryArrayEdges::ContinueBreakAndIntReturn);
        }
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
        if !observed_array_gate!(
            self,
            source.expression(),
            "owned-factory",
            self.standalone_array_owned_call(
                source,
                plan.descriptor().source_type(),
                arguments.len(),
            )
        ) {
            return false;
        }
        // The factory's short argument loans must already be closed before
        // iteration opens; Value scalar literals carry no action across it.
        // That proof is separate from retirement of the returned temporary.
        if has_int_fallback {
            return exact_mixed_int_return(TemporaryArrayEdges::ContinueBreakAndIntReturn)
                && (arguments.is_empty()
                    || self.standalone_array_scalar_arguments(source, arguments));
        }
        let explicit_edges = !normal_edges
            && (self.standalone_temporary_array_edges(
                statement,
                plan,
                TemporaryArrayEdges::MixedJumps,
            ) || exact_unit_return()
                || exact_continue_and_unit_return());
        observed_array_gate!(
            self,
            source.expression(),
            "provider-exits",
            normal_edges || explicit_edges
        ) && (arguments.is_empty()
            || (observed_array_gate!(
                self,
                source.expression(),
                "provider-cleanup",
                explicit_edges || self.standalone_temporary_array_cleanup(statement, plan)
            ) && observed_array_gate!(
                self,
                source.expression(),
                "scalar-arguments",
                self.standalone_array_scalar_arguments(source, arguments)
            )))
    }

    fn is_exact_nullable_parameter_return(&self, fallback: StatementId, ty: UnitTypeId) -> bool {
        let ast = self.inputs.parsed.ast();
        let result = || {
            let Statement::Expression { expression } =
                ast.statements().get(fallback).ok()?.payload()
            else {
                return None;
            };
            let Expression::Return {
                value: Some(value), ..
            } = ast.expressions().get(*expression).ok()?.payload()
            else {
                return None;
            };
            let symbol = self.reference(*value)?;
            (matches!(
                ast.expressions().get(*value).ok()?.payload(),
                Expression::Name
            ) && self.parameter_mode(symbol) == Some(ParameterMode::Value)
                && self.expression_type_of(self.id(*value)) == Some(ty)
                && self.inputs.typed.expression_falls_through(self.id(*value)) == Some(true))
            .then_some(())
        };
        result().is_some()
    }

    fn is_literal_int_return_statement(&self, fallback: StatementId) -> bool {
        let ast = self.inputs.parsed.ast();
        let Ok(statement) = ast.statements().get(fallback) else {
            return false;
        };
        let Statement::Expression { expression } = statement.payload() else {
            return false;
        };
        let Ok(return_node) = ast.expressions().get(*expression) else {
            return false;
        };
        let Expression::Return {
            value: Some(value), ..
        } = return_node.payload()
        else {
            return false;
        };
        let value_id = self.id(*value);
        self.expression_type_of(value_id) == Some(self.c(self.inputs.return_type))
            && self.inputs.typed.expression_falls_through(value_id) == Some(true)
            && ast.expressions().get(*value).is_ok_and(|node| {
                matches!(node.payload(), Expression::Literal(LiteralKind::Integer(_)))
            })
    }

    fn standalone_temporary_array_cleanup(
        &self,
        statement: StatementId,
        plan: &UnitIterationOwnershipPlan,
    ) -> bool {
        self.standalone_temporary_array_edges(statement, plan, TemporaryArrayEdges::Normal)
    }

    fn direct_terminal_array_break(&self, statement: StatementId) -> Option<UnitExpressionId> {
        let ast = self.inputs.parsed.ast();
        let Statement::For { body, .. } = ast.statements().get(statement).ok()?.payload() else {
            return None;
        };
        let Statement::Block { elements } = ast.statements().get(*body).ok()?.payload() else {
            return None;
        };
        let Statement::Expression { expression } =
            ast.statements().get(*elements.last()?).ok()?.payload()
        else {
            return None;
        };
        let jump = self.id(*expression);
        (matches!(
            ast.expressions().get(*expression).ok()?.payload(),
            Expression::Break { .. }
        ) && self.inputs.typed.expression_falls_through(jump) == Some(false))
        .then_some(jump)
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
        let ast = self.inputs.parsed.ast();
        let Ok(node) = ast.statements().get(statement) else {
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
        let int_return = matches!(permitted, TemporaryArrayEdges::ContinueBreakAndIntReturn);
        let nullable_return =
            matches!(permitted, TemporaryArrayEdges::ContinueAndNullableIntReturn);
        let mixed_return =
            int_return || matches!(permitted, TemporaryArrayEdges::ContinueAndUnitReturn);
        let conditional_mixed_unit = matches!(
            permitted,
            TemporaryArrayEdges::ConditionalContinueAndUnitReturn
        );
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
                        || (mixed_return
                            || matches!(permitted, TemporaryArrayEdges::ConditionalBreak)
                            || matches!(permitted, TemporaryArrayEdges::TerminalBreak(expected) if jump == expected))
                            && !breaking
                            && self.inputs.owned.iteration_cleanup_at(point)
                                == Some(exit.actions()))
                        && jump.source_unit() == self.inputs.source_unit
                        && point == UnitDropPoint::ControlTransfer(jump)
                        && jumps.insert(jump) =>
                {
                    if matches!(permitted, TemporaryArrayEdges::TerminalBreak(_))
                        && !matches!(exit.actions(), [Action::EndBinding { statement, symbol }, ..]
                            if *statement == id && *symbol == *binding)
                    {
                        return false;
                    }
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
                    if (mixed_return
                        || nullable_return
                        || conditional_mixed_unit
                        || matches!(permitted, TemporaryArrayEdges::ConditionalContinue))
                        && !continuing
                        && jump.source_unit() == self.inputs.source_unit
                        && point == UnitDropPoint::ControlTransfer(jump)
                        && jumps.insert(jump)
                        && self.inputs.owned.iteration_cleanup_at(point)
                            == Some(exit.actions())
                        && (!nullable_return
                            || matches!(exit.actions(), [Action::EndBinding { statement, symbol }, ..]
                            if *statement == id && *symbol == *binding))
                        && matches!(strip_element_binding(id, *binding, exit.actions()),
                            [Action::EndElement(provider)] if *provider == id) =>
                {
                    continuing = true;
                }
                // Both a bare Unit return and the checked Int copy close
                // the exact element and provider before retiring its owner.
                // The common return emitter reads the value before this row.
                Return(jump)
                    if (matches!(
                        permitted,
                        TemporaryArrayEdges::UnitReturn
                            | TemporaryArrayEdges::LiteralStringReturn
                            | TemporaryArrayEdges::ConditionalUnitReturn
                    ) && jumps.is_empty()
                        || (mixed_return || nullable_return || conditional_mixed_unit)
                            && !returning)
                        && !jumps.contains(&jump)
                        && jump.source_unit() == self.inputs.source_unit
                        && point == UnitDropPoint::ControlTransfer(jump)
                        && ast.expressions().get(jump.expression()).is_ok_and(
                            |node| match node.payload() {
                                Expression::Return {
                                    value: Some(value), ..
                                } if int_return || nullable_return => {
                                    let value_id = self.id(*value);
                                    self.expression_type_of(value_id)
                                        == Some(self.c(self.inputs.return_type))
                                        && self.inputs.typed.expression_falls_through(value_id)
                                            == Some(true)
                                        && self.reference(*value).is_some_and(|symbol| {
                                            symbol == *binding
                                                || (int_return
                                                    && self.exact_array_borrow_int_formal(
                                                        symbol, value_id,
                                                    ))
                                        })
                                        && ast.expressions().get(*value).is_ok_and(|operand| {
                                            matches!(operand.payload(), Expression::Name)
                                        })
                                }
                                Expression::Return { value: Some(value), .. }
                                    if matches!(permitted, TemporaryArrayEdges::LiteralStringReturn) =>
                                {
                                    ast.expressions().get(*value).is_ok_and(|node| {
                                        matches!(node.payload(), Expression::String { parts, .. }
                                            if parts.iter().all(|part| matches!(part, StringPart::Text(_))))
                                    })
                                }
                                Expression::Return { value: None, .. } => {
                                    !int_return && !nullable_return && !matches!(permitted, TemporaryArrayEdges::LiteralStringReturn)
                                }
                                _ => false,
                            },
                        )
                        && self.inputs.owned.iteration_cleanup_at(point)
                            == Some(exit.actions()) =>
                {
                    if nullable_return
                        && !matches!(exit.actions(), [Action::EndBinding { statement, symbol }, ..]
                            if *statement == id && *symbol == *binding)
                    {
                        return false;
                    }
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
                TemporaryArrayEdges::ConditionalBreak => fallthrough && breaking,
                TemporaryArrayEdges::TerminalBreak(_) => !fallthrough && breaking,
                TemporaryArrayEdges::ConditionalContinue => fallthrough && continuing,
                TemporaryArrayEdges::ConditionalUnitReturn
                | TemporaryArrayEdges::LiteralStringReturn => fallthrough && returning,
                TemporaryArrayEdges::MixedJumps | TemporaryArrayEdges::UnitReturn => {
                    !jumps.is_empty()
                }
                TemporaryArrayEdges::ContinueAndUnitReturn
                | TemporaryArrayEdges::ConditionalContinueAndUnitReturn => {
                    fallthrough && continuing && returning
                }
                TemporaryArrayEdges::ContinueAndNullableIntReturn => {
                    !fallthrough && continuing && returning
                }
                TemporaryArrayEdges::ContinueBreakAndIntReturn => {
                    fallthrough && continuing && breaking && returning
                }
            }
    }

    /// Authenticate an incoming Shared loan by its declared formal slot, not
    /// a loop binding, capture or inferred expression type on its own.
    fn exact_array_borrow_int_formal(
        &self,
        symbol: lang_frontend::name_resolution::UnitSymbolId,
        value: UnitExpressionId,
    ) -> bool {
        let ty = self.c(self.inputs.return_type);
        self.kind(ty) == Some(&UnitTypeKind::Builtin(BuiltinType::Int))
            && self.symbol_type(symbol) == Some(ty)
            && self.copyability_of(ty) == Copyability::Copyable
            && self.inputs.typed.expression_category(value) == Some(ExpressionCategory::Place)
            && self
                .inputs
                .parameters
                .iter()
                .zip(&self.inputs.modes)
                .any(|(formal, mode)| *formal == symbol && *mode == ParameterMode::Borrow)
    }

    /// Ordinary call lowering already owns argument evaluation and cleanup.
    /// This route proof requires a real short shared loan of each distinct
    /// scalar temporary; it does not infer an end from its Copyable type.
    fn standalone_array_scalar_arguments(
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
        let call_loan_count = exact_ends.len();
        let mut saw_value = false;
        let mut saw_producer = false;
        let drops = inputs.owned.drops();
        // The typed mapping, not named-prefix syntax, gives the formal slot.
        // Check both axes in linear work. Actual loans stay keyed by source
        // expression while the ordinary emitter evaluates lexically and
        // fills the ABI slots independently.
        let mut lexical = vec![false; arguments.len()];
        let mut formal = vec![false; arguments.len()];
        for argument in call.arguments() {
            let (Some(seen_lexical), Some(seen_formal)) = (
                lexical.get_mut(argument.argument_index()),
                formal.get_mut(argument.parameter_index()),
            ) else {
                return false;
            };
            if std::mem::replace(seen_lexical, true) || std::mem::replace(seen_formal, true) {
                return false;
            }
            let actual = &arguments[argument.argument_index()];
            let id = self.id(actual.value);
            let ty = self.c(argument.parameter_type());
            if !observed_array_gate!(
                self,
                source.expression(),
                "scalar-typed-argument",
                argument.category() == ExpressionCategory::Temporary
                    && !argument.crosses_thread()
                    && inputs.typed.expression_type(id).map(|ty| self.c(ty)) == Some(ty)
                    && inputs.typed.expression_falls_through(id) == Some(true)
                    && matches!(
                        self.kind(ty),
                        Some(UnitTypeKind::Builtin(
                            BuiltinType::Boolean | BuiltinType::Int
                        ))
                    )
            ) {
                return false;
            }
            if argument.mode() == ParameterMode::Value {
                saw_value = true;
                let immediate = matches!(
                    inputs
                        .parsed
                        .ast()
                        .expressions()
                        .get(actual.value)
                        .ok()
                        .map(|node| node.payload()),
                    Some(Expression::Literal(
                        LiteralKind::Integer(_) | LiteralKind::Boolean(_)
                    ))
                );
                if actual.mode_marker.is_some()
                    || !inputs.owned.call_argument_completed(id)
                    || exact_ends.contains_key(&id)
                    || !index
                        .emission_rows(UnitDropPoint::AfterExpression(id), drops)
                        .is_empty()
                    || !index
                        .direct_call_end_rows(UnitDropPoint::AfterExpression(id), end_facts)
                        .is_empty()
                {
                    return false;
                }
                if !immediate {
                    if saw_producer
                        || self.closed_array_scalar_producer(id, ty).is_none()
                        || self
                            .array_scalar_value_delivery(source, id, argument.parameter_index(), ty)
                            .is_none()
                    {
                        return false;
                    }
                    saw_producer = true;
                }
                continue;
            }
            if argument.mode() != ParameterMode::Borrow
                || !matches!(
                    actual.mode_marker,
                    None | Some(lang_frontend::parser::ParameterModeMarker::Borrow(_))
                )
            {
                return false;
            }
            let Some(loan) = observed_array_option!(
                self,
                source.expression(),
                "borrow-loan-present",
                index.exact_call_loan(source, id, inputs.owned.loans())
            ) else {
                return false;
            };
            let Some(end) = observed_array_option!(
                self,
                source.expression(),
                "borrow-end-present",
                exact_ends.remove(&id)
            ) else {
                return false;
            };
            if !observed_array_gate!(
                self,
                source.expression(),
                "borrow-exact-target-and-end",
                loan.kind() == LoanKind::Shared
                    && loan.target() == &UnitLoanTarget::Temporary(id)
                    && end.loan() == loan
                    && end.preceding_drops() == 0
            ) {
                return false;
            }
        }
        exact_ends.is_empty()
            && (!saw_value
                || (index.call_loan_count(source, inputs.owned.loans()) == call_loan_count
                    && index.emission_rows(point, drops).is_empty()))
    }

    /// A computed Value operand can use ordinary dispatch only when it is a
    /// closed scalar producer: return a literal, optionally after one
    /// independently checked static output. No general call-effect inference.
    fn closed_array_scalar_producer(&self, id: UnitExpressionId, ty: UnitTypeId) -> Option<()> {
        let inputs = self.inputs;
        let ast = inputs.parsed.ast();
        let Expression::Call {
            callee,
            arguments,
            type_arguments,
            ..
        } = ast.expressions().get(id.expression()).ok()?.payload()
        else {
            return None;
        };
        if !arguments.is_empty()
            || !type_arguments.is_empty()
            || !matches!(
                ast.expressions().get(*callee).ok()?.payload(),
                Expression::Name
            )
            || !self.standalone_array_owned_call(id, ty, 0)
            || self.copyability_of(ty) != Copyability::Copyable
        {
            return None;
        }
        let UnitCallTarget::Declaration(target) = inputs.typed.call(id)?.target() else {
            return None;
        };
        let declared = inputs
            .names
            .names()
            .index()
            .declarations()
            .get(target.index())?;
        if declared.id() != target || declared.source_unit() != id.source_unit() {
            return None;
        }
        let Item::Function {
            extension_receiver: None,
            parameters,
            type_parameters,
            form: FunctionForm::Explicit { body, .. },
            ..
        } = ast.items().get(declared.root()).ok()?.payload()
        else {
            return None;
        };
        if !parameters.is_empty() || !type_parameters.is_empty() {
            return None;
        }
        let literal = match body {
            FunctionBody::Absent => return None,
            FunctionBody::Expression { expression, .. } => *expression,
            FunctionBody::Block(block) => {
                let Statement::Block { elements } = ast.statements().get(*block).ok()?.payload()
                else {
                    return None;
                };
                let terminal = match elements.as_slice() {
                    [terminal] => terminal,
                    [effect, terminal] => {
                        let Statement::Expression { expression } =
                            ast.statements().get(*effect).ok()?.payload()
                        else {
                            return None;
                        };
                        crate::ssa::refine::nullable_when::static_output(
                            inputs,
                            *expression,
                            Some(UnitStatementId::new(inputs.source_unit, *effect)),
                        )?;
                        terminal
                    }
                    _ => return None,
                };
                let Statement::Expression { expression } =
                    ast.statements().get(*terminal).ok()?.payload()
                else {
                    return None;
                };
                let Expression::Return {
                    value: Some(value), ..
                } = ast.expressions().get(*expression).ok()?.payload()
                else {
                    return None;
                };
                *value
            }
        };
        if !matches!(
            ast.expressions().get(literal).ok()?.payload(),
            Expression::Literal(LiteralKind::Integer(_) | LiteralKind::Boolean(_))
        ) || self.expression_type_of(self.id(literal)) != Some(ty)
        {
            return None;
        }
        let index = inputs.drop_index?;
        let ends = inputs.owned.direct_call_loan_ends();
        (index.call_loan_count(id, inputs.owned.loans()) == 0
            && index.direct_call_end_count(id, ends) == 0
            && index
                .emission_rows(UnitDropPoint::CallReturn(id), inputs.owned.drops())
                .is_empty())
        .then_some(())
    }

    fn array_scalar_value_delivery(
        &self,
        factory: UnitExpressionId,
        operand: UnitExpressionId,
        formal: usize,
        ty: UnitTypeId,
    ) -> Option<()> {
        let inputs = self.inputs;
        let index = inputs.drop_index?;
        let contracts = inputs.owned.call_argument_contracts();
        let deliveries = inputs.owned.value_deliveries();
        let mut contract = index
            .argument_contract_rows(factory, contracts)
            .iter()
            .filter_map(|&row| contracts.get(row))
            .filter(|row| row.argument() == operand);
        let mut delivery = index
            .value_delivery_rows(factory, deliveries)
            .iter()
            .filter_map(|&row| deliveries.get(row))
            .filter(|row| row.argument() == operand);
        let receipt = contract.next()?;
        let value = delivery.next()?;
        (receipt.call() == factory
            && receipt.parameter_index() == formal
            && self.c(receipt.parameter_type()) == ty
            && receipt.category() == ExpressionCategory::Temporary
            && receipt.kind() == UnitCallArgumentOwnershipKind::Value
            && !receipt.crosses_thread()
            && value.call() == factory
            && value.kind() == UnitValueDeliveryKind::Temporary
            && value.source() == &UnitValueDeliverySource::Temporary(operand)
            && contract.next().is_none()
            && delivery.next().is_none())
        .then_some(())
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
        let UnitCallTarget::Declaration(declaration) = call.target() else {
            return false;
        };
        call.receiver().is_none()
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
                        && site.dispatch_key().is_some_and(|key| {
                            key.target() == UnitCallableTarget::Declaration(declaration)
                                && !key.is_specialized()
                                && inputs.function_ids.contains_key(key)
                        })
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
