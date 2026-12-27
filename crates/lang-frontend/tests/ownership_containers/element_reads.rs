//! SPEC-1333：只读运算借用 MoveOnly 元素，借用保持到整个运算完成。
use lang_frontend::ownership_checking::LoanKind;

use super::mutable_unit::check_each;

const POKE: &str =
    "fun poke(inout xs: MutableList<String>): String { xs.add(\"z\"); return \"z\" }\n";

#[test]
fn read_only_operands_lend_the_element_once_and_keep_the_container() {
    for read in [
        "xs[0] == s",
        "s != xs[0]",
        "(xs[0]) < s",
        "s >= ((xs[0]))",
        "xs[0] + s",
        "s + xs[0]",
        "\"<${xs[0]}>\"",
    ] {
        let text = format!(
            "fun eat(own xs: List<String>) {{}}\nfun run(own xs: List<String>, s: String) {{ val r = {read}; eat(xs) }}"
        );
        check_each(&text, &[], |_, _, _, owned| {
            let loans = owned
                .loans()
                .iter()
                .filter(|loan| {
                    let span = loan.begin_span();
                    text[span.start()..span.end()].contains("xs[0]")
                })
                .collect::<Vec<_>>();
            assert_eq!(loans.len(), 1, "{read}: {loans:?}");
            assert_eq!(loans[0].kind(), LoanKind::Shared, "{read}");
        });
    }
}

#[test]
fn mutating_the_container_before_the_operation_completes_conflicts() {
    for read in [
        "xs[0] == poke(&xs)",
        "xs[0] + poke(&xs)",
        "\"${xs[0]}${poke(&xs)}\"",
        "\"${xs[0]}-${1}-${poke(&xs)}\"",
    ] {
        let text = format!("{POKE}fun run(inout xs: MutableList<String>) {{ val r = {read} }}");
        check_each(&text, &["L0135"], |_, _, _, _| {});
    }
}

#[test]
fn moving_the_container_before_the_operation_completes_conflicts() {
    for read in [
        "xs[0] == eat(xs)",
        "xs[0] + eat(xs)",
        "\"${xs[0]}${eat(xs)}\"",
    ] {
        let text = format!(
            "fun eat(own xs: List<String>): String = \"z\"\nfun run(own xs: List<String>) {{ val r = {read} }}"
        );
        check_each(&text, &["L0135"], |_, _, _, _| {});
    }
}

/// 借用在运算完成后立即结束，同一语句外的变异不受影响；先变异后读取也合法。
#[test]
fn the_loan_ends_with_the_operation() {
    for body in [
        "val r = xs[0] == s; xs.add(\"z\")",
        "val r = \"${xs[0]}\"; xs.add(\"z\")",
        "val r = poke(&xs) + xs[0]",
    ] {
        let text = format!("{POKE}fun run(inout xs: MutableList<String>, s: String) {{ {body} }}");
        check_each(&text, &[], |_, _, _, _| {});
    }
}

#[test]
fn reads_outside_read_only_operators_still_move_and_are_rejected() {
    for body in [
        "val s = xs[0]",
        "val s = (xs[0])",
        "when (xs[0]) { \"a\" -> {}\n else -> {} }",
    ] {
        let text = format!("fun run(own xs: List<String>) {{ {body} }}");
        check_each(&text, &["L0136"], |_, _, _, _| {});
    }
}

#[test]
fn indexed_string_field_clone_borrows_the_element_through_call_return() {
    use lang_frontend::ownership_checking::{UnitDropPoint, UnitDropTarget, UnitLoanTarget};
    let text =
        "class Row(val text: String)\nfun run(own rows: List<Row>): String = rows[0].text.clone()";
    check_each(text, &[], |sources, _, _, owned| {
        let [loan] = owned.loans() else {
            panic!("{:?}", owned.loans())
        };
        assert_eq!(loan.kind(), LoanKind::Shared);
        assert_eq!(sources.slice(loan.begin_span()).unwrap(), "rows[0].text");
        let UnitLoanTarget::Place(place) = loan.target() else {
            panic!("{loan:?}")
        };
        assert!(place.element().is_some());
        assert!(
            owned
                .drops()
                .iter()
                .any(|drop| drop.target() == UnitDropTarget::Named(place.root())
                    && drop.point() == UnitDropPoint::CallReturn(loan.call()))
        );
    });
}

#[test]
fn indexed_string_field_operands_borrow_both_elements_until_the_operator_finishes() {
    use lang_frontend::ownership_checking::{UnitDropPoint, UnitDropTarget, UnitLoanTarget};
    for operator in ["+", "<"] {
        let text = format!(
            "class Row(val text: String)\nfun run(own a: MutableList<Row>, own b: List<Row>, i: Int) {{ val r = a[i].text {operator} (b[i].text) }}"
        );
        check_each(&text, &[], |sources, _, _, owned| {
            let [left, right] = owned.loans() else {
                panic!("{:?}", owned.loans())
            };
            assert_eq!(left.call(), right.call());
            for (loan, field) in [(left, "a[i].text"), (right, "(b[i].text)")] {
                assert_eq!(loan.kind(), LoanKind::Shared);
                assert_eq!(sources.slice(loan.begin_span()).unwrap(), field);
                let UnitLoanTarget::Place(place) = loan.target() else {
                    panic!("{loan:?}")
                };
                assert!(place.element().is_some());
                assert!(
                    owned
                        .drops()
                        .iter()
                        .any(|drop| drop.target() == UnitDropTarget::Named(place.root())
                            && drop.point() == UnitDropPoint::AfterBinaryOperands(loan.call()))
                );
            }
        });
    }
}

#[test]
fn indexed_string_field_read_protects_the_container_from_reallocation() {
    let text = "class Row(val text: String)\nfun poke(inout xs: MutableList<Row>): String { xs.add(Row(\"z\")); return \"z\" }\nfun run(inout xs: MutableList<Row>) { val r = xs[0].text + poke(&xs) }";
    check_each(text, &["L0135"], |_, _, _, _| {});
}

#[test]
fn indexed_string_field_with_an_unrepresented_owner_never_issues_a_loan() {
    let text =
        "class Row(val text: String)\nfun run(): String = listOf(Row(\"x\"))[0].text.clone()";
    check_each(text, &["L0164"], |_, _, _, owned| {
        assert!(owned.loans().is_empty())
    });
}

#[test]
fn string_binary_operands_cannot_borrow_a_field_of_a_temporary_element() {
    for read in [
        r#"listOf(Row("x"))[0].text + "!""#,
        r#""!" + (listOf(Row("x"))[0].text)"#,
        r#""x" == listOf(Row("x"))[0].text"#,
    ] {
        let text = format!("class Row(val text: String)\nfun run() {{ val r = {read} }}");
        check_each(&text, &["L0164"], |_, _, _, owned| {
            assert!(owned.loans().is_empty(), "{read}")
        });
    }
}

#[test]
fn indexed_string_field_never_lends_a_skipped_receiver() {
    let text = "class Row(val text: String)\nfun run(own rows: List<Row>): String { return rows[return \"stop\"].text.clone() }";
    check_each(text, &[], |_, _, _, owned| {
        assert!(owned.loans().is_empty())
    });
}
