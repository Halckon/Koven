//! Subset rules for `when` expressions (SPEC-0356, SPEC-0360) and intrinsic `Rc<T>` (SPEC-0359, SPEC-0378).
use std::collections::BTreeSet;

use lang_frontend::{
    ast::ExpressionId,
    name_resolution::UnitSymbolId,
    ownership_checking::{ConstructionRootKind, LoanKind, RcOwnershipEffectKind},
    parser::{Expression, WhenCondition, WhenEntry},
    type_checking::{
        BuiltinType, Copyability, ExpressionCategory, IntegerRangeOperationKind,
        IntrinsicTypeConstructor, ParameterMode, RcOperationKind, UnitConstructionTarget,
        UnitExpressionId, UnitNominalSignature, UnitRcOperationDescriptor, UnitTypeId,
        UnitTypeKind,
    },
};

use super::super::Checker;

impl Checker<'_, '_> {
    pub(in crate::ssa::refine::subset) fn rc_payload(&self, ty: UnitTypeId) -> Option<UnitTypeId> {
        self.rc_payload_seen(ty, &mut BTreeSet::new())
    }

    pub(in crate::ssa::refine::subset) fn rc_payload_seen(
        &self,
        ty: UnitTypeId,
        active: &mut BTreeSet<UnitTypeId>,
    ) -> Option<UnitTypeId> {
        let Some(UnitTypeKind::Intrinsic {
            constructor: IntrinsicTypeConstructor::Rc,
            arguments,
        }) = self.kind(ty)
        else {
            return None;
        };
        let [payload] = arguments.as_slice() else {
            return None;
        };
        if !active.insert(ty) {
            return Some(*payload);
        }
        let ok = self.storage_type_seen(*payload, active);
        active.remove(&ty);
        ok.then_some(*payload)
    }

    pub(in crate::ssa::refine::subset) fn rc_construction(
        &mut self,
        expression: ExpressionId,
    ) -> bool {
        self.migrated = true;
        let id = self.id(expression);
        let Some(descriptor) = self
            .inputs
            .typed
            .construction(id)
            .filter(|descriptor| descriptor.expression() == id)
            .cloned()
        else {
            return false;
        };
        let result = self.c(descriptor.result_type());
        let (Some(payload), [argument], [type_argument]) = (
            self.rc_payload(result),
            descriptor.arguments(),
            descriptor.instance().type_arguments(),
        ) else {
            return false;
        };
        let mut plans = self
            .inputs
            .owned
            .construction_plans()
            .iter()
            .filter(|plan| plan.construction() == id);
        let (Some(plan), None) = (plans.next(), plans.next()) else {
            return false;
        };
        let value = argument.argument();
        let shape = descriptor.target() == UnitConstructionTarget::IntrinsicRc
            && self.expression_type(expression) == Some(result)
            && self.c(*type_argument) == payload
            && self.c(argument.parameter_type()) == payload
            && value.source_unit() == self.inputs.source_unit
            && plan.target() == descriptor.target();
        if !shape {
            return false;
        }
        if let Some(terminating) = plan.terminating_operand() {
            return terminating == value
                && plan.deliveries().is_empty()
                && plan.root_obligation().is_none()
                && self.inputs.typed.expression_falls_through(value) == Some(false)
                && self.expression(value.expression());
        }
        let value_ty = self.expression_type(value.expression());
        let payload_compatible = value_ty == Some(payload)
            || value_ty
                .is_some_and(|actual| self.kind(payload) == Some(&UnitTypeKind::Nullable(actual)));
        plan.deliveries().len() == 1
            && plan.deliveries()[0].argument() == value
            && plan.root_obligation().is_some_and(|root| {
                root.construction() == id
                    && self.c(root.result_type()) == result
                    && root.kind() == ConstructionRootKind::SharedOwner
            })
            && payload_compatible
            && self.delivered(value.expression())
    }

