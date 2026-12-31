//! Direct-call When uses retain the analysis owner's loan or whole-root delivery.
use super::Builder;
use crate::ssa::{
    lowering_support::{LoweringError, LoweringErrorKind, error},
    model::EntityType,
    refine::{
        body::{ROp, Slot},
        nullable_when,
    },
};
use lang_frontend::{
    ast::ExpressionId,
    ownership_checking::{
        LoanKind, UnitCallArgumentOwnershipKind, UnitDropPoint, UnitLoanTarget,
        UnitNullableWhenUseKind, UnitValueDeliveryKind,
    },
    parser::Expression,
    source::Span,
    type_checking::{
        CallableResultSource, Copyability, ExpressionCategory, ParameterMode, UnitCallTarget,
        UnitCallableTarget, UnitExpressionId, UnitTypeId,
    },
};

pub(super) enum WhenArgument {
    Shared(Slot),
    SharedReborrow(Slot),
    Taken(Slot),
}

impl Builder<'_, '_> {
    /// Lend the original String storage as a non-null String? without creating an owner.
    pub(in crate::ssa::refine::build) fn nullable_string_place_argument(
        &mut self,
        call: ExpressionId,
        argument: ExpressionId,
        parameter: UnitTypeId,
    ) -> Result<Option<(Slot, Option<Slot>)>, LoweringError> {
        if !self
            .inputs
            .string_borrow_adaptation(self.unit(argument), self.c(parameter))
        {
            return Ok(None);
        }
        self.nullable_place_argument(call, argument, parameter)
    }

    /// Lend non-null storage using the nullable parameter ABI.
    pub(in crate::ssa::refine::build) fn nullable_place_argument(
        &mut self,
        call: ExpressionId,
        argument: ExpressionId,
        parameter: UnitTypeId,
    ) -> Result<Option<(Slot, Option<Slot>)>, LoweringError> {
        let parameter = self.c(parameter);
        if !self
            .inputs
            .nullable_borrow_adaptation(self.unit(call), self.unit(argument), parameter)
        {
            return Ok(None);
        }
        let root = self.ungrouped_expr(argument)?;
        let (payload, root_span) = self.node(root)?;
        if !matches!(payload, Expression::Name) {
            return Ok(None);
        }
        let symbol = self.reference(root_span)?;
        if !self.inputs.nullable_place_borrow(
            self.unit(call),
            self.unit(argument),
            symbol,
            parameter,
        ) {
            return Ok(None);
        }
        let span = self.span(argument);
        let target = self.ssa_type(parameter, span)?;
        let (source, local) = if let Some(proof) = self.narrowed_view(argument)? {
            (proof, None)
        } else if let Some(&loan) = self.borrowed.get(&symbol) {
            match self.body.slots[loan.0] {
                // `inout` 形参先降为同类型的共享借用，再改成可空视图。
                EntityType::Loan {
                    kind: crate::ssa::model::LoanKind::Exclusive,
                    target,
                } => {
                    let shared = self.value(
                        ROp::SharedReborrow { source: loan },
                        EntityType::Loan {
                            kind: crate::ssa::model::LoanKind::Shared,
                            target,
                        },
                        span,
                    )?;
                    (shared, Some(shared))
                }
                _ => (loan, None),
            }
        } else {
            let owner = self.owner_name(root, root_span)?;
            let loan = self
                .lend(owner, crate::ssa::model::LoanKind::Shared, span)?
                .loan;
            (loan, Some(loan))
        };
        let view = self.value(
            ROp::SharedReborrow { source },
            EntityType::Loan {
                kind: crate::ssa::model::LoanKind::Shared,
                target,
            },
            span,
        )?;
        Ok(Some((view, local)))
    }

