use super::*;
use crate::{
    diagnostic::DiagnosticDetail,
    ownership_checking::{
        UnitClosureCaptureSource, UnitDropPoint, UnitDropTarget, UnitIterationCleanupAction,
    },
    type_checking::UnitExpressionId,
};

// SPEC-0363 / ADR-0034: the original Single fixture moves g out of the then arm
// while its borrowed referent inner is declared inside it. The old successful
// cleanup snapshot never gave inner's lexical storage permission to escape.
const ORIGINAL: &str = "fun read(xs: List<Int>) {}\nfun run(own xs: List<Int>, own ys: List<Int>, flag: Boolean) { val f: () -> Unit = if (flag) { val inner: () -> Unit = { read(xs) }\nval g: () -> Unit = { inner() }\ng } else ({ read(ys) })\nval used = f() }";

#[test]
fn exact_branch_local_chain_does_not_publish_escaping_ownership() {
    for rooted in [false, true] {
        let fixture = Fixture::standard_source("branch-local-chain.ko", ORIGINAL, rooted);
        let facts = fixture.shared();
        let [diagnostic] = facts.diagnostics() else {
            panic!("one lexical escape: {:?}", facts.diagnostics());
        };
        assert_eq!(diagnostic.code().to_string(), "L0135");
        let reference = diagnostic.primary_span();
        assert_eq!(fixture.sources.slice(reference), Ok("inner"));
        assert_eq!(reference.start(), ORIGINAL.find("inner()").unwrap());
        let [DiagnosticDetail::Label(declaration)] = diagnostic.details() else {
            panic!("one referent declaration");
        };
        assert_eq!(fixture.sources.slice(declaration.span()), Ok("inner"));
        assert_eq!(
            declaration.span().start(),
            ORIGINAL.find("val inner").unwrap() + "val ".len()
        );
        assert!(facts.iterations().is_empty());
        assert!(facts.drops().is_empty());
        assert!(facts.loans().is_empty());
        assert!(facts.direct_call_loan_ends().is_empty());
        assert!(facts.validate().is_err());
    }
}

#[test]
fn exact_branch_local_chain_can_be_called_and_cleaned_before_leaving_its_arm() {
    let source = ORIGINAL.replace("val f: () -> Unit = if", "if").replace(
        "\ng } else ({ read(ys) })\nval used = f()",
        "\nval used = g() } else { val leaf: () -> Unit = { read(ys) }\nval used = leaf() }",
    );
    for rooted in [false, true] {
        let fixture = Fixture::standard_source("branch-local-chain.ko", &source, rooted);
        let facts = fixture.shared();
        assert!(facts.diagnostics().is_empty(), "{:?}", facts.diagnostics());
        assert!(facts.deferred().is_empty(), "{:?}", facts.deferred());
        assert!(facts.clone().validate().is_ok());
        let raw = fixture.dataflow(&fixture.parts(&facts));
        let id = |text| UnitExpressionId::new(fixture.source(0), fixture.expression(0, text));
        let g_call = id("g()");
        let g = fixture.local(0, "g");
        let inner = fixture.local(0, "inner");
        let closure = id("{ inner() }");
        let inner_closure = id("{ read(xs) }");
        assert_eq!(facts.call_may_dispatch(g_call), Some(true));
        let captures = facts.captures();
        let UnitClosureCaptureSource::Symbol(xs) = captures
            .iter()
            .find(|capture| capture.lambda() == inner_closure)
            .unwrap()
            .source()
        else {
            panic!("borrow original root");
        };
        let symbols = fixture.names.names().source_units()[xs.source_unit().index()]
            .resolution()
            .symbols();
        let span = symbols[xs.symbol().index()].span();
        assert_eq!(fixture.sources.slice(span), Ok("xs"));
        assert_eq!(span.start(), source.find("own xs").unwrap() + "own ".len());

        for (lambda, source) in [(closure, inner), (inner_closure, xs)] {
            assert_eq!(
                captures
                    .iter()
                    .filter(|capt| capt.lambda() == lambda
                        && capt.source() == UnitClosureCaptureSource::Symbol(source)
                        && capt.borrow_kind() == Some(crate::ownership_checking::LoanKind::Shared))
                    .count(),
                1
            );
        }
        let point = UnitDropPoint::CallReturn(g_call);
        let dropped = raw
            .drops
            .iter()
            .filter(|row| row.point() == point)
            .map(|row| row.target())
            .collect::<Vec<_>>();
        assert_eq!(
            dropped,
            [g, inner, xs].map(UnitDropTarget::Named),
            "{:?}",
            raw.drops
        );
        let retired = raw
            .iteration_loan_ends
            .iter()
            .filter(|(site, _)| *site == point)
            .map(|(_, action)| action.clone())
            .collect::<Vec<_>>();
        assert_eq!(
            retired,
            [(closure, inner), (inner_closure, xs)].map(|(closure, source)| {
                UnitIterationCleanupAction::EndCaptureLoan {
                    closure,
                    source: UnitClosureCaptureSource::Symbol(source),
                }
            }),
            "{:?}",
            raw.iteration_loan_ends
        );
    }
}
