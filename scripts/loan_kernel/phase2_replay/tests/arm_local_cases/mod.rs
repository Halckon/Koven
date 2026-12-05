//! 一臂建立结果借用，另一臂只发生普通整值移动。两条路径分别经过共同后缀。
mod matrix;

use super::{
    at,
    origin_input::{ArmLocalPaths, arm_local_paths},
};
use koven_offline_kernel::{
    field_values::Outcome as Value, return_origin::caller::Outcome as Borrow,
};

const ARM: &str = include_str!("../../../differential_cases/caller-arm-local.ko");

fn replay(source: &str) -> Result<ArmLocalPaths, String> {
    arm_local_paths(source, "leaf", "nameOf", "probe", "view")
}

fn join(source: &str, ops: &str) -> String {
    source.replace(
        "    }\n}\nfun main",
        &format!("    }}\n{ops}\n}}\nfun main"),
    )
}

fn accepted(source: &str, last: &str) -> Borrow {
    Borrow::Accepted {
        source: 0,
        field: 0,
        end: source.find(last).unwrap() + last.len(),
    }
}

#[test]
fn only_the_arm_creating_a_view_has_a_loan_end() {
    let result = replay(ARM).unwrap();
    assert!(result.borrowed_in_then);
    assert_eq!(result.borrowed, accepted(ARM, "println(view)"));
    assert_eq!(result.unborrowed, [Value::Transferred, Value::Retained]);

    let borrow = "        borrow val view = nameOf(source, other)\n        println(view)";
    let consume = "        consume(source)";
    let swapped = ARM.replace(
        &format!("{borrow}\n    }} else {{\n{consume}"),
        &format!("{consume}\n    }} else {{\n{borrow}"),
    );
    let result = replay(&swapped).unwrap();
    assert!(!result.borrowed_in_then);
    assert_eq!(result.borrowed, accepted(&swapped, "println(view)"));
    assert_eq!(result.unborrowed, [Value::Transferred, Value::Retained]);
}

#[test]
fn the_join_move_is_checked_with_each_arms_own_history() {
    let source = join(ARM, "    consume(source)");
    let result = replay(&source).unwrap();
    assert_eq!(result.borrowed, accepted(&source, "println(view)"));
    assert_eq!(
        result.unborrowed,
        [
            Value::Rejected {
                code: "L0131",
                primary: at(535, "source"),
                origin: at(509, "source"),
                parameter: at(43, "own h: Holder")
            },
            Value::Retained
        ]
    );
    let other = join(ARM, "    consume(other)");
    assert_eq!(
        replay(&other).unwrap().unborrowed,
        [Value::Transferred, Value::Transferred]
    );
}

#[test]
fn the_straight_borrowing_arm_can_release_before_its_closing_brace() {
    let after = ARM.replace(
        "        println(view)",
        "        println(view)\n        consume(source)",
    );
    assert_eq!(
        replay(&after).unwrap().borrowed,
        accepted(&after, "println(view)")
    );
    let unused = ARM.replace("        println(view)", "        consume(source)");
    assert_eq!(
        replay(&unused).unwrap().borrowed,
        accepted(&unused, "borrow val view = nameOf(source, other)")
    );
    let early = ARM.replace(
        "        println(view)",
        "        consume(source)\n        println(view)",
    );
    let actual = early.find("nameOf(source, other)").unwrap() + "nameOf(".len();
    assert_eq!(
        replay(&early).unwrap().borrowed,
        Borrow::Rejected {
            code: "L0135",
            local: 0,
            primary: at(474, "source"),
            origin: at(actual, "source"),
            parameter: at(43, "own h: Holder")
        }
    );
}

#[test]
fn both_paths_check_the_second_move_in_the_common_suffix() {
    let source = ARM
        .replace("        println(view)\n", "")
        .replace("        consume(source)\n", "");
    for source in [source.clone(), source.replace("    } else {\n", "")] {
        let source = join(&source, "    consume(source)\n    consume(source)");
        let moved = "consume(source)";
        let operand = |at_call| at(at_call + "consume(".len(), "source");
        let origin = operand(source.find(moved).unwrap());
        let primary = operand(source.rfind(moved).unwrap());
        let parameter = at(source.find("own h: Holder").unwrap(), "own h: Holder");
        let result = replay(&source).unwrap();
        assert_eq!(
            result.borrowed,
            Borrow::Rejected {
                code: "L0131",
                local: 0,
                primary,
                origin,
                parameter,
            }
        );
        assert_eq!(
            result.unborrowed,
            [
                Value::Rejected {
                    code: "L0131",
                    primary,
                    origin,
                    parameter,
                },
                Value::Retained
            ]
        );
    }
}

#[test]
fn unborrowed_owners_of_one_type_keep_distinct_move_witnesses() {
    let source = ARM.replace(
        "        consume(source)",
        "        consume(source)\n        consume(other)",
    );
    let source = join(&source, "    consume(other)\n    consume(source)");
    let expected = |owner: &str| {
        let text = format!("consume({owner})");
        Value::Rejected {
            code: "L0131",
            primary: at(source.rfind(&text).unwrap() + "consume(".len(), owner),
            origin: at(source.find(&text).unwrap() + "consume(".len(), owner),
            parameter: at(43, "own h: Holder"),
        }
    };
    assert_eq!(
        replay(&source).unwrap().unborrowed,
        [expected("source"), expected("other")]
    );
}

#[test]
fn unsupported_statements_on_either_path_prevent_a_partial_verdict() {
    let nested = ARM.replace(
        "        consume(source)",
        "        if (flag) { consume(source) }",
    );
    let before = ARM.replace("    if (flag)", "    consume(source)\n    if (flag)");
    let two = ARM.replace(
        "        consume(source)",
        "        borrow val view = nameOf(source, other)\n        println(view)",
    );
    for outside in [nested, before, two] {
        assert!(replay(&outside).is_err(), "{outside}");
    }
}

#[test]
fn the_borrowing_arm_keeps_the_selected_second_formal_and_the_other_arm_moves_independently() {
    let source = ARM
        .replace(
            "from source = leaf(second, source)",
            "from second = leaf(source, second)",
        )
        .replace(
            "nameOf(source, other)",
            "nameOf(second = other, source = source)",
        )
        .replace(
            "        println(view)",
            "        consume(source)\n        println(view)",
        );
    let res = replay(&source).unwrap();
    let last = "println(view)";
    assert_eq!(
        res.borrowed,
        Borrow::Accepted {
            source: 1,
            field: 0,
            end: source.find(last).unwrap() + last.len()
        }
    );
    assert_eq!(res.unborrowed, [Value::Transferred, Value::Retained]);

    let conflict = source.replacen("consume(source)", "consume(other)", 1);
    let origin = conflict.find("second = other").unwrap() + "second = ".len();
    let primary = conflict.find("consume(other)").unwrap() + "consume(".len();
    assert_eq!(
        replay(&conflict).unwrap().borrowed,
        Borrow::Rejected {
            code: "L0135",
            local: 1,
            primary: at(primary, "other"),
            origin: at(origin, "other"),
            parameter: at(43, "own h: Holder"),
        }
    );

    let invalid = conflict.replace(
        "    } else {\n        consume(source)",
        "    } else {\n        if (flag) { consume(source) }",
    );
    assert!(replay(&invalid).is_err());
}
