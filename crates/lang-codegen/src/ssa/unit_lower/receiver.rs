//! Instance receiver entry binding 与 `this` 的基础 lowering。
use lang_frontend::{
    ast::ExpressionId,
    name_resolution::UnitSymbolId,
    ownership_checking::{UnitReceiverOwnershipKind, UnitReceiverOwnershipTarget},
    source::Span,
    type_checking::{
        Copyability, NominalKind, ParameterMode, UnitCallDescriptor, UnitCallReceiverOrigin,
        UnitExpressionId, UnitTypeId, UnitTypeKind,
    },
};

use super::{
    LoweredValue, UnitExpressionLowerer, lowering_error, require_value, resolve_concrete_type,
};
use crate::ssa::{
    LoweringError, LoweringErrorKind,
    model::{
        EntityId, EntityType, LoanId, LoanKind, Operation, Origin, PlaceAccess, PlaceId, SsaTypeId,
    },
};

pub(super) struct LoweredReceiver {
    pub(super) entity: EntityId,
    pub(super) created_loans: Vec<(LoanId, Span)>,
    pub(super) writeback: Option<ReceiverWriteback>,
}

pub(super) struct ReceiverWriteback {
    pub(super) symbol: UnitSymbolId,
    pub(super) place: PlaceId,
    pub(super) target: SsaTypeId,
    pub(super) original: crate::ssa::model::ValueId,
    pub(super) span: Span,
    pub(super) kind: ReceiverWritebackKind,
}

#[derive(Clone, Copy)]
pub(super) enum ReceiverWritebackKind {
    Copyable,
    MoveOnly,
}

