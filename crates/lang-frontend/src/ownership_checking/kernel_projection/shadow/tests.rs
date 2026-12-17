//! 对照结论的判定表：分歧方向决定严重度，必须与离线语料对照的口径一致，否则真实项目上的影子
//! 报告无法与离线证据比较。
use super::{Kernel, LOOP_BORROW_LOCAL, ShadowOutcome, outcome};

fn reject(at: usize) -> Kernel {
    Kernel::Reject {
        code: "MOVE_UNAVAILABLE",
        at,
    }
}

#[test]
fn matching_verdicts_agree() {
    assert_eq!(
        outcome(Kernel::Accept, &[]),
        ShadowOutcome::Agree { rejected: false }
    );
    assert_eq!(
        outcome(Kernel::Trivial, &[]),
        ShadowOutcome::Agree { rejected: false }
    );
    // 内核主区间与前端任一条诊断起点重合即一致：前端可以在同一函数里报多条。
    assert_eq!(
        outcome(reject(40), &[(30, false), (40, false)]),
        ShadowOutcome::Agree { rejected: true }
    );
}

#[test]
fn a_frontend_rejection_the_kernel_accepts_is_a_silent_loss() {
    assert_eq!(
        outcome(Kernel::Accept, &[(12, false), (20, false)]),
        ShadowOutcome::SilentLoss { frontend: 12 }
    );
    // 没有跟踪槽时内核无从拒绝：前端仍有语义拒绝，说明投影漏掉了某种所有权效果。
    assert_eq!(
        outcome(Kernel::Trivial, &[(5, false)]),
        ShadowOutcome::SilentLoss { frontend: 5 }
    );
}

#[test]
fn a_kernel_rejection_the_frontend_accepts_is_stricter() {
    assert_eq!(
        outcome(reject(7), &[]),
        ShadowOutcome::KernelStricter {
            code: "MOVE_UNAVAILABLE",
            kernel: 7
        }
    );
}

#[test]
fn both_rejecting_at_different_starts_is_a_span_difference() {
    assert_eq!(
        outcome(reject(9), &[(3, false), (15, false)]),
        ShadowOutcome::SpanDiffers {
            kernel: 9,
            frontend: vec![3, 15]
        }
    );
}

#[test]
fn unsupported_frontend_shapes_and_out_of_scope_projections_are_not_judged() {
    // 前端只报自身不支持的写法时不作判定，即使内核拒绝。
    assert_eq!(
        outcome(reject(4), &[(4, true)]),
        ShadowOutcome::FrontendUnsupported
    );
    // 与语义拒绝同时出现时，按语义拒绝判定。
    assert_eq!(
        outcome(Kernel::Accept, &[(4, true), (8, false)]),
        ShadowOutcome::SilentLoss { frontend: 8 }
    );
    // 范围外优先：投影不能证明的函数不参与对照。
    assert_eq!(
        outcome(Kernel::OutOfScope("general: x".into()), &[(1, false)]),
        ShadowOutcome::OutOfScope {
            reason: "general: x".into()
        }
    );
}

#[test]
fn a_loop_borrow_local_the_frontend_does_not_support_is_not_out_of_scope() {
    // SPEC-1018：投影因循环内借用局部放弃，而前端在函数内报告了自身不支持的写法（L0164）：前端
    // 本身不支持这个函数，计为前端不支持，即使前端另有语义拒绝。
    let gate = || Kernel::OutOfScope(LOOP_BORROW_LOCAL.into());
    assert_eq!(
        outcome(gate(), &[(4, true)]),
        ShadowOutcome::FrontendUnsupported
    );
    assert_eq!(
        outcome(gate(), &[(2, false), (4, true)]),
        ShadowOutcome::FrontendUnsupported
    );
    // 前端没有报告不支持（如所在 lambda 的体未被检查）时仍为范围外。
    assert_eq!(
        outcome(gate(), &[(2, false)]),
        ShadowOutcome::OutOfScope {
            reason: LOOP_BORROW_LOCAL.into()
        }
    );
}

#[test]
fn a_kernel_failure_on_a_successful_projection_is_a_divergence() {
    // 投影产出了内核不接受的输入：即使前端也拒绝，也不能当作范围外而隐藏。
    let failed = outcome(Kernel::Failed("invalid: x".into()), &[(2, false)]);
    assert_eq!(
        failed,
        ShadowOutcome::KernelFailed {
            reason: "invalid: x".into()
        }
    );
    assert!(failed.is_divergence());
    // 前端只报自身不支持时仍不作判定（离线口径相同）。
    assert_eq!(
        outcome(Kernel::Failed("unsupported: y".into()), &[(2, true)]),
        ShadowOutcome::FrontendUnsupported
    );
}

