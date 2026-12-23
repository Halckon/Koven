use super::{
    CompilationUnitTypes, UnitExpressionId, UnitMapWhenMembershipDescriptor, UnitTypeId,
    UnitWhenSelector,
};
use crate::{name_resolution::UnitSymbolId, type_checking::IntrinsicCallable};
use std::collections::BTreeMap;
/// source-qualified 消费式 Map 类型移交。
pub type UnitMapConsumeDescriptor =
    crate::type_checking::MapConsumeDescriptor<UnitExpressionId, UnitTypeId, UnitSymbolId>;
/// source-qualified 确定 Map 槽位借用。
pub type UnitMapRequireValueDescriptor =
    crate::type_checking::MapRequireValueDescriptor<UnitExpressionId, UnitTypeId>;

/// compilation-unit 中经过 Phase 2 检查的 Map 构造调用 (`mapOf()` / `mutableMapOf()`，
/// 以及 v0.90 的非空形式 `mapOf(p1, ..., pn)`)。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct UnitMapConstructionDescriptor {
    expression: UnitExpressionId,
    callable: IntrinsicCallable,
    map_type: UnitTypeId,
    key_type: UnitTypeId,
    value_type: UnitTypeId,
    /// 非空形式中每个实参的形参类型 `Pair<K, V>`；空构造为 `None`。
    entry_type: Option<UnitTypeId>,
}

impl UnitMapConstructionDescriptor {
    pub(crate) const fn new(
        expression: UnitExpressionId,
        callable: IntrinsicCallable,
        map_type: UnitTypeId,
        key_type: UnitTypeId,
        value_type: UnitTypeId,
        entry_type: Option<UnitTypeId>,
    ) -> Self {
        Self {
            expression,
            callable,
            map_type,
            key_type,
            value_type,
            entry_type,
        }
    }

    /// 返回非空构造中每个 `Pair<K, V>` 实参的形参类型；空构造返回 `None`。
    #[must_use]
    pub const fn entry_type(self) -> Option<UnitTypeId> {
        self.entry_type
    }

    /// 返回 Map 构造调用的表达式节点。
    #[must_use]
    pub const fn expression(self) -> UnitExpressionId {
        self.expression
    }

    /// 返回内建调用目标 (`MapOf` 或 `MutableMapOf`)。
    #[must_use]
    pub const fn callable(self) -> IntrinsicCallable {
        self.callable
    }

    /// 返回构造的目标 Map 类型标识。
    #[must_use]
    pub const fn map_type(self) -> UnitTypeId {
        self.map_type
    }

    /// 返回键类型标识。
    #[must_use]
    pub const fn key_type(self) -> UnitTypeId {
        self.key_type
    }

    /// 返回值类型标识。
    #[must_use]
    pub const fn value_type(self) -> UnitTypeId {
        self.value_type
    }
}

/// compilation-unit 中 Map 的 `size` 属性访问描述符。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct UnitMapSizeDescriptor {
    expression: UnitExpressionId,
    receiver: UnitExpressionId,
    map_type: UnitTypeId,
}

impl UnitMapSizeDescriptor {
    pub(crate) const fn new(
        expression: UnitExpressionId,
        receiver: UnitExpressionId,
        map_type: UnitTypeId,
    ) -> Self {
        Self {
            expression,
            receiver,
            map_type,
        }
    }

    /// 返回访问 `size` 属性的成员表达式节点。
    #[must_use]
    pub const fn expression(self) -> UnitExpressionId {
        self.expression
    }

    /// 返回 Map receiver 表达式节点。
    #[must_use]
    pub const fn receiver(self) -> UnitExpressionId {
        self.receiver
    }

    /// 返回 Map 容器类型标识。
    #[must_use]
    pub const fn map_type(self) -> UnitTypeId {
        self.map_type
    }
}

/// Map 查询的源码形态，决定操作数顺序及一次查询后的取反。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UnitMapContainsForm {
    /// 接收者先于键实参。
    Method,
    /// 键先于 Map；`!in` 对同次查询取反。
    Infix {
        /// Whether the source operator is `!in`.
        negated: bool,
    },
}

/// compilation-unit 中经 Phase 2 检查的 Map 包含性查询。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct UnitMapContainsDescriptor {
    expression: UnitExpressionId,
    receiver: UnitExpressionId,
    key: UnitExpressionId,
    key_type: UnitTypeId,
    form: UnitMapContainsForm,
}

