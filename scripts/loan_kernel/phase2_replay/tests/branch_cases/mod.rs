//! 绑定先于 if/else 的真实源码。分别报告 then、else 经过合流语句后的结果。
mod matrix;

use super::origin_input::branch_outcomes;
use koven_offline_kernel::{input::Span, return_origin::caller::Outcome};

const OTHER_ARM: &str = include_str!("../../../differential_cases/caller-other-arm-move.ko");
const BOTH_READ: &str = include_str!("../../../differential_cases/caller-both-use-before-move.ko");
const JOIN_READ: &str = include_str!("../../../differential_cases/caller-join-use-after-move.ko");
const ARM_LOCAL: &str = include_str!("../../../differential_cases/caller-arm-local.ko");

fn replay(s: &str) -> Result<[Outcome; 2], String> {
    branch_outcomes(s, "leaf", "nameOf", "probe", "view")
}

fn live_to_exit(source: &str) -> Outcome {
    let end = source.find("}\nfun main()").unwrap() + 1;
    Outcome::Accepted {
        source: 0,
        field: 0,
        end,
    }
}

fn conflict(start: usize) -> Outcome {
    Outcome::Rejected {
        code: "L0135",
        local: 0,
        primary: Span {
            start,
            end: start + 6,
        },
        origin: Span {
            start: 423,
            end: 429,
        },
        parameter: Span { start: 43, end: 56 },
    }
}

#[test]
fn the_outer_binding_survives_a_read_in_the_other_arm() {
    assert_eq!(
        replay(OTHER_ARM).unwrap(),
        [live_to_exit(OTHER_ARM), conflict(505)]
    );
}

#[test]
fn a_shared_join_move_sees_the_lifetime_from_both_predecessors() {
    assert_eq!(replay(BOTH_READ).unwrap(), [conflict(529), conflict(529)]);
}

#[test]
fn a_join_use_preserves_the_conflict_in_the_moving_arm() {
    assert_eq!(
        replay(JOIN_READ).unwrap(),
        [conflict(470), live_to_exit(JOIN_READ)]
    );
}

#[test]
fn unrelated_moves_are_valid_and_common_statements_are_checked_on_both_paths() {
    let good = BOTH_READ.replace("consume(source)", "consume(other)");
    assert_eq!(
        replay(&good).unwrap(),
        [live_to_exit(&good), live_to_exit(&good)]
    );
    let twice = good.replace("    if (flag)", "    consume(other)\n    if (flag)");
    let selected = "consume(other)";
    let first = twice.find(selected).unwrap() + "consume(".len();
    let last = twice.rfind(selected).unwrap() + "consume(".len();
    let error = || Outcome::Rejected {
        code: "L0131",
        local: 1,
        primary: Span {
            start: last,
            end: last + 5,
        },
        origin: Span {
            start: first,
            end: first + 5,
        },
        parameter: Span { start: 43, end: 56 },
    };
    assert_eq!(replay(&twice).unwrap(), [error(), error()]);
}

#[test]
fn a_bad_arm_or_guard_cannot_leave_a_partial_result() {
    let hidden = JOIN_READ.replace(
        "    } else {\n        println(view)",
        "    } else {\n        if (flag) { println(view) }",
    );
    let wrong_guard = OTHER_ARM.replace("if (flag)", "if (true)");
    let extra = OTHER_ARM.replace(
        "}\nfun main",
        "    if (flag) { println(view) } else { println(view) }\n}\nfun main",
    );
    for outside in [
        hidden.as_str(),
        wrong_guard.as_str(),
        extra.as_str(),
        ARM_LOCAL,
    ] {
        assert!(replay(outside).is_err(), "{outside}");
    }
}

#[test]
fn each_incoming_path_preserves_its_own_prior_move_at_the_join() {
    let source = BOTH_READ
        .replace("println(view)", "consume(other)")
        .replace("consume(source)", "consume(other)");
    let sites: Vec<_> = source
        .match_indices("consume(other)")
        .map(|(i, _)| i + "consume(".len())
        .collect();
    let [then_move, else_move, join] = sites[..] else {
        panic!("expected one move per arm and one at the join")
    };
    let error = |prior| Outcome::Rejected {
        code: "L0131",
        local: 1,
        primary: Span {
            start: join,
            end: join + "other".len(),
        },
        origin: Span {
            start: prior,
            end: prior + "other".len(),
        },
        parameter: Span { start: 43, end: 56 },
    };
    assert_eq!(
        replay(&source).unwrap(),
        [error(then_move), error(else_move)]
    );
}

#[test]
fn reversed_aliased_arguments_keep_the_borrow_origin_in_both_arms() {
    let source = BOTH_READ
        .replace(
            "from source = leaf(second, source)",
            "from second = leaf(source, second)",
        )
        .replace(
            "nameOf(source, other)",
            "nameOf(second = source, source = source)",
        );
    let argument = source.find("second = source").unwrap() + "second = ".len();
    let moved = source.find("consume(source)").unwrap() + "consume(".len();
    let err = || Outcome::Rejected {
        code: "L0135",
        local: 0,
        primary: Span {
            start: moved,
            end: moved + 6,
        },
        origin: Span {
            start: argument,
            end: argument + 6,
        },
        parameter: Span { start: 43, end: 56 },
    };
    assert_eq!(replay(&source).unwrap(), [err(), err()]);
}

#[test]
fn a_borrowed_unit_result_requires_another_return_contract() {
    let accepted = OTHER_ARM.replace("consume(source)", "consume(other)");
    let borrowed = accepted.replace(
        "probe(flag: Boolean): Unit",
        "probe(flag: Boolean): borrow Unit from flag",
    );
    assert!(replay(&accepted).is_ok());
    assert!(replay(&borrowed).is_err());
}

#[test]
fn a_resolved_caller_parameter_is_not_an_initialized_owner() {
    let source = OTHER_ARM
        .replace("borrow spare: Holder", "borrow spare: Boolean")
        .replace("borrow second: Holder", "borrow second: Boolean")
        .replace("nameOf(source, other)", "nameOf(source, flag)");
    assert_eq!(
        replay(&source).unwrap_err(),
        "argument must be an initialized owner"
    );
}