    pub(in crate::ssa::refine::subset) fn rc_operation_on_owner(
        &mut self,
        expression: ExpressionId,
    ) -> Option<UnitRcOperationDescriptor> {
        let id = self.id(expression);
        let descriptor = self.inputs.typed.rc_operation(id)?;
        let mut effects = self
            .inputs
            .owned
            .rc_effects()
            .iter()
            .filter(|effect| effect.expression() == id);
        let effect = effects.next()?;
        let expected = match descriptor.kind() {
            RcOperationKind::Share => RcOwnershipEffectKind::Retain,
            RcOperationKind::Value => RcOwnershipEffectKind::BorrowPayload,
        };
        let receiver = descriptor.receiver();
        let shape = descriptor.expression() == id
            && effects.next().is_none()
            && effect.receiver() == receiver
            && self.c(effect.payload_type()) == self.c(descriptor.payload_type())
            && effect.kind() == expected
            && receiver.source_unit() == self.inputs.source_unit;
        if !shape {
            return None;
        }
        let root = self.ungrouped(receiver.expression());
        let node = self.inputs.parsed.ast().expressions().get(root).ok()?;
        let payload_ty = self.c(descriptor.payload_type());
        let category = self.inputs.typed.expression_category(receiver);
        let temporary = if category == Some(ExpressionCategory::Temporary) {
            receiver
        } else {
            self.id(root)
        };
        if self.inputs.typed.expression_category(temporary) == Some(ExpressionCategory::Temporary)
            && self
                .expression_type(root)
                .and_then(|ty| self.rc_payload(ty))
                == Some(payload_ty)
            && self.inputs.typed.expression_falls_through(receiver) != Some(false)
            && self.expression(receiver.expression())
        {
            self.temporary_field_parents.insert(temporary);
            self.migrated = true;
            return Some(descriptor);
        }
        if category == Some(ExpressionCategory::Place)
            && let Some(inner) = self.inputs.typed.rc_operation(self.id(root))
            && inner.kind() == RcOperationKind::Value
            && self.rc_payload(self.c(inner.payload_type())) == Some(payload_ty)
            && self.rc_operation_on_owner(root).is_some()
        {
            self.migrated = true;
            return Some(descriptor);
        }
        if category == Some(ExpressionCategory::Place)
            && self
                .lent_handle_type(root)
                .and_then(|ty| self.rc_payload(ty))
                == Some(payload_ty)
        {
            self.migrated = true;
            return Some(descriptor);
        }
        if category == Some(ExpressionCategory::Place)
            && self
                .inputs
                .move_only_element(root)
                .is_some_and(|element| self.element_operand_place(&element, None))
            && self
                .expression_type(root)
                .and_then(|ty| self.rc_payload(ty))
                == Some(payload_ty)
        {
            self.migrated = true;
            return Some(descriptor);
        }
        let owner = category == Some(ExpressionCategory::Place)
            && matches!(node.payload(), Expression::Name)
            && self.reference(root).is_some_and(|symbol| {
                self.known.contains(&symbol)
                    && match self.inputs.typed.non_null_use(receiver) {
                        None => {
                            (matches!(
                                self.parameter_mode(symbol),
                                None | Some(ParameterMode::Value | ParameterMode::Borrow)
                            ) || self.inputs.lends_exclusive_storage(symbol))
                                && self
                                    .symbol_type(symbol)
                                    .is_some_and(|ty| self.rc_payload(ty) == Some(payload_ty))
                        }
                        Some(fact) => {
                            fact.symbol() == symbol
                                && self.view_symbols.contains(&symbol)
                                && self.rc_payload(self.c(fact.narrowed_type())) == Some(payload_ty)
                        }
                    }
            });
        owner.then_some(descriptor)
    }

    pub(in crate::ssa::refine::subset) fn rc_operation(
        &mut self,
        expression: ExpressionId,
    ) -> bool {
        self.migrated = true;
        if let Some(receiver) = self
            .inputs
            .non_completing_projection_receiver(self.id(expression))
        {
            return self.expression(receiver);
        }
        self.rc_operation_on_owner(expression)
            .is_some_and(|descriptor| match descriptor.kind() {
                RcOperationKind::Share => true,
                RcOperationKind::Value => {
                    let payload = self.c(descriptor.payload_type());
                    self.storage_type(payload)
                        && self.copyability_of(payload) == Copyability::Copyable
                }
            })
    }

