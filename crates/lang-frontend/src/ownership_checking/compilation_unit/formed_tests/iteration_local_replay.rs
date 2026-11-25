use super::*;
use crate::{
    diagnostic::DiagnosticDetail,
    ownership_checking::{
        UnitClosureCaptureSource, UnitDropPoint, UnitDropTarget, UnitIterationCleanupAction,
        UnitIterationExitKind,
    },
    type_checking::UnitExpressionId,
};

// SPEC-0363 / ADR-0034: the Single test retained each iteration-local xs
// after its scope, then treated its owner as a valid source for the next round.
// The real backedge and continue both leave the declaration's lexical scope.
fn legacy(transfer: &str) -> String {
    format!(
        "fun read(xs: List<Int>) {{}}\nfun run(flags: List<Boolean>) {{
            var f: () -> Unit = {{}}
            var g: () -> Unit = {{}}
            for (_ in flags) {{
                val prior = f
                val xs = listOf(1)
                block {{ g = prior }}
                block {{ f = ({{ read(xs) }}) }}
                {transfer}
            }}
            val first = g()
            val second = f()
        }}"
    )
}

#[test]
fn exact_iteration_local_replay_rejects_both_lexical_exits() {
    for (transfer, bytes) in [("", 403), ("continue", 411)] {
        let text = legacy(transfer);
        assert_eq!(text.len(), bytes);
        for rooted in [false, true] {
            let fixture = Fixture::standard_source("iteration-local-replay.ko", &text, rooted);
            let facts = fixture.shared();
            let [diagnostic] = facts.diagnostics() else {
                panic!("exactly one lexical escape: {:?}", facts.diagnostics());
            };
            assert_eq!(diagnostic.code().to_string(), "L0135");
            let primary = diagnostic.primary_span();
            assert_eq!(fixture.sources.slice(primary), Ok("xs"));
            assert_eq!(primary.start(), 297);
            let [DiagnosticDetail::Label(declaration)] = diagnostic.details() else {
                panic!("one actual per-round declaration");
            };
            assert_eq!(fixture.sources.slice(declaration.span()), Ok("xs"));
            assert_eq!(declaration.span().start(), 210);
            assert!(facts.deferred().is_empty());
            assert!(facts.iterations().is_empty());
            assert!(facts.drops().is_empty());
            assert!(facts.loans().is_empty());
            assert!(facts.direct_call_loan_ends().is_empty());
            assert!(facts.validate().is_err());
        }
    }
}

#[test]
fn exact_iteration_local_replay_allows_same_round_transfer_and_retirement() {
    for transfer in ["", "continue"] {
        let text = format!(
            "fun read(xs: List<Int>) {{}}\nfun run(flags: List<Boolean>) {{
            for (_ in flags) {{
                val xs = listOf(1)
                val f: () -> Unit = {{ read(xs) }}
                val g = f
                val used = g()
                {transfer}
            }}
        }}"
        );
        for rooted in [false, true] {
            let fixture = Fixture::standard_source("iteration-local-consume.ko", &text, rooted);
            let facts = fixture.shared();
            assert!(
                facts.diagnostics().is_empty(),
                "{transfer}: {:?}",
                facts.diagnostics()
            );
            assert!(
                facts.deferred().is_empty(),
                "{transfer}: {:?}",
                facts.deferred()
            );
            assert!(facts.clone().validate().is_ok());
            let [plan] = facts.iterations() else {
                panic!("one actual sequential provider");
            };
            assert!(plan.exits().iter().any(|exit| match exit.kind() {
                UnitIterationExitKind::Continue(_) => transfer == "continue",
                UnitIterationExitKind::Fallthrough => transfer.is_empty(),
                _ => false,
            }));
            let raw = fixture.dataflow(&fixture.parts(&facts));
            let id =
                |source| UnitExpressionId::new(fixture.source(0), fixture.expression(0, source));
            let capture = id("{ read(xs) }");
            let call = id("g()");
            let g = fixture.local(0, "g");
            let f = fixture.local(0, "f");
            let [descriptor] = facts.captures() else {
                panic!("one actual closure formation");
            };
            assert_eq!(descriptor.lambda(), capture);
            let UnitClosureCaptureSource::Symbol(xs) = descriptor.source() else {
                panic!("capture original iteration local");
            };
            let scope = fixture.names.names().source_units()[xs.source_unit().index()].resolution();
            let span = scope.symbols()[xs.symbol().index()].span();
            assert_eq!(fixture.sources.slice(span), Ok("xs"));
            assert_eq!(span.start(), text.find("val xs").unwrap() + "val ".len());
            assert_eq!(facts.call_may_dispatch(call), Some(true));
            let point = UnitDropPoint::CallReturn(call);
            let drops=raw.drops.iter().filter(|row|matches!(row.target(),UnitDropTarget::Named(target) if [g,f,xs].contains(&target)))
                .map(|row|(row.point(),row.target())).collect::<Vec<_>>();
            assert_eq!(
                drops,
                [
                    (point, UnitDropTarget::Named(g)),
                    (point, UnitDropTarget::Named(xs))
                ]
            );
            let ends = raw
                .iteration_loan_ends
                .iter()
                .filter_map(|(point, action)| {
                    matches!(action, UnitIterationCleanupAction::EndCaptureLoan { .. })
                        .then_some((*point, action.clone()))
                })
                .collect::<Vec<_>>();
            assert_eq!(
                ends,
                [(
                    point,
                    UnitIterationCleanupAction::EndCaptureLoan {
                        closure: capture,
                        source: descriptor.source()
                    }
                )]
            );
        }
    }
}