    /// 字段或元素按 `lent` 借出后，改成形参的同布局可空视图；新视图一并登记归还。
    pub(in crate::ssa::refine::build) fn widen_lent_view(
        &mut self,
        loan: Slot,
        lent: UnitTypeId,
        parameter: UnitTypeId,
        created: &mut Vec<Slot>,
        span: Span,
    ) -> Result<Slot, LoweringError> {
        let parameter = self.c(parameter);
        if lent == parameter {
            return Ok(loan);
        }
        let target = self.ssa_type(parameter, span)?;
        let view = self.value(
            ROp::SharedReborrow { source: loan },
            EntityType::Loan {
                kind: crate::ssa::model::LoanKind::Shared,
                target,
            },
            span,
        )?;
        created.push(view);
        Ok(view)
    }

    pub(super) fn narrowed_owner_argument(
        &mut self,
        call: UnitExpressionId,
        argument: ExpressionId,
        parameter: UnitTypeId,
        span: Span,
    ) -> Result<Option<Slot>, LoweringError> {
        let parameter = self.c(parameter);
        let Some(symbol) =
            self.inputs
                .narrowed_owner_delivery(call, self.unit(argument), parameter)
        else {
            return Ok(None);
        };
        self.taking_from_slot(symbol, span, |this| {
            this.take_narrowed_argument(argument, symbol, parameter, span)
        })
    }

    fn take_narrowed_argument(
        &mut self,
        argument: ExpressionId,
        symbol: lang_frontend::name_resolution::UnitSymbolId,
        parameter: UnitTypeId,
        span: Span,
    ) -> Result<Option<Slot>, LoweringError> {
        self.sync_dead();
        let owner = self
            .bindings
            .get(&symbol)
            .copied()
            .filter(|_| !self.dead.contains(&symbol))
            .ok_or_else(|| error(LoweringErrorKind::MissingFact, span))?;
        let proof = self
            .narrowed_view(argument)?
            .ok_or_else(|| error(LoweringErrorKind::MissingFact, span))?;
        let inner = self.ssa_type(parameter, span)?;
        let value = self.take_nullable_argument(argument, symbol, owner, proof, inner, span)?;
        let mut operand = argument;
        let mut operands = vec![operand];
        while let (Expression::Group { expression }, _) = self.node(operand)? {
            operand = expression;
            operands.push(operand);
        }
        for operand in operands.into_iter().rev() {
            self.drops(UnitDropPoint::AfterExpression(self.unit(operand)))?;
        }
        Ok(Some(value))
    }

