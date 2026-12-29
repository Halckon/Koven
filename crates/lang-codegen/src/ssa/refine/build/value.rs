//! Copyable `value class` in the refined CFG (SPEC-0361): construction builds the inline
//! aggregate and a field read projects a copy out of the owner's value.
use lang_frontend::{
    ast::ExpressionId,
    ownership_checking::{UnitDropPoint, UnitDropTarget},
    parser::{BinaryOperator, Expression},
    source::Span,
    type_checking::{NominalKind, UnitAggregateProjectionReceiver, UnitTypeId, UnitTypeKind},
};

use super::{Builder, Lowered, container::element_operand::ElementRead};
use crate::ssa::{
    lowering_support::{LoweringError, LoweringErrorKind, error},
    model::{ComparisonOperator, EntityType, LoanKind, ScalarConstant},
    refine::{
        body::{BlockRef, ROp, RTerm, Slot},
        nullable_when::CopyableWhenSelector,
        value_equality::{EnumCaseEquality, ValueEquality},
    },
};

/// 比较一侧操作数的借用。
struct EqualityOperand {
    loan: Slot,
    /// 没有析构事实、须由比较自行释放的临时值。
    temporary: Option<(ExpressionId, Slot)>,
    /// 比较后随借用一起结束读取的字段接收者。
    receivers: Vec<ExpressionId>,
}

impl EqualityOperand {
    const fn borrowed(loan: Slot) -> Self {
        Self {
            loan,
            temporary: None,
            receivers: Vec::new(),
        }
    }
}

impl Builder<'_, '_> {
    pub(super) fn nominal_equality(
        &mut self,
        expression: ExpressionId,
        left: ExpressionId,
        operator: BinaryOperator,
        right: ExpressionId,
        plan: ValueEquality,
        span: Span,
    ) -> Result<Lowered, LoweringError> {
        if matches!(plan, ValueEquality::Always) {
            if matches!(self.expression(left)?, Lowered::Diverged) {
                return Ok(Lowered::Diverged);
            }
            if matches!(self.expression(right)?, Lowered::Diverged) {
                return Ok(Lowered::Diverged);
            }
            let boolean = self.ssa_type(self.expression_type(expression)?, span)?;
            let result = self.body.slot(EntityType::Value(boolean));
            self.push(
                ROp::Constant(ScalarConstant::Boolean(operator == BinaryOperator::Equal)),
                vec![result],
                span,
            )?;
            self.drops(UnitDropPoint::AfterBinaryOperands(self.unit(expression)))?;
            return Ok(Lowered::Value(result));
        }
        let (left_expr, right_expr) = (left, right);
        let uses_loans = plan.uses_loans();
        let mut owned_temps = Vec::new();
        let mut receivers = Vec::new();
        // 左侧借用须跨越右侧求值；提前退出时与未完成的调用实参共用同一清理。
        let loan_boundary = self.pending_call_loans.len();
        let (left, right) = if uses_loans {
            let mut loans = Vec::with_capacity(2);
            for operand in [left, right] {
                let Some(operand) = self.equality_operand_loan(expression, operand, span)? else {
                    return Ok(Lowered::Diverged);
                };
                loans.push(operand.loan);
                owned_temps.extend(operand.temporary);
                receivers.extend(operand.receivers);
            }
            (loans[0], loans[1])
        } else {
            let mixed = ValueEquality::mixed_nullable(
                self.inputs,
                self.expression_type(left_expr)?,
                self.expression_type(right_expr)?,
            );
            let Some(left) = self.required(left)? else {
                return Ok(Lowered::Diverged);
            };
            let left = match mixed {
                Some(nullable) => self.adapt(left, left_expr, nullable)?,
                None => left,
            };
            // Snapshot a Copyable local before a later operand could rebind its slot.
            let left = self.value(ROp::Copy { source: left }, self.body.slots[left.0], span)?;
            let Some(right) = self.required(right)? else {
                return Ok(Lowered::Diverged);
            };
            let right = match mixed {
                Some(nullable) => self.adapt(right, right_expr, nullable)?,
                None => right,
            };
            (left, right)
        };
        let loans = self.pending_call_loans.split_off(loan_boundary);
        let equal = self.body.block();
        let unequal = self.body.block();
        let join = self.body.block();
        let boolean = self.ssa_type(self.expression_type(expression)?, span)?;
        let result = self.body.slot(EntityType::Value(boolean));
        if uses_loans {
            self.branch_move_value_equality(&plan, left, right, (equal, unequal), span)?;
        } else {
            self.branch_value_equality(&plan, left, right, (equal, unequal), span)?;
        }
        for (block, fields_equal) in [(equal, true), (unequal, false)] {
            self.block = Some(block);
            for &loan in loans.iter().rev() {
                self.push(ROp::BorrowEnd { loan }, Vec::new(), span)?;
            }
            self.push(
                ROp::Constant(ScalarConstant::Boolean(
                    fields_equal == (operator == BinaryOperator::Equal),
                )),
                vec![result],
                span,
            )?;
            self.goto(join, span)?;
        }
        self.block = Some(join);
        for receiver in receivers {
            self.drops(UnitDropPoint::AfterExpression(self.unit(receiver)))?;
        }
        if uses_loans {
            self.drops(UnitDropPoint::AfterExpression(self.unit(left_expr)))?;
            self.drops(UnitDropPoint::AfterExpression(self.unit(right_expr)))?;
        }
        self.drops(UnitDropPoint::AfterBinaryOperands(self.unit(expression)))?;
        for (expr, owner) in owned_temps.into_iter().rev() {
            self.deliver(expr);
            self.push(ROp::Drop { owner }, Vec::new(), span)?;
        }
        Ok(Lowered::Value(result))
    }