impl UnitMapContainsDescriptor {
    pub(crate) const fn new(
        expression: UnitExpressionId,
        receiver: UnitExpressionId,
        key: UnitExpressionId,
        key_type: UnitTypeId,
        form: UnitMapContainsForm,
    ) -> Self {
        Self {
            expression,
            receiver,
            key,
            key_type,
            form,
        }
    }

    /// 返回包含性查询的表达式节点。
    #[must_use]
    pub const fn expression(self) -> UnitExpressionId {
        self.expression
    }

    /// 返回 Map receiver 表达式节点。
    #[must_use]
    pub const fn receiver(self) -> UnitExpressionId {
        self.receiver
    }

    /// 返回查找键实参表达式节点。
    #[must_use]
    pub const fn key(self) -> UnitExpressionId {
        self.key
    }

    /// 返回查找键类型标识。
    #[must_use]
    pub const fn key_type(self) -> UnitTypeId {
        self.key_type
    }
    /// 返回经过检查的查询形态。
    #[must_use]
    pub const fn form(self) -> UnitMapContainsForm {
        self.form
    }
}

/// compilation-unit 中 Map 的 `get` 方法或下标读取 `map[key]` 描述符。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct UnitMapGetDescriptor {
    expression: UnitExpressionId,
    receiver: UnitExpressionId,
    key: UnitExpressionId,
    key_type: UnitTypeId,
    value_type: UnitTypeId,
    result_type: UnitTypeId,
}

impl UnitMapGetDescriptor {
    pub(crate) const fn new(
        expression: UnitExpressionId,
        receiver: UnitExpressionId,
        key: UnitExpressionId,
        key_type: UnitTypeId,
        value_type: UnitTypeId,
        result_type: UnitTypeId,
    ) -> Self {
        Self {
            expression,
            receiver,
            key,
            key_type,
            value_type,
            result_type,
        }
    }

    /// 返回 `get` 调用或下标表达式节点。
    #[must_use]
    pub const fn expression(self) -> UnitExpressionId {
        self.expression
    }

    /// 返回 Map receiver 表达式节点。
    #[must_use]
    pub const fn receiver(self) -> UnitExpressionId {
        self.receiver
    }

    /// 返回查询键实参表达式节点。
    #[must_use]
    pub const fn key(self) -> UnitExpressionId {
        self.key
    }

    /// 返回查询键类型标识。
    #[must_use]
    pub const fn key_type(self) -> UnitTypeId {
        self.key_type
    }

    /// 返回值类型标识。
    #[must_use]
    pub const fn value_type(self) -> UnitTypeId {
        self.value_type
    }

    /// 返回查询结果类型标识 (通常为 `V?`)。
    #[must_use]
    pub const fn result_type(self) -> UnitTypeId {
        self.result_type
    }
}

/// compilation-unit 中 MutableMap 的 `put` 方法或下标赋值 `map[key] = value` 描述符。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct UnitMapPutDescriptor {
    expression: UnitExpressionId,
    receiver: UnitExpressionId,
    key: UnitExpressionId,
    value: UnitExpressionId,
    key_type: UnitTypeId,
    value_type: UnitTypeId,
}

impl UnitMapPutDescriptor {
    pub(crate) const fn new(
        expression: UnitExpressionId,
        receiver: UnitExpressionId,
        key: UnitExpressionId,
        value: UnitExpressionId,
        key_type: UnitTypeId,
        value_type: UnitTypeId,
    ) -> Self {
        Self {
            expression,
            receiver,
            key,
            value,
            key_type,
            value_type,
        }
    }

    /// 返回 `put` 调用或赋值表达式节点。
    #[must_use]
    pub const fn expression(self) -> UnitExpressionId {
        self.expression
    }

    /// 返回 MutableMap receiver 表达式节点。
    #[must_use]
    pub const fn receiver(self) -> UnitExpressionId {
        self.receiver
    }

    /// 返回插入键实参表达式节点。
    #[must_use]
    pub const fn key(self) -> UnitExpressionId {
        self.key
    }

    /// 返回插入值实参表达式节点。
    #[must_use]
    pub const fn value(self) -> UnitExpressionId {
        self.value
    }

    /// 返回键类型标识。
    #[must_use]
    pub const fn key_type(self) -> UnitTypeId {
        self.key_type
    }

