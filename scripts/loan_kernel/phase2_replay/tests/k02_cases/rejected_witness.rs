//! SPEC-1421：历史单文件前端与 K02 回放共用原始输入和字节坐标，不共享判定结果。
use super::Span;

pub(super) const SOURCE: &str = include_str!("rejected.ko");
pub(super) const INPUT: u64 = 0xc6cf_0873_4e29_5a45;
pub(super) const REJECTIONS: [(usize, usize); 3] = [(146, 134), (261, 237), (273, 249)];

// 对整份源码做稳定 FNV-1a 校验，连同被调声明锁定，防止等结论的样本替换。
pub(super) fn fingerprint(source: &str) -> u64 {
    source.bytes().fold(0xcbf2_9ce4_8422_2325u64, |hash, byte| {
        (hash ^ u64::from(byte)).wrapping_mul(0x100_0000_01b3)
    })
}

pub(super) fn matches_take(
    source: &str,
    name: &str,
    declaration: Span,
    parameter: Span,
    origin: Span,
    exit: Span,
) -> bool {
    source == SOURCE
        && fingerprint(source) == INPUT
        && name == "take"
        && [
            (declaration, 42, 74),
            (parameter, 51, 64),
            (origin, 55, 56),
            (exit, 72, 74),
        ]
        .iter()
        .all(|(span, start, end)| {
            span.source_id() == declaration.source_id()
                && span.start() == *start
                && span.end() == *end
        })
}