    /// 借用一侧操作数并登记其借用；`None` 表示求值已离开当前路径。
    fn equality_operand_loan(
        &mut self,
        binary: ExpressionId,
        expression: ExpressionId,
        span: Span,
    ) -> Result<Option<EqualityOperand>, LoweringError> {
        if let Some(read) = self.element_operand_loan(expression)? {
            let ElementRead::Loan((loan, created, _)) = read else {
                return Ok(None);
            };
            self.pending_call_loans.extend(created);
            return Ok(Some(EqualityOperand::borrowed(loan)));
        }
        if self
            .inputs
            .shared_field_operand_target(binary, expression)
            .is_some()
        {
            let field_span = self.span(expression);
            let (loan, created, receivers) = self
                .borrowed_string_field_loan(
                    expression,
                    self.expression_type(expression)?,
                    field_span,
                )?
                .ok_or_else(|| error(LoweringErrorKind::MissingFact, field_span))?;
            self.pending_call_loans.extend(created);
            return Ok(Some(EqualityOperand {
                loan,
                temporary: None,
                receivers,
            }));
        }
        let mut inner = expression;
        while let (Expression::Group { expression: next }, _) = self.node(inner)? {
            inner = next;
        }
        if matches!(self.node(inner)?.0, Expression::Name | Expression::This) {
            let owner = self.owner_loan(
                field::OwnerRef::Expression(expression),
                LoanKind::Shared,
                span,
            )?;
            if owner.scoped {
                self.pending_call_loans.push(owner.loan);
            }
            return Ok(Some(EqualityOperand::borrowed(owner.loan)));
        }
        let Some(owner) = self.required(expression)? else {
            return Ok(None);
        };
        let loan = self.lend(owner, LoanKind::Shared, span)?;
        if loan.scoped {
            self.pending_call_loans.push(loan.loan);
        }
        // 析构事实以去括号后的临时值为目标；已有事实时不得再自行释放。
        let (unit_expr, leaf) = (self.unit(expression), self.unit(inner));
        let has_drop_fact = self.caller_drop_facts().iter().any(|fact| {
            fact.target() == UnitDropTarget::Temporary(unit_expr)
                || fact.target() == UnitDropTarget::Temporary(leaf)
        });
        Ok(Some(EqualityOperand {
            loan: loan.loan,
            temporary: (!has_drop_fact).then_some((expression, owner)),
            receivers: Vec::new(),
        }))
    }

