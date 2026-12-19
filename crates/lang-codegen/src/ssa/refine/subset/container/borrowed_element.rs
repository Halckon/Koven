//! Admit shared container element reads using their exact operand loan place.
use super::*;

impl Checker<'_, '_> {
    /// `f(xs[i])` where `f` borrows a MoveOnly element from a known local or Borrow container.
    pub(in crate::ssa::refine::subset) fn borrowed_container_element(
        &mut self,
        call: ExpressionId,
        value: ExpressionId,
        parameter: UnitTypeId,
    ) -> bool {
        let Ok(call_node) = self.inputs.parsed.ast().expressions().get(call) else {
            return false;
        };
        let display_target = self
            .inputs
            .shared_display_receiver(self.id(call), self.id(value));
        if display_target.is_none() && self.span_has_control_transfer(call_node.span()) {
            return false;
        }
        let root = self.ungrouped(value);
        let id = self.id(root);
        let Some(descriptor) = self.inputs.typed.element_place(id) else {
            return false;
        };
        let Some(container_ty) = self.expression_type_of(descriptor.receiver()) else {
            return false;
        };
        let element_ty = self.c(descriptor.element_type());
        if descriptor.expression() != id
            || descriptor.receiver().source_unit() != self.inputs.source_unit
            || descriptor.index().source_unit() != self.inputs.source_unit
            || element_ty != parameter
            || self.unit(element_ty)
            || self.container_element(container_ty) != Some(element_ty)
            || self.expression_type_of(id) != Some(element_ty)
        {
            return false;
        }
        let receiver = descriptor.receiver().expression();
        let symbol = self
            .named_container_owner(receiver, container_ty, true)
            .or_else(|| {
                self.named_container_binding(receiver, container_ty)
                    .filter(|&sym| self.parameter_mode(sym) == Some(ParameterMode::Inout))
            });
        let projected = self.borrowed_container_enum_field(receiver);
        let index = descriptor.index().expression();
        if projected.is_some() {
            let Ok(node) = self.inputs.parsed.ast().expressions().get(index) else {
                return false;
            };
            // Keep the payload loan scoped to normal index evaluation.
            if self.span_has_control_transfer(node.span())
                || self.inputs.typed.expression_falls_through(self.id(index)) != Some(true)
            {
                return false;
            }
        } else if symbol.is_none() && !self.expression(receiver) {
            return false;
        }
        let rooted = |place: &lang_frontend::ownership_checking::UnitOwnershipPlace| {
            let Some((fields, _)) = place.as_terminal_element_path() else {
                return false;
            };
            match (symbol, projected) {
                (Some(root), None) => place.root() == root && fields.is_empty(),
                (None, Some((root, field))) => place.root() == root && fields == [field],
                _ => false,
            }
        };
        let is_temporary = symbol.is_none() && projected.is_none();
        let receiver_target = display_target
            .or_else(|| self.shared_text_element_receiver(self.id(call), self.id(value)));
        let loan_ok = self.inputs.owned.loans().iter().any(|loan| {
            loan.call() == self.id(call)
                && (loan.argument() == self.id(value) || loan.argument() == id)
                && loan.kind() == LoanKind::Shared
                && match loan.target() {
                    UnitLoanTarget::Place(place) => rooted(place),
                    UnitLoanTarget::Temporary(_) => is_temporary,
                    _ => false,
                }
        }) || receiver_target.is_some_and(|target| match target {
            UnitReceiverOwnershipTarget::Place(place) => rooted(place),
            UnitReceiverOwnershipTarget::Temporary(_) => is_temporary,
            _ => false,
        });
        let ok = loan_ok && self.is_int_index(index) && self.expression(index);
        self.migrated |= ok;
        ok
    }

    fn shared_text_element_receiver(
        &self,
        call: lang_frontend::type_checking::UnitExpressionId,
        operand: lang_frontend::type_checking::UnitExpressionId,
    ) -> Option<&UnitReceiverOwnershipTarget> {
        use lang_frontend::{
            ownership_checking::UnitReceiverOwnershipKind,
            type_checking::{UnitCallReceiverOrigin, UnitCallTarget},
        };
        let descriptor = self.inputs.typed.call(call)?;
        let UnitCallTarget::Declaration(declaration) = descriptor.target() else {
            return None;
        };
        self.inputs
            .typed
            .signatures()
            .declaration(declaration)?
            .callable()?
            .trusted_extension()?;
        let receiver = descriptor.receiver()?;
        let source = UnitCallReceiverOrigin::Expression(operand);
        let fact = self.inputs.owned.receiver_fact(call)?;
        (receiver.mode() == ParameterMode::Borrow
            && receiver.origin() == source
            && fact.kind() == UnitReceiverOwnershipKind::SharedLoan
            && fact.source() == source
            && fact.receiver_type() == receiver.ty())
        .then_some(fact.target())
    }

    fn borrowed_container_enum_field(
        &self,
        receiver: ExpressionId,
    ) -> Option<(UnitSymbolId, UnitSymbolId)> {
        use lang_frontend::type_checking::UnitAggregateProjectionReceiver;
        let projection = self
            .inputs
            .typed
            .aggregate_projection(self.id(self.ungrouped(receiver)))?;
        if self.borrowed_enum_payload(projection) != Some(true) {
            return None;
        }
        let UnitAggregateProjectionReceiver::Expression(owner) = projection.receiver() else {
            return None;
        };
        Some((
            self.reference(self.ungrouped(owner.expression()))?,
            projection.field(),
        ))
    }
}
