//! Compilation unit 级别的 `MutableList.insertAt` 描述符。
use super::{UnitExpressionId, UnitTypeId};

/// Compilation unit 级别的 MutableList.insertAt 元素插入描述符。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct UnitContainerInsertAtDescriptor {
    expression: UnitExpressionId,
    receiver: UnitExpressionId,
    index: UnitExpressionId,
    element: UnitExpressionId,
    container_type: UnitTypeId,
    element_type: UnitTypeId,
    result_type: UnitTypeId,
    span: crate::source::Span,
}

impl UnitContainerInsertAtDescriptor {
    #[allow(clippy::too_many_arguments)]
    pub(crate) const fn new(
        expression: UnitExpressionId,
        receiver: UnitExpressionId,
        index: UnitExpressionId,
        element: UnitExpressionId,
        container_type: UnitTypeId,
        element_type: UnitTypeId,
        result_type: UnitTypeId,
        span: crate::source::Span,
    ) -> Self {
        Self {
            expression,
            receiver,
            index,
            element,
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

    /// 返回插入位置的 index expression identity。
    #[must_use]
    pub const fn index(self) -> UnitExpressionId {
        self.index
    }

    /// 返回插入的 element expression identity。
    #[must_use]
    pub const fn element(self) -> UnitExpressionId {
        self.element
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
    pub const fn span(self) -> crate::source::Span {
        self.span
    }
}