    pub(super) fn branch_value_equality(
        &mut self,
        plan: &ValueEquality,
        left: Slot,
        right: Slot,
        (equal, unequal): (BlockRef, BlockRef),
        span: Span,
    ) -> Result<(), LoweringError> {
        let op = match plan {
            ValueEquality::Always => return self.goto(equal, span),
            ValueEquality::String | ValueEquality::Owner | ValueEquality::Mixed(..) => {
                return Err(error(LoweringErrorKind::UnsupportedNode, span));
            }
            ValueEquality::Scalar => ROp::Compare {
                operator: ComparisonOperator::Equal,
                left,
                right,
            },
            ValueEquality::Range => ROp::IntegerRangeEqual { left, right },
            ValueEquality::Fields(fields) => {
                for (index, (field, plan)) in fields.iter().enumerate() {
                    if matches!(plan, ValueEquality::Always) {
                        continue;
                    }
                    let ty = EntityType::Value(self.ssa_type(*field, span)?);
                    let project = |aggregate| ROp::AggregateProject {
                        aggregate,
                        field: index,
                    };
                    let left_field = self.value(project(left), ty, span)?;
                    let right_field = self.value(project(right), ty, span)?;
                    let next = self.body.block();
                    self.branch_value_equality(
                        plan,
                        left_field,
                        right_field,
                        (next, unequal),
                        span,
                    )?;
                    self.block = Some(next);
                }
                return self.goto(equal, span);
            }
            ValueEquality::Enum(root, cases) => {
                return self.branch_enum_equality(
                    *root,
                    cases,
                    [left, right],
                    (equal, unequal),
                    span,
                );
            }
            ValueEquality::Nullable(_, plan) if matches!(**plan, ValueEquality::Always) => {
                return self.branch_presence_equality(left, right, (equal, unequal), span);
            }
            ValueEquality::Nullable(inner, plan) => {
                let ty = self.ssa_type(*inner, span)?;
                let left_null = self.body.block();
                let left_present = self.body.block();
                let both_present = self.body.block();
                let selector = CopyableWhenSelector::Null;
                let left_payload = self
                    .copyable_nullable_when_branch(
                        left,
                        ty,
                        None,
                        selector,
                        (left_null, left_present),
                        span,
                    )?
                    .ok_or_else(|| error(LoweringErrorKind::MissingFact, span))?;
                self.block = Some(left_null);
                let boolean = self.boolean_type(span)?;
                let right_is_null = self.value(
                    ROp::NullableIsNull { owner: right },
                    EntityType::Value(boolean),
                    span,
                )?;
                self.terminate(
                    RTerm::Branch {
                        condition: right_is_null,
                        when_true: equal,
                        when_false: unequal,
                    },
                    span,
                )?;
                self.block = Some(left_present);
                let right_payload = self
                    .copyable_nullable_when_branch(
                        right,
                        ty,
                        None,
                        selector,
                        (unequal, both_present),
                        span,
                    )?
                    .ok_or_else(|| error(LoweringErrorKind::MissingFact, span))?;
                self.block = Some(both_present);
                return self.branch_value_equality(
                    plan,
                    left_payload,
                    right_payload,
                    (equal, unequal),
                    span,
                );
            }
        };
        let boolean = self.boolean_type(span)?;
        let condition = self.value(op, EntityType::Value(boolean), span)?;
        self.terminate(
            RTerm::Branch {
                condition,
                when_true: equal,
                when_false: unequal,
            },
            span,
        )
    }

    /// 载荷只有一个值时，两侧同为空或同为非空即相等，不读取载荷。
    fn branch_presence_equality(
        &mut self,
        left: Slot,
        right: Slot,
        (equal, unequal): (BlockRef, BlockRef),
        span: Span,
    ) -> Result<(), LoweringError> {
        let boolean = self.boolean_type(span)?;
        let is_null = |this: &mut Self, owner| {
            this.value(
                ROp::NullableIsNull { owner },
                EntityType::Value(boolean),
                span,
            )
        };
        let left_null = self.body.block();
        let left_present = self.body.block();
        let condition = is_null(self, left)?;
        self.terminate(
            RTerm::Branch {
                condition,
                when_true: left_null,
                when_false: left_present,
            },
            span,
        )?;
        for (block, when_true, when_false) in
            [(left_null, equal, unequal), (left_present, unequal, equal)]
        {
            self.block = Some(block);
            let condition = is_null(self, right)?;
            self.terminate(
                RTerm::Branch {
                    condition,
                    when_true,
                    when_false,
                },
                span,
            )?;
        }
        Ok(())
    }