    pub(in crate::ssa::refine::subset) fn rc_value_owner(
        &mut self,
        receiver: ExpressionId,
    ) -> Option<UnitTypeId> {
        self.migrated = true;
        let descriptor = self.rc_operation_on_owner(self.ungrouped(receiver))?;
        let payload = self.c(descriptor.payload_type());
        (descriptor.kind() == RcOperationKind::Value
            && (self.class(payload) || self.rc_inline_payload_signature(payload).is_some()))
        .then_some(payload)
    }

    fn rc_inline_payload_signature(&self, payload: UnitTypeId) -> Option<&UnitNominalSignature> {
        let (nominal, arguments) = self.value_signature(payload)?;
        (arguments.is_empty() && self.move_value_class(payload)).then_some(nominal)
    }

    pub(in crate::ssa::refine::subset) fn rc_inline_payload_field(
        &self,
        payload: UnitTypeId,
        field: UnitSymbolId,
    ) -> bool {
        self.rc_inline_payload_signature(payload)
            .is_some_and(|nominal| {
                nominal
                    .fields()
                    .iter()
                    .any(|candidate| candidate.symbol() == field)
            })
    }

    pub(in crate::ssa::refine::subset) fn borrowed_rc_payload(
        &mut self,
        call: ExpressionId,
        value: ExpressionId,
        parameter: UnitTypeId,
    ) -> bool {
        if self.copyability_of(parameter) != Copyability::MoveOnly || !self.storage_type(parameter)
        {
            return false;
        }
        let root = self.ungrouped(value);
        let Some(descriptor) = self.rc_operation_on_owner(root) else {
            return false;
        };
        let ok = descriptor.kind() == RcOperationKind::Value
            && self.c(descriptor.payload_type()) == parameter
            && self.expression_type(root) == Some(parameter)
            && (self.inputs.owned.loans().iter().any(|loan| {
                loan.call() == self.id(call)
                    && (loan.argument() == self.id(value) || loan.argument() == self.id(root))
                    && loan.kind() == LoanKind::Shared
            }) || self.inputs.owned.receiver_facts().iter().any(|fact| {
                fact.call() == self.id(call)
                    && matches!(
                        fact.source(),
                        lang_frontend::type_checking::UnitCallReceiverOrigin::Expression(expr)
                            if expr == self.id(value) || expr == self.id(root)
                    )
                    && fact.kind()
                        == lang_frontend::ownership_checking::UnitReceiverOwnershipKind::SharedLoan
            }) || self
                .inputs
                .shared_display_receiver(self.id(call), self.id(value))
                .is_some());
        self.migrated |= ok;
        ok
    }

