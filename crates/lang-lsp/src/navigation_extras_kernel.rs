//! `navigation_extras` 共享纯内核：折叠区域尾行裁剪、连续行注释归并步进与最小包含表达式选择。
//!
//! 本模块仅包含零堆分配纯函数，供 `navigation_extras.rs` 生产路径、单元测试与 Kani 有界验证共享。

/// 计算多行区域折叠的结束行号：
/// - `end_line <= start_line` 返回 `None`（单行不可折叠）
/// - 跨越 3 行及以上（`end_line > start_line + 1`）返回 `Some(end_line - 1)` 以保留闭合 `}` 行
/// - 跨越 2 行（`end_line == start_line + 1`）返回 `Some(end_line)`
#[inline]
pub(crate) const fn region_fold_end_line(start_line: u32, end_line: u32) -> Option<u32> {
    if end_line <= start_line {
        return None;
    }
    if end_line > start_line + 1 {
        Some(end_line - 1)
    } else {
        Some(end_line)
    }
}

/// 连续 `//` 行注释归并步进结果。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum CommentRunStep {
    /// 与前一条注释行严格相邻（`line == prev_end + 1`），直接扩展当前区间。
    Extend { start: u32, end: u32 },
    /// 不相邻或尚无活跃区间：先输出旧区间（若有），再以 `(line, line)` 开启新区间。
    FlushAndStart {
        flushed: Option<(u32, u32)>,
        new_start: u32,
        new_end: u32,
    },
}

/// 处理一行 `//` 注释时的纯状态转移。
#[inline]
pub(crate) const fn step_comment_run(current: Option<(u32, u32)>, line: u32) -> CommentRunStep {
    match current {
        Some((start, prev_end)) if prev_end < u32::MAX && line == prev_end + 1 => {
            CommentRunStep::Extend { start, end: line }
        }
        other => CommentRunStep::FlushAndStart {
            flushed: other,
            new_start: line,
            new_end: line,
        },
    }
}

/// `type_definition` 中选择最短（最内层）包含表达式的严格偏序比较。
#[inline]
pub(crate) const fn should_replace_innermost_expr(
    best_len: Option<usize>,
    candidate_len: usize,
) -> bool {
    match best_len {
        None => true,
        Some(best) => candidate_len < best,
    }
}
