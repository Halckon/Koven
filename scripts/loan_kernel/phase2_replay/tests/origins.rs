//! 从真实源码的类型事实重放返回来源及调用方的使用。
mod caller_cases;
mod host;
mod origin_input;

use koven_offline_kernel::{Failure, input::Span, return_origin::check};
use origin_input::from_source;

const LAST_USE: &str = include_str!("../../differential_cases/wrapper-origin-last-use.ko");
const LIVE_SOURCE: &str = include_str!("../../differential_cases/wrapper-origin-live-source.ko");
const WRONG_LEAF: &str = include_str!("../../differential_cases/wrapper-origin-wrong-leaf.ko");
const WRONG_BRANCH: &str = include_str!("../../differential_cases/wrapper-origin-wrong-branch.ko");

fn mismatch(source: &str) -> Failure {
    let input = from_source(source, "leaf", "nameOf").expect("requires a complete typed source");
    check(&input).unwrap_err()
}

fn rejected(local: usize, span: Span, declaration: Span) -> Failure {
    Failure::Reject {
        code: "L0162",
        local,
        span,
        conflict: Some(declaration),
    }
}

#[test]
fn callee_proof_tracks_the_declared_field_for_both_caller_lifetimes() {
    for source in [LAST_USE, LIVE_SOURCE] {
        let input = from_source(source, "leaf", "nameOf").unwrap();
        let proof = check(&input).unwrap();
        assert_eq!((proof.source_parameter(), proof.field()), (0, 0));
        assert_eq!(proof.field_declaration().span, Span { start: 17, end: 21 });
    }
}

#[test]
fn leaf_root_mismatch_anchors_the_projection_and_declared_source() {
    assert_eq!(
        mismatch(WRONG_LEAF),
        rejected(
            0,
            Span {
                start: 119,
                end: 129
            },
            Span { start: 70, end: 78 }
        )
    );
}

#[test]
fn every_return_contributes_its_selected_arguments_and_own_call_site() {
    let input = from_source(WRONG_BRANCH, "leaf", "nameOf").unwrap();
    assert_eq!(
        input.exits.iter().map(|e| e.arguments).collect::<Vec<_>>(),
        [[1, 0], [0, 1]]
    );
    assert_eq!(
        check(&input).unwrap_err(),
        rejected(
            1,
            Span {
                start: 291,
                end: 311
            },
            Span {
                start: 151,
                end: 157
            }
        )
    );
    let repaired =
        WRONG_BRANCH.replace("return leaf(source, second)", "return leaf(second, source)");
    let input = from_source(&repaired, "leaf", "nameOf").unwrap();
    assert_eq!(check(&input).unwrap().source_parameter(), 0);
}

#[test]
fn named_argument_reordering_preserves_the_declared_origin_parameter() {
    let source = WRONG_BRANCH.replace(
        "return leaf(second, source)",
        "return leaf(selected = source, spare = second)",
    );
    let input = from_source(&source, "leaf", "nameOf").unwrap();
    assert_eq!(input.exits[0].arguments, [1, 0]);
    let actual = "leaf(source, second)";
    let start = source.rfind(actual).unwrap();
    assert_eq!(
        check(&input).unwrap_err(),
        rejected(
            1,
            Span {
                start,
                end: start + actual.len()
            },
            Span {
                start: 151,
                end: 157
            }
        )
    );
}

#[test]
fn a_leading_or_middle_guard_cannot_renumber_the_source_parameter_in_a_proof() {
    let repaired =
        WRONG_BRANCH.replace("return leaf(source, second)", "return leaf(second, source)");
    for parameters in [
        "flag: Boolean, borrow source: Holder, borrow second: Holder",
        "borrow source: Holder, flag: Boolean, borrow second: Holder",
    ] {
        let source = repaired.replace(
            "borrow source: Holder, borrow second: Holder, flag: Boolean",
            parameters,
        );
        assert!(from_source(&source, "leaf", "nameOf").is_err());
    }
}

#[test]
fn mutability_comes_from_the_selected_constructor_field() {
    let source = LAST_USE.replace("val name", "var name");
    let input = from_source(&source, "leaf", "nameOf").unwrap();
    assert!(!input.fields[input.returned.field].stable);
    assert!(matches!(check(&input), Err(Failure::Unsupported(_))));
}

