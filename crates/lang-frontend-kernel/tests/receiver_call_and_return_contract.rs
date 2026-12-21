//! SPEC-1180：`receiver::check` 与 `receiver::check_then_return` 的完整契约测试。
//! 覆盖无效输入（元素、越界根、非单调/越界 span）、不可变接收者不支持、
//! 同根/异根三类 `Effect` 判定，以及调用后立即返回时的 `MOVE_UNAVAILABLE`。
use lang_frontend_kernel::Failure;
use lang_frontend_kernel::input::{Argument, ElementIndex, Span};
use lang_frontend_kernel::receiver::{Effect, Input, SharedEnd, check, check_then_return};

fn span(start: usize, end: usize) -> Span {
    Span { start, end }
}

fn arg(local: usize, start: usize, end: usize) -> Argument {
    Argument {
        local,
        span: span(start, end),
        field: None,
        element: None,
        receiver: false,
        name: None,
    }
}

fn base_input<'a>(
    root_mutability: &'a [bool],
    receiver: Argument,
    operand: Argument,
    effect: Effect,
    activation: Span,
) -> Input<'a> {
    Input {
        source_len: 100,
        root_mutability,
        receiver,
        operand,
        effect,
        activation,
    }
}

#[test]
fn check_rejects_invalid_and_unsupported_inputs() {
    let mutables = [true, true];
    let elem = Argument {
        element: Some(ElementIndex::Unknown),
        ..arg(0, 1, 5)
    };
    assert!(matches!(
        check(&base_input(
            &mutables,
            elem,
            arg(1, 6, 10),
            Effect::Move,
            span(11, 15)
        )),
        Err(Failure::Invalid(_))
    ));
    assert!(matches!(
        check(&base_input(
            &mutables,
            arg(0, 1, 5),
            Argument {
                element: Some(ElementIndex::Unknown),
                ..arg(1, 6, 10)
            },
            Effect::Move,
            span(11, 15)
        )),
        Err(Failure::Invalid(_))
    ));
    // 越界根
    assert!(matches!(
        check(&base_input(
            &mutables,
            arg(2, 1, 5),
            arg(0, 6, 10),
            Effect::Move,
            span(11, 15)
        )),
        Err(Failure::Invalid(_))
    ));
    assert!(matches!(
        check(&base_input(
            &mutables,
            arg(0, 1, 5),
            arg(2, 6, 10),
            Effect::Move,
            span(11, 15)
        )),
        Err(Failure::Invalid(_))
    ));
    // 非单调/空/越界 span（含 InnerReturn）
    assert!(matches!(
        check(&base_input(
            &mutables,
            arg(0, 5, 5),
            arg(1, 6, 10),
            Effect::Move,
            span(11, 15)
        )),
        Err(Failure::Invalid(_))
    ));
    assert!(matches!(
        check(&base_input(
            &mutables,
            arg(0, 1, 6),
            arg(1, 5, 10),
            Effect::Move,
            span(11, 15)
        )),
        Err(Failure::Invalid(_))
    ));
    assert!(matches!(
        check(&base_input(
            &mutables,
            arg(0, 1, 5),
            arg(1, 6, 10),
            Effect::Shared(SharedEnd::InnerReturn(span(9, 12))),
            span(13, 16)
        )),
        Err(Failure::Invalid(_))
    ));
    assert!(matches!(
        check(&base_input(
            &mutables,
            arg(0, 1, 5),
            arg(1, 6, 10),
            Effect::Move,
            span(11, 101)
        )),
        Err(Failure::Invalid(_))
    ));
    // 不可变接收者根
    assert!(matches!(
        check(&base_input(
            &[false, true],
            arg(0, 1, 5),
            arg(1, 6, 10),
            Effect::Move,
            span(11, 15)
        )),
        Err(Failure::Unsupported(_))
    ));
}

#[test]
fn check_distinguishes_same_and_distinct_root_effects() {
    let mutables = [true, true];
    // 异根对三类 Effect 均接受。
    for effect in [
        Effect::Move,
        Effect::Shared(SharedEnd::CallReturn),
        Effect::Shared(SharedEnd::InnerReturn(span(12, 16))),
    ] {
        assert_eq!(
            check(&base_input(
                &mutables,
                arg(0, 1, 5),
                arg(1, 6, 10),
                effect,
                span(20, 24)
            )),
            Ok(())
        );
    }

    // 同根：InnerReturn 在激活前释放，允许；Move 与 CallReturn 拒绝并携带 conflict。
    assert_eq!(
        check(&base_input(
            &mutables,
            arg(0, 1, 5),
            arg(0, 6, 10),
            Effect::Shared(SharedEnd::InnerReturn(span(12, 16))),
            span(20, 24)
        )),
        Ok(())
    );
    assert_eq!(
        check(&base_input(
            &mutables,
            arg(0, 1, 5),
            arg(0, 6, 10),
            Effect::Move,
            span(20, 24)
        )),
        Err(Failure::Reject {
            code: "LOAN_CONFLICT",
            local: 0,
            span: span(6, 10),
            conflict: Some(span(1, 5)),
        })
    );
    assert_eq!(
        check(&base_input(
            &mutables,
            arg(0, 1, 5),
            arg(0, 6, 10),
            Effect::Shared(SharedEnd::CallReturn),
            span(20, 24)
        )),
        Err(Failure::Reject {
            code: "LOAN_ACTIVATION_CONFLICT",
            local: 0,
            span: span(6, 10),
            conflict: Some(span(1, 5)),
        })
    );
}

#[test]
fn check_then_return_detects_moved_return_and_invalid_return_metadata() {
    let mutables = [true, true];
    let move_other = base_input(
        &mutables,
        arg(0, 1, 5),
        arg(1, 6, 10),
        Effect::Move,
        span(12, 16),
    );
    // 无效返回根或 span 顺序
    assert!(matches!(
        check_then_return(&move_other, arg(2, 18, 22)),
        Err(Failure::Invalid(_))
    ));
    assert!(matches!(
        check_then_return(
            &move_other,
            Argument {
                element: Some(ElementIndex::Unknown),
                ..arg(0, 18, 22)
            }
        ),
        Err(Failure::Invalid(_))
    ));
    assert!(matches!(
        check_then_return(&move_other, arg(0, 15, 22)),
        Err(Failure::Invalid(_))
    ));

    // 返回被 Move 实参消费的根 -> MOVE_UNAVAILABLE；返回接收者根或 Shared 后返回均允许。
    assert_eq!(
        check_then_return(&move_other, arg(1, 18, 22)),
        Err(Failure::Reject {
            code: "MOVE_UNAVAILABLE",
            local: 1,
            span: span(18, 22),
            conflict: None,
        })
    );
    assert_eq!(check_then_return(&move_other, arg(0, 18, 22)), Ok(()));
    let shared_other = base_input(
        &mutables,
        arg(0, 1, 5),
        arg(1, 6, 10),
        Effect::Shared(SharedEnd::CallReturn),
        span(12, 16),
    );
    assert_eq!(check_then_return(&shared_other, arg(1, 18, 22)), Ok(()));
}
