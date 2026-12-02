//! F6 Slice 64 共享纯内核：`declaration_index` 顶层普通函数准入、函数形态到签名终点的纯投影与严格短路偏移解析。
//!
//! 生产代码与 Kani harness 直接共享本模块的纯函数；零堆分配，严格保持短路求值。

use crate::{
    ast::StatementId,
    parser::{FunctionBody, FunctionForm},
};

/// 函数签名终点偏移的纯来源分类，不依赖 AST 表查找。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum SignatureEndSource<B> {
    /// 无函数体，签名终点即函数节点自身末端。
    Absent,
    /// 表达式体，签名终点即 `=` 起点。
    EqualsStart(usize),
    /// 块体，签名终点需按块 ID 查询块起点。
    Block(B),
}

/// 将 `FunctionForm` 规范投影为统一的 `SignatureEndSource<StatementId>`。
#[inline]
pub(crate) const fn signature_end_source(form: &FunctionForm) -> SignatureEndSource<StatementId> {
    let body = match form {
        FunctionForm::ImplicitUnitAbsent => FunctionBody::Absent,
        FunctionForm::ImplicitUnitBlock(id) => FunctionBody::Block(*id),
        FunctionForm::Explicit { body, .. } => *body,
    };
    match body {
        FunctionBody::Absent => SignatureEndSource::Absent,
        FunctionBody::Expression { equals_span, .. } => {
            SignatureEndSource::EqualsStart(equals_span.start())
        }
        FunctionBody::Block(id) => SignatureEndSource::Block(id),
    }
}

/// 严格短路签名终点偏移解析：仅在 `Block(id)` 分支调用 `block_start`，无体或表达式体绝不访问语句表。
#[inline]
pub(crate) fn resolve_signature_end_by<B, E>(
    source: SignatureEndSource<B>,
    node_end: usize,
    block_start: impl FnOnce(B) -> Result<usize, E>,
) -> Result<usize, E> {
    match source {
        SignatureEndSource::Absent => Ok(node_end),
        SignatureEndSource::EqualsStart(start) => Ok(start),
        SignatureEndSource::Block(block) => block_start(block),
    }
}

/// 顶层普通函数导出门禁：仅当存在真实名称且无扩展接收者时导出，否则归入 `omitted`。
#[inline]
pub(crate) const fn should_export_ordinary_function(
    has_present_name: bool,
    has_extension_receiver: bool,
) -> bool {
    has_present_name && !has_extension_receiver
}