    /// A scalar subject compared by value, an integer subject tested for Range membership,
    /// or a Copyable enum subject tested for its case. A value-context `when` needs `else`
    /// unless the subject is an enum, whose closed domain the frontend proved covered.
    pub(in crate::ssa::refine::subset) fn subject_when(
        &mut self,
        control: ExpressionId,
        ty: UnitTypeId,
        subject: ExpressionId,
        entries: &[WhenEntry],
    ) -> bool {
        self.migrated = true;
        let Some(subject_type) = self
            .inputs
            .owned_active_enum_when_subject(subject)
            .map(|(root, _)| root)
            .or_else(|| self.expression_type(subject))
        else {
            return false;
        };
        let copy_enum = self.enum_type(subject_type);
        let move_enum = self.box_enum_type(subject_type);
        let tagged = copy_enum || move_enum;
        let string = self.string(subject_type);
        let nullable_string = self.inputs.is_nullable_string(subject_type);
        let character = self.kind(subject_type) == Some(&UnitTypeKind::Builtin(BuiltinType::Char));
        let floating = matches!(
            self.kind(subject_type),
            Some(UnitTypeKind::Builtin(builtin))
                if crate::ssa::lowering_support::is_float_builtin(*builtin)
        );
        // SPEC-0954：可空 Copyable 标量主体按存在位分支，null 与等值 selector 共用同一 CFG。
        // SPEC-1194：可空 Copyable `enum class` 主体复用同一 CopyableNullable CFG。
        let nullable_copy_enum_inner = self
            .inputs
            .nullable_copyable_enum_inner(subject)
            .filter(|inner| self.enum_type(*inner));
        // SPEC-1341：可空 MoveOnly `enum class` 主体先按存在位与判别式快照为标签。
        let nullable_move_enum_inner = self
            .inputs
            .nullable_move_enum_inner(subject)
            .filter(|inner| self.box_enum_type(*inner));
        let nullable_enum_inner = nullable_copy_enum_inner.or(nullable_move_enum_inner);
        // SPEC-1197：Copyable `value class` 与可空 `value class?` 复用结构相等分支。
        let copy_value_class = self.inputs.copyable_value_class_type(subject_type);
        let nullable_copy_vc_inner = self.inputs.nullable_copyable_value_class_inner(subject);
        let nullable_inner = self
            .inputs
            .nullable_scalar_inner(subject)
            .or(nullable_copy_enum_inner)
            .or(nullable_copy_vc_inner);
        let nullable_scalar = nullable_inner.is_some();
        let nullable_enum = nullable_enum_inner.is_some();
        let nullable_boolean = nullable_inner.is_some_and(|inner| {
            self.kind(inner) == Some(&UnitTypeKind::Builtin(BuiltinType::Boolean))
        });
        let control = self.id(control);
        let closed_after = self.inputs.typed.when_closed_after(control);
        let Some(entries) = entries.get(..closed_after.unwrap_or(entries.len())) else {
            return false;
        };
        let tested = self
            .inputs
            .tested_when_subject(control.expression(), subject);
        let borrowed_subject = move_enum
            .then(|| self.borrowed_enum_subject_active(subject, subject_type))
            .flatten();
        let subject_ok = if let Some(field) = tested {
            self.tested_field_read(subject, field.ty)
        } else if string || nullable_string {
            self.string_when_subject(subject)
        } else if borrowed_subject.is_some() {
            true
        } else if move_enum {
            self.move_enum_when_subject(control, subject, subject_type, entries)
        } else if nullable_move_enum_inner.is_some() {
            self.storage_type(subject_type)
                && self.nullable_move_enum_when_subject(subject, subject_type)
        } else {
            (self.scalar(subject_type)
                || character
                || floating
                || copy_enum
                || copy_value_class
                || nullable_scalar)
                && self.expression(subject)
        };
        let has_else = entries.iter().any(|entry| entry.else_span.is_some());
        let boolean_exhaustive = (nullable_boolean && closed_after.is_some())
            || (nullable_enum && closed_after.is_some())
            || matches!(
                self.kind(subject_type),
                Some(lang_frontend::type_checking::UnitTypeKind::Builtin(
                    lang_frontend::type_checking::BuiltinType::Boolean
                ))
            ) && (closed_after.is_some() || self.boolean_two_arms(entries));
        let nullable_enum_exhaustive = closed_after.is_some() && nullable_enum_inner.is_some();
        if !subject_ok
            || !(self.unit(ty)
                || has_else
                || tagged
                || boolean_exhaustive
                || tested.is_some() && closed_after.is_some()
                || nullable_enum_exhaustive)
        {
            return false;
        }
        // Each arm tail of a callable result is formed as a concrete callable (SPEC-1362).
        let callable = self.view_or_function(ty);
        let mut can_reach_entry = true;
        let narrowed = nullable_string
            .then(|| {
                self.inputs
                    .string_when_else_borrow(self.ungrouped(subject), entries)
            })
            .flatten();
        if narrowed.is_some() {
            self.note_owner_tails(ty, entries.iter().map(|entry| entry.body));
        }
        entries.iter().enumerate().all(|(index, entry)| {
            if !can_reach_entry {
                return true;
            }
            let saved = self.view_symbols.clone();
            let mut can_match = entry.else_span.is_some();
            let selector_count = self
                .inputs
                .typed
                .when_final_selector_count(control, index)
                .unwrap_or(entry.conditions.len());
            let conditions_ok = entry.else_span.is_some() == entry.conditions.is_empty()
                && entry
                    .conditions
                    .iter()
                    .take(selector_count)
                    .enumerate()
                    .all(|(alternative, condition)| {
                        if !can_reach_entry {
                            return true;
                        }
                        let ok = match condition {
                            _ if tested.is_some() => tested
                                .is_some_and(|field| self.tested_field_condition(field, condition)),
                            WhenCondition::Expression(condition) if string || nullable_string => {
                                self.string_when_candidate(*condition, nullable_string)
                            }
                            WhenCondition::Expression(condition) if tagged => {
                                self.case_value_condition(*condition, subject_type)
                                    || copy_enum && self.enum_candidate(*condition, subject_type)
                                    || move_enum
                                        && self.owner_candidate(subject, *condition, subject_type)
                            }
                            WhenCondition::Expression(condition) if nullable_enum => {
                                matches!(
                                self.inputs.copyable_when_selector(*condition),
                                Some(crate::ssa::refine::nullable_when::CopyableWhenSelector::Null)
                            ) || nullable_copy_enum_inner
                                    .is_some_and(|inner| self.enum_candidate(*condition, inner))
                                    || nullable_move_enum_inner.is_some_and(|inner| {
                                        self.case_value_condition(*condition, inner)
                                    })
                            }
                            WhenCondition::Expression(condition) if nullable_scalar => {
                                self.inputs.copyable_when_selector(*condition).is_some()
                                    || nullable_inner.is_some_and(|inner| {
                                        if self.enum_type(inner) {
                                            self.enum_candidate(*condition, inner)
                                        } else {
                                            self.compared_candidate(*condition, inner)
                                        }
                                    })
                            }
                            WhenCondition::Expression(condition) => {
                                self.compared_candidate(*condition, subject_type)
                            }
                            WhenCondition::Contains { expression, .. } => self
                                .when_membership(
                                    (control, index, alternative),
                                    subject,
                                    subject_type,
                                    condition,
                                )
                                .unwrap_or_else(|| {
                                    let range_subject = if nullable_scalar {
                                        nullable_inner.filter(|inner| self.integer_type(*inner))
                                    } else {
                                        (!tagged && !floating && !string && !nullable_string)
                                            .then_some(subject_type)
                                    };
                                    range_subject.is_some_and(|target| {
                                        self.range_condition(*expression, target)
                                    })
                                }),
                            WhenCondition::TypeTest { type_ref, .. } => {
                                (tagged && self.type_test_target(*type_ref, subject_type))
                                    || nullable_enum_inner.is_some_and(|inner| {
                                        self.type_test_target(*type_ref, inner)
                                    })
                            }
                        };
                        if let WhenCondition::Expression(expression)
                        | WhenCondition::Contains { expression, .. } = condition
                            && self
                                .inputs
                                .typed
                                .expression_falls_through(self.id(*expression))
                                == Some(false)
                        {
                            can_reach_entry = false;
                        } else {
                            can_match = true;
                        }
                        ok
                    });
            if let Some(borrow) = &narrowed
                && borrow.narrowed_arms.contains(&index)
            {
                self.view_symbols.insert(borrow.symbol);
            }
            let ok = conditions_ok
                && (!can_match
                    || if callable {
                        self.callable_branch_statement(entry.body)
                    } else {
                        self.statement(entry.body)
                    });
            self.view_symbols = saved;
            ok
        })
    }

