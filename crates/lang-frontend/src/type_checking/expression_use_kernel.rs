//! F6 第四十三片：`type_checking/expression_use` 零分配共享纯内核。
//!
//! 将语句容器尾表达式值语境、元素语句位判定、表达式语句传播分类、`inout` 存储解包步进与
//! 控制流分支尾动作抽离为纯函数，由生产 `expression_use.rs` 与 Kani harness 直接共享。

/// 包含子语句序列的 AST 容器形态。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum StatementContainerKind {
    Block,
    LambdaBody,
    ControlBody,
}

/// 参与 `expression_use` 传播与 `inout` 解包的表达式形态。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ExpressionNodeShape {
    Group,
    Name,
    If,
    When,
    Other,
}

/// `mark_statement_expression` 对当前表达式节点的传播分派。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum StatementPropagationKind {
    UnwrapGroup,
    ControlIf,
    ControlWhen,
    Leaf,
}

/// `mark_inout_storage_name` 的单步解包动作。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum InoutStorageStep {
    UnwrapGroup,
    MarkInoutStorage,
    Stop,
}

/// `mark_control_tail` 看到的分支体语句形态。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ControlTailKind {
    Expression,
    ControlBody,
    Other,
}

/// `mark_control_tail` 的执行动作。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ControlTailAction {
    MarkExpression,
    InspectLastElement,
    Stop,
}

/// 判定容器末尾元素是否处于值语境（`Block` 为 `false`，`LambdaBody`/`ControlBody` 为 `true`）。
#[inline]
pub(crate) const fn tail_is_value_context(kind: StatementContainerKind) -> bool {
    match kind {
        StatementContainerKind::Block => false,
        StatementContainerKind::LambdaBody | StatementContainerKind::ControlBody => true,
    }
}

/// 判定容器内第 `index` 个元素（共 `len` 个）是否处于语句位（需要标记为 `ExpressionUse::Statement`）。
///
/// 对 `Block` 覆盖全部 `index < len`；对 `LambdaBody` 与 `ControlBody` 仅排除最后一个元素
/// `index + 1 == len`（无算术溢出）。
#[inline]
pub(crate) const fn is_statement_position_element(
    kind: StatementContainerKind,
    index: usize,
    len: usize,
) -> bool {
    index < len && (!tail_is_value_context(kind) || index + 1 < len)
}

/// 判定 `mark_inout_storage_name` 在当前表达式形态上的单步动作。
#[inline]
pub(crate) const fn inout_storage_step(shape: ExpressionNodeShape) -> InoutStorageStep {
    match shape {
        ExpressionNodeShape::Group => InoutStorageStep::UnwrapGroup,
        ExpressionNodeShape::Name => InoutStorageStep::MarkInoutStorage,
        ExpressionNodeShape::If | ExpressionNodeShape::When | ExpressionNodeShape::Other => {
            InoutStorageStep::Stop
        }
    }
}

/// 判定 `mark_statement_expression` 在当前表达式形态上的传播分派。
#[inline]
pub(crate) const fn statement_propagation_kind(
    shape: ExpressionNodeShape,
) -> StatementPropagationKind {
    match shape {
        ExpressionNodeShape::Group => StatementPropagationKind::UnwrapGroup,
        ExpressionNodeShape::If => StatementPropagationKind::ControlIf,
        ExpressionNodeShape::When => StatementPropagationKind::ControlWhen,
        ExpressionNodeShape::Name | ExpressionNodeShape::Other => StatementPropagationKind::Leaf,
    }
}

/// 判定 `mark_control_tail` 在分支体语句上的执行动作。
#[inline]
pub(crate) const fn control_tail_action(
    kind: ControlTailKind,
    has_last_element: bool,
) -> ControlTailAction {
    match kind {
        ControlTailKind::Expression => ControlTailAction::MarkExpression,
        ControlTailKind::ControlBody => {
            if has_last_element {
                ControlTailAction::InspectLastElement
            } else {
                ControlTailAction::Stop
            }
        }
        ControlTailKind::Other => ControlTailAction::Stop,
    }
}