impl UnitExpressionLowerer<'_> {
    /// A present descriptor with no lowered receiver means evaluation terminated.
    pub(super) fn lower_call_receiver(
        &mut self,
        call: UnitExpressionId,
        descriptor: &UnitCallDescriptor,
        span: Span,
    ) -> Result<Option<LoweredReceiver>, LoweringError> {
        let Some(receiver) = descriptor.receiver() else {
            if self.owned.receiver_fact(call).is_some()
                || self.owned.conditional_receiver_delivery(call).is_some()
            {
                return Err(lowering_error(LoweringErrorKind::MissingFact, span));
            }
            return Ok(None);
        };
        let fact = self.owned.receiver_fact(call);
        let conditional = self
            .owned
            .conditional_receiver_deliveries()
            .iter()
            .copied()
            .filter(|fact| fact.call() == call)
            .collect::<Vec<_>>();
        match (fact, conditional.as_slice()) {
            (None, [conditional]) => {
                return self.lower_conditional_this_receiver(descriptor, *conditional, receiver);
            }
            (Some(_), []) => {}
            (None, []) => return Err(lowering_error(LoweringErrorKind::MissingFact, span)),
            (Some(_), _) | (None, [_, _, ..]) => {
                return Err(lowering_error(LoweringErrorKind::InvalidModel, span));
            }
        }
        let fact = fact.expect("regular receiver fact shape was checked");
        if fact.source() != receiver.origin()
            || fact.receiver_type() != receiver.ty()
            || !receiver_kind_matches(receiver.mode(), fact.kind())
            || fact.is_receiver_reservation() != (receiver.mode() == ParameterMode::Inout)
            || fact
                .activation_point()
                .is_some_and(|activation| activation != call)
            || (receiver.mode() != ParameterMode::Inout && fact.activation_point().is_some())
        {
            return Err(lowering_error(LoweringErrorKind::MissingFact, span));
        }
        let concrete = resolve_concrete_type(
            self.typed,
            receiver.ty(),
            self.substitutions,
            self.static_self,
            fact.begin_span(),
        )?;
        let target = self
            .type_ids
            .get(&concrete)
            .copied()
            .ok_or_else(|| lowering_error(LoweringErrorKind::MissingFact, fact.begin_span()))?;

        if matches!(fact.target(), UnitReceiverOwnershipTarget::This(_)) {
            return self.lower_existing_this_receiver(fact, target);
        }
        let UnitCallReceiverOrigin::Expression(expression) = receiver.origin() else {
            return Err(lowering_error(
                LoweringErrorKind::MissingFact,
                fact.begin_span(),
            ));
        };
        if expression.source_unit() != self.source_unit {
            return Err(lowering_error(
                LoweringErrorKind::MissingFact,
                fact.begin_span(),
            ));
        }
        if fact.kind() == UnitReceiverOwnershipKind::SharedLoan
            && let UnitReceiverOwnershipTarget::Place(place) = fact.target()
            && place.is_root()
            && let leaf =
                self.ungroup_nullable_text_operand(expression.expression(), fact.begin_span())?
            && let Some(field) = self.current_receiver_field(leaf, fact.begin_span())?
        {
            let super::aggregate::CurrentReceiverFieldStorage::Heap { receiver } = field.storage
            else {
                return Err(lowering_error(
                    LoweringErrorKind::UnsupportedNode,
                    fact.begin_span(),
                ));
            };
            let leaf_id = UnitExpressionId::new(self.source_unit, leaf);
            if self
                .typed
                .aggregate_projection(leaf_id)
                .is_none_or(|projection| projection.field() != place.root())
                || field.ssa_type != target
            {
                return Err(lowering_error(
                    LoweringErrorKind::MissingFact,
                    fact.begin_span(),
                ));
            }
            let loan = self.lower_shared_heap_field_loan(
                receiver,
                field.field,
                target,
                fact.begin_span(),
            )?;
            return Ok(Some(LoweredReceiver {
                entity: EntityId::Loan(loan),
                created_loans: vec![(loan, fact.end_span())],
                writeback: None,
            }));
        }
        if fact.kind() == UnitReceiverOwnershipKind::SharedLoan
            && let UnitReceiverOwnershipTarget::Place(place) = fact.target()
            && place.is_root()
            && self.direct_place_symbol(expression.expression(), fact.begin_span())? == place.root()
            && let Some(loan) = self.borrow_bindings.get(&place.root()).copied()
        {
            if self
                .function
                .entity(EntityId::Loan(loan))
                .map(|entity| entity.ty)
                != Some(EntityType::Loan {
                    kind: LoanKind::Shared,
                    target,
                })
            {
                return Err(lowering_error(
                    LoweringErrorKind::MissingFact,
                    fact.begin_span(),
                ));
            }
            return Ok(Some(LoweredReceiver {
                entity: EntityId::Loan(loan),
                created_loans: Vec::new(),
                writeback: None,
            }));
        }

        let lowered = self.lower(expression.expression())?;
        let value = match lowered {
            LoweredValue::Value(value) => value,
            LoweredValue::Diverged => return Ok(None),
            LoweredValue::Unit => {
                return Err(lowering_error(
                    LoweringErrorKind::InvalidModel,
                    fact.begin_span(),
                ));
            }
        };
        match fact.kind() {
            UnitReceiverOwnershipKind::SharedLoan => {
                self.validate_receiver_loan_target(fact.target(), expression, fact.begin_span())?;
                self.begin_receiver_loan(
                    value,
                    target,
                    LoanKind::Shared,
                    fact.begin_span(),
                    fact.end_span(),
                    None,
                )
            }
            UnitReceiverOwnershipKind::ExclusiveLoan => {
                self.validate_receiver_loan_target(fact.target(), expression, fact.begin_span())?;
                let writeback = self.inline_receiver_writeback(
                    concrete,
                    fact.target(),
                    expression.expression(),
                    value,
                    fact.begin_span(),
                )?;
                self.begin_receiver_loan(
                    value,
                    target,
                    LoanKind::Exclusive,
                    fact.begin_span(),
                    fact.end_span(),
                    writeback,
                )
            }
            UnitReceiverOwnershipKind::Copy => Ok(Some(LoweredReceiver {
                entity: EntityId::Value(value),
                created_loans: Vec::new(),
                writeback: None,
            })),
            UnitReceiverOwnershipKind::Move => {
                let UnitReceiverOwnershipTarget::Place(place) = fact.target() else {
                    return Err(lowering_error(
                        LoweringErrorKind::MissingFact,
                        fact.begin_span(),
                    ));
                };
                if !place.is_root() {
                    return Err(lowering_error(
                        LoweringErrorKind::UnsupportedNode,
                        fact.begin_span(),
                    ));
                }
                self.take_owned_binding(place.root(), value, fact.begin_span())?;
                Ok(Some(LoweredReceiver {
                    entity: EntityId::Value(value),
                    created_loans: Vec::new(),
                    writeback: None,
                }))
            }
            UnitReceiverOwnershipKind::Temporary => {
                let UnitReceiverOwnershipTarget::Temporary(target_expression) = fact.target()
                else {
                    return Err(lowering_error(
                        LoweringErrorKind::MissingFact,
                        fact.begin_span(),
                    ));
                };
                if *target_expression != expression {
                    return Err(lowering_error(
                        LoweringErrorKind::MissingFact,
                        fact.begin_span(),
                    ));
                }
                if self.typed.copyability(concrete) == Copyability::MoveOnly {
                    self.take_owned_temporary(value, fact.begin_span())?;
                }
                Ok(Some(LoweredReceiver {
                    entity: EntityId::Value(value),
                    created_loans: Vec::new(),
                    writeback: None,
                }))
            }
        }
    }

    fn lower_conditional_this_receiver(
        &mut self,
        descriptor: &UnitCallDescriptor,
        fact: lang_frontend::ownership_checking::UnitConditionalReceiverDeliveryFact,
        receiver_descriptor: lang_frontend::type_checking::UnitCallReceiverDescriptor,
    ) -> Result<Option<LoweredReceiver>, LoweringError> {
        let current = self
            .current_receiver
            .ok_or_else(|| lowering_error(LoweringErrorKind::MissingFact, fact.delivery_span()))?;
        let concrete = resolve_concrete_type(
            self.typed,
            fact.receiver_type(),
            self.substitutions,
            self.static_self,
            fact.delivery_span(),
        )?;
        let valid_template = matches!(
            self.typed.types().get(fact.receiver_type()),
            Some(UnitTypeKind::StaticSelf(interface))
                if matches!(
                    self.typed.types().get(*interface),
                    Some(UnitTypeKind::Nominal { declaration, .. })
                        if *declaration == fact.owner()
                )
        );
        if !valid_template
            || descriptor.target() != fact.target()
            || receiver_descriptor.origin() != fact.source()
            || receiver_descriptor.mode() != ParameterMode::Value
            || receiver_descriptor.ty() != fact.receiver_type()
            || current.owner != fact.owner()
            || current.mode != ParameterMode::Value
            || current.template_ty != fact.receiver_type()
            || current.ty != concrete
            || current.origin != fact.receiver_origin()
        {
            return Err(lowering_error(
                LoweringErrorKind::MissingFact,
                fact.delivery_span(),
            ));
        }
        self.require_conditional_receiver_drop_obligation(
            fact.owner(),
            fact.receiver_type(),
            concrete,
            fact.receiver_origin(),
        )?;
        let EntityId::Value(value) = current.entity else {
            return Err(lowering_error(
                LoweringErrorKind::InvalidModel,
                fact.delivery_span(),
            ));
        };
        match self.typed.copyability(concrete) {
            Copyability::Copyable => {}
            Copyability::MoveOnly => {
                if !self.supports_control_prefix(
                    self.parsed
                        .ast()
                        .expressions()
                        .get(fact.call().expression())
                        .map_err(|_| {
                            lowering_error(LoweringErrorKind::MissingFact, fact.receiver_origin())
                        })?
                        .span(),
                ) {
                    self.consumed_receiver = Some(current.into());
                    self.current_receiver = None;
                }
            }
            Copyability::Unknown | Copyability::Error => {
                return Err(lowering_error(
                    LoweringErrorKind::InvalidModel,
                    fact.delivery_span(),
                ));
            }
        }
        Ok(Some(LoweredReceiver {
            entity: EntityId::Value(value),
            created_loans: Vec::new(),
            writeback: None,
        }))
    }

    fn lower_existing_this_receiver(
        &mut self,
        fact: &lang_frontend::ownership_checking::UnitReceiverOwnershipFact,
        target: crate::ssa::model::SsaTypeId,
    ) -> Result<Option<LoweredReceiver>, LoweringError> {
        let receiver = self
            .current_receiver
            .ok_or_else(|| lowering_error(LoweringErrorKind::MissingFact, fact.begin_span()))?;
        let UnitReceiverOwnershipTarget::This(owner) = fact.target() else {
            return Err(lowering_error(
                LoweringErrorKind::MissingFact,
                fact.begin_span(),
            ));
        };
        if *owner != receiver.owner || self.type_ids.get(&receiver.ty).copied() != Some(target) {
            return Err(lowering_error(
                LoweringErrorKind::MissingFact,
                fact.begin_span(),
            ));
        }
        match (fact.kind(), receiver.entity) {
            (UnitReceiverOwnershipKind::SharedLoan, EntityId::Value(value))
                if receiver.mode == ParameterMode::Value =>
            {
                self.begin_receiver_loan(
                    value,
                    target,
                    LoanKind::Shared,
                    fact.begin_span(),
                    fact.end_span(),
                    None,
                )
            }
            (UnitReceiverOwnershipKind::SharedLoan, EntityId::Loan(loan)) => {
                match self
                    .function
                    .entity(EntityId::Loan(loan))
                    .map(|entity| entity.ty)
                {
                    Some(EntityType::Loan {
                        kind: LoanKind::Shared,
                        target: actual,
                    }) if actual == target => Ok(Some(LoweredReceiver {
                        entity: EntityId::Loan(loan),
                        created_loans: Vec::new(),
                        writeback: None,
                    })),
                    _ => Err(lowering_error(
                        LoweringErrorKind::UnsupportedNode,
                        fact.begin_span(),
                    )),
                }
            }
            (UnitReceiverOwnershipKind::Copy, EntityId::Value(value))
                if receiver.mode == ParameterMode::Value =>
            {
                Ok(Some(LoweredReceiver {
                    entity: EntityId::Value(value),
                    created_loans: Vec::new(),
                    writeback: None,
                }))
            }
            (UnitReceiverOwnershipKind::Move, EntityId::Value(value))
                if receiver.mode == ParameterMode::Value =>
            {
                // 专用路径等参数完成后提交；参数退出可消费 Phase 3 的 This drop。
                if !self.supports_control_prefix(
                    self.parsed
                        .ast()
                        .expressions()
                        .get(fact.call().expression())
                        .map_err(|_| {
                            lowering_error(LoweringErrorKind::MissingFact, fact.begin_span())
                        })?
                        .span(),
                ) || !matches!(fact.source(), UnitCallReceiverOrigin::ImplicitThis(_))
                {
                    self.consumed_receiver = Some(receiver.into());
                    self.current_receiver = None;
                }
                Ok(Some(LoweredReceiver {
                    entity: EntityId::Value(value),
                    created_loans: Vec::new(),
                    writeback: None,
                }))
            }
            _ => Err(lowering_error(
                LoweringErrorKind::UnsupportedNode,
                fact.begin_span(),
            )),
        }
    }

    pub(super) fn lower_this_borrow_argument(
        &mut self,
        owner: lang_frontend::name_resolution::DeclarationId,
        argument: ExpressionId,
        target: SsaTypeId,
        begin_span: Span,
        end_span: Span,
    ) -> Result<(LoanId, bool, Span), LoweringError> {
        let receiver = self
            .current_receiver
            .ok_or_else(|| lowering_error(LoweringErrorKind::MissingFact, begin_span))?;
        if owner != receiver.owner
            || self.type_ids.get(&receiver.ty).copied() != Some(target)
            || !self.is_this_expression(argument, begin_span)?
        {
            return Err(lowering_error(LoweringErrorKind::MissingFact, begin_span));
        }
        let lowered = match receiver.entity {
            EntityId::Value(value) if receiver.mode == ParameterMode::Value => self
                .begin_receiver_loan(value, target, LoanKind::Shared, begin_span, end_span, None)?,
            EntityId::Loan(loan) => match self
                .function
                .entity(receiver.entity)
                .map(|entity| entity.ty)
            {
                Some(EntityType::Loan {
                    kind: LoanKind::Shared,
                    target: actual,
                }) if actual == target => return Ok((loan, false, end_span)),
                _ => return Err(lowering_error(LoweringErrorKind::MissingFact, begin_span)),
            },
            _ => return Err(lowering_error(LoweringErrorKind::MissingFact, begin_span)),
        }
        .ok_or_else(|| lowering_error(LoweringErrorKind::MissingFact, begin_span))?;
        let EntityId::Loan(loan) = lowered.entity else {
            return Err(lowering_error(LoweringErrorKind::InvalidModel, begin_span));
        };
        Ok((loan, true, end_span))
    }

    fn begin_receiver_loan(
        &mut self,
        value: crate::ssa::model::ValueId,
        target: crate::ssa::model::SsaTypeId,
        kind: LoanKind,
        begin_span: Span,
        end_span: Span,
        writeback: Option<(UnitSymbolId, ReceiverWritebackKind)>,
    ) -> Result<Option<LoweredReceiver>, LoweringError> {
        let (_, places) = self
            .function
            .append_instruction(
                self.block,
                Operation::RootPlace { owner: value },
                vec![EntityType::Place(target)],
                Origin::Source(begin_span),
            )
            .map_err(|_| lowering_error(LoweringErrorKind::InvalidModel, end_span))?;
        let EntityId::Place(place) = places[0] else {
            return Err(lowering_error(LoweringErrorKind::InvalidModel, end_span));
        };
        let writeback = writeback.map(|(symbol, kind)| ReceiverWriteback {
            symbol,
            place,
            target,
            original: value,
            span: end_span,
            kind,
        });
        if kind == LoanKind::Exclusive {
            // Phase 3 已保护 reservation；这里只地址化已求值 receiver，不提前建立独占。
            // Place 与原 owner 经 pending slots 跨参数 CFG，调用入口不会重求值 receiver。
            return Ok(Some(LoweredReceiver {
                entity: EntityId::Place(place),
                created_loans: Vec::new(),
                writeback,
            }));
        }
        let (_, loans) = self
            .function
            .append_instruction(
                self.block,
                Operation::BorrowBegin { place, kind },
                vec![EntityType::Loan { kind, target }],
                Origin::Source(begin_span),
            )
            .map_err(|_| lowering_error(LoweringErrorKind::InvalidModel, end_span))?;
        let EntityId::Loan(loan) = loans[0] else {
            return Err(lowering_error(LoweringErrorKind::InvalidModel, end_span));
        };
        Ok(Some(LoweredReceiver {
            entity: EntityId::Loan(loan),
            created_loans: vec![(loan, end_span)],
            writeback,
        }))
    }

    pub(super) fn activate_call_receiver(
        &mut self,
        call: UnitExpressionId,
        receiver: &mut LoweredReceiver,
        span: Span,
    ) -> Result<(), LoweringError> {
        let Some(fact) = self.owned.receiver_fact(call) else {
            // Conditional Value receiver 没有普通 receiver fact，也没有 reservation。
            if matches!(receiver.entity, EntityId::Place(_)) {
                return Err(lowering_error(LoweringErrorKind::MissingFact, span));
            }
            return Ok(());
        };
        if !fact.is_receiver_reservation() {
            if matches!(receiver.entity, EntityId::Place(_)) {
                return Err(lowering_error(LoweringErrorKind::MissingFact, span));
            }
            return Ok(());
        }
        if fact.kind() != UnitReceiverOwnershipKind::ExclusiveLoan
            || fact.activation_point() != Some(call)
        {
            return Err(lowering_error(LoweringErrorKind::MissingFact, span));
        }
        let EntityId::Place(place) = receiver.entity else {
            return Err(lowering_error(LoweringErrorKind::MissingFact, span));
        };
        let Some(EntityType::Place(target)) = self
            .function
            .entity(receiver.entity)
            .map(|entity| entity.ty)
        else {
            return Err(lowering_error(LoweringErrorKind::MissingFact, span));
        };
        let (_, loans) = self
            .function
            .append_instruction(
                self.block,
                Operation::BorrowBegin {
                    place,
                    kind: LoanKind::Exclusive,
                },
                vec![EntityType::Loan {
                    kind: LoanKind::Exclusive,
                    target,
                }],
                Origin::Source(fact.begin_span()),
            )
            .map_err(|_| lowering_error(LoweringErrorKind::InvalidModel, span))?;
        let EntityId::Loan(loan) = loans[0] else {
            return Err(lowering_error(LoweringErrorKind::InvalidModel, span));
        };
        receiver.entity = EntityId::Loan(loan);
        receiver.created_loans.push((loan, fact.end_span()));
        Ok(())
    }

    fn inline_receiver_writeback(
        &self,
        concrete: UnitTypeId,
        target: &UnitReceiverOwnershipTarget,
        expression: ExpressionId,
        value: crate::ssa::model::ValueId,
        span: Span,
    ) -> Result<Option<(UnitSymbolId, ReceiverWritebackKind)>, LoweringError> {
        let Some(UnitTypeKind::Nominal { declaration, .. }) = self.typed.types().get(concrete)
        else {
            return Ok(None);
        };
        let kind = self
            .typed
            .signatures()
            .declaration(*declaration)
            .and_then(|signature| signature.nominal())
            .map(|nominal| nominal.kind())
            .ok_or_else(|| lowering_error(LoweringErrorKind::MissingFact, span))?;
        if !matches!(kind, NominalKind::ValueClass | NominalKind::EnumClass) {
            return Ok(None);
        }
        let kind = match self.typed.copyability(concrete) {
            Copyability::Copyable => ReceiverWritebackKind::Copyable,
            Copyability::MoveOnly => ReceiverWritebackKind::MoveOnly,
            Copyability::Unknown | Copyability::Error => {
                return Err(lowering_error(LoweringErrorKind::MissingFact, span));
            }
        };
        let UnitReceiverOwnershipTarget::Place(place) = target else {
            return Err(lowering_error(LoweringErrorKind::UnsupportedNode, span));
        };
        if !place.is_root() {
            return Err(lowering_error(LoweringErrorKind::UnsupportedNode, span));
        }
        let symbol = self.direct_place_symbol(expression, span)?;
        if symbol != place.root()
            || self.bindings.get(&symbol).copied() != Some(LoweredValue::Value(value))
        {
            return Err(lowering_error(LoweringErrorKind::MissingFact, span));
        }
        Ok(Some((symbol, kind)))
    }

    fn validate_receiver_loan_target(
        &self,
        target: &UnitReceiverOwnershipTarget,
        expression: UnitExpressionId,
        span: Span,
    ) -> Result<(), LoweringError> {
        match target {
            UnitReceiverOwnershipTarget::Place(place) if place.is_root() => {
                let symbol = self.direct_place_symbol(expression.expression(), span)?;
                if symbol == place.root() {
                    Ok(())
                } else {
                    Err(lowering_error(LoweringErrorKind::MissingFact, span))
                }
            }
            UnitReceiverOwnershipTarget::Temporary(target) if *target == expression => Ok(()),
            UnitReceiverOwnershipTarget::Place(_)
            | UnitReceiverOwnershipTarget::Temporary(_)
            | UnitReceiverOwnershipTarget::This(_) => {
                Err(lowering_error(LoweringErrorKind::UnsupportedNode, span))
            }
        }
    }

    pub(super) fn lower_this(
        &mut self,
        expression: ExpressionId,
        span: Span,
    ) -> Result<LoweredValue, LoweringError> {
        let receiver = self
            .current_receiver
            .ok_or_else(|| lowering_error(LoweringErrorKind::MissingFact, span))?;
        let expression = UnitExpressionId::new(self.source_unit, expression);
        let ty = self
            .typed
            .expression_type(expression)
            .ok_or_else(|| lowering_error(LoweringErrorKind::MissingFact, span))?;
        let ty = resolve_concrete_type(self.typed, ty, self.substitutions, self.static_self, span)?;
        if ty != receiver.ty {
            return Err(lowering_error(LoweringErrorKind::MissingFact, span));
        }
        match receiver.entity {
            EntityId::Value(value) => Ok(LoweredValue::Value(value)),
            EntityId::Loan(loan) => {
                if self.typed.copyability(ty) != Copyability::Copyable {
                    return Err(lowering_error(LoweringErrorKind::UnsupportedNode, span));
                }
                let ssa = self
                    .type_ids
                    .get(&ty)
                    .copied()
                    .ok_or_else(|| lowering_error(LoweringErrorKind::MissingFact, span))?;
                let (_, results) = self
                    .function
                    .append_instruction(
                        self.block,
                        Operation::Read {
                            source: PlaceAccess::Loan(loan),
                        },
                        vec![EntityType::Value(ssa)],
                        Origin::Source(span),
                    )
                    .map_err(|_| lowering_error(LoweringErrorKind::InvalidModel, span))?;
                Ok(LoweredValue::Value(require_value(results[0], span)?))
            }
            EntityId::Place(_) => Err(lowering_error(LoweringErrorKind::InvalidModel, span)),
        }
    }
}

