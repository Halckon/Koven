//! 影子对照（ADR-0048，SPEC-0960）：在前端所有权检查之外，对每个用户顶层函数运行投影与
//! `lang-frontend-kernel`，再与前端已产出的所有权诊断对照。只读阶段产物，结果不改变任何诊断。
//!
//! 仅对照语义拒绝。内核首错须匹配同一条前端诊断的完整主区间、诊断码和内核给出的冲突区间。
use super::{Projection, project_function};
use crate::{
    diagnostic::{Diagnostic, DiagnosticDetail, Severity, codes},
    name_resolution::{CompilationUnitNames, SourceUnitInput, SymbolKind},
    source::{SourceId, SourceMap},
    type_checking::CompilationUnitTypes,
};
use lang_frontend_kernel::Failure;

/// 前端自身不支持、而非语义拒绝的诊断码：`UNSUPPORTED_BORROW_FLOW`、
/// `UNSUPPORTED_TOP_LEVEL_RUNTIME_VALUE` 与 `UNSUPPORTED_LEGACY_RECEIVER`。
const FRONTEND_UNSUPPORTED: [&str; 3] = [
    codes::UNSUPPORTED_BORROW_FLOW,
    codes::UNSUPPORTED_TOP_LEVEL_RUNTIME_VALUE,
    codes::UNSUPPORTED_LEGACY_RECEIVER,
];

/// 每个已知内核拒绝码只对应一个前端码。未映射的拒绝必须暴露为差异。
fn expected_frontend_code(kernel_code: &str) -> Option<&'static str> {
    Some(match kernel_code {
        "MOVE_UNAVAILABLE" | "LOAN_UNAVAILABLE" => codes::USE_AFTER_MOVE,
        "MOVE_COMPONENT" => codes::PARTIAL_MOVE,
        "MOVE_BORROWED" => codes::MOVE_FROM_BORROWED_BINDING,
        "LOAN_IMMUTABLE" => codes::IMMUTABLE_INOUT_PLACE,
        "LOAN_CONFLICT" | "IMMUTABLE_CAPTURE" => codes::LOAN_CONFLICT,
        "MOVE_ELEMENT" => codes::MOVE_FROM_CONTAINER_ELEMENT,
        "CLOSURE_ESCAPE" => codes::BORROWED_CLOSURE_ESCAPE,
        "ILLEGAL_OWNED_CAPTURE" => codes::ILLEGAL_OWNED_CAPTURE,
        "NON_TRANSFERABLE" => codes::NON_TRANSFERABLE_DELIVERY,
        "L0162" | "BORROW_ROOT" => codes::INVALID_BORROW_CONTRACT,
        _ => return None,
    })
}

/// 一个函数的对照结论。
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ShadowOutcome {
    /// 判定一致：同为接受，或同为拒绝且内核完整主区间与诊断码均与前端某条诊断一致。
    Agree {
        /// 双方是否都拒绝。
        rejected: bool,
    },
    /// 静默丢失：前端拒绝而内核接受。`frontend` 是前端首条诊断的起点字节。
    SilentLoss {
        /// 前端首条诊断主区间的起点字节。
        frontend: usize,
    },
    /// 内核更严：前端接受而内核拒绝。
    KernelStricter {
        /// 内核拒绝码。
        code: &'static str,
        /// 内核主区间的起点字节。
        kernel: usize,
    },
    /// 双方都拒绝，但内核主区间 `(start, end)` 不与任何前端诊断完整区间重合。
    SpanDiffers {
        /// 内核拒绝码。
        code: &'static str,
        /// 内核主区间的 `(start, end)` 字节偏移。
        kernel: (usize, usize),
        /// 函数区间内前端语义拒绝的 `(code, start, end)`，按源码顺序。
        frontend: Vec<(String, usize, usize)>,
    },
    /// 双方在同一完整主区间 `(start, end)` 都拒绝，但诊断码不匹配。
    CodeDiffers {
        /// 内核拒绝码。
        kernel_code: &'static str,
        /// 内核主区间的 `(start, end)` 字节偏移。
        kernel: (usize, usize),
        /// 落在同一主区间的前端诊断码列表。
        frontend_codes: Vec<String>,
    },
    /// 双方在同一完整主区间与诊断码都拒绝，但内核冲突来源次级区间 `conflict` 未匹配前端任何标签。
    ConflictDiffers {
        /// 内核拒绝码。
        kernel_code: &'static str,
        /// 内核主区间的 `(start, end)` 字节偏移。
        kernel: (usize, usize),
        /// 内核冲突来源次级区间的 `(start, end)` 字节偏移。
        kernel_conflict: (usize, usize),
        /// 同主区间、同诊断码的前端诊断次级标签区间列表。
        frontend_labels: Vec<(usize, usize)>,
    },
    /// 投影成功但内核报告不支持或输入无效：投影产出了内核不接受的输入，计为分歧（离线语料对照
    /// 的 `kernel_unsupported` / `kernel_invalid`）。
    KernelFailed {
        /// 内核给出的原因。
        reason: String,
    },
    /// 投影报告范围外，附原因；不作判定。
    OutOfScope {
        /// 范围外原因。
        reason: String,
    },
    /// 前端在函数内只报告了自身不支持的写法（见 [`FRONTEND_UNSUPPORTED`]），不作判定。
    FrontendUnsupported,
}

