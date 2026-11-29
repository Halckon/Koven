//! F6 第四十六片：`type_checking/nullable_when` 与 `control_body` 零分配共享纯内核。
//!
//! 将 `WhenDomain` 的可达性/非空性判定、有限域原子 `Null` 扫描、函数尾 `}` 诊断范围起点计算，
//! 以及 `control_body` 尾表达式与 `null` 表达式解包步进抽离为纯函数，由生产代码与 Kani harness 共享。

use super::WhenDomainAtom;

/// `WhenDomain` 的无堆分配标签视图。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum WhenDomainTag {
    Empty,
    Null,
    NonNull,
    Nullable,
    Finite,
}

/// `control_body::tail_expression` 看到的语句形态。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ControlBodyStmtKind {
    ControlBody,
    Expression,
    Other,
}

/// `control_body::tail_expression` 的单步动作。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ControlBodyTailStep {
    DescendLast,
    YieldExpression,
    Stop,
}

/// `control_body::null_expression` 看到的表达式形态。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum NullExprShape {
    Group,
    NullLiteral,
    Other,
}

/// `control_body::null_expression` 的单步动作。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum NullExprStep {
    UnwrapGroup,
    IsNull,
    NotNull,
}

/// 在有限域原子切片中执行无堆分配 `WhenDomainAtom::Null` 成员查询。
#[inline]
pub(crate) fn atoms_contain_null(atoms: &[WhenDomainAtom]) -> bool {
    let mut index = 0;
    while index < atoms.len() {
        if matches!(atoms[index], WhenDomainAtom::Null) {
            return true;
        }
        index += 1;
    }
    false
}

/// 判定 `WhenDomain` 是否为空（不可达）。
#[inline]
pub(crate) const fn when_domain_is_empty(tag: WhenDomainTag, finite_len: usize) -> bool {
    match tag {
        WhenDomainTag::Empty => true,
        WhenDomainTag::Finite => finite_len == 0,
        WhenDomainTag::Null | WhenDomainTag::NonNull | WhenDomainTag::Nullable => false,
    }
}

/// 判定 `WhenDomain` 是否非空且每个可达值均非 `null`（空域永不发布非空证明）。
#[inline]
pub(crate) const fn when_domain_is_non_null(
    tag: WhenDomainTag,
    finite_len: usize,
    contains_null: bool,
) -> bool {
    match tag {
        WhenDomainTag::NonNull => true,
        WhenDomainTag::Finite => finite_len > 0 && !contains_null,
        WhenDomainTag::Empty | WhenDomainTag::Null | WhenDomainTag::Nullable => false,
    }
}

/// 计算函数体结束位置诊断 Span 的起点：若源码以 `}` 结尾则回退 1 字节（饱和减法防下溢）。
#[inline]
pub(crate) const fn function_end_span_start(span_end: usize, ends_with_close_brace: bool) -> usize {
    if ends_with_close_brace {
        span_end.saturating_sub(1)
    } else {
        span_end
    }
}

/// 判定 `control_body::tail_expression` 在当前语句上的单步动作。
#[inline]
pub(crate) const fn control_body_tail_step(
    kind: ControlBodyStmtKind,
    has_last: bool,
) -> ControlBodyTailStep {
    match kind {
        ControlBodyStmtKind::ControlBody => {
            if has_last {
                ControlBodyTailStep::DescendLast
            } else {
                ControlBodyTailStep::Stop
            }
        }
        ControlBodyStmtKind::Expression => ControlBodyTailStep::YieldExpression,
        ControlBodyStmtKind::Other => ControlBodyTailStep::Stop,
    }
}

/// 判定 `control_body::null_expression` 在当前表达式上的单步动作。
#[inline]
pub(crate) const fn null_expr_step(shape: NullExprShape) -> NullExprStep {
    match shape {
        NullExprShape::Group => NullExprStep::UnwrapGroup,
        NullExprShape::NullLiteral => NullExprStep::IsNull,
        NullExprShape::Other => NullExprStep::NotNull,
    }
}