    fn branch_enum_equality(
        &mut self,
        root: UnitTypeId,
        cases: &[EnumCaseEquality],
        [left, right]: [Slot; 2],
        (equal, unequal): (BlockRef, BlockRef),
        span: Span,
    ) -> Result<(), LoweringError> {
        for EnumCaseEquality { case, fields } in cases {
            let (_, variant, payload) = self.variant(root, *case, span)?;
            let left_matches = self.variant_test(left, variant, false, span)?;
            let test_right = self.body.block();
            let other_case = self.body.block();
            self.terminate(
                RTerm::Branch {
                    condition: left_matches,
                    when_true: test_right,
                    when_false: other_case,
                },
                span,
            )?;
            self.block = Some(test_right);
            let right_matches = self.variant_test(right, variant, false, span)?;
            let matched = self.body.block();
            self.terminate(
                RTerm::Branch {
                    condition: right_matches,
                    when_true: matched,
                    when_false: unequal,
                },
                span,
            )?;

            self.block = Some(matched);
            if fields
                .iter()
                .any(|(_, plan)| !matches!(plan, ValueEquality::Always))
            {
                // The positive tag tests on both owners dominate these payload reads.
                let left_place = self.tagged_payload_place(left, variant, payload, span)?;
                let right_place = self.tagged_payload_place(right, variant, payload, span)?;
                for (field, (ty, plan)) in fields.iter().enumerate() {
                    if matches!(plan, ValueEquality::Always) {
                        continue;
                    }
                    let ty = self.ssa_type(*ty, span)?;
                    let left_field = self.copy_tagged_payload_field(left_place, field, ty, span)?;
                    let right_field =
                        self.copy_tagged_payload_field(right_place, field, ty, span)?;
                    let next = self.body.block();
                    self.branch_value_equality(
                        plan,
                        left_field,
                        right_field,
                        (next, unequal),
                        span,
                    )?;
                    self.block = Some(next);
                }
            }
            self.goto(equal, span)?;
            self.block = Some(other_case);
        }
        self.goto(unequal, span)
    }

    /// Whether `ty` is a value class.
    pub(super) fn is_value_class(&self, ty: UnitTypeId) -> bool {
        let Some(UnitTypeKind::Nominal { declaration, .. }) = self.inputs.typed.types().get(ty)
        else {
            return false;
        };
        self.inputs
            .typed
            .signatures()
            .declaration(*declaration)
            .and_then(|signature| signature.nominal())
            .is_some_and(|nominal| nominal.kind() == NominalKind::ValueClass)
    }

    /// Whether `ty` is a stateless `object` singleton.
    pub(super) fn is_object_type(&self, ty: UnitTypeId) -> bool {
        let Some(UnitTypeKind::Nominal {
            declaration,
            arguments,
        }) = self.inputs.typed.types().get(ty)
        else {
            return false;
        };
        arguments.is_empty()
            && self
                .inputs
                .typed
                .signatures()
                .declaration(*declaration)
                .and_then(|signature| signature.nominal())
                .is_some_and(|nominal| {
                    nominal.kind() == NominalKind::Object && nominal.fields().is_empty()
                })
    }

    /// Fields evaluate in source order and land in declaration order in the aggregate.
    pub(super) fn value_construction(
        &mut self,
        expression: ExpressionId,
        span: Span,
    ) -> Result<Lowered, LoweringError> {
        let id = self.unit(expression);
        let descriptor = self
            .inputs
            .typed
            .construction(id)
            .filter(|descriptor| descriptor.expression() == id)
            .cloned()
            .ok_or_else(|| error(LoweringErrorKind::MissingFact, span))?;
        let mut arguments = descriptor.arguments().iter().collect::<Vec<_>>();
        arguments.sort_by_key(|argument| argument.evaluation_index());
        let mut fields: Vec<Option<Slot>> = vec![None; arguments.len()];
        let mut delivered = Vec::with_capacity(arguments.len());
        for argument in arguments {
            if argument.argument().source_unit() != self.inputs.source_unit {
                return Err(error(LoweringErrorKind::MissingFact, span));
            }
            let value_expression = argument.argument().expression();
            let param_ty = self.c(argument.parameter_type());
            let Some(value) = self.with_expected_nullable(param_ty, span, |this| {
                this.required_element(value_expression)
            })?
            else {
                return Ok(Lowered::Diverged);
            };
            let value = self.adapt(value, value_expression, param_ty)?;
            let value = self.snapshot_binding_if_name(value_expression, value)?;
            self.repoint_temporary(value_expression, value);
            delivered.push(value_expression);
            let slot = fields
                .get_mut(argument.parameter_index())
                .ok_or_else(|| error(LoweringErrorKind::MissingFact, span))?;
            if slot.replace(value).is_some() {
                return Err(error(LoweringErrorKind::MissingFact, span));
            }
        }
        for value_expression in delivered {
            self.deliver(value_expression);
        }
        let fields = fields
            .into_iter()
            .collect::<Option<Vec<_>>>()
            .ok_or_else(|| error(LoweringErrorKind::MissingFact, span))?;
        let aggregate = self.ssa_type(self.c(descriptor.result_type()), span)?;
        Ok(Lowered::Value(self.value(
            ROp::AggregateConstruct { aggregate, fields },
            EntityType::Value(aggregate),
            span,
        )?))
    }

