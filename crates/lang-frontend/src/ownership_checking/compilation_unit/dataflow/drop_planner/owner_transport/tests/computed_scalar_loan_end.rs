//! Actual normal short argument tokens retain their outer grouped identity.
use super::*;
use crate::ownership_checking::{LoanKind, UnitDropPoint, UnitLoanTarget};

#[test]
fn computed_scalar_loan_end_keeps_exact_outer_operand_and_normal_call() {
    let source = r#"fun read(seed: Int): Unit {}
fun run(x: Int): Unit {
    read((0 + 0))
    read(((2 + 3)))
    read((x + 1))
}"#;
    for rooted in [false, true] {
        let fixture = Fixture::ownership_source(source, rooted);
        let owned = fixture.shared();
        assert!(owned.diagnostics().is_empty(), "{:?}", owned.diagnostics());
        assert!(owned.deferred().is_empty(), "{:?}", owned.deferred());
        owned.clone().validate().unwrap();
        let id = |text| UnitExpressionId::new(fixture.source(0), fixture.expression(0, text));
        let loans = owned.loans();
        let ends = owned.direct_call_loan_ends();
        assert_eq!(loans.len(), 3);
        assert_eq!(
            ends.len(),
            2,
            "the dynamic operand still has no bounded receipt"
        );
        for (call, argument, inner, expected) in [
            ("read((0 + 0))", "(0 + 0)", "0 + 0", true),
            ("read(((2 + 3)))", "((2 + 3))", "2 + 3", true),
            ("read((x + 1))", "(x + 1)", "x + 1", false),
        ] {
            let call = id(call);
            let argument = id(argument);
            let inner = id(inner);
            let [loan] = loans
                .iter()
                .filter(|row| row.call() == call)
                .collect::<Vec<_>>()[..]
            else {
                panic!("one actual short call loan")
            };
            assert_eq!(loan.kind(), LoanKind::Shared);
            assert_eq!(loan.argument(), argument);
            assert_ne!(loan.argument(), inner);
            assert_eq!(loan.target(), &UnitLoanTarget::Temporary(argument));
            assert_eq!(
                loan.begin_span(),
                fixture.parsed[0]
                    .ast()
                    .expressions()
                    .get(argument.expression())
                    .unwrap()
                    .span()
            );
            assert_eq!(
                loan.end_span(),
                fixture.parsed[0]
                    .ast()
                    .expressions()
                    .get(call.expression())
                    .unwrap()
                    .span()
            );
            let matching = ends
                .iter()
                .filter(|row| row.loan().call() == call)
                .collect::<Vec<_>>();
            if expected {
                let [end] = matching.as_slice() else {
                    panic!("one exact normal retirement")
                };
                assert_eq!(end.loan(), loan);
                assert_eq!(end.point(), UnitDropPoint::CallReturn(call));
                assert_eq!(end.preceding_drops(), 0);
                assert_eq!(end.preceding_call_loan_ends(), 0);
            } else {
                assert!(
                    matching.is_empty(),
                    "dynamic expression cannot borrow another receipt"
                );
            }
        }
    }
}

// The same local expression ordinal can belong to a different document.
// Only the actual source-qualified closed Group receives the receipt.
#[test]
fn computed_scalar_receipt_does_not_cross_source_units() {
    let first = "package p\nfun read(seed: Int): Unit {}\nfun run(x: Int): Unit { read((0 + 1)) }";
    let second = "package q\nfun read(seed: Int): Unit {}\nfun run(x: Int): Unit { read((x + 1)) }";
    let fixture = Fixture::new(&[("p/a.ko", first), ("q/a.ko", second)]);
    let owned = fixture.shared();
    assert!(owned.diagnostics().is_empty(), "{:?}", owned.diagnostics());
    assert!(owned.deferred().is_empty(), "{:?}", owned.deferred());
    owned.clone().validate().unwrap();
    assert_eq!(owned.loans().len(), 2);
    let [end] = owned.direct_call_loan_ends() else {
        panic!("one actual source-qualified receipt")
    };
    let call = UnitExpressionId::new(fixture.source(0), fixture.expression(0, "read((0 + 1))"));
    let other = UnitExpressionId::new(fixture.source(1), fixture.expression(1, "read((x + 1))"));
    assert_ne!(call.source_unit(), other.source_unit());
    assert_eq!(end.point(), UnitDropPoint::CallReturn(call));
    assert_eq!(end.loan().call(), call);
    let argument = UnitExpressionId::new(fixture.source(0), fixture.expression(0, "(0 + 1)"));
    assert_eq!(end.loan().argument(), argument);
    assert_eq!(end.loan().target(), &UnitLoanTarget::Temporary(argument));
    let [loan] = owned
        .loans()
        .iter()
        .filter(|loan| loan.call() == call)
        .collect::<Vec<_>>()[..]
    else {
        panic!("one actual registered loan in the first source")
    };
    assert_eq!(end.loan(), loan);
    let [other_loan] = owned
        .loans()
        .iter()
        .filter(|loan| loan.call() == other)
        .collect::<Vec<_>>()[..]
    else {
        panic!("one actual registered loan in the second source")
    };
    assert_ne!(end.loan(), other_loan);
}
