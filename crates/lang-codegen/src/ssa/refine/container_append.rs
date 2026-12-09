//! The activated receiver fact for appending to a direct field of the current Inout class.
use lang_frontend::{
    name_resolution::UnitSymbolId,
    ownership_checking::{UnitReceiverOwnershipKind, UnitReceiverOwnershipTarget},
    parser::Expression,
    source::Span,
    type_checking::{
        ParameterMode, UnitAggregateProjectionKind, UnitAggregateProjectionReceiver,
        UnitCallReceiverOrigin, UnitExpressionId, UnitTypeId,
    },
};

use super::RefineInputs;

pub(super) struct ContainerAppendField {
    pub(super) owner_type: UnitTypeId,
    pub(super) symbol: UnitSymbolId,
    pub(super) begin: Span,
}

impl RefineInputs<'_> {
    pub(super) fn container_append_field(
        &self,
        call: UnitExpressionId,
    ) -> Option<ContainerAppendField> {
        let append = self.typed.container_append(call)?;
        let argument = append.receiver();
        if call.source_unit() != self.source_unit || argument.source_unit() != self.source_unit {
            return None;
        }
        let current = self
            .receiver
            .filter(|receiver| receiver.mode == ParameterMode::Inout)?;
        let owner_type = self.concrete(current.ty)?;
        let container_type = self.concrete(append.container_type())?;
        let ungroup = |expression| {
            crate::ssa::borrow_result_support::ungroup(self.parsed, expression, self.span).ok()
        };
        let id = |expr| UnitExpressionId::new(self.source_unit, expr);
        let field = self
            .typed
            .aggregate_projection(id(ungroup(argument.expression())?))?;
        if field.kind() != UnitAggregateProjectionKind::Field
            || self.concrete(field.ty())? != container_type
        {
            return None;
        }
        match field.receiver() {
            UnitAggregateProjectionReceiver::This(declaration) if declaration == current.owner => {}
            UnitAggregateProjectionReceiver::Expression(base) => {
                if base.source_unit() != self.source_unit
                    || self.concrete(self.typed.expression_type(base)?)? != owner_type
                {
                    return None;
                }
                let node = self
                    .parsed
                    .ast()
                    .expressions()
                    .get(ungroup(base.expression())?)
                    .ok()?;
                let span = node.span();
                if !matches!(node.payload(), Expression::This)
                    || self.references.contains_key(&(span.start(), span.end()))
                {
                    return None;
                }
            }
            _ => return None,
        }
        let layout = self.typed.runtime_field_layout(owner_type)?;
        let symbol = field.field();
        if layout.declaration() != current.owner
            || !layout
                .fields()
                .iter()
                .any(|field| field.symbol() == symbol && field.concrete_type() == container_type)
        {
            return None;
        }
        let receiver = self.owned.receiver_fact(call)?;
        if receiver.source() != UnitCallReceiverOrigin::Expression(argument)
            || receiver.kind() != UnitReceiverOwnershipKind::ExclusiveLoan
            || !receiver.is_receiver_reservation()
            || receiver.activation_point() != Some(call)
            || receiver.receiver_type() != append.container_type()
            || receiver.end_span() != append.span()
            || !matches!(receiver.target(), UnitReceiverOwnershipTarget::Place(place)
                if place.is_root() && place.root() == symbol)
        {
            return None;
        }
        Some(ContainerAppendField {
            owner_type,
            symbol,
            begin: receiver.begin_span(),
        })
    }
}