    pub(super) fn local_destructuring(
        &mut self,
        statement: lang_frontend::ast::StatementId,
        initializer: ExpressionId,
        span: Span,
    ) -> Result<Lowered, LoweringError> {
        let statement_id =
            lang_frontend::type_checking::UnitStatementId::new(self.inputs.source_unit, statement);
        let descriptor = self
            .inputs
            .typed
            .destructuring(statement_id)
            .cloned()
            .ok_or_else(|| error(LoweringErrorKind::MissingFact, span))?;
        let Some(source) = self.required(initializer)? else {
            return Ok(Lowered::Diverged);
        };
        let mut results = Vec::with_capacity(descriptor.components().len());
        for component in descriptor.components() {
            let ty = self.ssa_type(self.c(component.ty()), span)?;
            let slot = self.body.slot(EntityType::Value(ty));
            results.push(slot);
        }
        let op = match descriptor.mode() {
            lang_frontend::type_checking::DestructuringMode::Copy => {
                ROp::AggregateCopyExplode { aggregate: source }
            }
            lang_frontend::type_checking::DestructuringMode::Consume => {
                self.deliver(initializer);
                ROp::AggregateExplode { aggregate: source }
            }
        };
        self.push(op, results.clone(), span)?;
        for (component, slot) in descriptor.components().iter().zip(results) {
            self.bindings.insert(component.symbol(), slot);
        }
        Ok(Lowered::Unit)
    }

    /// Whether the projection reads a field of a value class.
    pub(super) fn is_value_projection(&self, expression: ExpressionId) -> bool {
        let Some(projection) = self
            .inputs
            .typed
            .aggregate_projection(self.unit(expression))
        else {
            return false;
        };
        let owner = match projection.receiver() {
            UnitAggregateProjectionReceiver::This(_) => {
                self.inputs.receiver.map(|receiver| receiver.ty)
            }
            UnitAggregateProjectionReceiver::Expression(receiver) => {
                if receiver.source_unit() != self.inputs.source_unit {
                    return false;
                }
                let mut inner = receiver.expression();
                while let Ok((Expression::Group { expression }, _)) = self.node(inner) {
                    inner = expression;
                }
                self.inputs
                    .typed
                    .non_null_use(self.unit(inner))
                    .map(|fact| self.c(fact.narrowed_type()))
                    .or_else(|| self.expression_type_of(receiver))
            }
        };
        owner.is_some_and(|owner| self.is_value_class(owner))
    }