const fn receiver_kind_matches(mode: ParameterMode, kind: UnitReceiverOwnershipKind) -> bool {
    matches!(
        (mode, kind),
        (ParameterMode::Borrow, UnitReceiverOwnershipKind::SharedLoan)
            | (
                ParameterMode::Inout,
                UnitReceiverOwnershipKind::ExclusiveLoan
            )
            | (
                ParameterMode::Value,
                UnitReceiverOwnershipKind::Copy
                    | UnitReceiverOwnershipKind::Move
                    | UnitReceiverOwnershipKind::Temporary
            )
    )
}

#[cfg(test)]
mod runtime_slots_tests {
    //! Existing frontend loans retain the outer source-call prefix through inner loops.
    //! Both cases require a real sealed named source and clean frontend gates before lowering.
    use crate::ssa::{
        model::{EntityId, EntityType, Operation, SsaTypeKind},
        unit_lower::lower_scalar_unit_with_entry,
        unit_lower_test_support::{analyze, declaration, parsed},
    };
    use lang_frontend::{
        name_resolution::SourceUnitInput,
        ownership_checking::{UnitCallableOrigin, UnitLoanTarget},
        parser::Expression,
        source::SourceMap,
        type_checking::{
            UnitCallableTarget, UnitExpressionId, UnitTypeKind, standard_environments,
        },
    };

