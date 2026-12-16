//! Isolated actual producer candidate. No ordinary admission without a terminal contract.
use super::super::*;
use super::*;
use crate::parser::Statement;

struct ConditionalSite {
    left: ExpressionId,
    range_first: bool,
    control: ExpressionId,
    continuing: StatementId,
    exit: ExpressionId,
    roots: [UnitSymbolId; 2],
    moves: [Expr; 2],
    range: Scope,
}

impl Checker<'_> {
    fn conditional_list_range_candidate(&self, outer: ExpressionId) -> Option<ConditionalSite> {
        let ast = self.parsed.ast();
        let expression = |id| ast.expressions().get(id).ok().map(|n| n.payload());
        let statement = |id| ast.statements().get(id).ok().map(|n| n.payload());
        let Expression::Call { arguments, .. } = expression(outer)? else {
            return None;
        };
        let [left, right] = arguments.as_slice() else {
            return None;
        };
        if arguments
            .iter()
            .any(|argument| argument.named_prefix.is_some() || argument.mode_marker.is_some())
        {
            return None;
        }

        let call = self.unit_expression(outer);
        let desc = self.typed.call(call)?;
        let [a, b] = desc.arguments() else {
            return None;
        };
        if desc.aborts()
            || desc.receiver().is_some()
            || !matches!(desc.target(), UnitCallTarget::Declaration(_))
            || !desc.instance().type_arguments().is_empty()
            || desc.result_source() != CallableResultSource::Owned
            || self.typed.types().get(desc.return_type())
                != Some(&UnitTypeKind::Builtin(BuiltinType::Unit))
            || [a, b].into_iter().enumerate().any(|(slot, operand)| {
                operand.argument_index() != slot
                    || operand.parameter_index() != slot
                    || operand.mode() != ParameterMode::Borrow
                    || operand.crosses_thread()
            })
        {
            return None;
        }
        let int_shape = |ty, expected| {
            matches!(self.typed.types().get(ty), Some(UnitTypeKind::Intrinsic { constructor, arguments })
            if *constructor == expected && matches!(arguments.as_slice(), [elem] if self.typed.types().get(*elem) == Some(&UnitTypeKind::Builtin(BuiltinType::Int))))
        };
        let range_first = int_shape(a.parameter_type(), IntrinsicTypeConstructor::View)
            && int_shape(b.parameter_type(), IntrinsicTypeConstructor::List);
        if !(range_first
            || int_shape(a.parameter_type(), IntrinsicTypeConstructor::List)
                && int_shape(b.parameter_type(), IntrinsicTypeConstructor::View))
        {
            return None;
        }
        let Expression::If {
            condition,
            then_branch,
            else_branch: Some(continuing),
            ..
        } = expression(right.value)?
        else {
            return None;
        };
        if !matches!(expression(*condition)?, Expression::Name)
            || self
                .typed
                .expression_type(self.unit_expression(*condition))
                .and_then(|ty| self.typed.types().get(ty))
                != Some(&UnitTypeKind::Builtin(BuiltinType::Boolean))
            || self.ordinary_condition_outcomes(*condition) != (true, true)
        {
            return None;
        }
        let Statement::ControlBody { elements } = statement(*then_branch)? else {
            return None;
        };
        let [stmt] = elements.as_slice() else {
            return None;
        };
        let Statement::Expression { expression: exit } = statement(*stmt)? else {
            return None;
        };
        if !matches!(expression(*exit)?, Expression::Return { value: None, .. }) {
            return None;
        }
        let Statement::Expression {
            expression: carrier,
        } = statement(*continuing)?
        else {
            return None;
        };
        let [list_operand, range_operand] = if range_first {
            [*carrier, left.value]
        } else {
            [left.value, *carrier]
        };
        let list_ty = if range_first {
            b.parameter_type()
        } else {
            a.parameter_type()
        };
        if self.typed.expression_type(self.unit_expression(left.value)) != Some(a.parameter_type())
            || self
                .typed
                .expression_type(self.unit_expression(right.value))
                != Some(b.parameter_type())
            || self.typed.expression_type(self.unit_expression(*carrier))
                != Some(b.parameter_type())
            || self
                .typed
                .call(self.unit_expression(range_operand))?
                .range_construction()
                .is_some()
        {
            return None;
        }
        let list = self.qualified_list_return_root(list_operand, list_ty)?;
        let range = self.inline_range_carrier(range_operand, Destination::Call(outer), None)?;
        let place = self
            .place(self.borrowed_call_source(range.producer)?)
            .ok()??;
        let [first, second] = if range_first {
            [place.root(), list]
        } else {
            [list, place.root()]
        };
        if first == second
            || !place.is_root()
            || [first, second]
                .iter()
                .any(|root| !self.formed_owned_locals.contains(root))
        {
            return None;
        }
        let moves = self.mixed_range_tail(call, [first, second], list_ty)?;
        Some(ConditionalSite {
            left: list_operand,
            range_first,
            control: right.value,
            continuing: *continuing,
            exit: *exit,
            roots: [first, second],
            moves,
            range,
        })
    }
}

