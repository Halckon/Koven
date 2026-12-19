//! 所有权内核影子对照的 CLI 边界（ADR-0048，SPEC-0960）。设置环境变量
//! `KOVEN_OWNERSHIP_SHADOW=1` 时，前端检查路径额外运行 `lang-frontend-kernel` 并在 stderr 输出
//! 对照报告；不改变诊断、退出码与产物。默认关闭时不运行内核。
use std::fmt::Write as _;

use lang_frontend::{
    ownership_checking::kernel_projection::shadow::{ShadowFunction, ShadowOutcome},
    source::{SourceId, SourceMap},
};

/// 打开影子对照的环境变量；值必须恰为 `1`。
pub(crate) const ENV: &str = "KOVEN_OWNERSHIP_SHADOW";

/// 一次前端检查的对照结果；None 表示没有走到所有权检查（名称或类型阶段已报错，或为常量单元）。
pub(crate) type ShadowSlot = Option<Vec<ShadowFunction>>;

/// 是否打开了影子对照。
pub(crate) fn enabled() -> bool {
    std::env::var_os(ENV).is_some_and(|value| value == "1")
}

/// 把对照结果渲染为 stderr 文本：先一行摘要，再逐条列出分歧与范围外原因。
pub(crate) fn render(sources: &SourceMap, slot: &ShadowSlot) -> String {
    let mut out = String::new();
    let Some(functions) = slot else {
        out.push_str("ownership-shadow: not compared (no ordinary ownership check ran)\n");
        return out;
    };
    let count =
        |pred: fn(&ShadowOutcome) -> bool| functions.iter().filter(|f| pred(&f.outcome)).count();
    let _ = writeln!(
        out,
        "ownership-shadow: functions={} agree={} divergences={} out_of_scope={} frontend_unsupported={}",
        functions.len(),
        count(|o| matches!(o, ShadowOutcome::Agree { .. })),
        count(ShadowOutcome::is_divergence),
        count(|o| matches!(o, ShadowOutcome::OutOfScope { .. })),
        count(|o| matches!(o, ShadowOutcome::FrontendUnsupported)),
    );
    for function in functions {
        let at = |offset: usize| location(sources, function.source, offset);
        let span =
            |(start, end): (usize, usize)| span_location(sources, function.source, start, end);
        let line = match &function.outcome {
            ShadowOutcome::Agree { .. } | ShadowOutcome::FrontendUnsupported => continue,
            ShadowOutcome::SilentLoss { frontend } => {
                format!("silent-loss frontend={}", at(*frontend))
            }
            ShadowOutcome::KernelStricter { code, kernel } => {
                format!("kernel-stricter {code} kernel={}", at(*kernel))
            }
            ShadowOutcome::SpanDiffers {
                code,
                kernel,
                frontend,
            } => {
                let frontend: Vec<String> = frontend
                    .iter()
                    .map(|(fc, s, e)| format!("{fc}@{}", span((*s, *e))))
                    .collect();
                format!(
                    "span-differs {code} kernel={} frontend={}",
                    span(*kernel),
                    frontend.join(",")
                )
            }
            ShadowOutcome::CodeDiffers {
                kernel_code,
                kernel,
                frontend_codes,
            } => {
                format!(
                    "code-differs {kernel_code} kernel={} frontend={}",
                    span(*kernel),
                    frontend_codes.join(",")
                )
            }
            ShadowOutcome::ConflictDiffers {
                kernel_code,
                kernel,
                kernel_conflict,
                frontend_labels,
            } => {
                let labels: Vec<String> = frontend_labels.iter().map(|l| span(*l)).collect();
                format!(
                    "conflict-differs {kernel_code} kernel={} conflict={} frontend={}",
                    span(*kernel),
                    span(*kernel_conflict),
                    if labels.is_empty() {
                        "<none>".into()
                    } else {
                        labels.join(",")
                    }
                )
            }
            ShadowOutcome::OutOfScope { reason } => format!("out-of-scope {reason}"),
            ShadowOutcome::KernelFailed { reason } => format!("kernel-failed {reason}"),
        };
        let _ = writeln!(
            out,
            "ownership-shadow: {} {} {line}",
            at(function.start),
            function.name
        );
    }
    out
}

/// `文件:行:列`；位置换算失败时退回字节偏移。
fn location(sources: &SourceMap, source: SourceId, offset: usize) -> String {
    let name = sources.source_name(source).unwrap_or("<unknown>");
    match sources.position(source, offset) {
        Ok(position) => format!("{name}:{}:{}", position.line(), position.column()),
        Err(_) => format!("{name}@{offset}"),
    }
}

/// `文件:起行:起列..止行:止列`；换算失败时退回字节偏移区间。
fn span_location(sources: &SourceMap, source: SourceId, start: usize, end: usize) -> String {
    let name = sources.source_name(source).unwrap_or("<unknown>");
    match (
        sources.position(source, start),
        sources.position(source, end),
    ) {
        (Ok(s), Ok(e)) => format!(
            "{name}:{}:{}..{}:{}",
            s.line(),
            s.column(),
            e.line(),
            e.column()
        ),
        _ => format!("{name}@{start}..{end}"),
    }
}
