//! Concrete value-class storage checks for Refine preflight.

use std::collections::BTreeSet;

use lang_frontend::ast::ExpressionId;
use lang_frontend::type_checking::{
    Copyability, NominalKind, UnitNominalSignature, UnitTypeId, UnitTypeKind,
};

use super::Checker;
use crate::ssa::unit_plan::resolve_nominal_runtime_field_types;

impl Checker<'_, '_> {
    pub(in crate::ssa::refine::subset) fn value_signature(
        &self,
        ty: UnitTypeId,
    ) -> Option<(&UnitNominalSignature, Vec<UnitTypeId>)> {
        let Some(UnitTypeKind::Nominal {
            declaration,
            arguments,
        }) = self.kind(ty)
        else {
            return None;
        };
        let nominal = self
            .inputs
            .typed
            .signatures()
            .declaration(*declaration)?
            .nominal()?;
        (nominal.kind() == NominalKind::ValueClass).then(|| (nominal, arguments.clone()))
    }

    /// Use the ordinary active enum-payload read before projecting its
    /// inline field. A Copyable enum field needs only a Copyable active
    /// payload, not a Copyable Result carrier.
    pub(super) fn selected_result_value_field(
        &mut self,
        inner: ExpressionId,
        owner_type: UnitTypeId,
        field_type: UnitTypeId,
    ) -> bool {
        let id = self.id(inner);
        ((self.scalar(field_type)
            && self
                .inputs
                .owned_local_result_success_value_class(id, owner_type))
            || (self.enum_type(field_type)
                && self
                    .inputs
                    .owned_local_result_success_value_class_payload_read(id, owner_type)))
            && self.enum_projection(inner)
    }

    /// Concrete field types of a value class, in declaration order.
    pub(in crate::ssa::refine::subset) fn value_fields(
        &self,
        ty: UnitTypeId,
    ) -> Option<Vec<UnitTypeId>> {
        let (nominal, arguments) = self.value_signature(ty)?;
        resolve_nominal_runtime_field_types(self.inputs.typed, ty, nominal, &arguments).ok()
    }

    /// A concrete Copyable value class whose fields are supported storage types.
    pub(in crate::ssa::refine::subset) fn value_class(&self, ty: UnitTypeId) -> bool {
        self.value_class_seen(ty, &mut BTreeSet::new())
    }

    pub(in crate::ssa::refine::subset) fn value_class_seen(
        &self,
        ty: UnitTypeId,
        active: &mut BTreeSet<UnitTypeId>,
    ) -> bool {
        let Some(fields) = self
            .value_fields(ty)
            .filter(|_| self.inputs.typed.copyability(ty) == Copyability::Copyable)
        else {
            return false;
        };
        if !active.insert(ty) {
            return false;
        }
        let ok = fields
            .iter()
            .all(|field| self.storage_type_seen(*field, active));
        active.remove(&ty);
        ok
    }

    /// A concrete MoveOnly value class whose fields are supported storage types.
    pub(in crate::ssa::refine::subset) fn move_value_class(&self, ty: UnitTypeId) -> bool {
        self.move_value_class_seen(ty, &mut BTreeSet::new())
    }

    pub(in crate::ssa::refine::subset) fn move_value_class_seen(
        &self,
        ty: UnitTypeId,
        active: &mut BTreeSet<UnitTypeId>,
    ) -> bool {
        let Some(fields) = self
            .value_fields(ty)
            .filter(|_| self.inputs.typed.copyability(ty) == Copyability::MoveOnly)
        else {
            return false;
        };
        if !active.insert(ty) {
            // Unit admission has rejected inline layout cycles. As with enums,
            // keep checking the remaining fields in the original visit.
            return true;
        }
        let ok = fields
            .iter()
            .all(|field| self.storage_type_seen(*field, active));
        active.remove(&ty);
        ok
    }

    pub(in crate::ssa::refine::subset) fn local_destructuring(
        &mut self,
        statement: lang_frontend::ast::StatementId,
        initializer: ExpressionId,
    ) -> bool {
        let statement_id =
            lang_frontend::type_checking::UnitStatementId::new(self.inputs.source_unit, statement);
        let Some(descriptor) = self.inputs.typed.destructuring(statement_id).cloned() else {
            return false;
        };
        let Some(init_ty) = self.expression_type(initializer) else {
            return false;
        };
        let mode_ok = match descriptor.mode() {
            lang_frontend::type_checking::DestructuringMode::Copy => self.value_class(init_ty),
            lang_frontend::type_checking::DestructuringMode::Consume => {
                self.move_value_class(init_ty)
            }
        };
        if descriptor.statement() != statement_id || !mode_ok || !self.expression(initializer) {
            return false;
        }
        let ok = descriptor.components().iter().all(|component| {
            let ty = self.c(component.ty());
            self.note_nullable(ty);
            self.known.insert(component.symbol());
            self.symbol_type(component.symbol()) == Some(ty) && self.storage_type(ty)
        });
        self.has_local_destructuring |= ok
            && (self.loop_route == super::super::LoopRoute::Existing || descriptor.is_reachable());
        self.migrated |= ok;
        ok
    }
}