#[test]
fn extra_statements_or_a_different_selected_leaf_prevent_a_wrapper_proof() {
    let extra = WRONG_BRANCH.replace(
        "    return leaf(source, second)",
        "    leaf(second, source)\n    return leaf(source, second)",
    );
    let other = WRONG_BRANCH.replace("fun nameOf", "fun other(borrow spare: Holder, borrow selected: Holder): borrow String from selected = selected.name\nfun nameOf")
        .replace("return leaf(second, source)", "return other(second, source)");
    for source in [&extra, &other] {
        assert!(from_source(source, "leaf", "nameOf").is_err());
    }
}

fn initializer(source: &str) -> Result<(Span, Span, Span), String> {
    origin_input::initializer_origin(source, "leaf", "nameOf", "main", "view")
}

fn at(start: usize, name: &str) -> Span {
    Span {
        start,
        end: start + name.len(),
    }
}

#[test]
fn both_caller_lifetimes_initialize_from_the_same_binding_and_field() {
    for source in [LAST_USE, LIVE_SOURCE] {
        assert_eq!(
            initializer(source).unwrap(),
            (at(320, "source"), at(409, "source"), at(17, "name"))
        );
    }
}

#[test]
fn a_second_parameter_origin_selects_its_binding_even_when_supplied_first() {
    let source = LAST_USE
        .replace(
            "from source = leaf(second, source)",
            "from second = leaf(source, second)",
        )
        .replace(
            "nameOf(source, other)",
            "nameOf(second = other, source = source)",
        );
    let name = source.find("val other =").unwrap() + "val ".len();
    let operand = source.find("second = other").unwrap() + "second = ".len();
    assert_eq!(
        initializer(&source).unwrap(),
        (at(name, "other"), at(operand, "other"), at(17, "name"))
    );
}

#[test]
fn an_aliased_argument_keeps_its_own_occurrence_as_the_origin() {
    let source = LAST_USE.replace(
        "nameOf(source, other)",
        "nameOf(second = source, source = source)",
    );
    let operand = source.find("source = source)").unwrap() + "source = ".len();
    assert_eq!(
        initializer(&source).unwrap(),
        (at(320, "source"), at(operand, "source"), at(17, "name"))
    );
}

#[test]
fn the_initializer_requires_the_proved_wrapper_and_its_named_local_operands() {
    let other = LAST_USE.replace("fun main()", "fun alternate(borrow source: Holder, borrow second: Holder): borrow String from source = leaf(second, source)\nfun main()")
        .replace("view = nameOf(", "view = alternate(");
    let temporary = LAST_USE.replace(
        "nameOf(source, other)",
        "nameOf(source, Holder(\"temporary\"))",
    );
    let invalid_leaf = LAST_USE.replace(
        "from selected = selected.name",
        "from selected = spare.name",
    );
    for source in [&other, &temporary, &invalid_leaf] {
        assert!(initializer(source).is_err());
    }
}

#[test]
fn same_spelled_names_in_another_class_or_function_cannot_supply_the_origin() {
    let prefix =
        "class Other(val name: String)\nfun shadow(): Unit { val source = Other(\"other\") }\n";
    let source = format!("{prefix}{LAST_USE}");
    let shift = prefix.len();
    assert_eq!(
        initializer(&source).unwrap(),
        (
            at(shift + 320, "source"),
            at(shift + 409, "source"),
            at(shift + 17, "name")
        )
    );
}

#[test]
fn a_proved_three_argument_wrapper_is_outside_the_two_operand_initializer_query() {
    let source = LAST_USE.replace(
        "borrow second: Holder): borrow String from source = leaf(second, source)",
        "borrow second: Holder, flag: Boolean): borrow String from source {\nif (flag) { return leaf(second, source) }\nreturn leaf(second, source)\n}",
    ).replace("nameOf(source, other)", "nameOf(source, other, true)");
    let input = from_source(&source, "leaf", "nameOf").unwrap();
    assert_eq!(check(&input).unwrap().source_parameter(), 0);
    assert!(initializer(&source).is_err());
}

mod branch_cases;

mod arm_local_cases;