    /// 返回值类型标识。
    #[must_use]
    pub const fn value_type(self) -> UnitTypeId {
        self.value_type
    }
}

/// compilation-unit 中 MutableMap 的 `remove` 方法调用描述符。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct UnitMapRemoveDescriptor {
    expression: UnitExpressionId,
    receiver: UnitExpressionId,
    key: UnitExpressionId,
    key_type: UnitTypeId,
    value_type: UnitTypeId,
    result_type: UnitTypeId,
}

impl UnitMapRemoveDescriptor {
    pub(crate) const fn new(
        expression: UnitExpressionId,
        receiver: UnitExpressionId,
        key: UnitExpressionId,
        key_type: UnitTypeId,
        value_type: UnitTypeId,
        result_type: UnitTypeId,
    ) -> Self {
        Self {
            expression,
            receiver,
            key,
            key_type,
            value_type,
            result_type,
        }
    }

    /// 返回 `remove` 调用的表达式节点。
    #[must_use]
    pub const fn expression(self) -> UnitExpressionId {
        self.expression
    }

    /// 返回 MutableMap receiver 表达式节点。
    #[must_use]
    pub const fn receiver(self) -> UnitExpressionId {
        self.receiver
    }

    /// 返回移除键实参表达式节点。
    #[must_use]
    pub const fn key(self) -> UnitExpressionId {
        self.key
    }

    /// 返回键类型标识。
    #[must_use]
    pub const fn key_type(self) -> UnitTypeId {
        self.key_type
    }

    /// 返回值类型标识。
    #[must_use]
    pub const fn value_type(self) -> UnitTypeId {
        self.value_type
    }

    /// 返回移除结果类型标识 (通常为 `V?`)。
    #[must_use]
    pub const fn result_type(self) -> UnitTypeId {
        self.result_type
    }
}

/// compilation-unit 中所有 Map 相关的结构化操作描述符集合。
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct UnitMapDescriptors {
    pub(crate) iterations: Vec<crate::type_checking::UnitMapIterationDescriptor>,
    pub(crate) constructions: Vec<UnitMapConstructionDescriptor>,
    pub(crate) consumes: Vec<UnitMapConsumeDescriptor>,
    pub(crate) sizes: Vec<UnitMapSizeDescriptor>,
    pub(crate) contains_calls: Vec<UnitMapContainsDescriptor>,
    pub(super) when_memberships: BTreeMap<UnitWhenSelector, UnitMapWhenMembershipDescriptor>,
    pub(crate) gets: Vec<UnitMapGetDescriptor>,
    pub(crate) requires: Vec<UnitMapRequireValueDescriptor>,
    pub(crate) with_values:
        Vec<crate::type_checking::MapWithValueDescriptor<UnitExpressionId, UnitTypeId>>,
    pub(crate) puts: Vec<UnitMapPutDescriptor>,
    pub(crate) removes: Vec<UnitMapRemoveDescriptor>,
}

impl CompilationUnitTypes {
    /// Query authenticated membership at an actual ordinary when selector.
    #[must_use]
    pub fn map_when_membership(
        &self,
        control: UnitExpressionId,
        entry: usize,
        alternative: usize,
    ) -> Option<&UnitMapWhenMembershipDescriptor> {
        self.map_descriptors
            .when_memberships
            .get(&UnitWhenSelector::new(control, entry, alternative))
    }

    /// 编译单元中所有消费式 Map 类型移交事实。
    #[must_use]
    pub fn map_consumes(&self) -> &[UnitMapConsumeDescriptor] {
        &self.map_descriptors.consumes
    }
    /// 按 source-qualified 调用身份查询消费式移交。
    #[must_use]
    pub fn map_consume(&self, expression: UnitExpressionId) -> Option<&UnitMapConsumeDescriptor> {
        self.map_descriptors
            .consumes
            .iter()
            .find(|descriptor| descriptor.expression() == expression)
    }

    /// 编译单元中的确定槽位借用查询。
    pub fn map_require_values(&self) -> &[UnitMapRequireValueDescriptor] {
        &self.map_descriptors.requires
    }
    /// 按 source-qualified 调用 identity 查询确定槽位借用。
    pub fn map_require_value(
        &self,
        expression: UnitExpressionId,
    ) -> Option<&UnitMapRequireValueDescriptor> {
        self.map_descriptors
            .requires
            .iter()
            .find(|d| d.expression() == expression)
    }
    /// 普通与内建调用的借用返回合同。
    pub fn call_borrow_return(
        &self,
        expression: UnitExpressionId,
    ) -> Option<crate::type_checking::BorrowReturnContract> {
        self.map_require_value(expression)
            .map(|d| d.borrow_return())
            .or_else(|| self.call(expression).and_then(|d| d.borrow_return()))
    }

