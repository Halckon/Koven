//! 从同一份 Phase 2 快照恢复接收者及操作数，位置随源码变化。
mod host;
mod receiver_input;

use koven_offline_kernel::{Failure, input::Span};
use receiver_input::check_call;

const READ: &str = include_str!("../../differential_cases/receiver-reservation-completed-read.ko");
const HELD: &str = include_str!("../../differential_cases/receiver-reservation-live-shared.ko");
const MOVE: &str = include_str!("../../differential_cases/receiver-reservation-move.ko");

#[test]
fn completed_shared_read_ends_before_activation() {
    assert_eq!(check_call(READ, "transfer").unwrap(), Ok(()));
}

fn site(source: &str, expression: &str, root: &str, last: bool) -> Span {
    let start = source.find(expression).unwrap()
        + if last {
            expression.rfind(root).unwrap()
        } else {
            expression.find(root).unwrap()
        };
    Span {
        start,
        end: start + root.len(),
    }
}

#[test]
fn reservation_conflicts_retain_both_actual_operands_after_edits() {
    for (source, call, code) in [
        (HELD, "worker.link(worker)", "LOAN_ACTIVATION_CONFLICT"),
        (MOVE, "worker.update(consume(worker))", "LOAN_CONFLICT"),
    ] {
        for (name, prefix) in [("worker", ""), ("chosen", "// 移动位置\n")] {
            let source = format!("{prefix}{}", source.replace("worker", name));
            let call = call.replace("worker", name);
            assert_eq!(
                check_call(&source, "transfer").unwrap(),
                Err(Failure::Reject {
                    code,
                    local: 0,
                    span: site(&source, &call, name, true),
                    conflict: Some(site(&source, &call, name, false)),
                })
            );
        }
    }
}

#[test]
fn different_roots_and_intervening_comments_preserve_argument_delivery() {
    for (template, initial, replacement) in [
        (
            READ,
            "worker.update(worker.read())",
            "worker.update(output.read( /* 内层 */ ) /* 外层 */ )",
        ),
        (HELD, "worker.link(worker)", "worker.link(output)"),
        (MOVE, "consume(worker)", "consume(output)"),
    ] {
        let program = template
            .replace(initial, replacement)
            .replace("return output", "return worker");
        assert_eq!(check_call(&program, "transfer").unwrap(), Ok(()));
    }

    let consumed_result = MOVE.replace("consume(worker)", "consume(output)");
    assert_eq!(
        check_call(&consumed_result, "transfer").unwrap_err(),
        "return root was moved by the preceding call"
    );
    let early_conflict = MOVE.replace("return output", "return worker");
    assert!(matches!(
        check_call(&early_conflict, "transfer").unwrap(),
        Err(Failure::Reject {
            code: "LOAN_CONFLICT",
            ..
        })
    ));
}

#[test]
fn well_typed_side_effects_and_prior_operations_stay_outside_the_call_profile() {
    let cases = [
        READ.replace(
            "fun read(): Int = count",
            "fun read(): Int { println(\"side\"); return count }",
        ),
        MOVE.replace(
            "fun consume(own item: Counter): Int = 1",
            "fun consume(own item: Counter): Int { println(\"side\"); return 1 }",
        ),
        HELD.replace(
            "inout fun link(borrow other: Counter): Unit {}",
            "inout fun link(borrow other: Counter): Unit { println(\"side\") }",
        ),
        READ.replace(
            "val output = Counter(2)",
            "val output = Counter(2)\n    consume(worker)",
        ),
    ];
    for program in cases {
        host::with_source(&program, |_, _, _| Ok(())).unwrap();
        assert!(check_call(&program, "transfer").is_err(), "{program}");
    }
}

#[test]
fn completed_read_and_activation_use_the_two_real_closing_delimiters() {
    use koven_offline_kernel::receiver::{Effect, SharedEnd};
    let source = READ.replace(
        "worker.update(worker.read())",
        "worker.update(worker.read( /* 内 ) */ ) /* 外 ) */ )",
    );
    let close = |suffix: &str| {
        let end = source.find(suffix).unwrap() + suffix.len();
        Span {
            start: end - 1,
            end,
        }
    };
    receiver_input::with_projected_call(&source, "transfer", |input, _| {
        assert!(matches!(input.effect, Effect::Shared(SharedEnd::InnerReturn(span)) if span == close("/* 内 ) */ )")));
        assert_eq!(input.activation, close("/* 外 ) */ )"));
        Ok(())
    }).unwrap();
}
