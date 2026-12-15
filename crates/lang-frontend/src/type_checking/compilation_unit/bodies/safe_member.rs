//! SPEC-0931：安全调用 `r?.field` 的 source-qualified 类型事实。
//!
//! receiver 只求值一次；非空 edge 对 inner nominal 读取 Copyable 字段，null edge 交付 null。
//! 结果类型为字段类型的可空形式（字段本身可空时不叠加）。MoveOnly 字段在定型阶段以
//! L0175 拒绝，因此本事实只描述复制候选。
use super::CompilationUnitTypes;
use crate::{
    name_resolution::UnitSymbolId,
    type_checking::{UnitExpressionId, UnitTypeId},
};

/// 一次 `r?.field` 与其 receiver 求值绑定的类型事实。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct UnitSafeMemberDescriptor {
    pub(crate) expression: UnitExpressionId,
    pub(crate) receiver: UnitExpressionId,
    pub(crate) field: UnitSymbolId,
    pub(crate) receiver_type: UnitTypeId,
    pub(crate) inner_type: UnitTypeId,
    pub(crate) field_type: UnitTypeId,
    pub(crate) result_type: UnitTypeId,
}

impl UnitSafeMemberDescriptor {
    /// `?.` 成员表达式身份。
    #[must_use]
    pub fn expression(&self) -> UnitExpressionId {
        self.expression
    }
    /// 唯一一次求值的 receiver。
    #[must_use]
    pub fn receiver(&self) -> UnitExpressionId {
        self.receiver
    }
    /// 被读取的字段声明。
    #[must_use]
    pub fn field(&self) -> UnitSymbolId {
        self.field
    }
    /// receiver 的可空类型。
    #[must_use]
    pub fn receiver_type(&self) -> UnitTypeId {
        self.receiver_type
    }
    /// 非空 edge 上 receiver 的 nominal 类型。
    #[must_use]
    pub fn inner_type(&self) -> UnitTypeId {
        self.inner_type
    }
    /// 字段声明类型（Copyable）。
    #[must_use]
    pub fn field_type(&self) -> UnitTypeId {
        self.field_type
    }
    /// 整个 `?.` 表达式的可空结果类型。
    #[must_use]
    pub fn result_type(&self) -> UnitTypeId {
        self.result_type
    }
}

impl CompilationUnitTypes {
    /// 返回按表达式身份排序的安全成员事实。
    #[must_use]
    pub fn safe_members(&self) -> &[UnitSafeMemberDescriptor] {
        &self.nullable.safe_members
    }

    /// 查询指定 `?.` 表达式的安全成员事实。
    #[must_use]
    pub fn safe_member(&self, expression: UnitExpressionId) -> Option<UnitSafeMemberDescriptor> {
        self.nullable
            .safe_members
            .binary_search_by_key(&expression, |fact| fact.expression)
            .ok()
            .map(|index| self.nullable.safe_members[index])
    }
}