impl Checker<'_> {
    pub(in crate::ownership_checking::compilation_unit::dataflow) fn expected_conditional_sites(
        &self,
    ) -> impl Iterator<Item = &Site> {
        self.conditional_scope
            .iter()
            .flat_map(|scope| scope.rows.values().map(|row| &row.site))
    }

    pub(in crate::ownership_checking::compilation_unit::dataflow) fn conditional_family_mismatch(
        &self,
        actual: &[crate::ownership_checking::compilation_unit::dataflow::drop_planner::conditional_custody::Seal],
    ) -> Option<Expr> {
        let Some(book) = &self.conditional_scope else {
            return actual.first().map(|seal| seal.outer());
        };
        (!Self::conditional_family_matches(&book.rows, actual))
            .then(|| {
                book.rows
                    .keys()
                    .next()
                    .copied()
                    .or_else(|| actual.first().map(|seal| seal.outer()))
            })
            .flatten()
    }

    fn conditional_family_matches(
        expected: &BTreeMap<Expr, Row>,
        actual: &[crate::ownership_checking::compilation_unit::dataflow::drop_planner::conditional_custody::Seal],
    ) -> bool {
        expected.len() == actual.len()
            && expected
                .iter()
                .zip(actual)
                .all(|((outer, row), seal)| match &row.phase {
                    Phase::Delivered { left, range } => {
                        seal.matches(*outer, &row.site, left, range)
                    }
                    Phase::RangeFirstDelivered { prefix, list } => {
                        seal.matches_range_first(*outer, &row.site, prefix, list)
                    }
                    _ => false,
                })
    }

    pub(in crate::ownership_checking::compilation_unit::dataflow) fn conditional_checked_range(
        &self,
        outer: Expr,
        carrier: Expr,
    ) -> bool {
        self.conditional_scope
            .as_ref()
            .and_then(|scope| scope.rows.get(&outer))
            .is_some_and(|row| {
                row.site.carrier == carrier
                    && matches!(
                        row.phase,
                        Phase::Delivered { .. } | Phase::RangeFirstDelivered { .. }
                    )
            })
    }

    pub(in crate::ownership_checking::compilation_unit::dataflow) fn conditional_scope_checkpoint(
        &self,
    ) -> usize {
        self.conditional_scope
            .as_ref()
            .map_or(0, Tracker::checkpoint)
    }

    pub(in crate::ownership_checking::compilation_unit::dataflow) fn begin_conditional_range(
        &mut self,
        outer: ExpressionId,
        state: &State,
    ) -> bool {
        let call = self.unit_expression(outer);
        let Some(actual) = self.conditional_list_range_candidate(outer) else {
            return false;
        };
        let control = self.unit_expression(actual.control);
        if actual.roots.iter().any(|root| {
            state.moved.contains_key(root)
                || state.non_owning.contains_key(root)
                || state.borrow_bindings.contains_key(root)
        }) {
            return false;
        }
        let Some(left_arg) = self.borrowed_call_source(actual.left) else {
            return false;
        };
        let Some(right_arg) = self.borrowed_call_source(actual.range.producer) else {
            return false;
        };
        let site = Site {
            range_first: actual.range_first,
            outer: call,
            control,
            exit: self.unit_expression(actual.exit),
            list: [
                self.unit_expression(actual.left),
                self.unit_expression(left_arg),
            ],
            carrier: self.unit_expression(actual.range.carrier),
            upstream: [
                self.unit_expression(actual.range.producer),
                self.unit_expression(right_arg),
            ],
            origins: actual.roots.map(|root| {
                UnitLoanTarget::Place(crate::ownership_checking::UnitOwnershipPlace::new(
                    root,
                    Vec::new(),
                ))
            }),
            moves: Some(actual.moves),
            arm: Some(actual.continuing),
        };
        let transaction = self
            .conditional_scope
            .get_or_insert_with(|| Tracker::new(call.source_unit()));
        transaction.expect(site)
    }

    pub(in crate::ownership_checking::compilation_unit::dataflow) fn accepts_conditional_left(
        &self,
        outer: ExpressionId,
        operand: ExpressionId,
    ) -> bool {
        let call = self.unit_expression(outer);
        self.conditional_scope
            .as_ref()
            .and_then(|scope| scope.rows.get(&call))
            .is_some_and(|row| {
                !row.site.range_first
                    && row.site.list[0] == self.unit_expression(operand)
                    && row.phase == Phase::Pending
            })
    }

    pub(in crate::ownership_checking::compilation_unit::dataflow) fn capture_conditional_left(
        &mut self,
        call: Expr,
        loan_start: usize,
        index: usize,
    ) {
        if let Some(transaction) = self.conditional_scope.as_mut()
            && transaction.rows.contains_key(&call)
        {
            let fresh = &self.loans[loan_start..];
            match (transaction.rows[&call].site.range_first, index) {
                (false, 0) => {
                    transaction.observe_left(call, fresh);
                }
                (true, 0) => transaction.range_prefix(call, fresh),
                (true, 1) => transaction.range_first_delivered(call, fresh),
                _ => {}
            }
        }
    }

    pub(in crate::ownership_checking::compilation_unit::dataflow) fn conditional_else_scope(
        &self,
        control: ExpressionId,
        arm: usize,
        body: StatementId,
        state: &State,
    ) -> Option<(ExpressionId, Scope)> {
        use super::super::super::flow::ActiveLoanTarget;
        let transaction = self.conditional_scope.as_ref()?;
        let control = self.unit_expression(control);
        let outer = *transaction.locators.get(&control)?;
        let row = transaction.rows.get(&outer)?;
        if arm != 1 || row.site.control != control || row.site.arm != Some(body) {
            return None;
        }
        let Phase::Left(loans) = &row.phase else {
            return None;
        };
        let UnitLoanTarget::Place(place) = &row.site.origins[0] else {
            return None;
        };
        if loans.iter().any(|fact| {
            state.loans.iter().filter(|loan| loan.owner == ActiveLoanOwner::Call(outer)
                && loan.kind == LoanKind::Shared && !loan.reserved && loan.origin == fact.begin_span()
                && matches!(&loan.target, ActiveLoanTarget::Place(actual) if actual == place)).count() != 1
        }) { return None; }
        let outer = outer.expression();
        Some((
            outer,
            self.inline_range_carrier(
                row.site.carrier.expression(),
                Destination::Call(outer),
                None,
            )?,
        ))
    }

    pub(in crate::ownership_checking::compilation_unit::dataflow) fn capture_conditional_else(
        &mut self,
        control: ExpressionId,
        carrier: ExpressionId,
    ) {
        let control = self.unit_expression(control);
        let range = self.range_use(carrier).cloned();
        if let Some(transaction) = self.conditional_scope.as_mut() {
            transaction.observe_else(control, 1, range.as_ref());
        }
    }

    pub(in crate::ownership_checking::compilation_unit::dataflow) fn finish_conditional_range(
        &mut self,
        outer: ExpressionId,
        succeeded: bool,
        needs_diagnostic: bool,
        base: [usize; 4],
    ) -> Result<(), OwnershipCheckingError> {
        let call = self.unit_expression(outer);
        let delivered = self
            .conditional_scope
            .as_ref()
            .and_then(|tracker| tracker.rows.get(&call))
            .is_some_and(|row| {
                matches!(
                    row.phase,
                    Phase::Delivered { .. } | Phase::RangeFirstDelivered { .. }
                )
            });
        let accepted = succeeded && delivered;
        #[cfg(test)]
        let accepted = accepted && !super::reject_completed_transaction();
        if accepted {
            return Ok(());
        }
        // The prefix and conditionally evaluated operands belong only to this
        // registered item. Revoke their dispatch and completed-argument facts
        // with the private custody rows; a rejected escrow cannot reach planning.
        let site = self
            .conditional_scope
            .as_ref()
            .and_then(|tracker| tracker.rows.get(&call))
            .map(|row| row.site.clone());
        self.conditional_scope.as_mut().unwrap().rollback(base[3]);
        self.loans.truncate(base[0]);
        self.borrow_results.call_uses.truncate(base[1]);
        self.rollback_range_uses(base[2]);
        if let Some(site) = site {
            for call in [site.outer, site.list[0], site.carrier, site.upstream[0]] {
                self.entered_calls.remove(&call);
                self.call_dispatch.remove(&call);
                if let Expression::Call { arguments, .. } = self
                    .parsed
                    .ast()
                    .expressions()
                    .get(call.expression())?
                    .payload()
                {
                    for argument in arguments {
                        self.completed_arguments
                            .remove(&Expr::new(self.source_unit, argument.value));
                    }
                }
            }
        }
        if needs_diagnostic {
            self.emit_borrow_binding_diagnostic(
                crate::diagnostic::codes::UNSUPPORTED_BORROW_FLOW,
                "conditional Range producer has no authorized closed scope",
                self.parsed.ast().expressions().get(outer)?.span(),
            )?;
        }
        Ok(())
    }
    pub(in crate::ownership_checking::compilation_unit::dataflow) fn check_call(
        &mut self,
        id: ExpressionId,
        callee: Option<ExpressionId>,
        arguments: &[crate::parser::CallArgument],
        state: State,
    ) -> Result<Flows, OwnershipCheckingError> {
        let checkpoint = self.conditional_scope_checkpoint();
        if arguments.len() == 2 && self.begin_conditional_range(id, &state) {
            let base = [
                self.loans.len(),
                self.borrow_results.call_uses.len(),
                self.borrow_results.range_uses.len(),
                checkpoint,
            ];
            let diagnostics = self.diagnostics.len();
            let result = self.check_call_inner(id, callee, arguments, state);
            let succeeded = self.diagnostics.len() == diagnostics
                && result.as_ref().is_ok_and(|flows| flows.next.is_some());
            self.finish_conditional_range(
                id,
                succeeded,
                self.diagnostics.len() == diagnostics && result.is_ok(),
                base,
            )?;
            return result;
        }
        self.check_call_inner(id, callee, arguments, state)
    }
}
