//! 从三份真实调用手工交付已解析的根和求值边界，字节位置与两份固定编译器对照。
use lang_frontend_kernel::Failure;
use lang_frontend_kernel::input::{Argument, Span};
use lang_frontend_kernel::receiver::{Effect, Input, SharedEnd, check};

fn token(source: &str, start: usize, text: &str) -> Span {
    let end = start + text.len();
    assert_eq!(&source[start..end], text);
    Span { start, end }
}

fn call(source: &str, operand: usize, activation: usize, effect: Effect) -> Input<'static> {
    Input {
        source_len: source.len(),
        root_mutability: &[true],
        receiver: Argument {
            local: 0,
            span: token(source, 284, "worker"),
            field: None,
            element: None,
            receiver: false,
            name: None,
        },
        operand: Argument {
            local: 0,
            span: token(source, operand, "worker"),
            field: None,
            element: None,
            receiver: false,
            name: None,
        },
        activation: token(source, activation, ")"),
        effect,
    }
}

#[test]
fn returning_from_worker_read_releases_the_shared_root_before_update() {
    let source = include_str!("../../differential_cases/receiver-reservation-completed-read.ko");
    let read_returns = token(source, 310, ")");
    let input = call(
        source,
        298,
        311,
        Effect::Shared(SharedEnd::InnerReturn(read_returns)),
    );
    assert_eq!(check(&input), Ok(()));
}

#[test]
fn passing_worker_to_link_keeps_the_borrow_live_at_activation() {
    let source = include_str!("../../differential_cases/receiver-reservation-live-shared.ko");
    let input = call(source, 296, 302, Effect::Shared(SharedEnd::CallReturn));
    assert_eq!(
        check(&input),
        Err(Failure::Reject {
            code: "LOAN_ACTIVATION_CONFLICT",
            local: 0,
            span: Span {
                start: 296,
                end: 302
            },
            conflict: Some(Span {
                start: 284,
                end: 290
            }),
        })
    );
}

#[test]
fn consuming_worker_during_argument_evaluation_conflicts_with_the_reservation() {
    let source = include_str!("../../differential_cases/receiver-reservation-move.ko");
    let input = call(source, 306, 313, Effect::Move);
    assert_eq!(
        check(&input),
        Err(Failure::Reject {
            code: "LOAN_CONFLICT",
            local: 0,
            span: Span {
                start: 306,
                end: 312
            },
            conflict: Some(Span {
                start: 284,
                end: 290
            }),
        })
    );
}
