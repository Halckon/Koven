//! `RangeView` (`View<T>`), `borrow val` bindings, `Map.requireValue`, and
//! `borrow_return` / `carrier_return` contracts in the refined CFG.
mod pair_return;
mod returns;
mod short_range;

use std::collections::BTreeSet;

use lang_frontend::{
    ast::ExpressionId,
    ownership_checking::{
        BorrowSourceLoan, LoanKind as FrontendLoanKind, UnitDropPoint, UnitDropTarget,
        UnitLoanTarget,
    },
    parser::{CallArgument, Expression},
    source::Span,
    type_checking::{
        BorrowReturnOrigin, CallableResultSource, Copyability, ParameterMode,
        UnitAggregateProjectionReceiver, UnitCallDescriptor, UnitCallReceiverOrigin,
        UnitExpressionId, UnitMapRequireValueDescriptor, UnitTypeId, UnitTypeKind,
    },
};

use super::{Builder, Lowered};
use crate::ssa::{
    borrow_result_support::ordinary_local::Policy,
    lowering_support::{LoweringError, LoweringErrorKind, error},
    model::{EntityType, LoanKind, SsaTypeKind},
    refine::body::{ROp, RTerm, Slot},
};

type BorrowCallOperand = (Slot, Vec<Slot>, Option<ExpressionId>);

