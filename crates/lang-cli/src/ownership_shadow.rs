//! 所有权内核影子对照的 CLI 边界（ADR-0048，SPEC-0960）。设置环境变量
//! `KOVEN_OWNERSHIP_SHADOW=1` 时，前端检查路径额外运行 `lang-frontend-kernel` 并在 stderr 输出
//! 对照报告；不改变诊断、退出码与产物。默认关闭时不运行内核。
use std::fmt::Write as _;

use lang_frontend::{
    ownership_checking::kernel_projection::shadow::{
        ShadowFunction, ShadowOutcome,
        k02::{K02Outcome, K02ShadowFunction},
    },
    source::{SourceId, SourceMap},
};

/// 打开影子对照的环境变量；值必须恰为 `1`。
pub(crate) const ENV: &str = "KOVEN_OWNERSHIP_SHADOW";
/// 打开 K02 多错误与公开清理事实影子对照的环境变量；值必须恰为 `1`。
pub(crate) const K02_ENV: &str = "KOVEN_OWNERSHIP_SHADOW_K02";

/// 一次前端检查的对照结果；字段为 None 表示未启用或未走到普通所有权检查。
#[derive(Default)]
pub(crate) struct ShadowSlot {
    pub(crate) verdicts: Option<Vec<ShadowFunction>>,
    pub(crate) k02: Option<Vec<K02ShadowFunction>>,
}

impl ShadowSlot {
    pub(crate) fn clear(&mut self) {
        self.verdicts = None;
        self.k02 = None;
    }
}

/// 是否打开了常规影子对照。
pub(crate) fn enabled() -> bool {
    std::env::var_os(ENV).is_some_and(|value| value == "1")
}

/// 是否打开了 K02 多错误与清理事实影子对照。
pub(crate) fn k02_enabled() -> bool {
    std::env::var_os(K02_ENV).is_some_and(|value| value == "1")
}

/// 是否打开了任一影子对照开关。
pub(crate) fn any_enabled() -> bool {
    enabled() || k02_enabled()
}

/// 把对照结果渲染为 stderr 文本：先一行摘要，再逐条列出分歧与范围外原因。
pub(crate) fn render(sources: &SourceMap, slot: &Option<Vec<ShadowFunction>>) -> String {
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

/// 把 K02 多错误与公开清理事实对照结果渲染为 stderr 文本。
pub(crate) fn render_k02(sources: &SourceMap, slot: &Option<Vec<K02ShadowFunction>>) -> String {
    let mut out = String::new();
    let Some(functions) = slot else {
        out.push_str("ownership-shadow-k02: not compared (no ordinary ownership check ran)\n");
        return out;
    };
    let count =
        |pred: fn(&K02Outcome) -> bool| functions.iter().filter(|f| pred(&f.outcome)).count();
    let _ = writeln!(
        out,
        "ownership-shadow-k02: functions={} agree_diag={} agree_cleanup={} divergences={} out_of_scope={} frontend_unsupported={}",
        functions.len(),
        count(|o| matches!(o, K02Outcome::AgreeDiagnostics { .. })),
        count(|o| {
            matches!(
                o,
                K02Outcome::AgreeAcceptedAndCleanup { .. }
                    | K02Outcome::AgreeAcceptedWithoutUnitDrops
            )
        }),
        count(K02Outcome::is_divergence),
        count(|o| matches!(o, K02Outcome::OutOfK02Scope { .. })),
        count(|o| matches!(o, K02Outcome::FrontendUnsupported)),
    );
    for function in functions {
        let at = |offset: usize| location(sources, function.source, offset);
        let span =
            |(start, end): (usize, usize)| span_location(sources, function.source, start, end);
        let line = match &function.outcome {
            K02Outcome::AgreeDiagnostics { .. }
            | K02Outcome::AgreeAcceptedAndCleanup { .. }
            | K02Outcome::AgreeAcceptedWithoutUnitDrops
            | K02Outcome::FrontendUnsupported => continue,
            K02Outcome::VerdictDiffers {
                kernel_rejected,
                frontend_rejected,
            } => format!(
                "verdict-differs kernel_rejected={kernel_rejected} frontend_rejected={frontend_rejected}"
            ),
            K02Outcome::DiagnosticCountDiffers { kernel, frontend } => {
                format!("diag-count-differs kernel={kernel} frontend={frontend}")
            }
            K02Outcome::DiagnosticOrderOrSpanDiffers {
                index,
                kernel: (kc, ks, ke),
                frontend: (fc, fs, fe),
            } => format!(
                "diag-order-or-span-differs index={index} kernel={kc}@{} frontend={fc}@{}",
                span((*ks, *ke)),
                span((*fs, *fe)),
            ),
            K02Outcome::DiagnosticLabelDiffers {
                index,
                code,
                expected_label,
                frontend_labels,
            } => {
                let labels: Vec<String> = frontend_labels.iter().map(|l| span(*l)).collect();
                format!(
                    "diag-label-differs index={index} {code} expected={} frontend={}",
                    span(*expected_label),
                    if labels.is_empty() {
                        "<none>".into()
                    } else {
                        labels.join(",")
                    }
                )
            }
            K02Outcome::CleanupDiffers {
                kernel_lexical,
                frontend_lexical,
                kernel_immediate,
                frontend_immediate,
            } => format!(
                "cleanup-differs kernel_lex={kernel_lexical:?} frontend_lex={frontend_lexical:?} kernel_imm={kernel_immediate:?} frontend_imm={frontend_immediate:?}"
            ),
            K02Outcome::KernelFailed { reason } => format!("kernel-failed {reason}"),
            K02Outcome::OutOfK02Scope { reason } => format!("out-of-scope {reason}"),
        };
        let _ = writeln!(
            out,
            "ownership-shadow-k02: {} {} {line}",
            at(function.start),
            function.name
        );
    }
    out
}

pub(crate) fn emit_slot(sources: &SourceMap, slot: &ShadowSlot) {
    if enabled() {
        eprint!("{}", render(sources, &slot.verdicts));
    }
    if k02_enabled() {
        eprint!("{}", render_k02(sources, &slot.k02));
    }
}

pub(crate) fn record_k02(
    slot: &mut ShadowSlot,
    sources: &SourceMap,
    inputs: &[lang_frontend::name_resolution::SourceUnitInput<'_>],
    names: &lang_frontend::name_resolution::CompilationUnitNames,
    types: &lang_frontend::type_checking::CompilationUnitTypes,
    user: &[SourceId],
    owned: &lang_frontend::ownership_checking::CompilationUnitOwnership,
) {
    if k02_enabled() {
        use lang_frontend::ownership_checking::kernel_projection::shadow::k02;
        slot.k02 = Some(k02::k02_shadow_compare(
            sources, inputs, names, types, user, owned,
        ));
    }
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
