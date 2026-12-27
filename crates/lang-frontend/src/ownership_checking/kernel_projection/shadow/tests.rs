//! 对照结论的判定表：分歧方向决定严重度，并核对完整主区间 `start..end` 与诊断码映射。
use super::{FrontendDiag, Kernel, ShadowOutcome, outcome};

fn reject(code: &'static str, start: usize, end: usize) -> Kernel {
    Kernel::Reject {
        code,
        start,
        end,
        conflict: None,
    }
}

fn reject_with_conflict(
    code: &'static str,
    start: usize,
    end: usize,
    conflict: (usize, usize),
) -> Kernel {
    Kernel::Reject {
        code,
        start,
        end,
        conflict: Some(conflict),
    }
}

fn diag(start: usize, end: usize, code: &str, unsupported: bool) -> FrontendDiag {
    FrontendDiag {
        start,
        end,
        code: code.to_owned(),
        unsupported,
        prior_move: None,
        argument_labels: Default::default(),
        labels: Vec::new(),
    }
}

fn diag_with_labels(
    start: usize,
    end: usize,
    code: &str,
    labels: Vec<(usize, usize)>,
) -> FrontendDiag {
    FrontendDiag {
        start,
        end,
        code: code.to_owned(),
        unsupported: false,
        prior_move: None,
        argument_labels: Default::default(),
        labels,
    }
}

#[test]
fn matching_verdicts_and_codes_agree() {
    assert_eq!(
        outcome(Kernel::Accept, &[]),
        ShadowOutcome::Agree { rejected: false }
    );
    assert_eq!(
        outcome(Kernel::Trivial, &[]),
        ShadowOutcome::Agree { rejected: false }
    );
    // 内核完整主区间与诊断码与前端任一条诊断重合即一致：前端可以在同一函数里报多条。
    assert_eq!(
        outcome(
            reject("MOVE_UNAVAILABLE", 40, 44),
            &[diag(30, 34, "L0135", false), diag(40, 44, "L0131", false)]
        ),
        ShadowOutcome::Agree { rejected: true }
    );
}

#[test]
fn a_frontend_rejection_the_kernel_accepts_is_a_silent_loss() {
    assert_eq!(
        outcome(
            Kernel::Accept,
            &[diag(12, 16, "L0131", false), diag(20, 24, "L0131", false)]
        ),
        ShadowOutcome::SilentLoss { frontend: 12 }
    );
    // 没有跟踪槽时内核无从拒绝：前端仍有语义拒绝，说明投影漏掉了某种所有权效果。
    assert_eq!(
        outcome(Kernel::Trivial, &[diag(5, 9, "L0131", false)]),
        ShadowOutcome::SilentLoss { frontend: 5 }
    );
}

#[test]
fn a_kernel_rejection_the_frontend_accepts_is_stricter() {
    assert_eq!(
        outcome(reject("MOVE_UNAVAILABLE", 7, 10), &[]),
        ShadowOutcome::KernelStricter {
            code: "MOVE_UNAVAILABLE",
            kernel: 7
        }
    );
}

#[test]
fn both_rejecting_at_different_spans_is_a_span_difference() {
    // 即使起点相同但终点不同，也计为 SpanDiffers。
    assert_eq!(
        outcome(
            reject("MOVE_UNAVAILABLE", 9, 12),
            &[diag(9, 15, "L0131", false)]
        ),
        ShadowOutcome::SpanDiffers {
            code: "MOVE_UNAVAILABLE",
            kernel: (9, 12),
            frontend: vec![("L0131".into(), 9, 15)]
        }
    );
    assert_eq!(
        outcome(
            reject("MOVE_UNAVAILABLE", 9, 12),
            &[diag(3, 6, "L0131", false), diag(15, 18, "L0131", false)]
        ),
        ShadowOutcome::SpanDiffers {
            code: "MOVE_UNAVAILABLE",
            kernel: (9, 12),
            frontend: vec![("L0131".into(), 3, 6), ("L0131".into(), 15, 18)]
        }
    );
}

#[test]
fn matching_span_with_different_code_is_a_code_difference() {
    let diff = outcome(
        reject("LOAN_CONFLICT", 10, 14),
        &[diag(10, 14, "L0136", false)],
    );
    assert_eq!(
        diff,
        ShadowOutcome::CodeDiffers {
            kernel_code: "LOAN_CONFLICT",
            kernel: (10, 14),
            frontend_codes: vec!["L0136".into()],
        }
    );
    assert!(diff.is_divergence());
    // 同一内核拒绝码只有一种映射。MOVE_BORROWED 不接受 L0138，LOAN_IMMUTABLE 不接受 L0135。
    assert!(matches!(
        outcome(
            reject("MOVE_BORROWED", 10, 14),
            &[diag(10, 14, "L0138", false)]
        ),
        ShadowOutcome::CodeDiffers { .. }
    ));
    assert!(matches!(
        outcome(
            reject("LOAN_IMMUTABLE", 10, 14),
            &[diag(10, 14, "L0135", false)]
        ),
        ShadowOutcome::CodeDiffers { .. }
    ));
    assert_eq!(
        outcome(
            reject("ILLEGAL_OWNED_CAPTURE", 10, 14),
            &[diag(10, 14, "L0138", false)],
        ),
        ShadowOutcome::Agree { rejected: true }
    );
    assert_eq!(
        outcome(
            reject("IMMUTABLE_CAPTURE", 10, 14),
            &[diag(10, 14, "L0135", false)],
        ),
        ShadowOutcome::Agree { rejected: true }
    );
}