    /// Copies a field out of the owner's value: a name (a Borrow loan is read by copy) or
    /// the current receiver.
    pub(super) fn value_projection(
        &mut self,
        expression: ExpressionId,
        span: Span,
    ) -> Result<Lowered, LoweringError> {
        let projection = self
            .inputs
            .typed
            .aggregate_projection(self.unit(expression))
            .ok_or_else(|| error(LoweringErrorKind::MissingFact, span))?;
        // A loan owner (Borrow receiver or parameter) is never copied whole: one shared
        // field loan is read and ended. An owned value projects its field directly.
        let (owner_type, owner) = match projection.receiver() {
            UnitAggregateProjectionReceiver::This(declaration) => {
                let receiver = self
                    .inputs
                    .receiver
                    .filter(|receiver| receiver.owner == declaration)
                    .ok_or_else(|| error(LoweringErrorKind::MissingFact, span))?;
                let slot = self
                    .receiver
                    .ok_or_else(|| error(LoweringErrorKind::MissingFact, span))?;
                (receiver.ty, slot)
            }
            UnitAggregateProjectionReceiver::Expression(receiver) => {
                if receiver.source_unit() != self.inputs.source_unit {
                    return Err(error(LoweringErrorKind::MissingFact, span));
                }
                let grouped_receiver = receiver.expression();
                let mut receiver = grouped_receiver;
                while let (Expression::Group { expression: inner }, _) = self.node(receiver)? {
                    receiver = inner;
                }
                if self
                    .inputs
                    .typed
                    .box_value_receiver(self.unit(receiver))
                    .is_some()
                {
                    return self.read_projected_field(expression, span);
                }
                // 判空后的 MoveOnly 值类同样只借用视图读字段，不整体移走。
                if self
                    .inputs
                    .typed
                    .non_null_use(self.unit(receiver))
                    .is_some_and(|fact| self.move_only(self.c(fact.narrowed_type())))
                {
                    return self.read_projected_field(expression, span);
                }
                // `h.m.c`、`make().c`：MoveOnly 值类字段或临时值不能整体取值，只沿字段链借用
                // 并读取叶子。
                if (self
                    .inputs
                    .typed
                    .aggregate_projection(self.unit(receiver))
                    .is_some()
                    || self
                        .inputs
                        .typed
                        .element_place(self.unit(receiver))
                        .is_some()
                    || self.inputs.field_chain_temporary(expression).is_some())
                    && self.move_only(self.expression_type(receiver)?)
                {
                    return self.read_projected_field(expression, span);
                }
                let non_null_use = self.inputs.typed.non_null_use(self.unit(receiver));
                let owner_type = match non_null_use {
                    Some(fact) => self.c(fact.narrowed_type()),
                    None => self.expression_type(receiver)?,
                };
                let (payload, receiver_span) = self.node(receiver)?;
                let owner = match payload {
                    Expression::This => match self.receiver {
                        Some(slot) => slot,
                        None => {
                            let symbol = self.reference(receiver_span)?;
                            match self.borrowed.get(&symbol).copied() {
                                Some(loan) => loan,
                                None => self.this_value(receiver, receiver_span)?,
                            }
                        }
                    },
                    Expression::Name => {
                        let symbol = self.reference(receiver_span)?;
                        match self.borrowed.get(&symbol).copied() {
                            Some(loan)
                                if non_null_use.is_none()
                                    && matches!(
                                        self.body.slots[loan.0],
                                        EntityType::Loan { .. }
                                    ) =>
                            {
                                loan
                            }
                            _ => self
                                .required(receiver)?
                                .ok_or_else(|| error(LoweringErrorKind::MissingFact, span))?,
                        }
                    }
                    Expression::Call { .. } => {
                        // The expected nullable belongs to the projected field. A null
                        // in another constructor argument must keep its own type.
                        let outer_nullable = self.expected_nullable.take();
                        let result = self.required(grouped_receiver);
                        self.expected_nullable = outer_nullable;
                        let Some(value) = result? else {
                            return Ok(Lowered::Diverged);
                        };
                        value
                    }
                    _ if self
                        .inputs
                        .typed
                        .result_propagation(self.unit(receiver))
                        .is_some() =>
                    {
                        let Some(value) = self.required(grouped_receiver)? else {
                            return Ok(Lowered::Diverged);
                        };
                        value
                    }
                    _ => self
                        .required(receiver)?
                        .ok_or_else(|| error(LoweringErrorKind::MissingFact, span))?,
                };
                (owner_type, owner)
            }
        };
        let field = self
            .types
            .field_indices
            .get(&(owner_type, projection.field()))
            .copied()
            .ok_or_else(|| error(LoweringErrorKind::MissingFact, span))?;
        let result = self.ssa_type(self.expression_type(expression)?, span)?;
        if let EntityType::Loan { kind, target } = self.body.slots[owner.0] {
            let (base, reborrow) = match kind {
                LoanKind::Shared => (owner, None),
                LoanKind::Exclusive => {
                    let reborrow = self.value(
                        ROp::SharedReborrow { source: owner },
                        EntityType::Loan {
                            kind: LoanKind::Shared,
                            target,
                        },
                        span,
                    )?;
                    (reborrow, Some(reborrow))
                }
            };
            let loan = self.value(
                ROp::SharedFieldLoan { base, field },
                EntityType::Loan {
                    kind: LoanKind::Shared,
                    target: result,
                },
                span,
            )?;
            let value = self.value(ROp::ReadLoan { loan }, EntityType::Value(result), span)?;
            self.push(ROp::BorrowEnd { loan }, Vec::new(), span)?;
            if let Some(reborrow) = reborrow {
                self.push(ROp::BorrowEnd { loan: reborrow }, Vec::new(), span)?;
            }
            return Ok(Lowered::Value(value));
        }
        Ok(Lowered::Value(self.value(
            ROp::AggregateProject {
                aggregate: owner,
                field,
            },
            EntityType::Value(result),
            span,
        )?))
    }

