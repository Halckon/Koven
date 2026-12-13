//! 所有权内核影子对照的 CLI 边界（ADR-0046，SPEC-0944）。设置环境变量
//! `KOVEN_OWNERSHIP_SHADOW=1` 时，前端检查路径额外运行 `lang-frontend-kernel` 并在 stderr 输出
//! 对照报告；不改变诊断、退出码与产物。默认关闭时不运行内核。
use std::fmt::Write as _;

use lang_frontend::{
    name_resolution::SourceUnitInput,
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

/// 单元中的用户源文件：标准源码以 `koven-std/` 显示名注册（见 `standard_sources`），不参与对照。
pub(crate) fn user_sources(sources: &SourceMap, inputs: &[SourceUnitInput<'_>]) -> Vec<SourceId> {
    inputs
        .iter()
        .map(|input| input.source_id())
        .filter(|&id| {
            sources
                .source_name(id)
                .is_ok_and(|name| !name.starts_with("koven-std/"))
        })
        .collect()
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
        let line = match &function.outcome {
            ShadowOutcome::Agree { .. } | ShadowOutcome::FrontendUnsupported => continue,
            ShadowOutcome::SilentLoss { frontend } => {
                format!("silent-loss frontend={}", at(*frontend))
            }
            ShadowOutcome::KernelStricter { code, kernel } => {
                format!("kernel-stricter {code} kernel={}", at(*kernel))
            }
            ShadowOutcome::SpanDiffers { kernel, frontend } => {
                let frontend: Vec<String> = frontend.iter().map(|&o| at(o)).collect();
                format!(
                    "span-differs kernel={} frontend={}",
                    at(*kernel),
                    frontend.join(",")
                )
            }
            ShadowOutcome::OutOfScope { reason } => format!("out-of-scope {reason}"),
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
