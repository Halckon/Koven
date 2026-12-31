//! SPEC-0952：多层成员路径赋值 `root.f1...fn.leaf = v` 的接收者准入。
//!
//! 复用单层字段赋值的根准入（`owner_type(.., Inout)`：局部、Inout 参数或 Inout receiver），
//! 只把接收者从“根”扩展为“根上的普通 class 或 value class 字段投影链”。穿过 Rc/Box 或可空
//! 中间字段不在本规则内，保持原有结构化拒绝。

use lang_frontend::{ast::ExpressionId, type_checking::UnitTypeId};

use super::Checker;

impl Checker<'_, '_> {
    /// `receiver` 是一条以可 Inout 访问的普通 class 根开始、每一层都是普通 class 或 value class 直接字段
    /// 且末端字段类型为 `expected` 的投影链时返回 `true`（用于 `h.xs.swap(i, j)` 等容器独占操作）。
    pub(in crate::ssa::refine::subset) fn mutable_field_projection(
        &self,
        receiver: ExpressionId,
        expected: UnitTypeId,
    ) -> bool {
        self.exclusive_field(receiver)
            .is_some_and(|(field, _)| field == expected)
    }

    /// `receiver` 是一条以可 Inout 访问的根开始、每一层都是普通 class 或 value class 直接字段的投影链时，
    /// 返回链末端（即被赋值字段所在 owner）的类型；否则返回 `None`。
    pub(in crate::ssa::refine::subset) fn nested_field_owner(
        &self,
        receiver: ExpressionId,
    ) -> Option<UnitTypeId> {
        self.exclusive_field(receiver)
            .map(|(field, _)| field)
            .filter(|&field| {
                self.class(field) || self.value_class(field) || self.move_value_class(field)
            })
    }
}
