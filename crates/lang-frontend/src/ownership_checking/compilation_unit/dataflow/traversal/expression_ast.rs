//! AST dispatch after typed operations and the direct short-circuit chain.
use super::super::places::MemberPlaceRoute;
use super::{
    AccessKind, Checker, Expression, ExpressionId, ExpressionUse, Flows, OwnershipCheckingError,
    State,
};
use crate::{
    ownership_checking::callable_provenance::{
        UnitInterpolationEvaluation, merge_interpolation_evaluations,
    },
    parser::StringPart,
    type_checking::{UnitDisplayTarget, UnitInterpolationPart},
};

impl Checker<'_> {
    pub(super) fn check_expression_ast(
        &mut self,
        id: ExpressionId,
        state: State,
        usage: ExpressionUse,
        escaping: bool,
    ) -> Result<Flows, OwnershipCheckingError> {
        let node = self.parsed.ast().expressions().get(id)?;
        let span = node.span();
        match node.payload().clone() {
            Expression::Error | Expression::Literal(_) | Expression::SuperMember { .. } => {
                Ok(Flows::next(state))
            }
            Expression::This => {
                let mut state = state;
                if self.reference_symbol(span).is_some() {
                    self.use_name(id, span, usage, &mut state)?;
                } else {
                    self.use_this(id, span, usage, &mut state)?;
                }
                Ok(Flows::next(state))
            }
            Expression::Name => {
                let mut state = state;
                self.use_name(id, span, usage, &mut state)?;
                Ok(Flows::next(state))
            }
            Expression::Group { expression } => {
                self.check_expression_with_escape(expression, state, usage, escaping)
            }
            Expression::String { parts } => self.check_interpolated_string(id, parts, state),
            Expression::Lambda { body, .. } => self.check_lambda(id, body, state),
            Expression::If {
                condition,
                then_branch,
                else_branch,
                ..
            } => {
                let branch_usage = self.control_result_usage(id)?;
                self.check_if(
                    id,
                    condition,
                    (then_branch, else_branch),
                    state,
                    branch_usage,
                    false,
                )
            }
            Expression::When {
                subject, entries, ..
            } => {
                let branch_usage = self.control_result_usage(id)?;
                self.check_when(id, subject, &entries, state, branch_usage, false)
            }
            Expression::Return { value, .. } => self.check_ast_return(id, value, state),
            Expression::Break { .. } => {
                #[cfg(test)]
                super::super::tests::selected_capture_probe::break_edge(
                    self.unit_expression(id),
                    &state,
                );
                self.no_carry_break(id, &state);
                Ok(Flows {
                    breaks: Some(Box::new(state)),
                    ..Flows::default()
                })
            }
            Expression::Continue { .. } => Ok(Flows {
                continues: Some(Box::new(state)),
                ..Flows::default()
            }),
            Expression::NonNullAssert { operand, .. } => {
                self.check_non_null_assertion(id, operand, state, escaping)
            }
            Expression::Prefix { operand, .. }
            | Expression::Cast {
                expression: operand,
                ..
            }
            | Expression::TypeTest {
                expression: operand,
                ..
            } => self.check_expression(operand, state, ExpressionUse::Read),
            Expression::Propagate { value, .. } => {
                let usage = if self
                    .typed
                    .result_propagation(self.unit_expression(id))
                    .is_some()
                {
                    ExpressionUse::Consume {
                        parameter_span: None,
                    }
                } else {
                    ExpressionUse::Read
                };
                let propagation = self.unit_expression(id);
                let previous = self.map_receiver_propagation.replace(propagation);
                let checked = self.check_expression(value, state, usage);
                self.map_receiver_propagation = previous;
                let mut flows = checked?;
                if self
                    .typed
                    .expression_falls_through(self.unit_expression(id))
                    == Some(false)
                {
                    flows.next = None;
                }
                Ok(flows)
            }
            Expression::Binary {
                left,
                operator: crate::parser::BinaryOperator::Elvis,
                right,
                ..
            } if let Some(selection) = self.elvis_selection(id, left)? => {
                self.check_selected_elvis(left, right, state, escaping, selection)
            }
            Expression::Binary {
                left,
                operator: crate::parser::BinaryOperator::Elvis,
                right,
                ..
            } if escaping => self.check_escaping_elvis(id, left, right, state),
            Expression::Binary {
                left,
                operator: crate::parser::BinaryOperator::Elvis,
                right,
                ..
            } => {
                let mut flows = self.check_expression(left, state, ExpressionUse::Read)?;
                if let Some(next) = flows.next.clone() {
                    let usage = self.elvis_fallback_use(id);
                    flows.merge(self.check_expression(right, next, usage)?);
                }
                Ok(flows)
            }
            Expression::Binary {
                left,
                operator,
                right,
                ..
            } => {
                if self.is_infix_map_membership(id) {
                    self.check_map_query(id, left, right, state)
                } else if let Some(arguments) = self.sequential_membership_arguments(id) {
                    self.check_call(id, None, &arguments, state)
                } else if self.uses_string_binary_operands(left, operator, right)
                    || self.is_nominal_comparison(id, left)
                    || self.reads_element_operand(left, operator, right)?
                    || self.compares_borrow_result(left, operator, right)?
                {
                    self.check_binary_read(id, left, right, state)
                } else {
                    let flows = self.check_expression(left, state, ExpressionUse::Read)?;
                    self.chain_expression(flows, right, ExpressionUse::Read)
                }
            }
            Expression::Assignment {
                target,
                operator,
                value,
                ..
            } => {
                if let Some(put) = self.typed.map_put(self.unit_expression(target)) {
                    return self.check_map_assignment(put, state);
                }
                let diagnostic_count = self.diagnostics.len();
                if self.place(target)?.is_some_and(|place| {
                    !place.fields().is_empty()
                        || self.symbol_kind(place.root())
                            == Some(crate::name_resolution::SymbolKind::Field)
                }) {
                    self.reject_borrowed_closure_escape(value, &state)?;
                }
                if self.diagnostics.len() != diagnostic_count {
                    return self.check_expression(
                        value,
                        state,
                        ExpressionUse::Consume {
                            parameter_span: None,
                        },
                    );
                }
                self.check_assignment(id, target, operator, value, state)
            }
            Expression::Member {
                receiver,
                name_span,
                ..
            } => {
                if self.typed.call(self.unit_expression(id)).is_some() {
                    self.check_call(id, None, &[], state)
                } else {
                    self.check_member_expression(id, receiver, name_span, state, usage)
                }
            }
            Expression::Call {
                callee, arguments, ..
            } => self.check_call(id, Some(callee), &arguments, state),
            Expression::Index { receiver, index } => {
                if self.element_place_descriptor(id)?.is_some() {
                    return self.check_element_expression(id, state, usage);
                }
                if self.typed.map_get(self.unit_expression(id)).is_some() {
                    return self.check_map_query(id, receiver, index, state);
                }
                let flows = self.check_expression(receiver, state, ExpressionUse::Read)?;
                self.chain_expression(flows, index, ExpressionUse::Read)
            }
            Expression::CallableReference { receiver, .. } => {
                if let Some(receiver) = receiver {
                    self.check_expression(receiver, state, ExpressionUse::Read)
                } else {
                    Ok(Flows::next(state))
                }
            }
        }
    }
    // Cold paths that own Flows and State must not reserve that storage on
    // every recursive dispatch, including ordinary calls nested in closures.

    #[inline(never)]
    fn check_interpolated_string(
        &mut self,
        id: ExpressionId,
        parts: Vec<StringPart>,
        state: State,
    ) -> Result<Flows, OwnershipCheckingError> {
        let mut flows = Flows::next(state);
        let mut planned = self
            .typed
            .interpolation_plan(self.unit_expression(id))
            .into_iter()
            .flatten()
            .filter_map(|part| match *part {
                UnitInterpolationPart::Format { operand, target } => Some((
                    operand,
                    match target {
                        UnitDisplayTarget::Requirement(target) => Some(target),
                        UnitDisplayTarget::Builtin(_) => None,
                    },
                )),
                UnitInterpolationPart::Exit(operand) => Some((operand, None)),
                UnitInterpolationPart::Text(_) => None,
            })
            .peekable();
        for part in parts {
            if let StringPart::Interpolation { expression, .. } = part {
                flows = if self.is_element_read(expression)? {
                    self.chain_element_read(flows, id, expression)?
                } else if let Some(call) = self.borrow_result_read(expression)? {
                    self.chain_borrow_result(flows, id, expression, call)?
                } else {
                    self.chain_expression(flows, expression, ExpressionUse::Read)?
                };
                let operand = self.unit_expression(expression);
                let completes = flows.next.is_some();
                if let Some(&(source, requirement)) = planned.peek()
                    && source == operand
                {
                    planned.next();
                    merge_interpolation_evaluations(
                        &mut self.interpolation_evaluations,
                        [UnitInterpolationEvaluation {
                            operand,
                            requirement,
                            completes,
                        }],
                    );
                }
                if !completes {
                    break;
                }
            }
        }
        // 元素借用保持到整个字符串完成，正常出口与提前退出各自结束。
        self.end_held_reads(id, &mut flows);
        Ok(flows)
    }

    #[inline(never)]
    fn check_escaping_elvis(
        &mut self,
        id: ExpressionId,
        left: ExpressionId,
        right: ExpressionId,
        state: State,
    ) -> Result<Flows, OwnershipCheckingError> {
        let diagnostic_count = self.diagnostics.len();
        let mut flows = self.check_expression(left, state, ExpressionUse::Read)?;
        if let Some(next) = flows.next.clone() {
            // A nullable left result can outlive its actual closure holder.
            // Consume only diagnostic provenance; keep the original read and release.
            if self.diagnostics.len() == diagnostic_count
                && let Some(witnesses) = next
                    .escape_witnesses
                    .results
                    .get(&self.unit_expression(left))
                    .cloned()
            {
                self.reject_borrowed_closure_roots(left, &next, witnesses)?;
            }
            let usage = self.elvis_fallback_use(id);
            flows.merge(self.check_escaping_expression(right, next, usage)?);
        }
        Ok(flows)
    }

    #[inline(never)]
    fn check_ast_return(
        &mut self,
        id: ExpressionId,
        value: Option<ExpressionId>,
        state: State,
    ) -> Result<Flows, OwnershipCheckingError> {
        let mut flows = if let Some(value) = value {
            self.check_return_expression(
                value,
                state,
                ExpressionUse::Consume {
                    parameter_span: None,
                },
            )?
        } else {
            Flows::next(state)
        };
        if value.is_none()
            && let Some(state) = &flows.next
        {
            self.named_callable_return(id, state);
            self.observe_callback_return(id, state);
        }
        flows.next = None;
        Ok(flows)
    }

    // Keep the inactive arm temporaries out of each recursive AST dispatch
    // frame (notably while descending through If, Assignment and Lambda).
    #[inline(never)]
    fn check_selected_elvis(
        &mut self,
        left: ExpressionId,
        right: ExpressionId,
        state: State,
        escaping: bool,
        selection: super::super::elvis::ElvisSelection,
    ) -> Result<Flows, OwnershipCheckingError> {
        let errors = self.diagnostics.len();
        let left_use = if matches!(
            selection,
            super::super::elvis::ElvisSelection::BorrowedProjection
        ) {
            selection.rhs_use()
        } else {
            ExpressionUse::Read
        };
        let mut flows = self.check_expression(left, state, left_use)?;
        if let Some(next) = flows.next.take() {
            if selection.may_skip_rhs() {
                let mut selected = next.clone();
                if self.diagnostics.len() == errors
                    && let super::super::elvis::ElvisSelection::Move { expression, .. } = selection
                {
                    let span = self.parsed.ast().expressions().get(expression)?.span();
                    self.use_name(expression, span, selection.rhs_use(), &mut selected)?;
                }
                flows.merge(Flows::next(selected));
            }
            let right = if escaping {
                self.check_escaping_expression(right, next, selection.rhs_use())?
            } else {
                self.check_expression(right, next, selection.rhs_use())?
            };
            flows.merge(right);
        }
        Ok(flows)
    }

    #[inline(never)]
    fn check_member_expression(
        &mut self,
        id: ExpressionId,
        receiver: ExpressionId,
        name_span: crate::source::Span,
        state: State,
        usage: ExpressionUse,
    ) -> Result<Flows, OwnershipCheckingError> {
        if let Some(call) = self.copied_result_member(id)? {
            let mut flows = self.chain_borrow_result(Flows::next(state), id, id, call)?;
            self.end_held_reads(id, &mut flows);
            return Ok(flows);
        }
        if let Some(owner) = self.box_value_owner(id)? {
            let diagnostic_count = self.diagnostics.len();
            let flows = self.check_expression(receiver, state, ExpressionUse::Read)?;
            if flows.next.is_some()
                && self.diagnostics.len() == diagnostic_count
                && let ExpressionUse::Consume { parameter_span } = usage
                && self
                    .typed
                    .expression_type(self.unit_expression(id))
                    .is_some_and(|ty| {
                        self.typed.copyability(ty) == crate::type_checking::Copyability::MoveOnly
                    })
            {
                self.report_box_payload_move(owner, name_span, parameter_span)?;
            }
            return Ok(flows);
        }
        if let ExpressionUse::Consume { parameter_span } = usage
            && self
                .typed
                .expression_type(self.unit_expression(id))
                .is_some_and(|ty| {
                    self.typed.copyability(ty) == crate::type_checking::Copyability::MoveOnly
                })
            && let Some(owner) = self.rc_value_receiver(id)?
        {
            let diagnostic_count = self.diagnostics.len();
            let flows = self.check_expression(receiver, state, ExpressionUse::Read)?;
            if flows.next.is_some() && self.diagnostics.len() == diagnostic_count {
                self.report_rc_payload_move(owner, name_span, parameter_span)?;
            }
            return Ok(flows);
        }
        if matches!(
            usage,
            ExpressionUse::Consume {
                parameter_span: None
            }
        ) && self.active_indexed_copy_use == Some(id)
            && let Some((descriptor, element)) = self.indexed_copy_field(id, receiver, &state)?
        {
            return self.check_indexed_copy_field(id, name_span, descriptor, element, state);
        }
        let mut state = match self.check_element_field(id, name_span, state, usage)? {
            Ok(flows) => return Ok(flows),
            Err(state) => state,
        };
        match self.member_place_route(id, receiver)? {
            MemberPlaceRoute::Named(place) => {
                match usage {
                    ExpressionUse::Read => {
                        self.access_place(&place, AccessKind::Read, name_span, None, &mut state)?;
                    }
                    ExpressionUse::Consume { parameter_span } => {
                        self.consume_place(&place, id, name_span, parameter_span, &mut state)?;
                    }
                    ExpressionUse::Place { parameter_span } => {
                        self.ensure_available(&place, name_span, parameter_span, &state)?;
                    }
                }
                Ok(Flows::next(state))
            }
            MemberPlaceRoute::IndexedFieldNeedsProof(_) => {
                let diagnostic_count = self.diagnostics.len();
                let flows = self.check_expression(
                    receiver,
                    state,
                    ExpressionUse::Place {
                        parameter_span: None,
                    },
                )?;
                if flows.next.is_some()
                    && self.diagnostics.len() == diagnostic_count
                    && self.element_field_place(id)?.is_none()
                {
                    self.reject_unnamed_element_field(name_span)?;
                }
                Ok(flows)
            }
            MemberPlaceRoute::Unrooted => {
                let diagnostic_count = self.diagnostics.len();
                let flows = self.check_expression(receiver, state, ExpressionUse::Read)?;
                if flows.next.is_some()
                    && self.diagnostics.len() == diagnostic_count
                    && let ExpressionUse::Consume { parameter_span } = usage
                {
                    self.reject_unrooted_field_move(id, name_span, parameter_span)?;
                }
                Ok(flows)
            }
        }
    }
}