    pub(super) fn assignment(
        &mut self,
        assignment: ExpressionId,
        target: ExpressionId,
        value: ExpressionId,
        span: Span,
    ) -> Result<Lowered, LoweringError> {
        if let Some(rebound) = self.cursor_rebind(assignment, span)? {
            return Ok(rebound);
        }
        let symbol = self.reference(self.span(target))?;
        let declared = self
            .symbol_type(symbol)
            .ok_or_else(|| error(LoweringErrorKind::MissingFact, span))?;
        let slot = if self.is_unit(declared) {
            if self.expression(value)? == Lowered::Diverged {
                return Ok(Lowered::Diverged);
            }
            self.typed_value(
                ROp::Constant(crate::ssa::model::ScalarConstant::Unit),
                value,
            )?
        } else {
            match self.expression_for_storage(value, declared)? {
                Lowered::Value(slot) => slot,
                Lowered::Diverged => return Ok(Lowered::Diverged),
                Lowered::Unit => {
                    return Err(error(LoweringErrorKind::MissingFact, self.span(value)));
                }
            }
        };
        let slot = self.adapt(slot, value, declared)?;
        self.deliver(value);
        if let Some(loan) = self.inout_loan(symbol) {
            self.end_views_of(symbol, span)?;
            let assignment = self.unit(assignment);
            let facts = self.collect_drops(UnitDropPoint::BeforeReplacement(assignment));
            let op = if self.move_only(declared) {
                if !matches!(
                    facts.as_slice(),
                    [(_, UnitDropTarget::ReplacedInout {
                        assignment: planned, symbol: root,
                    } | UnitDropTarget::ReplacedCapture {
                        assignment: planned, symbol: root, ..
                    }, _)] if *planned == assignment && *root == symbol
                ) {
                    return Err(error(LoweringErrorKind::MissingFact, span));
                }
                self.finish_drops(&facts);
                ROp::LoanReplace { loan, value: slot }
            } else {
                if !facts.is_empty()
                    && !matches!(
                        facts.as_slice(),
                        [(_, UnitDropTarget::ReplacedInout {
                            assignment: planned, symbol: root,
                        } | UnitDropTarget::ReplacedCapture {
                            assignment: planned, symbol: root, ..
                        }, _)] if *planned == assignment && *root == symbol
                    )
                {
                    return Err(error(LoweringErrorKind::InvalidModel, span));
                }
                self.finish_drops(&facts);
                ROp::LoanMutate { loan, value: slot }
            };
            self.push(op, Vec::new(), span)?;
            self.forget_narrowing(symbol);
            return Ok(Lowered::Unit);
        }
        let binding = *self
            .bindings
            .get(&symbol)
            .ok_or_else(|| error(LoweringErrorKind::MissingFact, span))?;
        self.end_views_of(symbol, span)?;
        self.sync_dead();
        let binding = match (self.body.slots[binding.0], self.body.slots[slot.0]) {
            (EntityType::Value(current), EntityType::Value(rhs)) if current != rhs => {
                if !self.dead.contains(&symbol) {
                    return Err(error(LoweringErrorKind::InvalidModel, span));
                }
                let permitted = super::super::callable_rebinding::one_shot(
                    self.inputs,
                    assignment,
                    target,
                    value,
                    symbol,
                ) == Some((current, rhs));
                let permitted = permitted
                    || self.nested_borrowed_rebind.first_matches(
                        self.unit(assignment),
                        symbol,
                        current,
                        rhs,
                    );

                if !permitted {
                    return Err(error(LoweringErrorKind::InvalidModel, span));
                }
                let fresh = self.body.slot(EntityType::Value(rhs));
                self.bindings.insert(symbol, fresh);
                fresh
            }
            _ => binding,
        };
        self.dead.remove(&symbol);
        self.push(ROp::Alias { source: slot }, vec![binding], span)?;
        self.arm_counter_alias(symbol, value, slot, binding, false, span)?;
        self.forget_narrowing(symbol);
        Ok(Lowered::Unit)
    }