    /// 返回编译单元中所有 Map 构造调用描述符。
    #[must_use]
    pub fn map_constructions(&self) -> &[UnitMapConstructionDescriptor] {
        &self.map_descriptors.constructions
    }

    /// 按表达式 ID 查询 Map 构造描述符。
    #[must_use]
    pub fn map_construction(
        &self,
        expression: UnitExpressionId,
    ) -> Option<&UnitMapConstructionDescriptor> {
        self.map_descriptors
            .constructions
            .iter()
            .find(|descriptor| descriptor.expression() == expression)
    }

    /// 返回编译单元中所有 Map `size` 访问描述符。
    #[must_use]
    pub fn map_sizes(&self) -> &[UnitMapSizeDescriptor] {
        &self.map_descriptors.sizes
    }

    /// 按表达式 ID 查询 Map `size` 访问描述符。
    #[must_use]
    pub fn map_size(&self, expression: UnitExpressionId) -> Option<&UnitMapSizeDescriptor> {
        self.map_descriptors
            .sizes
            .iter()
            .find(|descriptor| descriptor.expression() == expression)
    }

    /// 返回编译单元中所有 Map `contains` 调用描述符。
    #[must_use]
    pub fn map_contains_calls(&self) -> &[UnitMapContainsDescriptor] {
        &self.map_descriptors.contains_calls
    }

    /// 按表达式 ID 查询 Map `contains` 调用描述符。
    #[must_use]
    pub fn map_contains(&self, expression: UnitExpressionId) -> Option<&UnitMapContainsDescriptor> {
        self.map_descriptors
            .contains_calls
            .iter()
            .find(|descriptor| descriptor.expression() == expression)
    }

    /// 返回编译单元中所有 Map `get` 及下标读取描述符。
    #[must_use]
    pub fn map_gets(&self) -> &[UnitMapGetDescriptor] {
        &self.map_descriptors.gets
    }

    /// 按表达式 ID 查询 Map `get` 及下标读取描述符。
    #[must_use]
    pub fn map_get(&self, expression: UnitExpressionId) -> Option<&UnitMapGetDescriptor> {
        self.map_descriptors
            .gets
            .iter()
            .find(|descriptor| descriptor.expression() == expression)
    }

    /// 返回编译单元中所有 MutableMap `put` 及下标赋值描述符。
    #[must_use]
    pub fn map_puts(&self) -> &[UnitMapPutDescriptor] {
        &self.map_descriptors.puts
    }

    /// 按表达式 ID 查询 MutableMap `put` 及下标赋值描述符。
    #[must_use]
    pub fn map_put(&self, expression: UnitExpressionId) -> Option<&UnitMapPutDescriptor> {
        self.map_descriptors
            .puts
            .iter()
            .find(|descriptor| descriptor.expression() == expression)
    }

    /// 返回编译单元中所有 MutableMap `remove` 调用描述符。
    #[must_use]
    pub fn map_removes(&self) -> &[UnitMapRemoveDescriptor] {
        &self.map_descriptors.removes
    }

    /// 按表达式 ID 查询 MutableMap `remove` 调用描述符。
    #[must_use]
    pub fn map_remove(&self, expression: UnitExpressionId) -> Option<&UnitMapRemoveDescriptor> {
        self.map_descriptors
            .removes
            .iter()
            .find(|descriptor| descriptor.expression() == expression)
    }
}

impl CompilationUnitTypes {
    /// 编译单元的同步作用域访问描述符。
    pub fn map_with_values(
        &self,
    ) -> &[crate::type_checking::MapWithValueDescriptor<UnitExpressionId, UnitTypeId>] {
        &self.map_descriptors.with_values
    }
    /// 查询 source-qualified 同步作用域访问。
    pub fn map_with_value(
        &self,
        expression: UnitExpressionId,
    ) -> Option<&crate::type_checking::MapWithValueDescriptor<UnitExpressionId, UnitTypeId>> {
        self.map_descriptors
            .with_values
            .iter()
            .find(|d| d.expression() == expression)
    }
}