    fn nullable_move_enum_when_subject(
        &mut self,
        subject: ExpressionId,
        subject_type: UnitTypeId,
    ) -> bool {
        let leaf = self.ungrouped(subject);
        if let Ok(node) = self.inputs.parsed.ast().expressions().get(leaf)
            && matches!(node.payload(), Expression::Name)
            && let Some(symbol) = self.reference(leaf)
            && self.known.contains(&symbol)
            && self.symbol_type(symbol) == Some(subject_type)
            && (matches!(
                self.parameter_mode(symbol),
                Some(ParameterMode::Borrow | ParameterMode::Inout)
            ) || self.for_borrowed.contains(&symbol))
        {
            return true;
        }
        self.expression(subject)
    }

    fn move_enum_when_subject(
        &mut self,
        control: UnitExpressionId,
        subject: ExpressionId,
        subject_type: UnitTypeId,
        entries: &[WhenEntry],
    ) -> bool {
        let mut operands = Vec::new();
        let mut current = subject;
        loop {
            let Ok(node) = self.inputs.parsed.ast().expressions().get(current) else {
                return false;
            };
            operands.push(current);
            match node.payload() {
                Expression::Group { expression } => current = *expression,
                Expression::Name => break,
                _ => return self.temporary_enum_operand(subject),
            }
        }
        let Some(symbol) = self.reference(current) else {
            return false;
        };
        if !self.known.contains(&symbol)
            || !matches!(
                self.parameter_mode(symbol),
                None | Some(ParameterMode::Value)
            )
            || self.symbol_type(symbol) != Some(subject_type)
            || !(if self.inputs.owned_active_enum_when_subject(subject)
                == Some((subject_type, symbol))
            {
                self.plain(subject) && self.name(subject)
            } else {
                self.expression(subject)
            })
        {
            return false;
        }
        let snapshot_tag = operands.iter().any(|&operand| {
            let point =
                lang_frontend::ownership_checking::UnitDropPoint::AfterExpression(self.id(operand));
            self.inputs.owned.drops().iter().any(|fact| {
                fact.point() == point
                    && fact.target()
                        == lang_frontend::ownership_checking::UnitDropTarget::Named(symbol)
            })
        });
        !snapshot_tag
            || entries.iter().enumerate().all(|(index, entry)| {
                let selectors = self
                    .inputs
                    .typed
                    .when_final_selector_count(control, index)
                    .unwrap_or(entry.conditions.len());
                entry.conditions.iter().take(selectors).all(|condition| {
                    matches!(condition, WhenCondition::TypeTest { .. })
                        || matches!(
                            condition,
                            WhenCondition::Expression(expression)
                                if self.case_value_condition(*expression, subject_type)
                        )
                })
            })
    }

