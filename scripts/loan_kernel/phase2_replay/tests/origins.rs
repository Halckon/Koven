//! 类型事实来自真实源码；这里只重放 leaf 和 wrapper 的返回来源。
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
