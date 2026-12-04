//! Guide v0.47 的离线所有权试验。公开阶段产物只通过检查函数构造。
#![forbid(unsafe_code)]

pub mod cleanup;
pub mod destructure;
pub mod field_reborrow;
pub mod field_values;
pub mod graph;
pub mod input;
mod loan;
pub mod ownership;
pub mod receiver;
pub mod return_origin;

use input::{LocalId, Span};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Failure {
    Invalid(&'static str),
    Unsupported(&'static str),
    Reject {
        code: &'static str,
        local: LocalId,
        span: Span,
        conflict: Option<Span>,
    },
}