    pub(super) fn nullable_when_argument(
        &mut self,
        call_expression: ExpressionId,
        argument: ExpressionId,
        mode: ParameterMode,
        parameter: UnitTypeId,
        span: Span,
    ) -> Result<Option<WhenArgument>, LoweringError> {
        let inputs = self.inputs;
        let call = self.unit(call_expression);
        let argument_id = self.unit(argument);
        let Some(witness) = inputs.scoped_when_use(argument_id) else {
            return Ok(None);
        };
        // The ordinary call path uses the Copyable value already narrowed on this edge.
        if self.copyability_of(self.c(witness.inner_type())) == Copyability::Copyable {
            return Ok(None);
        }
        let missing = || error(LoweringErrorKind::MissingFact, span);
        let fact = inputs
            .owned
            .nullable_when_use(argument_id)
            .ok_or_else(missing)?;
        let source = nullable_when::source(inputs, witness.control())?;
        let descriptor = source.plan.descriptor();
        let call_descriptor = inputs.typed.call(call).ok_or_else(missing)?;
        let UnitCallTarget::Declaration(target) = call_descriptor.target() else {
            return Err(error(LoweringErrorKind::UnsupportedNode, span));
        };
        let route = inputs
            .source_plan
            .call_site(inputs.source_token, call)
            .ok_or_else(missing)?;
        if call_descriptor.receiver().is_some()
            || (call_descriptor.result_source() != CallableResultSource::Owned
                && !inputs.abandoned_borrow_result_call(call))
            || call_descriptor.aborts()
            || call_descriptor.prints_line()
            || !route.delegation().is_empty()
            || !route.key().callable_arguments().is_empty()
            || route.key().target() != UnitCallableTarget::Declaration(target)
        {
            return Err(error(LoweringErrorKind::UnsupportedNode, span));
        }
        let (Expression::Call { arguments, .. }, call_span) = self.node(call_expression)? else {
            return Err(missing());
        };
        let indices = arguments
            .iter()
            .enumerate()
            .filter(|(_, actual)| actual.value == argument)
            .map(|(index, _)| index)
            .collect::<Vec<_>>();
        let [index] = indices.as_slice() else {
            return Err(missing());
        };
        let mappings = call_descriptor
            .arguments()
            .iter()
            .filter(|mapping| mapping.argument_index() == *index)
            .collect::<Vec<_>>();
        let [mapping] = mappings.as_slice() else {
            return Err(missing());
        };
        let contracts = inputs
            .owned
            .call_argument_contracts_for(call)
            .filter(|contract| contract.argument() == argument_id)
            .collect::<Vec<_>>();
        let [contract] = contracts.as_slice() else {
            return Err(missing());
        };
        let expected = match mode {
            ParameterMode::Borrow => UnitCallArgumentOwnershipKind::SharedLoan,
            ParameterMode::Value => UnitCallArgumentOwnershipKind::Value,
            ParameterMode::Inout => return Err(error(LoweringErrorKind::UnsupportedNode, span)),
        };
        let node_span = self.span(argument);
        let parameter = self.c(parameter);
        let widened = nullable_when::widens_borrow_argument(inputs, call, witness, mode, parameter);
        if fact.call() != call
            || fact.argument() != argument_id
            || fact.witness() != witness
            || witness.expression() != argument_id
            || !nullable_when::matches_non_null_arm(descriptor, witness)
            || source
                .plan
                .uses()
                .iter()
                .filter(|candidate| *candidate == fact)
                .count()
                != 1
            || mapping.mode() != mode
            || mapping.crosses_thread()
            || contract.crosses_thread()
            || mapping.parameter_index() != contract.parameter_index()
            || mapping.parameter_type() != contract.parameter_type()
            || mapping.category() != contract.category()
            || contract.category() != ExpressionCategory::Place
            || contract.kind() != expected
            || contract.call_span() != call_span
            || contract.argument_span() != node_span
            || (parameter != self.c(witness.inner_type()) && !widened)
        {
            return Err(missing());
        }
        let mut operands = Vec::new();
        let mut current = argument;
        loop {
            let id = self.unit(current);
            let actual = inputs.scoped_when_use(id).ok_or_else(missing)?;
            if actual.expression() != id
                || actual.reference() != witness.reference()
                || actual.control() != witness.control()
                || actual.subject() != witness.subject()
                || actual.entry_index() != witness.entry_index()
                || actual.body() != witness.body()
                || actual.symbol() != witness.symbol()
                || actual.source_generation() != witness.source_generation()
                || actual.nullable_type() != witness.nullable_type()
                || actual.inner_type() != witness.inner_type()
            {
                return Err(missing());
            }
            operands.push(id);
            match self.node(current)?.0 {
                Expression::Group { expression } => current = expression,
                Expression::Name
                    if id == witness.reference()
                        && self.reference(self.span(current))? == witness.symbol() =>
                {
                    break;
                }
                _ => return Err(missing()),
            }
        }
        let owner = if source.loan_kind.is_some() {
            if mode != ParameterMode::Borrow {
                return Err(error(LoweringErrorKind::UnsupportedNode, span));
            }
            self.borrowed.get(&witness.symbol())
        } else {
            self.bindings.get(&witness.symbol())
        }
        .copied()
        .ok_or_else(missing)?;
        let view = self
            .active_views
            .iter()
            .rev()
            .find(|view| {
                view.symbol == witness.symbol()
                    && view.when_scope == Some((witness.control(), owner))
            })
            .copied()
            .ok_or_else(missing)?;
        let inner = self.ssa_type(self.c(witness.inner_type()), span)?;
        if mode == ParameterMode::Borrow {
            let loan = fact.loan().ok_or_else(missing)?;
            let loans = inputs
                .owned
                .loans()
                .iter()
                .filter(|loan| loan.call() == call && loan.argument() == argument_id)
                .collect::<Vec<_>>();
            if fact.kind() != UnitNullableWhenUseKind::Observe
                || fact.delivery().is_some()
                || fact.moved_span().is_some()
                || loans.as_slice() != [loan]
                || loan.kind() != LoanKind::Shared
                || loan.begin_span() != contract.loan_begin_span()
                || loan.end_span() != call_span
                || loan.parameter_span() != contract.parameter_span()
                || !source.lexical_origin.map_or_else(
                    || matches!(loan.target(), UnitLoanTarget::Place(place) if place.is_root() && place.root() == witness.symbol()),
                    |origin| loan.target() == origin,
                )
                || inputs
                    .owned
                    .value_deliveries()
                    .iter()
                    .any(|value| value.call() == call && value.argument() == argument_id)
            {
                return Err(missing());
            }
            if widened {
                let target = self.ssa_type(parameter, span)?;
                let reborrow = self.value(
                    ROp::SharedReborrow { source: view.slot },
                    EntityType::Loan {
                        kind: crate::ssa::model::LoanKind::Shared,
                        target,
                    },
                    span,
                )?;
                return Ok(Some(WhenArgument::SharedReborrow(reborrow)));
            }
            return Ok(Some(WhenArgument::Shared(view.slot)));
        }
        let delivery = fact.delivery().ok_or_else(missing)?;
        let deliveries = inputs
            .owned
            .value_deliveries()
            .iter()
            .filter(|value| value.call() == call && value.argument() == argument_id)
            .collect::<Vec<_>>();
        if fact.kind() != UnitNullableWhenUseKind::Consume
            || fact.loan().is_some()
            || deliveries.as_slice() != [delivery]
            || delivery.kind() != UnitValueDeliveryKind::Move
            || delivery.span() != node_span
            || delivery.parameter_span() != contract.parameter_span()
            || delivery
                .place()
                .is_none_or(|place| !place.is_root() || place.root() != witness.symbol())
            || fact.moved_span() != Some(self.span(witness.reference().expression()))
            || inputs
                .owned
                .loans()
                .iter()
                .any(|loan| loan.call() == call && loan.argument() == argument_id)
        {
            return Err(missing());
        }
        // Like the original path, every fallible point check precedes the one take.
        for &operand in &operands {
            let point = UnitDropPoint::AfterExpression(operand);
            if inputs
                .owned
                .drops()
                .iter()
                .any(|fact| fact.point() == point)
                || inputs
                    .owned
                    .borrow_results()
                    .ends()
                    .iter()
                    .any(|fact| fact.point() == point)
                || inputs.owned.iteration_cleanup_at(point).is_some()
                || inputs
                    .owned
                    .conditional_receiver_drops()
                    .iter()
                    .any(|fact| fact.point() == point)
            {
                return Err(missing());
            }
        }
        self.take_nullable_argument(argument, witness.symbol(), owner, view.slot, inner, span)
            .map(|value| Some(WhenArgument::Taken(value)))
    }

