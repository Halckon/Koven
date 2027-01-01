//! Source-qualified Box payload reads and consuming receivers.
use lang_frontend::{
    ast::ExpressionId,
    name_resolution::UnitSymbolId,
    ownership_checking::{
        LoanKind, OwnershipBindingKind, UnitLoanTarget, UnitReceiverOwnershipKind,
        UnitReceiverOwnershipTarget,
    },
    parser::Expression,
    type_checking::{
        ExpressionCategory, IntrinsicTypeConstructor, ParameterMode, RcOperationKind,
        UnitAggregateProjectionKind, UnitCallReceiverOrigin, UnitConstructionTarget,
        UnitExpressionId, UnitTypeId, UnitTypeKind,
    },
};

use super::RefineInputs;

pub(super) struct BoxUnboxAccess {
    pub(super) receiver: ExpressionId,
    pub(super) box_type: UnitTypeId,
    pub(super) payload: UnitTypeId,
}

pub(super) enum BoxValueOwner {
    Owned(UnitSymbolId),
    SharedParameter(UnitSymbolId),
    /// 字段、枚举载荷或判空视图里的句柄，只能经共享借用取得（SPEC-1382）。
    Lent,
    Temporary,
}

pub(super) struct BoxValueAccess {
    pub(super) receiver: ExpressionId,
    pub(super) owner: BoxValueOwner,
    pub(super) box_type: UnitTypeId,
    pub(super) payload: UnitTypeId,
}

impl BoxValueAccess {
    pub(super) fn borrowed(&self) -> bool {
        matches!(self.owner, BoxValueOwner::SharedParameter(_))
    }

    pub(super) fn named_owner(&self) -> Option<UnitSymbolId> {
        match self.owner {
            BoxValueOwner::Owned(symbol) | BoxValueOwner::SharedParameter(symbol) => Some(symbol),
            BoxValueOwner::Lent | BoxValueOwner::Temporary => None,
        }
    }
}