    pub(super) fn snapshot_binding_if_name(
        &mut self,
        expression: ExpressionId,
        slot: Slot,
    ) -> Result<Slot, LoweringError> {
        let mut target = expression;
        while let (Expression::Group { expression: inner }, _) = self.node(target)? {
            target = inner;
        }
        if let (Expression::Name, span) = self.node(target)?
            && let Ok(symbol) = self.reference(span)
            && self
                .symbol_type(symbol)
                .is_some_and(|ty| !self.move_only(ty))
            && self.bindings.get(&symbol).copied() == Some(slot)
        {
            let snapshot = self.body.slot(self.body.slots[slot.0]);
            self.push(ROp::Alias { source: slot }, vec![snapshot], span)?;
            return Ok(snapshot);
        }
        Ok(slot)
    }

    /// A Borrow argument of type `T` for a `T?` parameter: the temporary is wrapped and
    /// its drop obligation moves to the wrapper.
    pub(super) fn adapt_borrowed(
        &mut self,
        value: Slot,
        expression: ExpressionId,
        parameter_type: lang_frontend::type_checking::UnitTypeId,
    ) -> Result<Slot, LoweringError> {
        let id = self.unit(expression);
        let temporary = self.temporaries.contains_key(&id);
        let adapted = self.adapt(value, expression, self.c(parameter_type))?;
        if adapted != value && temporary {
            self.temporaries.insert(id, adapted);
        }
        Ok(adapted)
    }

    pub(super) fn return_expression(
        &mut self,
        expression: ExpressionId,
        value: Option<ExpressionId>,
        span: Span,
    ) -> Result<Lowered, LoweringError> {
        if self.inputs.borrow_return.is_some() {
            let value = value.ok_or_else(|| error(LoweringErrorKind::MissingFact, span))?;
            return self.lower_borrow_return(expression, value, span);
        }
        if self.inputs.carrier_return.is_some() {
            let value = value.ok_or_else(|| error(LoweringErrorKind::MissingFact, span))?;
            return self.lower_carrier_return(expression, value, span);
        }
        let invariant = self.invariant_return_entry(expression, value, span)?;
        let unit_return = self.is_unit(self.inputs.return_type);
        let result = match value {
            Some(value) => {
                let saved_expected = self.expected_nullable;
                self.expected_nullable = if matches!(
                    self.inputs.typed.types().get(self.inputs.return_type),
                    Some(lang_frontend::type_checking::UnitTypeKind::Nullable(_))
                ) {
                    self.ssa_type(self.inputs.return_type, span).ok()
                } else {
                    None
                };
                let lowered = match self.returned_nullable_binding(value) {
                    Ok(Some(owner)) => Ok(Lowered::Value(owner)),
                    Ok(None) => self.expression_for_storage(value, self.inputs.return_type),
                    Err(error) => Err(error),
                };
                self.expected_nullable = saved_expected;
                let result = match lowered? {
                    Lowered::Value(slot) => {
                        Some(self.adapt(slot, value, self.inputs.return_type)?)
                    }
                    Lowered::Diverged => {
                        self.unreachable_drop_points
                            .push(UnitDropPoint::ControlTransfer(self.unit(expression)));
                        return Ok(Lowered::Diverged);
                    }
                    // An explicit Unit return still evaluates its operand and runs exit cleanup.
                    Lowered::Unit if unit_return && self.is_unit(self.expression_type(value)?) => {
                        None
                    }
                    Lowered::Unit => {
                        return Err(error(LoweringErrorKind::MissingFact, self.span(value)));
                    }
                };
                self.deliver(value);
                result
            }
            None => None,
        };
        self.end_enclosing_index_receiver_loans(span)?;
        self.finish_return_drops(UnitDropPoint::ControlTransfer(self.unit(expression)), span)?;
        self.arm_mixed_loop_return(self.unit(expression), unit_return && value.is_none(), span)?;
        self.owner_return(expression, result, unit_return, span)?;
        self.invariant_return_emitted(invariant.as_ref(), span)?;
        Ok(Lowered::Diverged)
    }
}

mod compound;
pub(in crate::ssa::refine::build) mod field;
mod move_equality;