    /// Move from an owned local on the edge with a live non-null proof.
    /// Unlike a call operand, a local initializer incurs no call custody.
    pub(in crate::ssa::refine::build) fn take_nullable_local_initializer(
        &mut self,
        expression: ExpressionId,
        symbol: lang_frontend::name_resolution::UnitSymbolId,
        inner: UnitTypeId,
    ) -> Result<Slot, LoweringError> {
        self.taking_from_slot(symbol, self.span(expression), |this| {
            this.take_nullable_binding(expression, symbol, inner)
        })
    }

    fn take_nullable_binding(
        &mut self,
        expression: ExpressionId,
        symbol: lang_frontend::name_resolution::UnitSymbolId,
        inner: UnitTypeId,
    ) -> Result<Slot, LoweringError> {
        let span = self.span(expression);
        let missing = || error(LoweringErrorKind::MissingFact, span);
        self.sync_dead();
        let owner = self
            .bindings
            .get(&symbol)
            .copied()
            .filter(|_| !self.dead.contains(&symbol) && !self.borrowed.contains_key(&symbol))
            .ok_or_else(missing)?;
        let proof = self.narrowed_view(expression)?.ok_or_else(missing)?;
        let inner = self.ssa_type(inner, span)?;
        let value = self.take_nullable_owner(symbol, owner, proof, inner, span)?;
        // Reproduce normal Group/Name expression boundaries without reading the
        // already moved wrapper again. Only the outer initializer is delivered.
        let mut operands = vec![expression];
        let mut operand = expression;
        while let (Expression::Group { expression }, _) = self.node(operand)? {
            operand = expression;
            operands.push(operand);
        }
        for operand in operands.into_iter().rev() {
            self.finish_expression(operand, super::Lowered::Value(value))?;
        }
        Ok(value)
    }

