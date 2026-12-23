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

    /// 返回按表达式身份排序的安全 `.size` 事实。
    #[must_use]
    pub fn safe_sizes(&self) -> &[UnitSafeSizeDescriptor] {
        &self.nullable.safe_sizes
    }

    /// 查询指定 `?.size` 表达式的安全长度读取事实。
    #[must_use]
    pub fn safe_size(&self, expression: UnitExpressionId) -> Option<UnitSafeSizeDescriptor> {
        self.nullable
            .safe_sizes
            .binary_search_by_key(&expression, |fact| fact.expression)
            .ok()
            .map(|index| self.nullable.safe_sizes[index])
    }
}

/// SPEC-1315 / SPEC-1317：安全 `?.size` / `?.length` / `?.isEmpty()` 读取的目标内建种类。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UnitSafeSizeKind {
    /// `List<T>?` / `MutableList<T>?` / `Array<T>?`（及非空 `?.size`）。
    Container(crate::type_checking::SequentialContainerKind),
    /// `Map<K, V>?` / `MutableMap<K, V>?`（及非空 `?.size`）。
    Map,
    /// `String?`（及非空 `String`）的 `?.length`（UTF-8 字节数，`Int?`）。
    StringLength,
    /// `String?`（及非空 `String`）的 `?.isEmpty()`（`byteLength() == 0`，`Boolean?`）。
    StringIsEmpty,
    /// `IntRange?` / `LongRange?`（及非空 `?.size`），结果为 `Int?` / `Long?`。
    IntegerRange(crate::type_checking::BuiltinType),
}

/// SPEC-1315：一次容器或 Map `r?.size` 的类型事实（结果为 `Int?`）。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct UnitSafeSizeDescriptor {
    pub(crate) expression: UnitExpressionId,
    pub(crate) receiver: UnitExpressionId,
    pub(crate) kind: UnitSafeSizeKind,
    pub(crate) receiver_type: UnitTypeId,
    pub(crate) inner_type: UnitTypeId,
    pub(crate) result_type: UnitTypeId,
}

impl UnitSafeSizeDescriptor {
    /// `?.size` 成员表达式身份。
    #[must_use]
    pub fn expression(&self) -> UnitExpressionId {
        self.expression
    }
    /// 唯一一次求值的 receiver。
    #[must_use]
    pub fn receiver(&self) -> UnitExpressionId {
        self.receiver
    }
    /// 被读取长度的内建容器种类。
    #[must_use]
    pub fn kind(&self) -> UnitSafeSizeKind {
        self.kind
    }
    /// receiver 的声明类型（可空或非空）。
    #[must_use]
    pub fn receiver_type(&self) -> UnitTypeId {
        self.receiver_type
    }
    /// 非空 edge 上 receiver 的容器类型。
    #[must_use]
    pub fn inner_type(&self) -> UnitTypeId {
        self.inner_type
    }
    /// 整个 `?.size` 表达式的可空结果类型（`Int?`）。
    #[must_use]
    pub fn result_type(&self) -> UnitTypeId {
        self.result_type
    }
}
