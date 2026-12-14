//! Guide v0.47 的离线所有权试验。公开阶段产物只通过检查函数构造。
#![forbid(unsafe_code)]

pub mod cleanup;
pub mod destructure;
pub mod field_reborrow;
pub mod field_values;
pub mod graph;
pub mod input;
pub mod ownership;
pub mod receiver;
pub mod return_origin;

use input::{LocalId, Span};

/// 内核检查失败的原因；区别于被拒绝的源码，那类结果由各阶段的 `Outcome` 表达。
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Failure {
    /// 输入自身不一致（下标越界、区间无效、顺序错误等），属宿主投影缺陷。
    Invalid(&'static str),
    /// 输入合法，但内核尚不支持其表达的情形。
    Unsupported(&'static str),
    /// 源码违反所有权规则，附诊断位置。
    Reject {
        /// 诊断码。
        code: &'static str,
        /// 出错的局部。
        local: LocalId,
        /// 主要诊断区间。
        span: Span,
        /// 关联的先前位置（如先前移动或借用处），没有则为 `None`。
        conflict: Option<Span>,
    },
}