    /// `x` 已判空而返回类型就是它声明的可空类型：原样移交整个绑定，不拆开再装回。
    pub(in crate::ssa::refine::build) fn returned_nullable_binding(
        &mut self,
        value: ExpressionId,
    ) -> Result<Option<Slot>, LoweringError> {
        let mut operands = vec![value];
        let mut root = value;
        while let (Expression::Group { expression }, _) = self.node(root)? {
            root = expression;
            operands.push(root);
        }
        let Some(fact) = self.inputs.typed.non_null_use(self.unit(root)) else {
            return Ok(None);
        };
        let symbol = fact.symbol();
        self.sync_dead();
        if !matches!(self.node(root)?.0, Expression::Name)
            || self.c(fact.declared_type()) != self.inputs.return_type
            || !self.move_only(self.c(fact.narrowed_type()))
            || self.dead.contains(&symbol)
            || self.borrowed.contains_key(&symbol)
            || self.active_view(symbol).is_none()
        {
            return Ok(None);
        }
        let Some(&owner) = self.bindings.get(&symbol) else {
            return Ok(None);
        };
        for operand in operands.into_iter().rev() {
            self.finish_expression(operand, super::Lowered::Value(owner))?;
        }
        Ok(Some(owner))
    }

    fn take_nullable_argument(
        &mut self,
        argument: ExpressionId,
        symbol: lang_frontend::name_resolution::UnitSymbolId,
        owner: Slot,
        proof: Slot,
        inner: crate::ssa::model::SsaTypeId,
        span: Span,
    ) -> Result<Slot, LoweringError> {
        let value = self.take_nullable_owner(symbol, owner, proof, inner, span)?;
        self.register_temporary(argument, value)?;
        self.taken_arguments.insert(self.unit(argument));
        Ok(value)
    }

    pub(in crate::ssa::refine::build) fn take_nullable_owner(
        &mut self,
        symbol: lang_frontend::name_resolution::UnitSymbolId,
        owner: Slot,
        proof: Slot,
        inner: crate::ssa::model::SsaTypeId,
        span: Span,
    ) -> Result<Slot, LoweringError> {
        // Only the selected proof is consumed by NullableTake.
        let other_proofs: Vec<_> = self
            .active_views
            .iter()
            .rev()
            .filter(|view| view.symbol == symbol && view.slot != proof)
            .map(|view| view.slot)
            .collect();
        for loan in other_proofs {
            self.end_short_call_loan(loan, span)?;
        }
        let value = self.value(
            ROp::NullableTake { owner, proof },
            EntityType::Value(inner),
            span,
        )?;
        self.consume_views_of(symbol);
        // The mapping still names the owner on the mutually exclusive null path.
        self.dead.insert(symbol);
        self.temporaries.retain(|_, actual| *actual != owner);
        Ok(value)
    }

    /// Observe cleanup follows the actual transparent chain, leaf first, after the call.
    pub(super) fn nullable_when_observe_drops(
        &mut self,
        argument: ExpressionId,
    ) -> Result<bool, LoweringError> {
        if self
            .inputs
            .owned
            .nullable_when_use(self.unit(argument))
            .is_none()
        {
            return Ok(false);
        }
        let mut operands = Vec::new();
        let mut current = argument;
        loop {
            operands.push(self.unit(current));
            match self.node(current)?.0 {
                Expression::Group { expression } => current = expression,
                _ => break,
            }
        }
        for operand in operands.into_iter().rev() {
            self.drops(UnitDropPoint::AfterExpression(operand))?;
        }
        Ok(true)
    }
}
