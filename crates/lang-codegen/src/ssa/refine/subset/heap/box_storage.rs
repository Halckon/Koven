//! Type and construction subset rules for a single-owner heap box.
use std::collections::BTreeSet;

use lang_frontend::{
    ast::ExpressionId,
    ownership_checking::ConstructionRootKind,
    type_checking::{
        IntrinsicTypeConstructor, ParameterMode, RcOperationKind, UnitAggregateProjectionKind,
        UnitAggregateProjectionReceiver, UnitConstructionTarget, UnitTypeId, UnitTypeKind,
    },
};

use super::Checker;
use crate::ssa::refine::box_value::{BoxValueAccess, BoxValueOwner};

impl Checker<'_, '_> {
    /// A concrete `Box<T>` whose payload is a supported `value class` or `enum class`.
    pub(in crate::ssa::refine::subset) fn box_payload(&self, ty: UnitTypeId) -> Option<UnitTypeId> {
        self.box_payload_seen(ty, &mut BTreeSet::new())
    }

    pub(in crate::ssa::refine::subset) fn box_payload_seen(
        &self,
        ty: UnitTypeId,
        active: &mut BTreeSet<UnitTypeId>,
    ) -> Option<UnitTypeId> {
        let Some(UnitTypeKind::Intrinsic {
            constructor: IntrinsicTypeConstructor::Box,
            arguments,
        }) = self.kind(ty)
        else {
            return None;
        };
        let [payload] = arguments.as_slice() else {
            return None;
        };
        if !active.insert(ty) {
            return Some(*payload);
        }
        let valid_payload = self.value_class_seen(*payload, active)
            || self.move_value_class_seen(*payload, active)
            || self.enum_type(*payload)
            || self.box_enum_type_seen(*payload, active)
            || active.contains(payload);
        let ok = valid_payload && self.storage_type_seen(*payload, active);
        active.remove(&ty);
        ok.then_some(*payload)
    }

    /// 读取 `Box` 载荷前，句柄所在位置可以取得：借用来的句柄须能沿字段链或判空视图借出。
    pub(in crate::ssa::refine::subset) fn box_owner(&mut self, access: &BoxValueAccess) -> bool {
        match access.owner {
            BoxValueOwner::SharedParameter(_) => true,
            // SPEC-1523：非 `move` 闭包捕获的句柄只有共享借用，读取方式与共享形参相同。
            BoxValueOwner::Owned(symbol)
                if self.known.contains(&symbol)
                    && self.parameter_mode(symbol) == Some(ParameterMode::Borrow) =>
            {
                true
            }
            BoxValueOwner::Owned(_) | BoxValueOwner::Temporary => self.expression(access.receiver),
            BoxValueOwner::Lent => {
                let root = self.ungrouped(access.receiver);
                if self
                    .inputs
                    .typed
                    .aggregate_projection(self.id(root))
                    .is_some()
                {
                    return self.lent_handle_type(root) == Some(access.box_type);
                }
                if self.inputs.typed.rc_operation(self.id(root)).is_some() {
                    return self.rc_operation_on_owner(root).is_some_and(|operation| {
                        operation.kind() == RcOperationKind::Value
                            && self.c(operation.payload_type()) == access.box_type
                    });
                }
                self.reference(root).is_some_and(|symbol| {
                    self.known.contains(&symbol) && self.view_symbols.contains(&symbol)
                }) && self
                    .inputs
                    .typed
                    .non_null_use(self.id(root))
                    .is_some_and(|fact| self.c(fact.narrowed_type()) == access.box_type)
            }
        }
    }

    /// 其他 owner 里的 `Rc`/`Box` 句柄：对象、value class 与载荷字段，或容器元素。
    /// 构造端只共享借用句柄槽位，不移出句柄（SPEC-1382）。
    pub(in crate::ssa::refine::subset) fn lent_handle_type(
        &mut self,
        handle: ExpressionId,
    ) -> Option<UnitTypeId> {
        let id = self.id(handle);
        if self.inputs.typed.element_place(id).is_some() {
            return self.element_field_parent(handle);
        }
        self.field_loan_receiver(handle, true)
            .or_else(|| self.shared_field_read_type(handle, None))
    }

    /// A direct field of a Box payload. The caller chooses a copy or a safe-member loan.
    pub(in crate::ssa::refine::subset) fn box_field_read_type(
        &mut self,
        expression: ExpressionId,
    ) -> Option<UnitTypeId> {
        let field = self
            .inputs
            .typed
            .aggregate_projection(self.id(expression))?;
        let UnitAggregateProjectionReceiver::Expression(receiver) = field.receiver() else {
            return None;
        };
        if receiver.source_unit() != self.inputs.source_unit {
            return None;
        }
        let access = self.inputs.box_value_access(receiver.expression())?;
        let owner_known = match access.named_owner() {
            Some(root) => {
                self.known.contains(&root) && self.symbol_type(root) == Some(access.box_type)
            }
            None => {
                matches!(access.owner, BoxValueOwner::Lent | BoxValueOwner::Temporary)
                    && self.box_owner(&access)
            }
        };
        let ty = self.c(field.ty());
        if !owner_known
            || self.expression_type_of(receiver) != Some(access.payload)
            || self.box_payload(access.box_type) != Some(access.payload)
            || field.kind() != UnitAggregateProjectionKind::Field
            || self.expression_type(expression) != Some(ty)
            || !self.unspecialized(expression)
        {
            return None;
        }
        let (nominal, _) = self.value_signature(access.payload)?;
        let index = nominal
            .fields()
            .iter()
            .position(|f| f.symbol() == field.field())?;
        let valid = self.value_fields(access.payload)?.get(index) == Some(&ty);
        self.migrated |= valid;
        valid.then_some(ty)
    }

    /// `Box(payload)` constructing a single-owner heap box.
    pub(in crate::ssa::refine::subset) fn box_construction(
        &mut self,
        expression: ExpressionId,
    ) -> bool {
        let id = self.id(expression);
        let Some(descriptor) = self
            .inputs
            .typed
            .construction(id)
            .filter(|descriptor| descriptor.expression() == id)
            .cloned()
        else {
            return false;
        };
        let result = self.c(descriptor.result_type());
        let Some(payload) = self.box_payload(result) else {
            return false;
        };
        let [type_argument] = descriptor.instance().type_arguments() else {
            return false;
        };
        let [argument] = descriptor.arguments() else {
            return false;
        };
        let Some(plan) = self.inputs.unique_construction_plan(id) else {
            return false;
        };
        let [delivery] = plan.deliveries() else {
            return false;
        };
        let value = argument.argument();
        let ok = descriptor.target() == UnitConstructionTarget::IntrinsicBox
            && self.expression_type(expression) == Some(result)
            && self.c(*type_argument) == payload
            && self.c(argument.parameter_type()) == payload
            && argument.parameter_symbol().is_none()
            && argument.parameter_index() == 0
            && argument.evaluation_index() == 0
            && value.source_unit() == self.inputs.source_unit
            && plan.target() == UnitConstructionTarget::IntrinsicBox
            && plan.terminating_operand().is_none()
            && plan.root_obligation().is_some_and(|root| {
                root.construction() == id
                    && self.c(root.result_type()) == result
                    && root.kind() == ConstructionRootKind::HeapOwner
            })
            && delivery.construction() == id
            && delivery.argument() == value
            && delivery.parameter_index() == 0
            && delivery.evaluation_index() == 0
            && self.adaptable(value.expression(), payload)
            && self.expression(value.expression());
        self.migrated |= ok;
        ok
    }
}
