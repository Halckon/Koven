use super::{UnitExpressionId, UnitTypeId};
use crate::{source::Span, type_checking::SequentialContainerKind};

/// Compilation unit 级别的 `Array.swap(i, j)` / `MutableList.swap(i, j)` 元素对换描述符。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct UnitContainerSwapDescriptor {
    expression: UnitExpressionId,
    receiver: UnitExpressionId,
    first_index: UnitExpressionId,
    second_index: UnitExpressionId,
    container: SequentialContainerKind,
    container_type: UnitTypeId,
    element_type: UnitTypeId,
    result_type: UnitTypeId,
    span: Span,
}

impl UnitContainerSwapDescriptor {
    #[allow(clippy::too_many_arguments)]
    pub(crate) const fn new(
        expression: UnitExpressionId,
        receiver: UnitExpressionId,
        first_index: UnitExpressionId,
        second_index: UnitExpressionId,
        container: SequentialContainerKind,
        container_type: UnitTypeId,
        element_type: UnitTypeId,
        result_type: UnitTypeId,
        span: Span,
    ) -> Self {
        Self {
            expression,
            receiver,
            first_index,
            second_index,
            container,
            container_type,
            element_type,
            result_type,
            span,
        }
    }

    /// 返回拥有该调用的 call expression identity。
    #[must_use]
    pub const fn expression(self) -> UnitExpressionId {
        self.expression
    }

    /// 返回只求值一次的 receiver expression identity。
    #[must_use]
    pub const fn receiver(self) -> UnitExpressionId {
        self.receiver
    }

    /// 返回第一个下标的 expression identity。
    #[must_use]
    pub const fn first_index(self) -> UnitExpressionId {
        self.first_index
    }

    /// 返回第二个下标的 expression identity。
    #[must_use]
    pub const fn second_index(self) -> UnitExpressionId {
        self.second_index
    }

    /// 返回 receiver 的封闭容器种类（Array 或 MutableList）。
    #[must_use]
    pub const fn container(self) -> SequentialContainerKind {
        self.container
    }

    /// 返回完整容器类型。
    #[must_use]
    pub const fn container_type(self) -> UnitTypeId {
        self.container_type
    }

    /// 返回保持不擦除的元素类型。
    #[must_use]
    pub const fn element_type(self) -> UnitTypeId {
        self.element_type
    }

    /// 返回 Unit 结果类型。
    #[must_use]
    pub const fn result_type(self) -> UnitTypeId {
        self.result_type
    }

    /// 返回调用的源码范围。
    #[must_use]
    pub const fn span(self) -> Span {
        self.span
    }
}