#[test]
fn matching_code_with_different_conflict_label_is_a_conflict_difference() {
    assert_eq!(
        outcome(
            reject_with_conflict("LOAN_CONFLICT", 20, 24, (5, 9)),
            &[diag_with_labels(20, 24, "L0135", vec![(5, 9)])],
        ),
        ShadowOutcome::Agree { rejected: true }
    );
    let diff = outcome(
        reject_with_conflict("LOAN_CONFLICT", 20, 24, (5, 9)),
        &[diag_with_labels(20, 24, "L0135", vec![(1, 4)])],
    );
    assert_eq!(
        diff,
        ShadowOutcome::ConflictDiffers {
            kernel_code: "LOAN_CONFLICT",
            kernel: (20, 24),
            kernel_conflict: (5, 9),
            frontend_labels: vec![(1, 4)],
        }
    );
    assert!(diff.is_divergence());
}

#[test]
fn unsupported_frontend_shapes_and_out_of_scope_projections_are_not_judged() {
    // 前端只报自身不支持的写法时不作判定，即使内核拒绝。
    assert_eq!(
        outcome(
            reject("MOVE_UNAVAILABLE", 4, 8),
            &[diag(4, 8, "L0164", true)]
        ),
        ShadowOutcome::FrontendUnsupported
    );
    // 与语义拒绝同时出现时，按语义拒绝判定。
    assert_eq!(
        outcome(
            Kernel::Accept,
            &[diag(4, 8, "L0164", true), diag(8, 12, "L0131", false)]
        ),
        ShadowOutcome::SilentLoss { frontend: 8 }
    );
    // 前端只报自身不支持时优先归类为 FrontendUnsupported；有语义拒绝时范围外仍不参与对照。
    assert_eq!(
        outcome(
            Kernel::OutOfScope("general: x".into()),
            &[diag(1, 3, "L0164", true)]
        ),
        ShadowOutcome::FrontendUnsupported
    );
    assert_eq!(
        outcome(
            Kernel::OutOfScope("general: x".into()),
            &[diag(1, 3, "L0131", false)]
        ),
        ShadowOutcome::OutOfScope {
            reason: "general: x".into()
        }
    );
    // 前端自身已报告不支持时，归类为 FrontendUnsupported，不掩盖为 OutOfScope。
    assert_eq!(
        outcome(
            Kernel::OutOfScope("general: x".into()),
            &[diag(1, 3, "L0164", true)]
        ),
        ShadowOutcome::FrontendUnsupported
    );
}

#[test]
fn a_kernel_failure_on_a_successful_projection_is_a_divergence() {
    // 投影产出了内核不接受的输入：即使前端也拒绝，也不能当作范围外而隐藏。
    let failed = outcome(
        Kernel::Failed("invalid: x".into()),
        &[diag(2, 5, "L0131", false)],
    );
    assert_eq!(
        failed,
        ShadowOutcome::KernelFailed {
            reason: "invalid: x".into()
        }
    );
    assert!(failed.is_divergence());
    // 前端只报自身不支持时仍不作判定（离线口径相同）。
    assert_eq!(
        outcome(
            Kernel::Failed("unsupported: y".into()),
            &[diag(2, 5, "L0164", true)]
        ),
        ShadowOutcome::FrontendUnsupported
    );
}

#[test]
fn unsupported_diagnostics_cannot_mask_semantic_differences() {
    // 同函数另有语义错误时，不支持码不能替代语义拒绝，也不能掩盖冲突来源不符。
    assert_eq!(
        outcome(
            reject("MOVE_UNAVAILABLE", 4, 8),
            &[diag(4, 8, "L0164", true), diag(8, 12, "L0131", false)]
        ),
        ShadowOutcome::SpanDiffers {
            code: "MOVE_UNAVAILABLE",
            kernel: (4, 8),
            frontend: vec![("L0131".into(), 8, 12)]
        }
    );
    let mixed = [diag(4, 8, "L0164", true), diag(4, 8, "L0135", false)];
    assert!(matches!(
        outcome(reject("MOVE_UNAVAILABLE", 4, 8), &mixed),
        ShadowOutcome::CodeDiffers { .. }
    ));
    assert!(matches!(
        outcome(reject_with_conflict("LOAN_CONFLICT", 4, 8, (1, 3)), &mixed),
        ShadowOutcome::ConflictDiffers { .. }
    ));
    assert_eq!(
        outcome(
            reject("MOVE_UNAVAILABLE", 6, 8),
            &[diag(4, 8, "L0164", true), diag(8, 12, "L0131", false)]
        ),
        ShadowOutcome::SpanDiffers {
            code: "MOVE_UNAVAILABLE",
            kernel: (6, 8),
            frontend: vec![("L0131".into(), 8, 12)]
        }
    );
}

#[test]
fn only_divergences_count_as_divergences() {
    assert!(ShadowOutcome::SilentLoss { frontend: 0 }.is_divergence());
    assert!(
        ShadowOutcome::CodeDiffers {
            kernel_code: "MOVE_UNAVAILABLE",
            kernel: (0, 1),
            frontend_codes: vec!["L0135".into()],
        }
        .is_divergence()
    );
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
