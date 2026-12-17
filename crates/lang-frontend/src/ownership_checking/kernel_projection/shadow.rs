//! 影子对照（ADR-0048，SPEC-0960）：在前端所有权检查之外，对每个用户顶层函数运行投影与
//! `lang-frontend-kernel`，再与前端已产出的所有权诊断对照。只读阶段产物，结果不改变任何诊断。
//!
//! 对照口径与离线语料对照（`phase2_replay` 的 `projection_coverage`）一致：前端一侧取函数区间内
//! 主区间落在该源文件的 Error 诊断起点；内核拒绝时只比较主区间起点是否与其中一条重合。
use super::borrow_local::LOOP_BORROW_LOCAL;
use super::{Projection, project_function};
use crate::{
    diagnostic::{Diagnostic, Severity},
    name_resolution::{CompilationUnitNames, SourceUnitInput, SymbolKind},
    source::{SourceId, SourceMap},
    type_checking::CompilationUnitTypes,
};
use lang_frontend_kernel::Failure;

/// 前端自身不支持、而非语义拒绝的诊断码：`UNSUPPORTED_BORROW_FLOW`、
/// `UNSUPPORTED_TOP_LEVEL_RUNTIME_VALUE` 与 `UNSUPPORTED_LEGACY_RECEIVER`。
const FRONTEND_UNSUPPORTED: [&str; 3] = ["L0164", "L0167", "L0170"];

/// 一个函数的对照结论。
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ShadowOutcome {
    /// 判定一致：同为接受，或同为拒绝且内核主区间起点与前端某条诊断起点相同。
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
    /// 双方都拒绝，但内核主区间起点不与任何前端诊断起点重合。
    SpanDiffers {
        /// 内核主区间的起点字节。
        kernel: usize,
        /// 函数区间内前端诊断（含前端不支持码）主区间的起点字节，按源码顺序。
        frontend: Vec<usize>,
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
    /// 是否为分歧（静默丢失、内核更严、区间不同或内核失败）。
    #[must_use]
    pub const fn is_divergence(&self) -> bool {
        matches!(
            self,
            Self::SilentLoss { .. }
                | Self::KernelStricter { .. }
                | Self::SpanDiffers { .. }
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
        at: usize,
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
            Err(Failure::Reject { code, span, .. }) => Kernel::Reject {
                code,
                at: span.start,
            },
            Err(Failure::Unsupported(reason)) => Kernel::Failed(format!("unsupported: {reason}")),
            Err(Failure::Invalid(reason)) => Kernel::Failed(format!("invalid: {reason}")),
        },
    }
}

impl KernelVerdicts {
    /// 与前端所有权诊断对照，按源文件与起点字节输出每个函数的结论。
    #[must_use]
    pub fn compare(self, diagnostics: &[Diagnostic]) -> Vec<ShadowFunction> {
        self.functions
            .into_iter()
            .map(|f| {
                // 函数区间内前端 Error 诊断的起点，及其是否属于前端自身不支持。
                let mut inside: Vec<(usize, bool)> = diagnostics
                    .iter()
                    .filter(|d| d.severity() == Severity::Error)
                    .map(|d| (d.primary_span(), d.code().to_string()))
                    .filter(|(span, _)| {
                        span.source_id() == f.source
                            && f.start <= span.start()
                            && span.start() < f.end
                    })
                    .map(|(span, code)| {
                        (span.start(), FRONTEND_UNSUPPORTED.contains(&code.as_str()))
                    })
                    .collect();
                inside.sort_unstable();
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

fn outcome(kernel: Kernel, inside: &[(usize, bool)]) -> ShadowOutcome {
    let rejects: Vec<usize> = inside
        .iter()
        .filter(|(_, u)| !u)
        .map(|(at, _)| *at)
        .collect();
    let frontend_unsupported = !inside.is_empty() && rejects.is_empty();
    match kernel {
        // 投影因循环内借用局部放弃、前端报告了自身不支持的写法（L0164）：前端本身不支持这个函数
        // （SPEC-1018）。
        Kernel::OutOfScope(reason)
            if reason == LOOP_BORROW_LOCAL
                && inside.iter().any(|(_, unsupported)| *unsupported) =>
        {
            ShadowOutcome::FrontendUnsupported
        }
        Kernel::OutOfScope(reason) => ShadowOutcome::OutOfScope { reason },
        _ if frontend_unsupported => ShadowOutcome::FrontendUnsupported,
        Kernel::Failed(reason) => ShadowOutcome::KernelFailed { reason },
        Kernel::Trivial | Kernel::Accept => match rejects.first() {
            None => ShadowOutcome::Agree { rejected: false },
            Some(&frontend) => ShadowOutcome::SilentLoss { frontend },
        },
        // 与离线口径一致：区间比较包含前端不支持码的诊断起点。
        Kernel::Reject { code, at } => {
            if rejects.is_empty() {
                ShadowOutcome::KernelStricter { code, kernel: at }
            } else if inside.iter().any(|(start, _)| *start == at) {
                ShadowOutcome::Agree { rejected: true }
            } else {
                ShadowOutcome::SpanDiffers {
                    kernel: at,
                    frontend: inside.iter().map(|(start, _)| *start).collect(),
                }
            }
        }
    }
}

#[cfg(test)]
mod tests;
