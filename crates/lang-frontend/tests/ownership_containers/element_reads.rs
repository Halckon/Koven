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

const NESTED: &str = "\
fun wipe(inout m: MutableList<MutableList<String>>): Int { m.clear(); return 0 }\n\
fun wipeInts(inout m: MutableList<MutableList<Int>>): Int { m.clear(); return 0 }\n\
fun look(s: String): Unit {}\n\
fun last(m: MutableList<MutableList<String>>): Int = m.size - 1\n";

/// 嵌套下标的 receiver `m[0]` 先形成元素 place，内层下标求值期间不得改动外层容器（Guide 12）。
#[test]
fn inner_index_cannot_mutate_the_outer_container() {
    for (element, bodies) in [
        (
            "String",
            [
                "val r = m[0][wipe(&m)] + \"x\"",
                "look(m[0][wipe(&m)])",
                "val r = m[0][m.removeAt(0).size - 1] + \"x\"",
                "val r = m[(0)][if (true) { m[0] = mutableListOf(\"b\"); 0 } else 0] + \"x\"",
                "val r = m[0][if (m.size == 1) { m.clear(); 0 } else 0] == \"x\"",
            ]
            .as_slice(),
        ),
        (
            "Int",
            [
                "val r = m[0][wipeInts(&m)]",
                "val r = \"${m[0][wipeInts(&m)]}\"",
            ]
            .as_slice(),
        ),
        (
            "MutableList<Int>",
            [
                "val r = m[0][m.removeAt(0).size - 1].size",
                "val r = m[0][0][m.removeAt(0).size - 1]",
            ]
            .as_slice(),
        ),
    ] {
        for body in bodies {
            for run in [
                format!(
                    "own seed: MutableList<MutableList<{element}>>) {{ var m = seed; {body} }}"
                ),
                format!("inout m: MutableList<MutableList<{element}>>) {{ {body} }}"),
            ] {
                let text = format!("{NESTED}fun run({run}");
                check_each(&text, &["L0135"], |_, _, _, _| {});
            }
        }
    }
}

/// 内层下标可以只读外层容器；借用随下标求值结束，单层下标不持有元素。
#[test]
fn inner_index_may_read_the_outer_container() {
    for body in [
        "val r = m[0][m.size - 1] + \"x\"",
        "val r = m[0][m[1].size - 1] + \"x\"",
        "val r = m[0][last(m)] + \"x\"",
        "look(m[0][m.size - 1])",
        "look(m[0][0]); m.clear()",
        "val r = m[wipe(&m)].size",
        "val r = m[wipe(&m)][0] + \"x\"",
        "val r = m[0][if (m.size == 0) { return } else 0] == \"x\"; m.clear()",
        "for (i in 0..<2) { val r = m[0][if (i == 0) { continue } else 0] == \"x\"; m.clear() }",
    ] {
        let text =
            format!("{NESTED}fun run(inout m: MutableList<MutableList<String>>) {{ {body} }}");
        check_each(&text, &[], |_, _, _, _| {});
    }
    for body in ["val r = m[0][m[1][0]]", "val r = m[0][m[1][m[0][0]]]"] {
        let text = format!("fun run(inout m: MutableList<MutableList<Int>>) {{ {body} }}");
        check_each(&text, &[], |_, _, _, _| {});
    }
}

/// 内层下标移走外层容器时，随后的读取按已移动报告。
#[test]
fn inner_index_moving_the_outer_container_reports_the_later_read() {
    let text = "fun eat(own m: List<List<String>>): Int = 0\n\
         fun run(own m: List<List<String>>) { val r = m[0][eat(m)] + \"x\" }";
    check_each(text, &["L0131"], |_, _, _, _| {});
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