    fn check_existing_frontend_loan_survives_inner_loop(control: &str) {
        let text = format!(
            "package test\nfun identity(index: Int): Int = index\nfun helper(callback: (Int)->Int, count: Int): Int {{ val items = List<Int>(count, callback)\nreturn items[2] }}\nfun entry(): Int {{ val outer = Array<Int>(1, {{ index -> index }})\nfor (value in outer) {{ return helper(identity, if (true) {{ {control}\n3 }} else {{ 3 }}) }}\nreturn 0 }}"
        );
        let mut sources = SourceMap::new();
        let (source, file) = parsed(&mut sources, "test/abi-slot-loop.ko", &text);
        let inputs = [SourceUnitInput::new(
            "root",
            "test/abi-slot-loop.ko",
            source,
            &file,
        )];
        let (name_environment, type_environment) = standard_environments();
        let (names, typed, owned) =
            analyze(&sources, &inputs, &name_environment, &type_environment);
        let identities = file
            .ast()
            .expressions()
            .iter()
            .filter(|(_, node)| {
                matches!(node.payload(), Expression::Name)
                    && &text[node.span().start()..node.span().end()] == "identity"
            })
            .collect::<Vec<_>>();
        assert_eq!(identities.len(), 1);
        let initializer = UnitExpressionId::new(
            names
                .names()
                .references()
                .iter()
                .find(|reference| reference.span() == identities[0].1.span())
                .expect("resolved source identity")
                .source_unit(),
            identities[0].0,
        );
        assert!(matches!(
            typed
                .types()
                .expression_type(initializer)
                .and_then(|ty| typed.types().types().get(ty)),
            Some(UnitTypeKind::Function { .. })
        ));
        assert_eq!(
            owned
                .ownership()
                .callable_origin(initializer)
                .expect("real sealed identity")
                .origin(),
            UnitCallableOrigin::KnownFunction(UnitCallableTarget::Declaration(declaration(
                &names, "test", "identity"
            )))
        );
        assert!(
            owned
                .ownership()
                .loans()
                .iter()
                .any(|loan| loan.argument() == initializer
                    && matches!(loan.target(), UnitLoanTarget::Temporary(owner) if *owner == initializer)),
            "this source-call operand follows its real frontend Temporary LoanFact"
        );
        assert_eq!(
            typed.types().sequential_iterations().len(),
            1,
            "real for facts authorize this existing control-prefix capability"
        );
        let before = typed.types().types().len();
        let (program, _) = lower_scalar_unit_with_entry(
            &sources,
            &inputs,
            &names,
            &type_environment,
            &typed,
            &owned,
            declaration(&names, "test", "entry"),
        )
        .expect("an inner loop control transfer must retain the existing outer call loan");
        let module = &program.modules[0];
        let entry = module
            .functions
            .iter()
            .find(|function| function.name.contains("test.entry"))
            .expect("entry body");
        let addresses = entry
            .instructions
            .iter()
            .filter(|instruction| {
                matches!(instruction.operation, Operation::FunctionAddress { target }
                if module.functions[target.index()].name.contains("test.identity"))
            })
            .collect::<Vec<_>>();
        assert_eq!(
            addresses.len(),
            1,
            "the selected named source address is formed once"
        );
        assert_eq!(
            entry
                .instructions
                .iter()
                .filter(|instruction| matches!(instruction.operation, Operation::DirectCall { .. }))
                .count(),
            1,
            "the callback address remains live until the normal helper call"
        );
        assert_eq!(
            entry
                .instructions
                .iter()
                .filter(|instruction| {
                    let Operation::Drop { owner } = instruction.operation else {
                        return false;
                    };
                    let Some(EntityType::Value(ty)) =
                        entry.entity(EntityId::Value(owner)).map(|e| e.ty)
                    else {
                        return false;
                    };
                    matches!(
                        module.types.get(ty.index()),
                        Some(SsaTypeKind::FunctionPointer { .. })
                    )
                })
                .count(),
            2,
            "both the outer generation lambda and the source-call address owner are cleaned; verifier proves each owner is consumed exactly once"
        );
        crate::llvm::render_verified_program(&program)
            .expect("existing frontend loan reaches verified LLVM");
        assert_eq!(typed.types().types().len(), before);
    }

    #[test]
    fn unit_runtime_existing_frontend_loan_survives_inner_loop_break() {
        check_existing_frontend_loan_survives_inner_loop("while (true) { break }");
    }

    #[test]
    fn unit_runtime_existing_frontend_loan_survives_inner_loop_continue() {
        check_existing_frontend_loan_survives_inner_loop(
            "var step = 0\nwhile (step < 1) { step += 1\ncontinue }",
        );
    }
}
