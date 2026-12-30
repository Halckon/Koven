//! Concrete value-class storage checks for Refine preflight.

use std::collections::BTreeSet;

use lang_frontend::ast::ExpressionId;
use lang_frontend::ownership_checking::OwnershipBindingKind;
use lang_frontend::parser::Expression;
use lang_frontend::type_checking::{
    CallableResultSource, Copyability, ExpressionCategory, NominalKind, ParameterMode,
    UnitAggregateProjectionKind, UnitAggregateProjectionReceiver, UnitCallTarget,
    UnitNominalSignature, UnitTypeId, UnitTypeKind,
};

use super::Checker;
use crate::ssa::refine::subset::receiver::Owner;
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

    /// 值类 `owner` 里 `field` 的具体类型。
    pub(in crate::ssa::refine::subset) fn value_field_type(
        &self,
        owner: UnitTypeId,
        field: lang_frontend::name_resolution::UnitSymbolId,
    ) -> Option<UnitTypeId> {
        let index = self
            .value_signature(owner)?
            .0
            .fields()
            .iter()
            .position(|candidate| candidate.symbol() == field)?;
        self.value_fields(owner)?.get(index).copied()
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
            .all(|field| self.unit(*field) || self.storage_type_seen(*field, active));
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
            .all(|field| self.unit(*field) || self.storage_type_seen(*field, active));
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
                    call.result_source() == CallableResultSource::Owned
                        && match (call.target(), call.receiver()) {
                            (UnitCallTarget::Declaration(_), None) => true,
                            (UnitCallTarget::Symbol(_), Some(receiver)) => {
                                receiver.mode() == ParameterMode::Borrow
                            }
                            _ => false,
                        }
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
            None => self.inputs.holds_owned_local(symbol),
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
        field_symbol: lang_frontend::name_resolution::UnitSymbolId,
    ) -> bool {
        self.migrated = true;
        (!inline_nullable || !is_this)
            && (self.value_class(owner_type) || self.move_value_class(owner_type))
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

    /// Read a Copyable field through the projection's verified value-class receiver.
    pub(in crate::ssa::refine::subset) fn value_projection(
        &mut self,
        expression: ExpressionId,
    ) -> bool {
        let id = self.id(expression);
        let typed = self.inputs.typed;
        let Some(projection) = typed.aggregate_projection(id) else {
            return false;
        };
        let field_type = self.c(projection.ty());
        let inline_nullable = self.inline_nullable_field(field_type, projection.receiver());
        if projection.kind() != UnitAggregateProjectionKind::Field
            || self.expression_type_of(id) != Some(field_type)
            || !(self.nullable_scalar_inner(field_type)
                || self.range_type(field_type)
                || self.value_class(field_type)
                || self.enum_type(field_type)
                || inline_nullable)
        {
            return false;
        }
        let (owner, is_this) = match projection.receiver() {
            UnitAggregateProjectionReceiver::Expression(receiver) => {
                if receiver.source_unit() != self.inputs.source_unit {
                    return false;
                }
                let receiver_expr = receiver.expression();
                let inner = self.ungrouped(receiver_expr);
                if let Some(propagation) = typed.result_propagation(self.id(inner)) {
                    let owner_type = self.c(propagation.success_type());
                    return receiver_expr != inner
                        && self.expression_type(receiver_expr) == Some(owner_type)
                        && self.value_class(owner_type)
                        && self
                            .value_signature(owner_type)
                            .is_some_and(|(nominal, _)| {
                                nominal
                                    .fields()
                                    .iter()
                                    .any(|field| field.symbol() == projection.field())
                            })
                        && self.expression(receiver_expr);
                }
                if typed.aggregate_projection(self.id(inner)).is_some() {
                    let Some(owner_type) = self.expression_type(inner) else {
                        return false;
                    };
                    if inline_nullable || !self.value_class(owner_type) {
                        return false;
                    }
                    // `r.error.v` 与先绑定 `val e = r.error` 再读字段等价：构造端先按普通
                    // 枚举载荷读取复制活动载荷，再从该值投影字段。
                    if !self.enum_projection(inner) && !self.value_projection(inner) {
                        return false;
                    }
                    self.migrated = true;
                    return self
                        .value_signature(owner_type)
                        .is_some_and(|(nominal, _)| {
                            nominal
                                .fields()
                                .iter()
                                .any(|field| field.symbol() == projection.field())
                        });
                }
                // `rc.value.n`：载荷可复制，构造端先读出载荷再取字段，与 `val v = rc.value` 相同。
                if typed.rc_operation(self.id(inner)).is_some() {
                    return self.expression_type(inner).is_some_and(|owner| {
                        self.value_class(owner) && self.nominal_field(owner, projection.field())
                    }) && self.expression(receiver_expr);
                }
                if self.temporary_value_call(inner) {
                    return self.computed_value_class_field(
                        inner,
                        receiver_expr,
                        projection.field(),
                    );
                }
                if !self.plain(receiver_expr) {
                    return false;
                }
                let Ok(node) = self.inputs.parsed.ast().expressions().get(inner) else {
                    return false;
                };
                match node.payload() {
                    Expression::Name => {
                        let Some(symbol) = self.reference(inner) else {
                            return false;
                        };
                        if !self.known.contains(&symbol)
                            || self.callables.contains(&symbol)
                            || typed.non_null_use(self.id(inner)).is_some_and(|fact| {
                                fact.symbol() != symbol
                                    || (self.copyability_of(self.c(fact.narrowed_type()))
                                        == Copyability::Copyable
                                        && inline_nullable)
                            })
                        {
                            return false;
                        }
                        (Owner::Expression(inner), false)
                    }
                    Expression::This => (Owner::Expression(inner), true),
                    Expression::Member { safe: false, .. }
                        if !inline_nullable && typed.call(self.id(inner)).is_some() =>
                    {
                        return self.computed_value_class_field(
                            inner,
                            receiver_expr,
                            projection.field(),
                        );
                    }
                    _ => return false,
                }
            }
            UnitAggregateProjectionReceiver::This(declaration) => (Owner::This(declaration), true),
        };
        let Some(owner_type) = self.owner_type(owner, ParameterMode::Borrow) else {
            return false;
        };
        self.value_class_field_admitted(owner_type, is_this, inline_nullable, projection.field())
    }
}