impl ShadowOutcome {
    /// 是否为分歧（静默丢失、内核更严、区间不同、诊断码不同、冲突来源不同或内核失败）。
    #[must_use]
    pub const fn is_divergence(&self) -> bool {
        matches!(
            self,
            Self::SilentLoss { .. }
                | Self::KernelStricter { .. }
                | Self::SpanDiffers { .. }
                | Self::CodeDiffers { .. }
                | Self::ConflictDiffers { .. }
                | Self::KernelFailed { .. }
        )
    }
}

/// 一个用户顶层函数的对照记录。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ShadowFunction {
    /// 函数所在源文件。
    pub source: SourceId,
    /// 函数名。
    pub name: String,
    /// 函数声明（含修饰符）的起点字节。
    pub start: usize,
    /// 函数声明的终点字节（不含）。
    pub end: usize,
    /// 对照结论。
    pub outcome: ShadowOutcome,
}

/// 内核一侧的结果。
enum Kernel {
    /// 投影不含任何跟踪槽：内核无从拒绝。
    Trivial,
    Accept,
    Reject {
        code: &'static str,
        start: usize,
        end: usize,
        conflict: Option<(usize, usize)>,
    },
    OutOfScope(String),
    /// 投影成功但内核不支持或判为无效。
    Failed(String),
}

struct Pending {
    source: SourceId,
    name: String,
    start: usize,
    end: usize,
    kernel: Kernel,
}

/// 在前端所有权检查之前算出的内核结果：投影需要借用尚未交给所有权检查的 typed 产物。之后用
/// [`KernelVerdicts::compare`] 与前端诊断对照。
pub struct KernelVerdicts {
    functions: Vec<Pending>,
}

