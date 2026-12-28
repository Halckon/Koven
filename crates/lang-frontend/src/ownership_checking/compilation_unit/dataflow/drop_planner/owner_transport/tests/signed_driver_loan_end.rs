//! Actual normal pending loan retirement for the original compound driver.
use super::*;
use crate::ownership_checking::{LoanKind, UnitDropPoint, UnitDropTarget, UnitLoanTarget};

const CALLEE: &str = "fun f(initial: Int, text: String): Int { var i = initial; i += 1; return i }";
const MAIN: &str =
    r#"fun main(): Unit { if (f(4, "a") == 5 && f(-1, "b") == 0) { println("ok") } }"#;

fn check(
    fixture: &Fixture,
    source_index: usize,
    call_text: &str,
    scalar: &str,
    has_signed_end: bool,
) {
    let owned = fixture.shared();
    assert!(owned.diagnostics().is_empty(), "{:?}", owned.diagnostics());
    assert!(owned.deferred().is_empty(), "{:?}", owned.deferred());
    owned.clone().validate().unwrap();
    let source = fixture.source(source_index);
    let id = |text| UnitExpressionId::new(source, fixture.expression(source_index, text));
    let call = id(call_text);
    let first = id(scalar);
    let second = id(r#""b""#);
    let [first_loan, second_loan] = [first, second].map(|argument| {
        let [loan] = owned
            .loans()
            .iter()
            .filter(|row| row.call() == call && row.argument() == argument)
            .collect::<Vec<_>>()[..]
        else {
            panic!("one actual loan for {argument:?}")
        };
        assert_eq!(loan.target(), &UnitLoanTarget::Temporary(argument));
        assert_eq!(loan.kind(), LoanKind::Shared);
        let ast = fixture.parsed[source_index].ast();
        assert_eq!(
            loan.begin_span(),
            ast.expressions().get(argument.expression()).unwrap().span()
        );
        assert_eq!(
            loan.end_span(),
            ast.expressions().get(call.expression()).unwrap().span()
        );
        loan
    });
    let ends = owned
        .direct_call_loan_ends()
        .iter()
        .filter(|row| row.loan().call() == call)
        .collect::<Vec<_>>();
    let point = UnitDropPoint::CallReturn(call);
    if has_signed_end {
        let [b, a] = ends.as_slice() else {
            panic!("actual text then signed scalar retirement: {ends:?}")
        };
        assert_eq!(b.loan(), second_loan);
        assert_eq!(a.loan(), first_loan);
        assert_eq!([b.point(), a.point()], [point; 2]);
        assert_eq!([b.preceding_drops(), a.preceding_drops()], [0; 2]);
        assert_eq!(
            [b.preceding_call_loan_ends(), a.preceding_call_loan_ends()],
            [0, 1]
        );
    } else {
        assert!(
            ends.iter().all(|end| end.loan() != first_loan),
            "other prefix/source or lifetime must not acquire the new signed receipt"
        );
    }
    let [drop] = owned
        .drops()
        .iter()
        .filter(|row| row.point() == point)
        .collect::<Vec<_>>()[..]
    else {
        panic!("exact text retirement")
    };
    assert_eq!(drop.target(), UnitDropTarget::Temporary(second));
    assert_eq!(drop.value_origin(), second_loan.begin_span());
    assert!(!drop.is_conditional_temporary());
}

#[test]
fn signed_driver_normal_loan_end_is_exact_and_bounded() {
    assert_eq!(CALLEE.len(), 76);
    let source = format!("{CALLEE}\n{MAIN}");
    assert_eq!(source.len(), 154);
    for rooted in [false, true] {
        let make = |text: &str| Fixture::standard_source("signed-driver.ko", text, rooted);
        check(&make(&source), 0, r#"f(-1, "b")"#, "-1", true);
        for (prefix, other) in [("+1", "+1"), ("(-1)", "(-1)"), ("-n", "-n")] {
            let mut variant = source.replace("-1", prefix);
            if prefix == "-n" {
                variant = variant.replace("fun main(): Unit {", "fun main(): Unit { val n = 1;");
            }
            let call = format!(r#"f({prefix}, "b")"#);
            check(&make(&variant), 0, &call, other, false);
        }
        let generic = source
            .replace("fun f(", "fun <T> f(")
            .replace("f(4,", "f<Int>(4,")
            .replace("f(-1,", "f<Int>(-1,");
        check(&make(&generic), 0, r#"f<Int>(-1, "b")"#, "-1", false);
        let nested = format!(
            "{CALLEE}\nfun usePrefix(text: String, value: Int): Unit {{}}\nfun main(): Unit {{ usePrefix(\"prefix\", f(-1, \"b\")) }}"
        );
        let nested_fixture = make(&nested);
        let _ = nested_fixture.expression(0, r#"usePrefix("prefix", f(-1, "b"))"#);
        check(&nested_fixture, 0, r#"f(-1, "b")"#, "-1", false);
    }
    // The call still has the same typed ordinary signature but its target is in
    // another source. Authentic per-source identity is required.
    let owner = format!("package p\n{CALLEE}");
    let caller = format!("package p\n{MAIN}");
    let fixture = Fixture::new(&[("p/owner.ko", &owner), ("p/caller.ko", &caller)]);
    check(&fixture, 1, r#"f(-1, "b")"#, "-1", false);
}
