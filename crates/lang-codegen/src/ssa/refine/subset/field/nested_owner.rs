//! SPEC-0952：多层成员路径赋值 `root.f1...fn.leaf = v` 的接收者准入。
//!
//! 复用单层字段赋值的根准入（`owner_type(.., Inout)`：局部、Inout 参数或 Inout receiver），
//! 只把接收者从“根”扩展为“根上的普通 class 字段投影链”。穿过 Rc/Box、可空或 value class
//! 中间字段不在本规则内，保持原有结构化拒绝。

use lang_frontend::{
    ast::ExpressionId,
    type_checking::{
        ParameterMode, UnitAggregateProjectionKind, UnitAggregateProjectionReceiver, UnitTypeId,
    },
};

use super::{super::receiver::Owner, Checker};

impl Checker<'_, '_> {
    /// 单层字段赋值的接收者若是字段投影链，返回链末端 owner 类型；根接收者返回 `None`。
    pub(in crate::ssa::refine::subset) fn nested_receiver_owner(
        &self,
        receiver: UnitAggregateProjectionReceiver,
    ) -> Option<UnitTypeId> {
        match receiver {
            UnitAggregateProjectionReceiver::Expression(receiver)
                if receiver.source_unit() == self.inputs.source_unit =>
            {
                self.nested_field_owner(receiver.expression())
            }
            _ => None,
        }
    }

    /// `receiver` 是一条以可 Inout 访问的普通 class 根开始、每一层都是普通 class 直接字段
    /// 且末端字段类型为 `expected` 的投影链时返回 `true`（用于 `h.xs.swap(i, j)` 等容器独占操作）。
    pub(in crate::ssa::refine::subset) fn mutable_field_projection(
        &self,
        receiver: ExpressionId,
        expected: UnitTypeId,
    ) -> bool {
        let Some(projection) = self
            .inputs
            .typed
            .aggregate_projection(self.id(self.ungrouped(receiver)))
        else {
            return false;
        };
        if projection.kind() != UnitAggregateProjectionKind::Field {
            return false;
        }
        let owner = match projection.receiver() {
            UnitAggregateProjectionReceiver::Expression(inner) => {
                if inner.source_unit() != self.inputs.source_unit {
                    return false;
                }
                self.nested_field_owner(inner.expression()).or_else(|| {
                    self.owner_type(Owner::Expression(inner.expression()), ParameterMode::Inout)
                })
            }
            UnitAggregateProjectionReceiver::This(declaration) => {
                self.owner_type(Owner::This(declaration), ParameterMode::Inout)
            }
        };
        let Some(owner) = owner else {
            return false;
        };
        self.class_field(owner, projection.field()) && self.c(projection.ty()) == expected
    }

    /// `receiver` 是一条以可 Inout 访问的根开始、每一层都是普通 class 直接字段的投影链时，
    /// 返回链末端（即被赋值字段所在 owner）的类型；否则返回 `None`。
    pub(in crate::ssa::refine::subset) fn nested_field_owner(
        &self,
        receiver: ExpressionId,
    ) -> Option<UnitTypeId> {
        let projection = self
            .inputs
            .typed
            .aggregate_projection(self.id(self.ungrouped(receiver)))?;
        if projection.kind() != UnitAggregateProjectionKind::Field {
            return None;
        }
        let owner = match projection.receiver() {
            UnitAggregateProjectionReceiver::Expression(inner) => {
                if inner.source_unit() != self.inputs.source_unit {
                    return None;
                }
                self.nested_field_owner(inner.expression()).or_else(|| {
                    self.owner_type(Owner::Expression(inner.expression()), ParameterMode::Inout)
                })?
            }
            UnitAggregateProjectionReceiver::This(declaration) => {
                self.owner_type(Owner::This(declaration), ParameterMode::Inout)?
            }
        };
        let field_type = self.c(projection.ty());
        (self.class_field(owner, projection.field()) && self.class(field_type))
            .then_some(field_type)
    }
}