/// 对 `user` 中各源文件的全部顶层函数投影并运行内核。`names` 与 `typed` 须是同一单元通过名称与
/// 类型检查（无诊断）后的产物；结果按 `user` 中的源文件顺序与起点字节排序。
#[must_use]
pub fn kernel_verdicts(
    sources: &SourceMap,
    inputs: &[SourceUnitInput<'_>],
    names: &CompilationUnitNames,
    typed: &CompilationUnitTypes,
    user: &[SourceId],
) -> KernelVerdicts {
    let index = names.index();
    let mut functions = Vec::new();
    for decl in index.declarations() {
        if decl.kind() != SymbolKind::Function {
            continue;
        }
        let Some(unit) = index.source_units().get(decl.source_unit().index()) else {
            continue;
        };
        let source = unit.source_id();
        if !user.contains(&source) {
            continue;
        }
        let Some(input) = inputs.iter().find(|input| input.source_id() == source) else {
            continue;
        };
        let parsed = input.parsed();
        // 只对照顶层函数：局部函数随所在函数一并投影。
        if !parsed.roots().contains(&decl.root()) {
            continue;
        }
        let Ok(node) = parsed.ast().items().get(decl.root()) else {
            continue;
        };
        let (start, end) = (node.span().start(), node.span().end());
        let kernel = match sources.source_text(source) {
            Ok(text) => kernel_result(project_function(text, parsed.ast(), names, typed, decl)),
            Err(error) => Kernel::OutOfScope(error.to_string()),
        };
        functions.push(Pending {
            source,
            name: decl.name().to_owned(),
            start,
            end,
            kernel,
        });
    }
    // `user` 的顺序由调用方给定，保证输出确定。
    functions.sort_by_key(|f| (user.iter().position(|id| *id == f.source), f.start));
    KernelVerdicts { functions }
}

fn kernel_result(projection: Result<Projection, String>) -> Kernel {
    match projection {
        Err(reason) => Kernel::OutOfScope(reason),
        Ok(projection) if projection.tracked == 0 => Kernel::Trivial,
        Ok(projection) => match projection.check() {
            Ok(()) => Kernel::Accept,
            Err(Failure::Reject {
                code,
                span,
                conflict,
                ..
            }) => Kernel::Reject {
                code,
                start: span.start,
                end: span.end,
                conflict: conflict.map(|c| (c.start, c.end)),
            },
            Err(Failure::Unsupported(reason)) => Kernel::Failed(format!("unsupported: {reason}")),
            Err(Failure::Invalid(reason)) => Kernel::Failed(format!("invalid: {reason}")),
        },
    }
}

/// 前端函数区间内的一条 Error 诊断摘要。
struct FrontendDiag {
    start: usize,
    end: usize,
    code: String,
    unsupported: bool,
    labels: Vec<(usize, usize)>,
    prior_move: Option<(usize, usize)>,
    argument_labels: ArgumentLabels,
}

// K02 在原始标签顺序上识别历史来源。形参可能位于别的文件，必须先核角色再筛同源位置。
// 诊断尚无结构化角色，按现有 value / this 两种移动文案识别。文案变化只影响只读对照。
fn prior_move_label(diagnostic: &Diagnostic, source: SourceId) -> Option<(usize, usize)> {
    let mut labels = diagnostic
        .details()
        .iter()
        .filter_map(|detail| match detail {
            DiagnosticDetail::Label(label) => Some(label),
            _ => None,
        });
    let first = labels.next()?;
    let expected = match diagnostic.message() {
        "use of moved this receiver" => "receiver was moved here",
        "use of moved value" | "moved value may be used again on the next loop iteration" => {
            "value was moved here"
        }
        _ => return None,
    };
    let span = first.span();
    if span.source_id() != source
        || first.message() != expected
        || labels.any(|label| {
            matches!(
                label.message(),
                "value was moved here" | "receiver was moved here"
            )
        })
    {
        return None;
    }
    Some((span.start(), span.end()))
}

#[derive(Default)]
struct ArgumentLabels {
    conflict: Option<(usize, usize)>,
    parameter: Option<crate::source::Span>,
}

// 直接调用的冲突起点在首位，所选形参在第二位。必须在筛同源、排序和去重前取证。
fn argument_labels(diagnostic: &Diagnostic) -> ArgumentLabels {
    let mut labels = diagnostic
        .details()
        .iter()
        .filter_map(|detail| match detail {
            DiagnosticDetail::Label(label) => Some(label),
            _ => None,
        });
    let conflict = labels
        .next()
        .filter(|label| {
            label.message() == "conflicting loan starts here"
                && label.span().source_id() == diagnostic.primary_span().source_id()
        })
        .map(|label| (label.span().start(), label.span().end()));
    let parameter = labels
        .next()
        .filter(|label| {
            label.message() == "selected parameter declared here" && labels.next().is_none()
        })
        .map(|label| label.span());
    ArgumentLabels {
        conflict,
        parameter,
    }
}

fn collect_frontend_diags(
    diagnostics: &[Diagnostic],
    source: SourceId,
    start: usize,
    end: usize,
) -> Vec<FrontendDiag> {
    let mut inside: Vec<FrontendDiag> = diagnostics
        .iter()
        .filter(|d| d.severity() == Severity::Error)
        .filter(|d| {
            let span = d.primary_span();
            span.source_id() == source && start <= span.start() && span.start() < end
        })
        .map(|d| {
            let span = d.primary_span();
            let code = d.code().to_string();
            let unsupported = FRONTEND_UNSUPPORTED.contains(&code.as_str());
            let mut labels: Vec<(usize, usize)> = d
                .details()
                .iter()
                .filter_map(|detail| match detail {
                    DiagnosticDetail::Label(label) if label.span().source_id() == source => {
                        Some((label.span().start(), label.span().end()))
                    }
                    _ => None,
                })
                .collect();
            labels.sort_unstable();
            labels.dedup();
            FrontendDiag {
                start: span.start(),
                end: span.end(),
                code,
                unsupported,
                prior_move: prior_move_label(d, source),
                argument_labels: argument_labels(d),
                labels,
            }
        })
        .collect();
    inside
        .sort_by(|a, b| (a.start, a.end, a.code.as_str()).cmp(&(b.start, b.end, b.code.as_str())));
    inside
}

impl KernelVerdicts {
    /// 与前端所有权诊断对照，按源文件与起点字节输出每个函数的结论。
    #[must_use]
    pub fn compare(self, diagnostics: &[Diagnostic]) -> Vec<ShadowFunction> {
        self.functions
            .into_iter()
            .map(|f| {
                let inside = collect_frontend_diags(diagnostics, f.source, f.start, f.end);
                let outcome = outcome(f.kernel, &inside);
                ShadowFunction {
                    source: f.source,
                    name: f.name,
                    start: f.start,
                    end: f.end,
                    outcome,
                }
            })
            .collect()
    }
}

fn outcome(kernel: Kernel, inside: &[FrontendDiag]) -> ShadowOutcome {
    let rejects: Vec<&FrontendDiag> = inside.iter().filter(|d| !d.unsupported).collect();
    let frontend_unsupported = !inside.is_empty() && rejects.is_empty();
    match kernel {
        _ if frontend_unsupported => ShadowOutcome::FrontendUnsupported,
        Kernel::OutOfScope(reason) => ShadowOutcome::OutOfScope { reason },
        Kernel::Failed(reason) => ShadowOutcome::KernelFailed { reason },
        Kernel::Trivial | Kernel::Accept => match rejects.first() {
            None => ShadowOutcome::Agree { rejected: false },
            Some(frontend) => ShadowOutcome::SilentLoss {
                frontend: frontend.start,
            },
        },
        Kernel::Reject {
            code,
            start,
            end,
            conflict,
        } => {
            if rejects.is_empty() {
                return ShadowOutcome::KernelStricter {
                    code,
                    kernel: start,
                };
            }
            let same_span: Vec<_> = rejects
                .iter()
                .copied()
                .filter(|d| d.start == start && d.end == end)
                .collect();
            if same_span.is_empty() {
                return ShadowOutcome::SpanDiffers {
                    code,
                    kernel: (start, end),
                    frontend: rejects
                        .iter()
                        .map(|d| (d.code.clone(), d.start, d.end))
                        .collect(),
                };
            }
            let expected = expected_frontend_code(code);
            let matching: Vec<_> = same_span
                .iter()
                .filter(|d| Some(d.code.as_str()) == expected)
                .collect();
            if matching.is_empty() {
                return ShadowOutcome::CodeDiffers {
                    kernel_code: code,
                    kernel: (start, end),
                    frontend_codes: same_span.iter().map(|d| d.code.clone()).collect(),
                };
            }
            if let Some(expected_conflict) = conflict
                && !matching
                    .iter()
                    .any(|d| d.labels.contains(&expected_conflict))
            {
                let mut frontend_labels: Vec<(usize, usize)> = matching
                    .iter()
                    .flat_map(|d| d.labels.iter().copied())
                    .collect();
                frontend_labels.sort_unstable();
                frontend_labels.dedup();
                return ShadowOutcome::ConflictDiffers {
                    kernel_code: code,
                    kernel: (start, end),
                    kernel_conflict: expected_conflict,
                    frontend_labels,
                };
            }
            ShadowOutcome::Agree { rejected: true }
        }
    }
}

pub mod k02;

#[cfg(test)]
mod tests;
