//! Concrete value-class storage checks for Refine preflight.

use std::collections::BTreeSet;

use lang_frontend::ast::ExpressionId;
use lang_frontend::ownership_checking::OwnershipBindingKind;
use lang_frontend::type_checking::{
    BuiltinType, CallableResultSource, Copyability, ExpressionCategory, NominalKind, ParameterMode,
    UnitAggregateProjectionReceiver, UnitCallTarget, UnitNominalSignature, UnitTypeId,
    UnitTypeKind,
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
            && (self
                .inputs
                .owned_local_result_success_value_class(id, owner_type)
                || self
                    .inputs
                    .owned_local_result_error_value_class(id, owner_type)
                || self.borrowed_result_ok_int_field(inner, owner_type, field_type)))
            || (self.enum_type(field_type)
                && self
                    .inputs
                    .owned_local_result_success_value_class_payload_read(id, owner_type)))
            && self.enum_projection(inner)
    }

    /// Reuse the active borrowed-case proof for a Copyable value snapshot,
    /// without treating the shared Result formal itself as an owned local.
    fn borrowed_result_ok_int_field(
        &self,
        inner: ExpressionId,
        owner_type: UnitTypeId,
        field_type: UnitTypeId,
    ) -> bool {
        if !matches!(
            self.kind(field_type),
            Some(UnitTypeKind::Builtin(BuiltinType::Int))
        ) || self.copyability_of(owner_type) != Copyability::Copyable
            || !self
                .value_signature(owner_type)
                .is_some_and(|(_, arguments)| arguments.is_empty())
        {
            return false;
        }
        let Some(proof) = self.inputs.borrowed_case_field(self.id(inner)) else {
            return false;
        };
        if !self.borrowed_cases.contains(&proof.case)
            || !self
                .inputs
                .parameters
                .iter()
                .zip(&self.inputs.modes)
                .any(|(formal, mode)| {
                    *formal == proof.case.symbol && *mode == ParameterMode::Borrow
                })
        {
            return false;
        }
        let Some(UnitTypeKind::Nominal {
            declaration,
            arguments,
        }) = self.kind(proof.case.root)
        else {
            return false;
        };
        let [success, _] = arguments.as_slice() else {
            return false;
        };
        Some(*declaration) == self.inputs.names.builtin_result_declaration()
            && self.c(*success) == owner_type
            && self
                .inputs
                .typed
                .signatures()
                .declaration(*declaration)
                .and_then(|sig| sig.nominal())
                .is_some_and(|nominal| {
                    nominal.enum_cases().iter().any(|case| {
                        case.type_symbol() == proof.case.case
                            && case.name() == "Ok"
                            && proof.index == 0
                            && case.payloads().len() == 1
                    })
                })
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

    /// Copy an already computed aggregate, never a call's borrowed result.
    pub(super) fn temporary_value_call(&self, inner: ExpressionId) -> bool {
        let id = self.id(inner);
        let typed = self.inputs.typed;
        typed.expression_category(id) == Some(ExpressionCategory::Temporary)
            && (typed.construction(id).is_some()
                || typed.call(id).is_some_and(|call| {
                    matches!(call.target(), UnitCallTarget::Declaration(_))
                        && call.receiver().is_none()
                        && call.result_source() == CallableResultSource::Owned
                }))
    }

    pub(super) fn computed_value_class_field(
        &mut self,
        inner: ExpressionId,
        receiver_expr: ExpressionId,
        field_symbol: lang_frontend::name_resolution::UnitSymbolId,
    ) -> bool {
        let Some(owner_type) = self.expression_type(inner) else {
            return false;
        };
        if self.expression_type(receiver_expr) != Some(owner_type) || !self.value_class(owner_type)
        {
            return false;
        }
        if !self.expression(receiver_expr) {
            return false;
        }
        self.migrated = true;
        self.value_signature(owner_type)
            .is_some_and(|(nominal, _)| {
                nominal
                    .fields()
                    .iter()
                    .any(|field| field.symbol() == field_symbol)
            })
    }

    /// Nullable nominals reuse the scalar field copy only for a named owner or
    /// an imported shared parameter. The owner layout is checked by value_projection.
    pub(super) fn inline_nullable_field(
        &self,
        ty: UnitTypeId,
        receiver: UnitAggregateProjectionReceiver,
    ) -> bool {
        let Some(UnitTypeKind::Nullable(inner)) = self.kind(ty) else {
            return false;
        };
        if self.nullable_scalar_inner(*inner) || self.unit(*inner) {
            return true;
        }
        let UnitAggregateProjectionReceiver::Expression(receiver) = receiver else {
            return false;
        };
        if receiver.source_unit() != self.inputs.source_unit
            || self.copyability_of(ty) != Copyability::Copyable
            || !(self.value_class(*inner) || self.enum_type(*inner))
        {
            return false;
        }
        let Some(symbol) = self.direct_place_symbol(receiver.expression()) else {
            return false;
        };
        let owned = self.inputs.owned;
        match self.parameter_mode(symbol) {
            None => owned.formed_owned_locals().binary_search(&symbol).is_ok(),
            Some(ParameterMode::Value) => {
                owned.binding_kind(symbol) == Some(OwnershipBindingKind::Owned)
            }
            Some(ParameterMode::Borrow) => {
                self.inputs.parameters.contains(&symbol)
                    && owned.binding_kind(symbol) == Some(OwnershipBindingKind::Shared)
            }
            Some(ParameterMode::Inout) => false,
        }
    }

    pub(in crate::ssa::refine::subset) fn value_class_field_admitted(
        &mut self,
        owner_type: UnitTypeId,
        is_this: bool,
        inline_nullable: bool,
        floating: bool,
        field_symbol: lang_frontend::name_resolution::UnitSymbolId,
    ) -> bool {
        self.migrated = true;
        (!inline_nullable || !is_this)
            && (self.value_class(owner_type)
                || (!floating && !inline_nullable && self.move_value_class(owner_type)))
            && self
                .value_signature(owner_type)
                .is_some_and(|(nominal, args)| {
                    (!self.inputs.receiver.is_some_and(|r| {
                        r.mode == lang_frontend::type_checking::ParameterMode::Inout && is_this
                    }) || args.is_empty())
                        && nominal
                            .fields()
                            .iter()
                            .any(|field| field.symbol() == field_symbol)
                })
    }
}
