//! 同一调用内依源码顺序交付各个实参，形参身份来自本次已选择的声明。
mod structural;
use super::{Outcome, Span, check, from_source, host, replay, site};
use koven_offline_kernel::field_values::{Rejection, diagnostics};

fn assert_baseline(text: &str, rejected: &[Rejection]) {
    super::baseline::assert_diagnostics(
        text,
        rejected
            .iter()
            .map(|r| (r.code, r.primary, r.origin, r.parameter)),
    );
}

fn source(callee: &str, arguments: &str) -> String {
    format!(
        "class Holder(val n: Int)\n{callee}\nfun probe(own h: Holder): Unit {{ both({arguments}) }}\n"
    )
}

fn spot(text: &str, prefix: &str, token: &str) -> Span {
    let needle = format!("{prefix}{token}");
    let mut sites = text.match_indices(&needle);
    let at = sites.next().unwrap().0 + prefix.len();
    assert!(sites.next().is_none(), "{needle}");
    site(at, at + token.len())
}

#[test]
fn a_field_copy_precedes_handoff_even_when_argument_labels_are_present() {
    let callee = "fun both(own value: Int, own all: Holder): Unit {}";
    for arguments in ["h.n, h", "h.n, all = h", "value = h.n, all = h"] {
        let text = source(callee, arguments);
        let input = from_source(&text, "probe").unwrap();
        let [copy, handoff] = input.uses.as_slice() else {
            panic!("both operands must be projected")
        };
        assert!(copy.field.is_some());
        assert_eq!(handoff.field, None);
        assert_eq!(
            input.parameters[copy.parameter].span,
            spot(&text, "both(", "own value: Int")
        );
        assert_eq!(
            input.parameters[handoff.parameter].span,
            spot(&text, ", ", "own all: Holder")
        );
        assert_eq!(check(&input).unwrap(), Outcome::Transferred);
        let rejected = diagnostics(&input).unwrap().collect::<Vec<_>>();
        assert!(rejected.is_empty());
        assert_baseline(&text, &rejected);
    }
    let text = source(callee, "all = h, value = h.n");
    assert_eq!(
        replay(&text, "probe"),
        Outcome::Rejected {
            code: "L0131",
            primary: spot(&text, "value = h.", "n"),
            origin: spot(&text, "all = ", "h"),
            parameter: spot(&text, "both(", "own value: Int"),
        }
    );
}

#[test]
fn two_equal_generic_operands_keep_their_own_occurrence_and_selected_parameter() {
    let text = source(
        "fun <T> both(own left: T, own right: T): Unit {}",
        "right = h, left = h",
    );
    assert_eq!(
        replay(&text, "probe"),
        Outcome::Rejected {
            code: "L0131",
            primary: spot(&text, "left = ", "h"),
            origin: spot(&text, "right = ", "h"),
            parameter: spot(&text, "both(", "own left: T"),
        }
    );
}

#[test]
fn a_move_only_field_points_to_its_declaration_and_the_selected_value_parameter() {
    let text = super::PARTIAL
        .replace("own item: Resource", "own value: Int, own item: Resource")
        .replace(
            "take(pair.first)",
            "take(item = pair.first, value = pair.second)",
        );
    assert_eq!(
        replay(&text, "fail"),
        Outcome::Rejected {
            code: "L0132",
            primary: spot(&text, "item = pair.", "first"),
            origin: spot(&text, "val ", "first"),
            parameter: spot(&text, ", ", "own item: Resource"),
        }
    );
}

#[test]
fn two_copies_can_precede_a_handoff_in_the_same_call() {
    let text = source(
        "fun both(own all: Holder, own first: Int, own last: Int): Unit {}",
        "last = h.n, first = h.n, all = h",
    );
    let input = from_source(&text, "probe").unwrap();
    let expected = ["own last: Int", "own first: Int", "own all: Holder"];
    let selected: Vec<_> = input
        .uses
        .iter()
        .map(|u| {
            let span = input.parameters[u.parameter].span;
            &text[span.start..span.end]
        })
        .collect();
    assert_eq!(selected, expected);
    assert_eq!(check(&input).unwrap(), Outcome::Transferred);
}

#[test]
fn only_complete_nonempty_calls_can_supply_field_uses() {
    for (parameters, arguments) in [
        ("own item: Resource, own value: Int", "pair.first, 42"),
        (
            "own item: Resource, borrow value: Int",
            "pair.first, pair.second",
        ),
        ("own item: Resource, own value: Int", "pair.first, extra()"),
        ("", ""),
    ] {
        let text = super::PARTIAL
            .replace("own item: Resource", parameters)
            .replace("take(pair.first)", &format!("take({arguments})"))
            + "\nfun extra(): Int = 42\n";
        host::with_source(&text, |_, _, _| Ok(())).expect("negative control must pass Phase 2");
        assert!(from_source(&text, "fail").is_err(), "{arguments}");
    }
}

#[test]
fn a_rejected_field_does_not_undo_the_later_handoff_in_the_same_call() {
    let text = super::AFTER_MOVE
        .replace(
            "fun fail",
            "fun both(own whole: Pair<Resource, Int>, own field: Resource): Unit {}\nfun fail",
        )
        .replace(
            "    take(pair)",
            "    /* 移交 */ val result = both(field = pair.first, whole = pair)",
        );
    let input = from_source(&text, "fail").unwrap();
    let rejected = diagnostics(&input).unwrap().collect::<Vec<_>>();
    assert_eq!(
        rejected,
        [
            Rejection {
                code: "L0132",
                primary: spot(&text, "field = pair.", "first"),
                origin: spot(&text, "val ", "first"),
                parameter: spot(&text, ", ", "own field: Resource"),
            },
            Rejection {
                code: "L0131",
                primary: spot(&text, "number(pair.", "second"),
                origin: spot(&text, "whole = ", "pair"),
                parameter: spot(&text, "number(", "own value: Int"),
            },
        ]
    );
    assert_baseline(&text, &rejected);
}

#[test]
fn later_field_reads_follow_argument_order_and_keep_the_first_move() {
    let text = super::AFTER_MOVE
        .replace(
            "fun fail",
            "fun mix(own field: Resource, own copy: Int): Unit {}\nfun fail",
        )
        .replace(
            "number(pair.second)",
            "mix(copy = pair.second, field = pair.first)",
        );
    let input = from_source(&text, "fail").unwrap();
    let origin = spot(&text, "take(", "pair");
    let rejected = diagnostics(&input).unwrap().collect::<Vec<_>>();
    assert_eq!(
        rejected,
        [
            Rejection {
                code: "L0131",
                primary: spot(&text, "copy = pair.", "second"),
                origin,
                parameter: spot(&text, ", ", "own copy: Int"),
            },
            Rejection {
                code: "L0131",
                primary: spot(&text, "field = pair.", "first"),
                origin,
                parameter: spot(&text, "mix(", "own field: Resource"),
            },
        ]
    );
    assert_baseline(&text, &rejected);
}
