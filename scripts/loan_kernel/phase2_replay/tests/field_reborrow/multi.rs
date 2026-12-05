//! 第三个实参能区分最早成功的借用、最近一次访问与失败后恢复。
use crate::{
    Outcome, Span, at, check_with_bindings,
    compare::{Comparison, compare_diagnostics},
    diagnostics, reborrow_input, s,
};

fn source(parent: &str, right: &str, params: &str, args: &str) -> String {
    let value = if right == "Int" { "2" } else { "\"b\"" };
    let root = if parent == "inout" { "&h" } else { "h" };
    format!(
        "class Holder(var left: String, var right: {right})\n\
         fun visit({params}): Unit {{ }}\n\
         fun relay({parent} held: Holder): Unit {{ visit({args}) }}\n\
         fun main(): Unit {{ var h = Holder(\"a\", {value}); relay({root}) }}\n"
    )
}

fn occurrence(text: &str, token: &str, index: usize) -> Span {
    let (start, _) = text.match_indices(token).nth(index).unwrap();
    s(start, start + token.len())
}

fn check(
    caller: &str,
    text: &str,
    order: [usize; 3],
    expected: &[(&'static str, Span, Span, Span)],
) {
    let (input, bindings) = reborrow_input::from_source_with_arity::<3>(text, caller).unwrap();
    assert_eq!(bindings, order, "{text}");
    let errors: Vec<_> = diagnostics(&input, bindings)
        .unwrap()
        .map(|r| (r.code, r.primary, r.origin, r.parameter))
        .collect();
    assert_eq!(errors, expected, "{text}");
    let first = match expected.first().copied() {
        Some((code, primary, origin, parameter)) => Outcome::Rejected {
            code,
            primary,
            origin,
            parameter,
        },
        None => Outcome::Accepted,
    };
    assert_eq!(check_with_bindings(&input, bindings), Ok(first), "{text}");
    assert_eq!(
        compare_diagnostics(text, errors.into_iter()),
        Ok(Comparison::Match),
        "{text}"
    );
}

#[test]
fn a_write_after_two_reads_points_to_the_first_read_in_source_order() {
    for (params, args, order, target) in [
        (
            "borrow a: String, borrow b: String, inout c: String",
            "held.left, held.left, &held.left",
            [0, 1, 2],
            "inout c: String",
        ),
        (
            "inout a: String, borrow b: String, borrow c: String",
            "c = held.left, b = held.left, a = &held.left",
            [2, 1, 0],
            "inout a: String",
        ),
    ] {
        let t = source("inout", "String", params, args);
        check(
            "relay",
            &t,
            order,
            &[("L0135", at(&t, "&"), at(&t, "held.left"), at(&t, target))],
        );
    }
}

#[test]
fn an_intervening_sibling_read_preserves_the_write_and_named_parameter_types() {
    let t = source(
        "inout",
        "Int",
        "borrow a: String, borrow b: Int, inout c: String",
        "c = &held.left, b = held.right, a = held.left",
    );
    check(
        "relay",
        &t,
        [2, 1, 0],
        &[(
            "L0135",
            occurrence(&t, "held.left", 1),
            at(&t, "&"),
            at(&t, "borrow a: String"),
        )],
    );
    let ok = source(
        "inout",
        "Int",
        "borrow a: Int, borrow b: Int, inout c: String",
        "c = &held.left, b = held.right, a = held.right",
    );
    check("relay", &ok, [2, 1, 0], &[]);
    assert_eq!(
        reborrow_input::from_source(&ok, "relay").err().as_deref(),
        Some("requires two source arguments and two selected parameters")
    );
}

#[test]
fn a_failed_write_neither_shadows_an_earlier_write_nor_blocks_a_compatible_read() {
    let t = source(
        "inout",
        "String",
        "inout a: String, inout b: String, borrow c: String",
        "&held.left, &held.left, held.left",
    );
    let first = at(&t, "&");
    check(
        "relay",
        &t,
        [0, 1, 2],
        &[
            (
                "L0135",
                occurrence(&t, "&", 1),
                first,
                at(&t, "inout b: String"),
            ),
            (
                "L0135",
                occurrence(&t, "held.left", 2),
                first,
                at(&t, "borrow c: String"),
            ),
        ],
    );
    let t = source(
        "inout",
        "String",
        "borrow a: String, inout b: String, borrow c: String",
        "held.left, &held.left, held.left",
    );
    check(
        "relay",
        &t,
        [0, 1, 2],
        &[(
            "L0135",
            at(&t, "&"),
            at(&t, "held.left"),
            at(&t, "inout b: String"),
        )],
    );
}

#[test]
fn a_shared_parent_denies_each_write_at_its_own_marker_but_allows_reads() {
    let t = source(
        "borrow",
        "Int",
        "inout a: String, borrow b: String, inout c: Int",
        "&held.left, held.left, &held.right",
    );
    let root = at(&t, "held");
    check(
        "relay",
        &t,
        [0, 1, 2],
        &[
            ("L0134", at(&t, "&"), root, at(&t, "inout a: String")),
            (
                "L0134",
                occurrence(&t, "&", 1),
                root,
                at(&t, "inout c: Int"),
            ),
        ],
    );
    let ok = source(
        "borrow",
        "Int",
        "borrow a: String, borrow b: String, borrow c: Int",
        "held.left, held.left, held.right",
    );
    check("relay", &ok, [0, 1, 2], &[]);
}

#[test]
fn a_three_cycle_maps_source_to_declaration_even_when_the_callee_is_declared_later() {
    let text = "class Holder(var left: String, var right: Int)\n\
        fun main(): Unit { val h = Holder(\"a\", 2); visit(c = &h.left, a = h.right, b = h.left) }\n\
        fun visit(borrow a: Int, borrow b: String, inout c: String): Unit { }\n";
    check(
        "main",
        text,
        [2, 0, 1],
        &[(
            "L0135",
            occurrence(text, "h.left", 1),
            at(text, "&"),
            at(text, "borrow b: String"),
        )],
    );
}

#[test]
fn two_named_writes_can_share_an_owner_but_cannot_target_the_same_field() {
    let text = include_str!("../../../differential_cases/owned-field-two-writes.ko");
    check("main", text, [2, 0, 1], &[]);
    let alias = text.replace("&h.left", "&h.right");
    check(
        "main",
        &alias,
        [2, 0, 1],
        &[(
            "L0135",
            occurrence(&alias, "&", 1),
            at(&alias, "&"),
            at(&alias, "inout a: String"),
        )],
    );
}
