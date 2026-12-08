//! source-qualified root 与独立一级字段 commit 从已检查的普通 call 契约产生。
use super::{Checker, OwnershipCheckingError, State, UnitOwnershipDeferredFact};
use crate::{
    ast::ExpressionId,
    ownership_checking::{
        OwnershipDeferredReason, OwnershipPrimitiveValueTransfer,
        UnitOwnershipPrimitiveOwnershipPlan, UnitValueDeliveryKind,
    },
    parser::{CallArgument, VariableKind},
    type_checking::{Copyability, OwnershipPrimitiveKind, ParameterMode, UnitTypeId, UnitTypeKind},
};

struct FieldReplaceTarget {
    place: crate::ownership_checking::UnitOwnershipPlace,
    owner_type: UnitTypeId,
    inout_receiver: Option<(crate::type_checking::UnitExpressionId, crate::source::Span)>,
}

impl Checker<'_> {
    pub(super) fn record_ownership_primitive(
        &mut self,
        id: ExpressionId,
        arguments: &[CallArgument],
        state: &State,
    ) -> Result<(), OwnershipCheckingError> {
        let call = self.unit_expression(id);
        let Some(descriptor) = self.typed.diagnostic_ownership_primitive(call) else {
            return Ok(());
        };
        if arguments.len() != 2
            || descriptor.operands()
                != arguments
                    .iter()
                    .map(|argument| self.unit_expression(argument.value))
                    .collect::<Vec<_>>()
                    .as_slice()
        {
            return Err(OwnershipCheckingError::InvalidUnitCall {
                source_unit: self.source_unit.index(),
                expression: id.index(),
            });
        }
        if self.type_has_closure_storage(descriptor.value_type()) {
            self.checker_deferred.push(UnitOwnershipDeferredFact::new(
                call,
                OwnershipDeferredReason::OwnershipPrimitiveClosureTransport,
            ));
            return Ok(());
        }
        if !matches!(
            self.typed.copyability(descriptor.value_type()),
            Copyability::Copyable | Copyability::MoveOnly
        ) || !self.type_has_concrete_storage(descriptor.value_type())
        {
            return Ok(());
        }
        let count = if descriptor.kind() == OwnershipPrimitiveKind::Replace {
            1
        } else {
            2
        };
        if descriptor.kind() == OwnershipPrimitiveKind::Replace
            && let Some(target) =
                self.direct_field_replace_target(arguments[0].value, descriptor.value_type())?
        {
            if state.immutable_captures.contains_key(&target.place.root()) {
                self.checker_deferred.push(UnitOwnershipDeferredFact::new(
                    call,
                    OwnershipDeferredReason::OwnershipPrimitiveClosureTransport,
                ));
                return Ok(());
            }
            let transfer = self.primitive_new_value_transfer(call, descriptor.operands()[1])?;
            self.field_replacements.push(
                crate::ownership_checking::UnitFieldReplaceOwnershipPlan {
                    descriptor,
                    place: target.place,
                    owner_type: target.owner_type,
                    inout_receiver: target.inout_receiver,
                    new_value_transfer: transfer,
                },
            );
            return Ok(());
        }
        let mut places = Vec::new();
        for argument in &arguments[..count] {
            let Some(place) = self.place(argument.value)? else {
                return Ok(());
            };
            if !place.is_root()
                || self.variable_kinds.get(&place.root()) != Some(&VariableKind::Var)
                || self.bindings.contains_key(&place.root())
            {
                return Ok(());
            }
            places.push(place);
        }
        let new_value_transfer = if descriptor.kind() == OwnershipPrimitiveKind::Replace {
            Some(self.primitive_new_value_transfer(call, descriptor.operands()[1])?)
        } else {
            None
        };
        self.ownership_primitives
            .push(UnitOwnershipPrimitiveOwnershipPlan {
                descriptor,
                places,
                new_value_transfer,
            });
        Ok(())
    }

    fn primitive_new_value_transfer(
        &self,
        call: crate::type_checking::UnitExpressionId,
        argument: crate::type_checking::UnitExpressionId,
    ) -> Result<OwnershipPrimitiveValueTransfer, OwnershipCheckingError> {
        let delivery = self
            .value_deliveries
            .iter()
            .rev()
            .find(|delivery| delivery.call() == call && delivery.argument() == argument)
            .ok_or(OwnershipCheckingError::InvalidUnitArgumentType {
                source_unit: self.source_unit.index(),
                expression: argument.expression().index(),
            })?;
        Ok(match delivery.kind() {
            UnitValueDeliveryKind::Copy => OwnershipPrimitiveValueTransfer::Copy,
            UnitValueDeliveryKind::Move => OwnershipPrimitiveValueTransfer::Move,
            UnitValueDeliveryKind::Temporary => OwnershipPrimitiveValueTransfer::Temporary,
        })
    }

    /// This is a structural admission check only. Evaluating the call must
    /// still produce its usual checked loan, delivery and replacement plan.
    pub(super) fn is_explicit_receiver_field_replace(
        &self,
        call: ExpressionId,
    ) -> Result<bool, OwnershipCheckingError> {
        let crate::parser::Expression::Call { arguments, .. } =
            self.parsed.ast().expressions().get(call)?.payload()
        else {
            return Ok(false);
        };
        let [place, _] = arguments.as_slice() else {
            return Ok(false);
        };
        let Some(descriptor) = self.typed.ownership_primitive(self.unit_expression(call)) else {
            return Ok(false);
        };
        if descriptor.kind() != OwnershipPrimitiveKind::Replace
            || self
                .typed
                .expression_falls_through(self.unit_expression(call))
                != Some(true)
            || descriptor.operands()
                != [
                    self.unit_expression(arguments[0].value),
                    self.unit_expression(arguments[1].value),
                ]
        {
            return Ok(false);
        }
        // A later liveness/cleanup pass uses the same classification after
        // the transient checker receiver has been restored. Use only the
        // checked AST/type projection here; ordinary call checking separately
        // verifies exclusive access and produces the replacement plan.
        use crate::type_checking::{UnitAggregateProjectionKind, UnitAggregateProjectionReceiver};
        let mut expression = place.value;
        while let crate::parser::Expression::Group { expression: inner } =
            self.parsed.ast().expressions().get(expression)?.payload()
        {
            expression = *inner;
        }
        let Some(projection) = self
            .typed
            .aggregate_projection(self.unit_expression(expression))
        else {
            return Ok(false);
        };
        let UnitAggregateProjectionReceiver::Expression(receiver) = projection.receiver() else {
            return Ok(false);
        };
        Ok(projection.kind() == UnitAggregateProjectionKind::Field
            && projection.ty() == descriptor.value_type()
            && receiver.source_unit() == self.source_unit
            && self.field_kinds.get(&projection.field()) == Some(&VariableKind::Var)
            && self.expression_is_this(receiver.expression())?)
    }

    fn direct_field_replace_target(
        &self,
        mut argument: ExpressionId,
        value_type: UnitTypeId,
    ) -> Result<Option<FieldReplaceTarget>, OwnershipCheckingError> {
        use crate::{
            parser::Expression,
            type_checking::{
                NominalKind, UnitAggregateProjectionKind, UnitAggregateProjectionReceiver,
            },
        };
        let Some(place) = self.place(argument)? else {
            return Ok(None);
        };
        while let Expression::Group { expression } =
            self.parsed.ast().expressions().get(argument)?.payload()
        {
            argument = *expression;
        }
        let Some(projection) = self
            .typed
            .aggregate_projection(self.unit_expression(argument))
        else {
            return Ok(None);
        };
        let UnitAggregateProjectionReceiver::Expression(receiver) = projection.receiver() else {
            return Ok(None);
        };
        if projection.ty() != value_type
            || projection.kind() != UnitAggregateProjectionKind::Field
            || receiver.source_unit() != self.source_unit
            || self.field_kinds.get(&projection.field()) != Some(&VariableKind::Var)
            || place.element().is_some()
        {
            return Ok(None);
        }
        let (owner_type, inout_receiver) = if self.expression_is_this(receiver.expression())? {
            let Some(current) = self.current_receiver else {
                return Ok(None);
            };
            if current.mode != ParameterMode::Inout
                || !place.is_root()
                || place.root() != projection.field()
            {
                return Ok(None);
            }
            (
                current.ty,
                Some((projection.expression(), current.declaration_span)),
            )
        } else {
            if place.fields() != [projection.field()]
                || !self.variable_kinds.contains_key(&place.root())
                || self.bindings.contains_key(&place.root())
                || !self
                    .names
                    .source_units()
                    .get(place.root().source_unit().index())
                    .is_some_and(|source| {
                        crate::ownership_checking::ownership_primitive::is_local_variable(
                            source.resolution(),
                            place.root().symbol(),
                        )
                    })
                || !self
                    .place(receiver.expression())?
                    .is_some_and(|receiver| receiver.is_root() && receiver.root() == place.root())
            {
                return Ok(None);
            }
            let Some(owner_type) = self.typed.symbol_type(place.root()) else {
                return Ok(None);
            };
            (owner_type, None)
        };
        let Some(UnitTypeKind::Nominal {
            declaration,
            arguments,
        }) = self.typed.types().get(owner_type)
        else {
            return Ok(None);
        };
        let Some(owner) = self
            .typed
            .signatures()
            .declaration(*declaration)
            .and_then(|owner| owner.nominal())
        else {
            return Ok(None);
        };
        if !arguments.is_empty()
            || owner.kind() != NominalKind::Class
            || !owner
                .fields()
                .iter()
                .any(|field| field.symbol() == projection.field() && field.ty() == value_type)
            || self.typed.expression_type(receiver) != Some(owner_type)
            || self.type_has_closure_storage(owner_type)
        {
            return Ok(None);
        }
        Ok(Some(FieldReplaceTarget {
            place,
            owner_type,
            inout_receiver,
        }))
    }

    // Only actual type arguments decide whether a generic instance is concrete.
    pub(super) fn type_has_concrete_storage(&self, root: UnitTypeId) -> bool {
        let mut pending = vec![root];
        let mut visited = std::collections::BTreeSet::new();
        while let Some(ty) = pending.pop() {
            if !visited.insert(ty) {
                continue;
            }
            match self.typed.types().get(ty) {
                Some(UnitTypeKind::Builtin(_)) => {}
                Some(UnitTypeKind::Nullable(inner)) => pending.push(*inner),
                Some(UnitTypeKind::EnumCase { root, .. }) => pending.push(*root),
                Some(
                    UnitTypeKind::Nominal { arguments, .. }
                    | UnitTypeKind::Intrinsic { arguments, .. },
                ) => pending.extend(arguments),
                _ => return false,
            }
        }
        true
    }

    pub(super) fn type_has_closure_storage(&self, root: UnitTypeId) -> bool {
        let mut pending = vec![root];
        let mut visited = std::collections::BTreeSet::new();
        while let Some(ty) = pending.pop() {
            if !visited.insert(ty) {
                continue;
            }
            match self.typed.types().get(ty) {
                Some(UnitTypeKind::Function { .. }) => return true,
                Some(UnitTypeKind::Nullable(inner) | UnitTypeKind::StaticSelf(inner)) => {
                    pending.push(*inner)
                }
                Some(UnitTypeKind::EnumCase { root, .. }) => pending.push(*root),
                Some(UnitTypeKind::Intrinsic { arguments, .. }) => pending.extend(arguments),
                Some(UnitTypeKind::Nominal {
                    declaration,
                    arguments,
                }) => {
                    pending.extend(arguments);
                    if let Some(nominal) = self
                        .typed
                        .signatures()
                        .declaration(*declaration)
                        .and_then(|declaration| declaration.nominal())
                    {
                        pending.extend(nominal.fields().iter().map(|field| field.ty()));
                        pending.extend(
                            nominal
                                .enum_cases()
                                .iter()
                                .flat_map(|case| case.payloads().iter().map(|field| field.ty())),
                        );
                    }
                }
                _ => {}
            }
        }
        false
    }
}
