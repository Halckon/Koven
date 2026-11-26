//! Concrete value-class storage checks for Refine preflight.

use std::collections::BTreeSet;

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
}
