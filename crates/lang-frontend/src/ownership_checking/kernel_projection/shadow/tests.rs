//! 对照结论的判定表：分歧方向决定严重度，必须与离线语料对照的口径一致，否则真实项目上的影子
//! 报告无法与离线证据比较。
use super::{Kernel, ShadowOutcome, outcome};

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