impl RefineInputs<'_> {
    pub(super) fn box_unbox_access(&self, call: UnitExpressionId) -> Option<BoxUnboxAccess> {
        let receiver = self.typed.box_unbox_receiver(call)?;
        if call.source_unit() != self.source_unit
            || receiver.source_unit() != self.source_unit
            || self.typed.expression_falls_through(receiver) != Some(true)
        {
            return None;
        }
        let fact = self.single_receiver_facts.map_or_else(
            || self.owned.receiver_fact(call),
            |index| index.receiver(self.owned, call),
        )?;
        let receiver_type = self.typed.expression_type(receiver)?;
        if fact.call() != call
            || fact.source() != UnitCallReceiverOrigin::Expression(receiver)
            || fact.receiver_type() != receiver_type
        {
            return None;
        }
        match (fact.kind(), fact.target()) {
            (UnitReceiverOwnershipKind::Move, UnitReceiverOwnershipTarget::Place(place))
                if place.is_root() =>
            {
                let root = crate::ssa::borrow_result_support::ungroup(
                    self.parsed,
                    receiver.expression(),
                    self.span,
                )
                .ok()?;
                let node = self.parsed.ast().expressions().get(root).ok()?;
                let span = node.span();
                let symbol = self.references.get(&(span.start(), span.end())).copied()?;
                if !matches!(node.payload(), Expression::Name)
                    || place.root() != symbol
                    || self.typed.non_null_use(receiver).is_some()
                    || self
                        .typed
                        .non_null_use(UnitExpressionId::new(self.source_unit, root))
                        .is_some()
                {
                    return None;
                }
            }
            (
                UnitReceiverOwnershipKind::Temporary,
                UnitReceiverOwnershipTarget::Temporary(target),
            ) if *target == receiver
                && self.typed.expression_category(receiver)
                    == Some(ExpressionCategory::Temporary) => {}
            _ => return None,
        }

        Some(BoxUnboxAccess {
            receiver: receiver.expression(),
            box_type: self.concrete(receiver_type)?,
            payload: self.concrete(self.typed.expression_type(call)?)?,
        })
    }

    pub(super) fn box_value_access(&self, expression: ExpressionId) -> Option<BoxValueAccess> {
        let id = |expression| UnitExpressionId::new(self.source_unit, expression);
        let ungroup = |expression| {
            crate::ssa::borrow_result_support::ungroup(self.parsed, expression, self.span).ok()
        };
        let view = id(ungroup(expression)?);
        let receiver = self.typed.box_value_receiver(view)?;
        if receiver.source_unit() != self.source_unit {
            return None;
        }
        let box_type = self.concrete(self.typed.expression_type(receiver)?)?;
        let UnitTypeKind::Intrinsic {
            constructor: IntrinsicTypeConstructor::Box,
            arguments,
        } = self.typed.types().get(box_type)?
        else {
            return None;
        };
        let [payload] = arguments.as_slice() else {
            return None;
        };
        let payload = self.concrete(*payload)?;
        let view_type = self.typed.expression_type(view)?;
        if matches!(
            self.typed.types().get(view_type)?,
            UnitTypeKind::EnumCase { .. }
        ) || self.concrete(view_type)? != payload
        {
            return None;
        }
        let owner_expression = ungroup(receiver.expression())?;
        if self.typed.expression_falls_through(receiver) != Some(true) {
            return None;
        }
        let node = self.parsed.ast().expressions().get(owner_expression).ok()?;
        let owner = match node.payload() {
            Expression::Name if self.typed.non_null_use(id(owner_expression)).is_some() => {
                BoxValueOwner::Lent
            }
            Expression::Member { safe: false, .. }
                if self
                    .typed
                    .aggregate_projection(id(owner_expression))
                    .is_some_and(|field| field.kind() == UnitAggregateProjectionKind::Field)
                    || self
                        .typed
                        .rc_operation(id(owner_expression))
                        .is_some_and(|operation| operation.kind() == RcOperationKind::Value) =>
            {
                BoxValueOwner::Lent
            }
            Expression::Name => {
                let span = node.span();
                let symbol = *self.references.get(&(span.start(), span.end()))?;
                let binding = self.owned.binding_kind(symbol);
                if binding == Some(OwnershipBindingKind::Owned)
                    || self
                        .owned
                        .formed_owned_locals()
                        .binary_search(&symbol)
                        .is_ok()
                {
                    BoxValueOwner::Owned(symbol)
                } else if binding == Some(OwnershipBindingKind::Shared)
                    && self
                        .parameters
                        .iter()
                        .zip(&self.modes)
                        .any(|(formal, mode)| *formal == symbol && *mode == ParameterMode::Borrow)
                    && self.concrete(self.typed.symbol_type(symbol)?)? == box_type
                {
                    BoxValueOwner::SharedParameter(symbol)
                } else {
                    return None;
                }
            }
            _ if self
                .typed
                .construction(id(owner_expression))
                .is_some_and(|descriptor| {
                    descriptor.target() == UnitConstructionTarget::IntrinsicBox
                        && self.concrete(descriptor.result_type()) == Some(box_type)
                }) =>
            {
                BoxValueOwner::Temporary
            }
            _ => return None,
        };
        Some(BoxValueAccess {
            receiver: receiver.expression(),
            owner,
            box_type,
            payload,
        })
    }

    pub(super) fn box_value_argument(
        &self,
        call: ExpressionId,
        argument: ExpressionId,
        parameter: UnitTypeId,
    ) -> Option<BoxValueAccess> {
        let access = self.box_value_access(argument)?;
        if access.payload != parameter {
            return None;
        }
        let id = |expression| UnitExpressionId::new(self.source_unit, expression);
        let loan = self
            .owned
            .loans()
            .iter()
            .find(|loan| loan.call() == id(call) && loan.argument() == id(argument))?;
        let matches_owner = match (&access.owner, loan.target()) {
            (
                BoxValueOwner::Owned(root) | BoxValueOwner::SharedParameter(root),
                UnitLoanTarget::Place(place),
            ) => place.root() == *root && place.is_root(),
            (BoxValueOwner::Lent, UnitLoanTarget::Place(_)) => true,
            (BoxValueOwner::Temporary, UnitLoanTarget::Temporary(owner)) => {
                *owner == id(access.receiver)
            }
            _ => false,
        };
        (matches_owner && loan.kind() == LoanKind::Shared).then_some(access)
    }
}