    fn boolean_two_arms(&self, entries: &[WhenEntry]) -> bool {
        let ast = self.inputs.parsed.ast().expressions();
        let pair = |left: ExpressionId, right: ExpressionId| {
            matches!(
                (
                    ast.get(left).map(|n| n.payload()),
                    ast.get(right).map(|n| n.payload())
                ),
                (
                    Ok(Expression::Literal(
                        lang_frontend::parser::LiteralKind::Boolean(a)
                    )),
                    Ok(Expression::Literal(
                        lang_frontend::parser::LiteralKind::Boolean(b)
                    ))
                ) if a != b
            )
        };
        match entries {
            [first, second] if first.else_span.is_none() && second.else_span.is_none() => {
                match (first.conditions.as_slice(), second.conditions.as_slice()) {
                    ([WhenCondition::Expression(left)], [WhenCondition::Expression(right)]) => {
                        pair(*left, *right)
                    }
                    _ => false,
                }
            }
            [only] if only.else_span.is_none() => match only.conditions.as_slice() {
                [
                    WhenCondition::Expression(left),
                    WhenCondition::Expression(right),
                ] => pair(*left, *right),
                _ => false,
            },
            _ => false,
        }
    }

    fn string_when_subject(&mut self, expression: ExpressionId) -> bool {
        if let Some(ty) = self.inputs.string_field_subject(expression) {
            return self.tested_field_read(expression, ty);
        }
        let Ok(node) = self.inputs.parsed.ast().expressions().get(expression) else {
            return false;
        };
        match node.payload() {
            Expression::Group { expression } => self.string_when_subject(*expression),
            Expression::Name
                if self.reference(expression).is_some_and(|symbol| {
                    self.known.contains(&symbol)
                        && (self.parameter_mode(symbol) == Some(ParameterMode::Borrow)
                            || self.for_borrowed.contains(&symbol))
                }) || self.inout_string_name(expression) =>
            {
                true
            }
            Expression::Member { .. } | Expression::Index { .. } => false,
            _ => self.expression(expression),
        }
    }

