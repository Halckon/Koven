//! P1 / K02 `receiver::check` 与 `receiver::check_then_return` 两阶段接收者与返回契约测试。
//!
//! 严格位于 ADR-0048 只读内核契约边界内：核对同根实参在 `InnerReturn`、`CallReturn` 与 `Move`
//! 下的预留/激活分界、跨根移动后立即返回的 `MOVE_UNAVAILABLE` 判定，以及不可变根与畸形输入 fail-closed。

use lang_frontend_kernel::Failure;
use lang_frontend_kernel::input::{Argument, ElementIndex, Span};
use lang_frontend_kernel::receiver::{self, Effect, Input, SharedEnd};

fn sp(start: usize, end: usize) -> Span {
    Span { start, end }
}

fn whole(local: usize, span: Span) -> Argument {
    Argument {
        local,
        span,
        field: None,
        element: None,
        receiver: false,
        name: None,
    }
}

#[test]
fn k02_receiver_shared_inner_return_vs_call_return_activation_boundary() {
    let make = |effect: Effect| Input {
        source_len: 40,
        root_mutability: &[true, true],
        receiver: whole(0, sp(2, 6)),
        operand: whole(0, sp(8, 12)),
        effect,
        activation: sp(20, 24),
    };

    // 内层调用在激活前结束借用 -> 接受。
    assert_eq!(
        receiver::check(&make(Effect::Shared(SharedEnd::InnerReturn(sp(14, 18))))),
        Ok(())
    );

    // 借用延续到外层返回 -> 激活冲突 LOAN_ACTIVATION_CONFLICT。
    assert_eq!(
        receiver::check(&make(Effect::Shared(SharedEnd::CallReturn))),
        Err(Failure::Reject {
            code: "LOAN_ACTIVATION_CONFLICT",
            local: 0,
            span: sp(8, 12),
            conflict: Some(sp(2, 6)),
        })
    );

    // 求值期间直接移出预留根 -> 立即冲突 LOAN_CONFLICT。
    assert_eq!(
        receiver::check(&make(Effect::Move)),
        Err(Failure::Reject {
            code: "LOAN_CONFLICT",
            local: 0,
            span: sp(8, 12),
            conflict: Some(sp(2, 6)),
        })
    );
}

#[test]
fn k02_receiver_check_then_return_tracks_moved_distinct_operand_vs_preserved_root() {
    let base = |effect: Effect| Input {
        source_len: 40,
        root_mutability: &[true, false],
        receiver: whole(0, sp(2, 6)),
        operand: whole(1, sp(8, 12)),
        effect,
        activation: sp(20, 24),
    };

    // 不同根 Move 实参：调用后返回 receiver（0）仍合法，返回被移出的 operand（1）报 MOVE_UNAVAILABLE。
    let move_call = base(Effect::Move);
    assert_eq!(
        receiver::check_then_return(&move_call, whole(0, sp(26, 30))),
        Ok(())
    );
    assert_eq!(
        receiver::check_then_return(&move_call, whole(1, sp(26, 30))),
        Err(Failure::Reject {
            code: "MOVE_UNAVAILABLE",
            local: 1,
            span: sp(26, 30),
            conflict: None,
        })
    );

    // 不同根 Shared 实参：调用后返回 operand（1）仍合法。
    let shared_call = base(Effect::Shared(SharedEnd::CallReturn));
    assert_eq!(
        receiver::check_then_return(&shared_call, whole(1, sp(26, 30))),
        Ok(())
    );
}

#[test]
fn k02_receiver_immutable_root_and_malformed_inputs_fail_closed() {
    // 不可变接收者根 -> Failure::Unsupported。
    let immutable = Input {
        source_len: 40,
        root_mutability: &[false, true],
        receiver: whole(0, sp(2, 6)),
        operand: whole(1, sp(8, 12)),
        effect: Effect::Move,
        activation: sp(20, 24),
    };
    assert!(matches!(
        receiver::check(&immutable),
        Err(Failure::Unsupported(_))
    ));

    // 元素操作数 -> Failure::Invalid。
    let mut elem_operand = Input {
        source_len: 40,
        root_mutability: &[true, true],
        receiver: whole(0, sp(2, 6)),
        operand: whole(1, sp(8, 12)),
        effect: Effect::Move,
        activation: sp(20, 24),
    };
    elem_operand.operand.element = Some(ElementIndex::Known(0));
    assert!(matches!(
        receiver::check(&elem_operand),
        Err(Failure::Invalid(_))
    ));

    // 返回区间早于 activation 结束 -> Failure::Invalid。
    elem_operand.operand.element = None;
    assert!(matches!(
        receiver::check_then_return(&elem_operand, whole(0, sp(22, 26))),
        Err(Failure::Invalid(_))
    ));
}