#[derive(Clone, Copy)]
enum SourceOperandContext<'a> {
    Ordinary,
    NestedRange(&'a [BorrowSourceLoan<UnitExpressionId>]),
    Reborrow(UnitExpressionId),
    DeclaredEntry(
        crate::ssa::provider::borrow_result::nullable_entry_return::DeclaredOperand,
        Slot,
    ),
    Iteration(&'a lang_frontend::ownership_checking::UnitIterationOwnershipPlan),
    CarrierReturn {
        upstream: BorrowSourceLoan<UnitExpressionId>,
        entry: Slot,
    },
}

impl Builder<'_, '_> {
    pub(super) fn ungrouped_expr(
        &self,
        mut expression: ExpressionId,
    ) -> Result<ExpressionId, LoweringError> {
        while let (Expression::Group { expression: inner }, _) = self.node(expression)? {
            expression = inner;
        }
        Ok(expression)
    }

    pub(super) fn lower_result_place(
        &mut self,
        initializer: ExpressionId,
        span: Span,
    ) -> Result<Option<(Slot, Vec<Slot>)>, LoweringError> {
        let ty = EntityType::Loan {
            kind: LoanKind::Shared,
            target: self.ssa_type(self.expression_type(initializer)?, span)?,
        };
        let mut created = Vec::new();
        let Some(source) = self.clone_field_loan(initializer, &mut created, span)? else {
            return Ok(None);
        };
        let loan = if created.last() == Some(&source) {
            created.pop();
            source
        } else {
            self.value(ROp::SharedReborrow { source }, ty, span)?
        };
        Ok(Some((loan, created)))
    }

    pub(super) fn clone_field_loan(
        &mut self,
        expression: ExpressionId,
        created: &mut Vec<Slot>,
        span: Span,
    ) -> Result<Option<Slot>, LoweringError> {
        let root = self.ungrouped_expr(expression)?;
        let id = self.unit(root);
        let target = self.ssa_type(self.expression_type(root)?, span)?;
        if let Some(projection) = self.inputs.typed.aggregate_projection(id) {
            let UnitAggregateProjectionReceiver::Expression(receiver) = projection.receiver()
            else {
                return Err(error(LoweringErrorKind::UnsupportedNode, span));
            };
            let Some(base) = self.clone_field_loan(receiver.expression(), created, span)? else {
                return Ok(None);
            };
            let owner_ty = match self.inputs.typed.non_null_use(receiver) {
                Some(fact) => self.c(fact.narrowed_type()),
                None => self.expression_type(receiver.expression())?,
            };
            let field = *self
                .types
                .field_indices
                .get(&(owner_ty, projection.field()))
                .ok_or_else(|| error(LoweringErrorKind::MissingFact, span))?;
            let op = if self.is_value_class(owner_ty) {
                ROp::SharedFieldLoan { base, field }
            } else {
                ROp::SharedHeapFieldLoan { base, field }
            };
            let loan = self.value(
                op,
                EntityType::Loan {
                    kind: LoanKind::Shared,
                    target,
                },
                span,
            )?;
            created.push(loan);
            return Ok(Some(loan));
        }
        let (payload, root_span) = self.node(root)?;
        if matches!(payload, Expression::Name) {
            if let Some(view) = self.narrowed_view(root)? {
                return Ok(Some(view));
            }
            if let Ok(symbol) = self.reference(root_span)
                && let Some(&loan) = self.borrowed.get(&symbol)
            {
                return Ok(Some(loan));
            }
        }
        let Some(owner) = self.required(expression)? else {
            return Ok(None);
        };
        let place = self.value(ROp::RootPlace { owner }, EntityType::Place(target), span)?;
        let loan = self.value(
            ROp::BorrowBegin {
                place,
                kind: LoanKind::Shared,
            },
            EntityType::Loan {
                kind: LoanKind::Shared,
                target,
            },
            span,
        )?;
        created.push(loan);
        Ok(Some(loan))
    }

    pub(super) fn lower_result_call(
        &mut self,
        expression: ExpressionId,
        source: BorrowSourceLoan<UnitExpressionId>,
        span: Span,
        local_policy: Option<Policy>,
        forwarded_entry: Option<Slot>,
        early_controls: Option<&BTreeSet<usize>>,
    ) -> Result<Option<(Slot, Vec<Slot>)>, LoweringError> {
        self.lower_result_call_with_operand(
            expression,
            source,
            span,
            local_policy,
            forwarded_entry,
            early_controls,
            &[],
        )
    }

    fn lower_result_call_with_operand(
        &mut self,
        expression: ExpressionId,
        source: BorrowSourceLoan<UnitExpressionId>,
        span: Span,
        local_policy: Option<Policy>,
        forwarded_entry: Option<Slot>,
        early_controls: Option<&BTreeSet<usize>>,
        nested_range: &[BorrowSourceLoan<UnitExpressionId>],
    ) -> Result<Option<(Slot, Vec<Slot>)>, LoweringError> {
        let actual = self.ungrouped_expr(expression)?;
        let id = self.unit(actual);
        self.body.forward_plans.source_call(id, source, span)?;
        self.body.branch_plans.source_call(id, source, span)?;
        self.body.nested_plans.source_call(id, source, span)?;
        self.body.bounded_plans.source_call(id, source, span)?;
        self.body.single_plans.source_call(id, source, span)?;
        self.body.multi_plans.source_call(id, source, span)?;
        if source.call() != id {
            return Err(error(LoweringErrorKind::MissingFact, span));
        }
        if self.inputs.typed.map_require_value(id).is_some() {
            return self.lower_map_require_result(actual, source, span);
        }
        let (Expression::Call { arguments, .. }, call_span) = self.node(actual)? else {
            return Err(error(LoweringErrorKind::UnsupportedNode, span));
        };
        let descriptor = self
            .inputs
            .typed
            .call(id)
            .cloned()
            .ok_or_else(|| error(LoweringErrorKind::MissingFact, span))?;
        let index = match descriptor
            .borrow_return()
            .ok_or_else(|| error(LoweringErrorKind::MissingFact, span))?
            .origin()
        {
            BorrowReturnOrigin::Parameter(index) => index,
            BorrowReturnOrigin::Receiver => 0,
        };
        let site = self
            .inputs
            .source_plan
            .call_site(self.inputs.source_token, id)
            .ok_or_else(|| error(LoweringErrorKind::MissingFact, span))?;
        if self
            .inputs
            .has_range_use(id, crate::ssa::refine::drop_index::RangeRole::CallConsumer)
        {
            return Err(error(LoweringErrorKind::UnsupportedNode, call_span));
        }
        let legacy_gate = self.inputs.borrow_return.is_none()
            && local_policy.is_none()
            && self.inputs.owned.field_replacements().is_empty()
            && self.inputs.typed.ownership_primitives().is_empty();
        if legacy_gate {
            self.inputs
                .check_ordinary_result_binding(call_span, early_controls)?;
        }
        let reborrow_proof = matches!(
            local_policy,
            Some(Policy::NarrowedWhen | Policy::NarrowedNullableString)
        );
        if legacy_gate || reborrow_proof || local_policy == Some(Policy::Scoped) {
            for argument in &arguments {
                self.inputs.check_ordinary_result_argument(argument.span)?;
            }
        }
        let callee = *self
            .inputs
            .function_ids
            .get(site.key())
            .ok_or_else(|| error(LoweringErrorKind::MissingFact, span))?;
        let target = self.ssa_type(self.expression_type(actual)?, span)?;
        let argument_entry = self.current(call_span)?;
        let proof_source = reborrow_proof.then_some(source.argument());
        let context = match (
            forwarded_entry,
            self.inputs
                .drop_index
                .and_then(|index| index.nullable_entry_returns())
                .and_then(|plans| plans.declared_operand(id)),
        ) {
            (Some(entry), Some(operand)) => SourceOperandContext::DeclaredEntry(operand, entry),
            _ => proof_source.map_or(
                SourceOperandContext::Ordinary,
                SourceOperandContext::Reborrow,
            ),
        };
        let context = if nested_range.is_empty() {
            context
        } else {
            SourceOperandContext::NestedRange(nested_range)
        };
        let Some((lowered_args, mut arg_loans, created_loans, view_reads)) = self
            .lower_source_call_arguments(id, &arguments, &descriptor, index, context, call_span)?
        else {
            return Ok(None);
        };
        let source_loan = *lowered_args
            .get(index)
            .ok_or_else(|| error(LoweringErrorKind::MissingFact, span))?;
        let continued = arg_loans
            .remove(&source.argument())
            .ok_or_else(|| error(LoweringErrorKind::MissingFact, span))?;
        if let Some(entry) = forwarded_entry {
            // The borrowed return uses the existing entry loan on every continuing path.
            if entry != source_loan || !continued.is_empty() {
                return Err(error(LoweringErrorKind::InvalidModel, call_span));
            }
        } else if self.inputs.borrow_return.is_some() {
            self.require_straight_line_result_arguments(argument_entry, call_span)?;
        }
        #[cfg(feature = "d10-catalog-experiment")]
        let entry_borrow = super::super::entry_borrow_receipt::Pending::new(
            self.inputs,
            id,
            source,
            callee,
            &lowered_args,
            source_loan,
        );
        let result = self.value(
            ROp::BorrowCall {
                callee,
                arguments: lowered_args,
                source: source_loan,
            },
            EntityType::Loan {
                kind: LoanKind::Shared,
                target,
            },
            call_span,
        )?;
        #[cfg(feature = "d10-catalog-experiment")]
        if let Some(pending) = entry_borrow {
            self.body.entry_borrows.push(pending.with_result(result));
        }
        for (loan, end_span) in created_loans.into_iter().rev() {
            self.pending_call_loans.retain(|&active| active != loan);
            if !continued.contains(&loan) {
                self.push(ROp::BorrowEnd { loan }, Vec::new(), end_span)?;
            }
        }
        for read_expr in view_reads {
            self.drops(UnitDropPoint::AfterExpression(self.unit(read_expr)))?;
        }
        self.drops(UnitDropPoint::CallReturn(id))?;
        Ok(Some((result, continued)))
    }

    /// Only an original producer/consumer transaction can qualify its exact
    /// AST nodes. Other syntax still goes through the ordinary guard.
    pub(super) fn proved_early_consumer_return(
        &self,
        source: BorrowSourceLoan<UnitExpressionId>,
        call: UnitExpressionId,
        argument: UnitExpressionId,
        origin: &UnitLoanTarget,
        span: Span,
    ) -> Result<Option<BTreeSet<usize>>, LoweringError> {
        let retirement = match self
            .inputs
            .owned
            .return_borrow_retirements_at(source.call())
        {
            [] => return Ok(None),
            [retirement] => retirement,
            _ => return Err(error(LoweringErrorKind::MissingFact, span)),
        };
        let [consumer, transported] = retirement.ended_loans();
        let UnitLoanTarget::Place(place) = origin else {
            return Err(error(LoweringErrorKind::MissingFact, span));
        };
        let exit = retirement.exit();
        let control = retirement.control();
        // The sealed transaction already holds the exact Drop from the original
        // planner stream. Do not scan that stream again for every occurrence.
        if (consumer.call(), consumer.argument()) != (call, argument)
            || (transported.call(), transported.argument()) != (source.call(), source.argument())
            || consumer.target() != origin
            || transported.target() != origin
            || [control, exit]
                .iter()
                .any(|id| id.source_unit() != self.inputs.source_unit)
            || retirement.owner_drop().point() != UnitDropPoint::ControlTransfer(exit)
            || retirement.owner_drop().target() != UnitDropTarget::Named(place.root())
        {
            return Err(error(LoweringErrorKind::MissingFact, span));
        }
        let mut controls =
            BTreeSet::from([control.expression().index(), exit.expression().index()]);
        if let Some(tail) = retirement.normal_tail() {
            use lang_frontend::{
                parser::{IntegerLiteralKind, LiteralKind},
                type_checking::BuiltinType,
            };
            if tail.source_unit() != self.inputs.source_unit
                || !controls.insert(tail.expression().index())
            {
                return Err(error(LoweringErrorKind::MissingFact, span));
            }
            let (
                Expression::Return {
                    value: Some(value), ..
                },
                _,
            ) = self.node(tail.expression())?
            else {
                return Err(error(LoweringErrorKind::MissingFact, span));
            };
            if !matches!(
                self.node(value)?.0,
                Expression::Literal(LiteralKind::Integer(IntegerLiteralKind::Unsuffixed))
            ) || self.inputs.typed.types().get(self.expression_type(value)?)
                != Some(&UnitTypeKind::Builtin(BuiltinType::Int))
            {
                return Err(error(LoweringErrorKind::MissingFact, span));
            }
        }
        Ok(Some(controls))
    }

    fn lower_map_require_result(
        &mut self,
        expression: ExpressionId,
        source: BorrowSourceLoan<UnitExpressionId>,
        span: Span,
    ) -> Result<Option<(Slot, Vec<Slot>)>, LoweringError> {
        let id = self.unit(expression);
        let descriptor = *self
            .inputs
            .typed
            .map_require_value(id)
            .ok_or_else(|| error(LoweringErrorKind::MissingFact, span))?;
        if source.call() != id || source.argument() != descriptor.receiver() {
            return Err(error(LoweringErrorKind::MissingFact, span));
        }
        let receiver = descriptor.receiver().expression();
        let receiver_span = self.span(receiver);
        let Some((source_loan, created, receiver_read)) =
            self.borrow_call_operand_loan(receiver, None, receiver_span)?
        else {
            return Ok(None);
        };
        for &loan in &created {
            self.pending_call_loans.push(loan);
        }
        let key = descriptor.key().expression();
        let key_span = self.span(key);
        let Some((key_loan, key_created, key_read)) =
            self.borrow_call_operand_loan(key, None, key_span)?
        else {
            return Ok(None);
        };
        let target = self.ssa_type(self.expression_type(expression)?, span)?;
        let result = self.value(
            ROp::MapRequireValue {
                source: source_loan,
                key: key_loan,
            },
            EntityType::Loan {
                kind: LoanKind::Shared,
                target,
            },
            span,
        )?;
        for &loan in &created {
            self.pending_call_loans.retain(|&active| active != loan);
        }
        for loan in key_created.into_iter().rev() {
            self.push(ROp::BorrowEnd { loan }, Vec::new(), span)?;
        }
        for arg in [receiver_read, key_read].into_iter().flatten() {
            self.drops(UnitDropPoint::AfterExpression(self.unit(arg)))?;
        }
        self.drops(UnitDropPoint::CallReturn(id))?;
        Ok(Some((result, created)))
    }

    pub(super) fn lower_abandoned_map_require_value(
        &mut self,
        descriptor: UnitMapRequireValueDescriptor,
        span: Span,
    ) -> Result<Lowered, LoweringError> {
        let receiver = descriptor.receiver().expression();
        let operand = if self
            .inputs
            .typed
            .expression_falls_through(descriptor.receiver())
            == Some(false)
        {
            receiver
        } else {
            let key = descriptor.key();
            if self.inputs.typed.expression_falls_through(key) != Some(false) {
                return Err(error(LoweringErrorKind::InvalidModel, span));
            }
            let receiver_span = self.span(receiver);
            let Some((_, created, _)) =
                self.borrow_call_operand_loan(receiver, None, receiver_span)?
            else {
                return Err(error(LoweringErrorKind::InvalidModel, receiver_span));
            };
            self.pending_call_loans.extend(created);
            key.expression()
        };
        match self.expression(operand)? {
            Lowered::Diverged => Ok(Lowered::Diverged),
            _ => Err(error(LoweringErrorKind::InvalidModel, span)),
        }
    }

    fn borrow_call_operand_loan(
        &mut self,
        expression: ExpressionId,
        copy_to: Option<UnitTypeId>,
        span: Span,
    ) -> Result<Option<BorrowCallOperand>, LoweringError> {
        let root = self.ungrouped_expr(expression)?;
        let id = self.unit(root);
        if copy_to.is_none() && self.inputs.typed.aggregate_projection(id).is_some() {
            let mut created = Vec::new();
            let Some(loan) = self.clone_field_loan(root, &mut created, span)? else {
                return Ok(None);
            };
            return Ok(Some((loan, created, Some(expression))));
        }
        let (payload, root_span) = self.node(root)?;
        let target = self.ssa_type(copy_to.unwrap_or(self.expression_type(expression)?), span)?;
        if copy_to.is_none() && matches!(payload, Expression::Name | Expression::This) {
            if let Some(view) = self.narrowed_view(root)? {
                return Ok(Some((view, Vec::new(), Some(expression))));
            }
            if let Ok(symbol) = self.reference(root_span) {
                if let Some(&view) = self.range_views.get(&symbol) {
                    let place = self.value(
                        ROp::RootPlace { owner: view },
                        EntityType::Place(target),
                        span,
                    )?;
                    let loan = self.value(
                        ROp::BorrowBegin {
                            place,
                            kind: LoanKind::Shared,
                        },
                        EntityType::Loan {
                            kind: LoanKind::Shared,
                            target,
                        },
                        span,
                    )?;
                    return Ok(Some((loan, vec![loan], Some(expression))));
                }
                if let Some(&source_loan) = self.borrowed.get(&symbol)
                    && self.inputs.typed.non_null_use(id).is_none()
                    && self
                        .inputs
                        .constant_owned
                        .is_none_or(|owned| owned.materialization_at(id).is_none())
                {
                    return self
                        .shared_result_call_operand(source_loan, expression, span)
                        .map(Some);
                }
            }
        }
        let Some(owner) = self.required(expression)? else {
            return Ok(None);
        };
        let owner = if let Some(parameter) = copy_to {
            self.adapt_borrowed(owner, expression, parameter)?
        } else {
            owner
        };
        let place = self.value(ROp::RootPlace { owner }, EntityType::Place(target), span)?;
        let loan = self.value(
            ROp::BorrowBegin {
                place,
                kind: LoanKind::Shared,
            },
            EntityType::Loan {
                kind: LoanKind::Shared,
                target,
            },
            span,
        )?;
        Ok(Some((loan, vec![loan], None)))
    }

    #[allow(clippy::type_complexity)]
    fn lower_source_call_arguments(
        &mut self,
        call: UnitExpressionId,
        arguments: &[CallArgument],
        descriptor: &UnitCallDescriptor,
        source_index: usize,
        context: SourceOperandContext<'_>,
        span: Span,
    ) -> Result<
        Option<(
            Vec<Slot>,
            std::collections::BTreeMap<UnitExpressionId, Vec<Slot>>,
            Vec<(Slot, Span)>,
            Vec<ExpressionId>,
        )>,
        LoweringError,
    > {
        let is_extension = match descriptor.target() {
            lang_frontend::type_checking::UnitCallTarget::Declaration(id) => self
                .inputs
                .typed
                .signatures()
                .declaration(id)
                .and_then(|sig| sig.callable())
                .is_some_and(|c| c.range_extension().is_some() || c.text_extension().is_some()),
            _ => false,
        };
        let ext_offset = usize::from(is_extension);
        let mut call_args = Vec::with_capacity(arguments.len() + ext_offset);
        if is_extension
            && let Some(rec) = descriptor.receiver()
            && let UnitCallReceiverOrigin::Expression(expr) = rec.origin()
            && expr.source_unit() == self.inputs.source_unit
        {
            call_args.push((
                0,
                expr.expression(),
                self.span(expr.expression()),
                rec.mode(),
                rec.ty(),
            ));
        }
        let mut sorted_args: Vec<_> = descriptor.arguments().iter().collect();
        sorted_args.sort_by_key(|a| a.argument_index());
        for arg in sorted_args {
            let call_arg = arguments
                .get(arg.argument_index())
                .ok_or_else(|| error(LoweringErrorKind::MissingFact, span))?;
            call_args.push((
                arg.parameter_index() + ext_offset,
                call_arg.value,
                call_arg.span,
                arg.mode(),
                arg.parameter_type(),
            ));
        }
        let mut lowered_slots: Vec<Option<Slot>> = vec![None; call_args.len()];
        let mut arg_loans = std::collections::BTreeMap::new();
        let mut created_loans = Vec::new();
        let mut view_reads = Vec::new();
        let mut delivered = Vec::new();
        for (param_slot, value_expr, call_arg_span, mode, param_ty) in call_args {
            let arg_id = self.unit(value_expr);
            if let SourceOperandContext::DeclaredEntry(operand, entry) = context {
                if mode != ParameterMode::Borrow
                    || param_slot != source_index
                    || arg_id != operand.argument
                    || self.c(param_ty) != self.c(operand.target)
                    || self.borrowed.get(&operand.root) != Some(&entry)
                    || self.body.slots.get(entry.0)
                        != Some(&EntityType::Loan {
                            kind: LoanKind::Shared,
                            target: self.ssa_type(self.c(param_ty), call_arg_span)?,
                        })
                {
                    return Err(error(LoweringErrorKind::InvalidModel, call_arg_span));
                }
                lowered_slots[param_slot] = Some(entry);
                arg_loans.insert(arg_id, Vec::new());
                continue;
            }
            if mode == ParameterMode::Borrow {
                if source_index == 0
                    && param_slot == 1
                    && arguments.len() == 2
                    && arguments
                        .iter()
                        .all(|arg| arg.named_prefix.is_none() && arg.mode_marker.is_none())
                    && matches!(
                        descriptor.target(),
                        lang_frontend::type_checking::UnitCallTarget::Declaration(_)
                    )
                    && descriptor.receiver().is_none()
                    && descriptor.instance().type_arguments().is_empty()
                    && descriptor.borrow_return().is_some_and(|contract| {
                        contract.origin() == BorrowReturnOrigin::Parameter(0)
                    })
                    && self
                        .inputs
                        .typed
                        .types()
                        .get(self.c(descriptor.return_type()))
                        == Some(&UnitTypeKind::Builtin(
                            lang_frontend::type_checking::BuiltinType::Int,
                        ))
                    && let Some((operand, created, read)) = self
                        .borrowed_result_callable_auxiliary(
                            call,
                            value_expr,
                            param_ty,
                            call_arg_span,
                        )?
                {
                    created_loans.extend(created.iter().map(|&loan| (loan, call_arg_span)));
                    self.pending_call_loans.extend(created.iter().copied());
                    arg_loans.insert(arg_id, created);
                    view_reads.extend(read);
                    lowered_slots[param_slot] = Some(operand);
                    continue;
                }
                if param_slot != source_index
                    && let Some((view, local)) = self.nullable_string_place_argument(
                        call.expression(),
                        value_expr,
                        param_ty,
                    )?
                {
                    let loans: Vec<_> = local.into_iter().chain([view]).collect();
                    created_loans.extend(loans.iter().map(|&loan| (loan, call_arg_span)));
                    self.pending_call_loans.extend(loans.iter().copied());
                    arg_loans.insert(arg_id, loans);
                    view_reads.push(value_expr);
                    lowered_slots[param_slot] = Some(view);
                    continue;
                }
                let borrowed = if param_slot == source_index
                    && let SourceOperandContext::CarrierReturn { upstream, entry } = context
                {
                    if upstream.call() != arg_id {
                        return Err(error(LoweringErrorKind::MissingFact, call_arg_span));
                    }
                    let forwarded = self.lower_result_call(
                        value_expr,
                        upstream,
                        call_arg_span,
                        Some(Policy::Scoped),
                        Some(entry),
                        None,
                    )?;
                    if forwarded
                        .as_ref()
                        .is_some_and(|(_, parents)| !parents.is_empty())
                    {
                        return Err(error(LoweringErrorKind::InvalidModel, call_arg_span));
                    }
                    forwarded
                } else if param_slot == source_index
                    && let SourceOperandContext::NestedRange(chain) = context
                {
                    let Some((source, rest)) = chain.split_first() else {
                        return Err(error(LoweringErrorKind::MissingFact, call_arg_span));
                    };
                    if source.call() != arg_id {
                        return Err(error(LoweringErrorKind::MissingFact, call_arg_span));
                    }
                    // Do not open the synchronous consumer plan for this operand:
                    // the actual returned Loan and its parents belong to the Range.
                    self.lower_result_call_with_operand(
                        value_expr,
                        *source,
                        call_arg_span,
                        Some(Policy::Scoped),
                        None,
                        None,
                        rest,
                    )?
                } else if param_slot == source_index
                    && matches!(descriptor.result_source(), CallableResultSource::Carrier(_))
                    && let Some(source) = self.inputs.inline_range_source(
                        call,
                        arg_id,
                        match context {
                            SourceOperandContext::Iteration(plan) => Some(plan),
                            _ => None,
                        },
                    )
                {
                    // The exact provider and both real exits have already been
                    // validated by inline_range_source. Keep the scoped
                    // operand check without the generic function-wide loop ban.
                    let policy = matches!(context, SourceOperandContext::Iteration(_))
                        .then_some(Policy::Scoped);
                    let controls = self.inputs.paired_range_source_controls(call, source);
                    let controls = controls
                        .or_else(|| self.inputs.scoped_continuing_source_controls(call, source))
                        .or_else(|| self.inputs.range_first_controls(call, source));

                    self.lower_result_call(
                        value_expr,
                        source,
                        call_arg_span,
                        policy,
                        None,
                        controls.as_ref(),
                    )?
                } else {
                    self.lower_nested_borrow_argument(call, value_expr, param_ty, call_arg_span)?
                };
                if let Some((loan, created)) = borrowed {
                    for &c in &created {
                        created_loans.push((c, call_arg_span));
                        self.pending_call_loans.push(c);
                    }
                    created_loans.push((loan, call_arg_span));
                    self.pending_call_loans.push(loan);
                    let mut all = created;
                    all.push(loan);
                    arg_loans.insert(arg_id, all);
                    lowered_slots[param_slot] = Some(loan);
                    continue;
                }
                if let Some((loan, created, read_expr)) =
                    self.lower_short_range_argument(value_expr, self.c(param_ty), call_arg_span)?
                {
                    for &c in &created {
                        created_loans.push((c, call_arg_span));
                        self.pending_call_loans.push(c);
                    }
                    arg_loans.insert(arg_id, created);
                    view_reads.extend(read_expr);
                    lowered_slots[param_slot] = Some(loan);
                    continue;
                }
                let operand = if param_slot != source_index
                    && let Some((loan, created)) = self.lower_temporary_field_argument(
                        call,
                        value_expr,
                        param_ty,
                        call_arg_span,
                    )? {
                    Some((loan, created, None))
                } else {
                    let parameter = self.c(param_ty);
                    let adapt_temporary_to = if param_slot != source_index
                        && let Some(UnitTypeKind::Nullable(payload)) =
                            self.inputs.typed.types().get(parameter)
                        && self.expression_type(value_expr)? == *payload
                        && (self.copyability_of(*payload) == Copyability::Copyable
                            || self.inputs.string_borrow_adaptation(arg_id, parameter))
                        && self.inputs.owned.loans().iter().any(|loan| {
                            loan.call() == call
                                && loan.argument() == arg_id
                                && loan.kind() == FrontendLoanKind::Shared
                                && matches!(loan.target(), UnitLoanTarget::Temporary(owner)
                                    if owner.source_unit() == arg_id.source_unit())
                        }) {
                        // A narrowed read of an existing nullable Place does not authorize a copy.
                        Some(parameter)
                    } else {
                        None
                    };
                    self.body
                        .binding_plans
                        .source_operand(call, arg_id, call_arg_span)?;
                    self.body
                        .aux_binding_plans
                        .source_operand(call, arg_id, call_arg_span)?;
                    self.body
                        .distinct_aux_plans
                        .source_operand(call, arg_id, call_arg_span)?;
                    self.body
                        .later_aux_plans
                        .source_operand(call, arg_id, call_arg_span)?;
                    self.body.auxiliary_sequence_plans.source_operand(
                        call,
                        arg_id,
                        call_arg_span,
                    )?;
                    self.body
                        .interleaved_aux_plans
                        .source_operand(call, arg_id, call_arg_span)?;
                    self.body
                        .multi_binding_plans
                        .source_operand(call, arg_id, call_arg_span)?;
                    self.body
                        .child_plans
                        .source_operand(call, arg_id, call_arg_span)?;
                    self.borrow_call_operand_loan(value_expr, adapt_temporary_to, call_arg_span)?
                };
                let Some((mut loan, mut created, read_expr)) = operand else {
                    return Ok(None);
                };
                if matches!(context, SourceOperandContext::Reborrow(source) if source == arg_id)
                    && param_slot == source_index
                {
                    // The prefix owns this call loan, while the arm owns its proof.
                    loan = self.value(
                        ROp::SharedReborrow { source: loan },
                        EntityType::Loan {
                            kind: LoanKind::Shared,
                            target: self.ssa_type(self.c(param_ty), call_arg_span)?,
                        },
                        call_arg_span,
                    )?;
                    created.push(loan);
                }
                for &c in &created {
                    created_loans.push((c, call_arg_span));
                    self.pending_call_loans.push(c);
                }
                arg_loans.insert(arg_id, created);
                view_reads.extend(read_expr);
                lowered_slots[param_slot] = Some(loan);
                continue;
            }
            let Some(value) = self.required(value_expr)? else {
                return Ok(None);
            };
            let mut value = self.adapt(value, value_expr, self.c(param_ty))?;
            value = self.snapshot_binding_if_name(value_expr, value)?;
            self.repoint_temporary(value_expr, value);
            delivered.push(value_expr);
            lowered_slots[param_slot] = Some(value);
        }
        let lowered = lowered_slots
            .into_iter()
            .collect::<Option<Vec<_>>>()
            .ok_or_else(|| error(LoweringErrorKind::MissingFact, span))?;
        for expr in delivered {
            self.deliver(expr);
        }
        Ok(Some((lowered, arg_loans, created_loans, view_reads)))
    }

    pub(super) fn lower_range_call(
        &mut self,
        expression: ExpressionId,
        span: Span,
    ) -> Result<Option<(Slot, Slot, Vec<Slot>)>, LoweringError> {
        self.lower_range_call_at(expression, None, span)
    }

    pub(super) fn lower_range_call_at(
        &mut self,
        expression: ExpressionId,
        iteration: Option<&lang_frontend::ownership_checking::UnitIterationOwnershipPlan>,
        span: Span,
    ) -> Result<Option<(Slot, Slot, Vec<Slot>)>, LoweringError> {
        self.lower_range_call_in_context(
            expression,
            iteration.map_or(
                SourceOperandContext::Ordinary,
                SourceOperandContext::Iteration,
            ),
            span,
        )
    }

    pub(super) fn lower_nested_range_binding(
        &mut self,
        expression: ExpressionId,
        sources: [BorrowSourceLoan<UnitExpressionId>; 3],
        span: Span,
    ) -> Result<Option<(Slot, Slot, Vec<Slot>)>, LoweringError> {
        let result = self.lower_range_call_in_context(
            expression,
            SourceOperandContext::NestedRange(&sources[1..]),
            span,
        )?;
        if result.as_ref().is_some_and(|(_, _, continued)| {
            let [entry, first, second] = continued.as_slice() else {
                return true;
            };
            entry == first || entry == second || first == second
        }) {
            return Err(error(LoweringErrorKind::InvalidModel, span));
        }
        Ok(result)
    }

    fn lower_range_call_in_context(
        &mut self,
        expression: ExpressionId,
        context: SourceOperandContext<'_>,
        span: Span,
    ) -> Result<Option<(Slot, Slot, Vec<Slot>)>, LoweringError> {
        let actual = self.ungrouped_expr(expression)?;
        let (Expression::Call { arguments, .. }, call_span) = self.node(actual)? else {
            return Err(error(LoweringErrorKind::UnsupportedNode, span));
        };
        let call = self.unit(actual);
        let descriptor = self
            .inputs
            .typed
            .call(call)
            .cloned()
            .ok_or_else(|| error(LoweringErrorKind::MissingFact, span))?;
        let CallableResultSource::Carrier(contract) = descriptor.result_source() else {
            return Err(error(LoweringErrorKind::UnsupportedNode, span));
        };
        let index = match contract.origin() {
            BorrowReturnOrigin::Parameter(index) => index,
            BorrowReturnOrigin::Receiver => 0,
        };
        let view_ty = self.ssa_type(self.expression_type(actual)?, span)?;
        let Some(&SsaTypeKind::RangeView { source: source_ty }) =
            self.types.ssa_types.get(view_ty.index())
        else {
            return Err(error(LoweringErrorKind::MissingFact, span));
        };
        let Some((lowered_args, mut arg_loans, created_loans, view_reads)) = self
            .lower_source_call_arguments(
                call,
                &arguments,
                &descriptor,
                index,
                context,
                call_span,
            )?
        else {
            return Ok(None);
        };
        let source = *lowered_args
            .get(index)
            .ok_or_else(|| error(LoweringErrorKind::MissingFact, span))?;
        let op = if descriptor.range_construction().is_some() {
            let begin = self.range_index_operand(lowered_args[1], span)?;
            let end = self.range_index_operand(lowered_args[2], span)?;
            ROp::RangeConstruct {
                view: view_ty,
                source,
                begin,
                end,
            }
        } else {
            let site = self
                .inputs
                .source_plan
                .call_site(self.inputs.source_token, call)
                .ok_or_else(|| error(LoweringErrorKind::MissingFact, span))?;
            let callee = *self
                .inputs
                .function_ids
                .get(site.key())
                .ok_or_else(|| error(LoweringErrorKind::MissingFact, span))?;
            ROp::RangeCall {
                callee,
                arguments: lowered_args,
                source,
            }
        };
        let view = self.body.slot(EntityType::Value(view_ty));
        let protecting = self.body.slot(EntityType::Loan {
            kind: LoanKind::Shared,
            target: source_ty,
        });
        self.push(op, vec![view, protecting], call_span)?;
        let source_arg = match contract.origin() {
            BorrowReturnOrigin::Parameter(i) => descriptor
                .arguments()
                .iter()
                .find(|a| a.parameter_index() == i)
                .and_then(|a| arguments.get(a.argument_index()))
                .map(|a| self.unit(a.value)),
            BorrowReturnOrigin::Receiver => descriptor.receiver().and_then(|r| match r.origin() {
                UnitCallReceiverOrigin::Expression(e) => Some(e),
                UnitCallReceiverOrigin::ImplicitThis(_) => None,
            }),
        };
        let kept = if self.body.slots[source.0].semantic_type() == source_ty {
            source_arg
                .and_then(|a| arg_loans.remove(&a))
                .unwrap_or_default()
        } else {
            Vec::new()
        };
        let mut continued = Vec::new();
        for (created, end_span) in created_loans.into_iter().rev() {
            self.pending_call_loans.retain(|&active| active != created);
            if kept.contains(&created) {
                continued.push(created);
            } else {
                self.end_short_call_loan(created, end_span)?;
            }
        }
        continued.reverse();
        if let SourceOperandContext::CarrierReturn { entry, .. } = context
            && (source == entry || continued.as_slice() != [source])
        {
            return Err(error(LoweringErrorKind::InvalidModel, span));
        }
        for read_expr in view_reads {
            self.drops(UnitDropPoint::AfterExpression(self.unit(read_expr)))?;
        }
        self.drops(UnitDropPoint::CallReturn(call))?;
        Ok(Some((view, protecting, continued)))
    }
}
