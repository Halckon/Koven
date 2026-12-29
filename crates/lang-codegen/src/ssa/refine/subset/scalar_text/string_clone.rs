//! `String.clone()` 接收者的共享读取路径。
use super::super::Checker;
use lang_frontend::{ast::ExpressionId, type_checking::UnitTypeId};

impl Checker<'_, '_> {
    pub(in crate::ssa::refine::subset) fn string_clone_receiver(
        &mut self,
        expression: ExpressionId,
        receiver: ExpressionId,
        receiver_ty: UnitTypeId,
    ) -> bool {
        if self.borrowed_string_name(receiver)
            || self.borrowed_rc_payload(expression, receiver, receiver_ty)
            || self.borrowed_container_element(expression, receiver, receiver_ty)
        {
            self.migrated = true;
            return true;
        }
        if let Some(ok) = self.string_proof_operand(receiver) {
            self.migrated |= ok;
            return ok;
        }
        let temporary_parent = match self
            .inputs
            .shared_display_receiver(self.id(expression), self.id(receiver))
        {
            Some(lang_frontend::ownership_checking::UnitReceiverOwnershipTarget::Temporary(
                owner,
            )) => Some(*owner),
            _ => self.temporary_operand_parent(receiver),
        };
        let active_payload = self
            .inputs
            .typed
            .aggregate_projection(self.id(self.ungrouped(receiver)))
            .is_some_and(|field| {
                self.c(field.ty()) == receiver_ty && self.borrowed_enum_payload(field) == Some(true)
            });
        if active_payload
            || self.shared_field_read_type(receiver, temporary_parent) == Some(receiver_ty)
        {
            self.migrated = true;
            return true;
        }
        let ok = self.expression(receiver);
        self.migrated |= ok;
        ok
    }
}