#[test]
fn span_comparison_includes_unsupported_frontend_starts() {
    // 离线口径：双方拒绝时，内核主区间与任一前端诊断起点（含不支持码）重合即一致。
    assert_eq!(
        outcome(reject(4), &[(4, true), (8, false)]),
        ShadowOutcome::Agree { rejected: true }
    );
    assert_eq!(
        outcome(reject(6), &[(4, true), (8, false)]),
        ShadowOutcome::SpanDiffers {
            kernel: 6,
            frontend: vec![4, 8]
        }
    );
}

#[test]
fn only_divergences_count_as_divergences() {
    assert!(ShadowOutcome::SilentLoss { frontend: 0 }.is_divergence());
    assert!(!ShadowOutcome::Agree { rejected: true }.is_divergence());
    assert!(!ShadowOutcome::FrontendUnsupported.is_divergence());
    assert!(
        !ShadowOutcome::OutOfScope {
            reason: String::new()
        }
        .is_divergence()
    );
}

mod compare {
    //! `compare` 的前端一侧过滤：只有落在本函数区间、本源文件的 Error 诊断计入，
    //! L0164/L0167/L0170 归为前端不支持。任一过滤失效都会把别处的诊断算进本函数，
    //! 制造假分歧或掩盖静默丢失。
    use super::super::{KernelVerdicts, Pending};
    use super::{Kernel, ShadowOutcome};
    use crate::{
        diagnostic::{Diagnostic, DiagnosticCodeCatalog, Severity},
        source::{SourceId, SourceMap},
    };

    const TEXT: &str = "0123456789012345678901234567890123456789";

    fn diagnostic(
        sources: &SourceMap,
        id: SourceId,
        severity: Severity,
        code: &str,
        at: usize,
    ) -> Diagnostic {
        let catalog = DiagnosticCodeCatalog::try_new(&[code]).expect("code");
        let code = catalog.resolve(code).expect("resolve");
        let span = sources.span(id, at, at + 1).expect("span");
        Diagnostic::new(sources, severity, code, "x", span).expect("diagnostic")
    }

    /// 单个函数占 `[10, 20)`，内核结果为 `kernel`。
    fn compare(
        kernel: Kernel,
        make: impl Fn(&SourceMap, SourceId, SourceId) -> Vec<Diagnostic>,
    ) -> ShadowOutcome {
        let mut sources = SourceMap::new();
        let id = sources.add_source("a.ko", TEXT).expect("a");
        let other = sources.add_source("b.ko", TEXT).expect("b");
        let verdicts = KernelVerdicts {
            functions: vec![Pending {
                source: id,
                name: "f".into(),
                start: 10,
                end: 20,
                kernel,
            }],
        };
        let diagnostics = make(&sources, id, other);
        let mut out = verdicts.compare(&diagnostics);
        assert_eq!(out.len(), 1);
        out.remove(0).outcome
    }

    #[test]
    fn diagnostics_outside_the_function_or_file_or_below_error_are_ignored() {
        let outcome = compare(Kernel::Accept, |s, id, other| {
            vec![
                diagnostic(s, id, Severity::Error, "L0131", 9),
                // 区间半开：终点处的诊断属于下一个声明。
                diagnostic(s, id, Severity::Error, "L0131", 20),
                diagnostic(s, other, Severity::Error, "L0131", 12),
                diagnostic(s, id, Severity::Warning, "L0131", 12),
            ]
        });
        assert_eq!(outcome, ShadowOutcome::Agree { rejected: false });
    }

    #[test]
    fn an_error_inside_the_function_counts() {
        let outcome = compare(Kernel::Accept, |s, id, _| {
            vec![
                diagnostic(s, id, Severity::Error, "L0131", 10),
                diagnostic(s, id, Severity::Error, "L0131", 19),
            ]
        });
        assert_eq!(outcome, ShadowOutcome::SilentLoss { frontend: 10 });
    }

    #[test]
    fn each_frontend_unsupported_code_is_not_a_semantic_rejection() {
        for code in ["L0164", "L0167", "L0170"] {
            let outcome = compare(Kernel::Accept, |s, id, _| {
                vec![diagnostic(s, id, Severity::Error, code, 12)]
            });
            assert_eq!(outcome, ShadowOutcome::FrontendUnsupported, "{code}");
        }
    }
}