    /// `inout` 的 `String` 或 `String?` 形参：`when` 在比较期间经它的独占借用只读重借。
    fn inout_string_name(&self, expression: ExpressionId) -> bool {
        self.reference(expression).is_some_and(|symbol| {
            self.parameter_mode(symbol) == Some(ParameterMode::Inout)
                && self.known.contains(&symbol)
                && self
                    .expression_type(expression)
                    .is_some_and(|ty| self.text_type(ty))
                && self
                    .symbol_type(symbol)
                    .is_some_and(|ty| self.expression_type(expression) == Some(ty))
        })
    }

    /// `String` 或 `String?`；二者用同一相等比较。
    fn text_type(&self, ty: UnitTypeId) -> bool {
        self.string(ty) || self.inputs.is_nullable_string(ty)
    }

    fn string_when_candidate(&mut self, expression: ExpressionId, nullable: bool) -> bool {
        let expression = self.ungrouped(expression);
        let Ok(node) = self.inputs.parsed.ast().expressions().get(expression) else {
            return false;
        };
        match node.payload() {
            Expression::Literal(lang_frontend::parser::LiteralKind::Null) => nullable,
            // 任何共享借用的名称（形参、循环变量、`borrow val`）与自有局部都可在比较期间直接借用。
            Expression::Name | Expression::Member { .. }
                if let Some(ty) = self.inputs.string_field_subject(expression) =>
            {
                self.tested_field_read(expression, ty)
            }
            Expression::Name => {
                self.borrowed_string_name(expression)
                    || self.inout_string_name(expression)
                    || (self
                        .inputs
                        .typed
                        .non_null_use(self.id(expression))
                        .is_none()
                        && self.reference(expression).is_some_and(|symbol| {
                            let nullable = self
                                .symbol_type(symbol)
                                .is_some_and(|ty| self.inputs.is_nullable_string(ty));
                            symbol.source_unit() == self.inputs.source_unit
                                && (self.parameter_mode(symbol) == Some(ParameterMode::Value)
                                    || nullable
                                        && self.known.contains(&symbol)
                                        && self.parameter_mode(symbol)
                                            == Some(ParameterMode::Borrow)
                                    || self
                                        .inputs
                                        .owned
                                        .formed_owned_locals()
                                        .binary_search(&symbol)
                                        .is_ok())
                                && self
                                    .symbol_type(symbol)
                                    .is_some_and(|ty| self.text_type(ty))
                        }))
            }
            Expression::String { .. } => self.expression(expression),
            Expression::Call { .. }
            | Expression::If { .. }
            | Expression::When { .. }
            | Expression::Binary {
                operator:
                    lang_frontend::parser::BinaryOperator::Add
                    | lang_frontend::parser::BinaryOperator::Elvis,
                ..
            } => {
                self.expression_type(expression)
                    .is_some_and(|ty| self.text_type(ty))
                    && self.expression(expression)
            }
            _ if self
                .inputs
                .typed
                .expression_falls_through(self.id(expression))
                == Some(false) =>
            {
                self.expression(expression)
            }
            _ => false,
        }
    }

    fn range_condition(&mut self, range: ExpressionId, subject_type: UnitTypeId) -> bool {
        let Some(operation) = self
            .inputs
            .typed
            .integer_range_operation(self.id(range))
            .copied()
        else {
            let types = self.inputs.typed.types();
            let expected = if types.builtin(BuiltinType::Int) == Some(subject_type) {
                BuiltinType::IntRange
            } else if types.builtin(BuiltinType::Long) == Some(subject_type) {
                BuiltinType::LongRange
            } else {
                return false;
            };
            return self
                .expression_type(range)
                .zip(types.builtin(expected))
                .is_some_and(|(actual, expected)| actual == expected)
                && self.expression(range);
        };
        matches!(
            operation.kind(),
            IntegerRangeOperationKind::Inclusive | IntegerRangeOperationKind::Exclusive
        ) && self.integer_type(subject_type)
            && self.c(operation.left_type()) == subject_type
            && self.c(operation.right_type()) == subject_type
            && operation.left().source_unit() == self.inputs.source_unit
            && operation.right().source_unit() == self.inputs.source_unit
            && self.expression(operation.left().expression())
            && (self.inputs.typed.expression_falls_through(operation.left()) == Some(false)
                || self.expression(operation.right().expression()))
    }
}
