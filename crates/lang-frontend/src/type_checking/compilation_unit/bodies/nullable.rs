use super::{CompilationUnitTypes, UnitExpressionId, UnitTypeId};
use crate::name_resolution::UnitSymbolId;
use std::collections::BTreeSet;

/// 一个 source-qualified symbol 使用点已由控制流证明为非空。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct UnitNonNullUseDescriptor {
    expression: UnitExpressionId,
    symbol: UnitSymbolId,
    declared_type: UnitTypeId,
    narrowed_type: UnitTypeId,
    string_when_subject: Option<UnitExpressionId>,
}

impl UnitNonNullUseDescriptor {
    pub(crate) const fn new(
        expression: UnitExpressionId,
        symbol: UnitSymbolId,
        declared_type: UnitTypeId,
        narrowed_type: UnitTypeId,
        string_when_subject: Option<UnitExpressionId>,
    ) -> Self {
        Self {
            expression,
            symbol,
            declared_type,
            narrowed_type,
            string_when_subject,
        }
    }

    /// 返回被窄化的 source-qualified expression 使用点。
    #[must_use]
    pub const fn expression(self) -> UnitExpressionId {
        self.expression
    }

    /// 返回该使用点解析到的 source-qualified symbol。
    #[must_use]
    pub const fn symbol(self) -> UnitSymbolId {
        self.symbol
    }

    /// 返回 symbol 的 nullable 声明类型。
    #[must_use]
    pub const fn declared_type(self) -> UnitTypeId {
        self.declared_type
    }

    /// 返回当前 edge 上证明成立的非空 inner type。
    #[must_use]
    pub const fn narrowed_type(self) -> UnitTypeId {
        self.narrowed_type
    }

    /// 多分支 String? 的 else 中仍与本次读取同代的具名主体（去括号）。
    #[must_use]
    pub const fn string_when_subject(self) -> Option<UnitExpressionId> {
        self.string_when_subject
    }
}

/// 一个 null equality condition 对 source-qualified symbol 建立的 edge fact。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct UnitNullComparisonDescriptor {
    expression: UnitExpressionId,
    symbol: UnitSymbolId,
    nullable_type: UnitTypeId,
    non_null_when_true: bool,
}

impl UnitNullComparisonDescriptor {
    pub(crate) const fn new(
        expression: UnitExpressionId,
        symbol: UnitSymbolId,
        nullable_type: UnitTypeId,
        non_null_when_true: bool,
    ) -> Self {
        Self {
            expression,
            symbol,
            nullable_type,
            non_null_when_true,
        }
    }

    /// 返回产生 edge fact 的 source-qualified equality expression。
    #[must_use]
    pub const fn expression(self) -> UnitExpressionId {
        self.expression
    }

    /// 返回被比较的 source-qualified symbol。
    #[must_use]
    pub const fn symbol(self) -> UnitSymbolId {
        self.symbol
    }

    /// 返回 symbol 的 nullable 声明类型。
    #[must_use]
    pub const fn nullable_type(self) -> UnitTypeId {
        self.nullable_type
    }

    /// 返回非空事实是否建立在 condition 的 true edge。
    #[must_use]
    pub const fn non_null_when_true(self) -> bool {
        self.non_null_when_true
    }
}

/// trial 必须整体快照和回滚的 nullable typed facts。
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct UnitNullableFacts {
    pub(crate) whens: Vec<super::UnitNullableWhenDescriptor>,
    pub(crate) when_uses: Vec<super::UnitNullableWhenUseWitness>,
    pub(crate) non_null_assertions: Vec<super::UnitNonNullAssertionDescriptor>,
    pub(crate) non_null_uses: Vec<UnitNonNullUseDescriptor>,
    pub(crate) null_comparisons: Vec<UnitNullComparisonDescriptor>,
    /// SPEC-1334：lambda body → 形成时已证明非空、且 body 内按非空读取的外层 symbol。
    pub(crate) lambda_entry_non_null:
        std::collections::BTreeMap<super::UnitStatementId, BTreeSet<UnitSymbolId>>,
    pub(crate) map_value_presence: std::collections::BTreeMap<
        UnitExpressionId,
        (UnitNullComparisonDescriptor, super::UnitStatementId),
    >,
    /// SPEC-0931：`r?.field` 的 Copyable 字段读取事实。
    pub(crate) safe_members: Vec<super::UnitSafeMemberDescriptor>,
    /// SPEC-1405：顺序容器或 Map 的 `r?.size` 读取事实。
    pub(crate) safe_sizes: Vec<super::UnitSafeSizeDescriptor>,
}

impl CompilationUnitTypes {
    /// Compiler-only observation of the value loan in the source-qualified Map provider.
    /// This is deliberately not a flow proof or an ordinary comparison descriptor.
    pub fn map_value_presence(
        &self,
        expression: UnitExpressionId,
    ) -> Option<(UnitNullComparisonDescriptor, super::UnitStatementId)> {
        self.nullable.map_value_presence.get(&expression).copied()
    }

    /// 返回源码稳定顺序的已证明非空 symbol 使用点。
    #[must_use]
    pub fn non_null_uses(&self) -> &[UnitNonNullUseDescriptor] {
        &self.nullable.non_null_uses
    }

    /// 查询指定 source-qualified expression 的非空使用事实。
    #[must_use]
    pub fn non_null_use(&self, expression: UnitExpressionId) -> Option<UnitNonNullUseDescriptor> {
        self.nullable
            .non_null_uses
            .iter()
            .copied()
            .find(|descriptor| descriptor.expression() == expression)
    }

    /// 该 symbol 在形成 `body` 所属 lambda 时是否已证明非空，且 body 内有按非空读取的使用点。
    ///
    /// body 内部自行判空得到的收窄不在此列，后端不得据此在入口取出内值。
    #[must_use]
    pub fn lambda_entry_non_null(
        &self,
        body: super::UnitStatementId,
        symbol: UnitSymbolId,
    ) -> bool {
        self.nullable
            .lambda_entry_non_null
            .get(&body)
            .is_some_and(|symbols| symbols.contains(&symbol))
    }

    /// 返回源码稳定顺序的 null equality edge facts。
    #[must_use]
    pub fn null_comparisons(&self) -> &[UnitNullComparisonDescriptor] {
        &self.nullable.null_comparisons
    }

    /// 查询指定 source-qualified equality expression 的 null comparison fact。
    #[must_use]
    pub fn null_comparison(
        &self,
        expression: UnitExpressionId,
    ) -> Option<UnitNullComparisonDescriptor> {
        self.nullable
            .null_comparisons
            .iter()
            .copied()
            .find(|descriptor| descriptor.expression() == expression)
    }
}
