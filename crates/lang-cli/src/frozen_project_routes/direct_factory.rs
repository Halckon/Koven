//! Separate actual Project observations of two verified direct owned-factory
//! source shapes; not part of the frozen 13 denominator.
use super::{Case, Route, observe_actual_case, physical};
use lang_codegen::project_route_observation::{
    FunctionReceipt, IncomingRole, ProjectRoute, ProjectSourceRole, SourceEvidence,
};
use lang_frontend::{
    source::{SourceId, Span},
    type_checking::UnitCallableTarget,
};
use std::collections::BTreeSet;

const OLD: &str =
    include_str!("../../../lang-codegen/src/ssa/refine_closure_tests/callable_control.rs");
const MAKER: &str = "fun make(own d: Data): (Int) -> Int = move { n -> n + d.v }";
const LAMBDA: &str = "move { n -> n + d.v }";
const FACTORY: &str = "make(Data(10))";
const EARLY: &str = "fun run(flag: Boolean): Unit { val result = make(Data(10))(if (flag) { return } else { 4 }); if (result == 14) { println(\"ok\") } }";
const EARLY_MAIN: &str = "fun main(): Unit { run(true); run(false) }";
const NORMAL_MAIN: &str =
    "fun main(): Unit { val result = make(Data(10))(4); if (result == 14) { println(\"ok\") } }";

fn exact_fragment(span: Span, source_id: SourceId, source: &str, fragment: &str) {
    assert_eq!(span.source_id(), source_id);
    assert_eq!(source.matches(fragment).count(), 1);
    let start = source.find(fragment).unwrap();
    assert_eq!((span.start(), span.end()), (start, start + fragment.len()));
    assert_eq!(&source[span.start()..span.end()], fragment);
}

fn evidence(row: &FunctionReceipt) -> &SourceEvidence {
    row.source
        .as_ref()
        .expect("actual same-object source-plan evidence")
}

#[test]
#[ignore = "opt-in two actual Project same-object direct factory Refine observations"]
fn original_factory_and_argument_return_observe_actual_generated_thunk() {
    let original = OLD
        .split_once("fn temporary_factory_callee_without_cleanup_is_rejected() {")
        .unwrap()
        .1
        .split_once("let source = r#\"")
        .unwrap()
        .1
        .split_once("\"#;")
        .unwrap()
        .0;
    assert_eq!(original.len(), 179);
    let early = original
        .split_once("fun main(): Unit")
        .unwrap()
        .0
        .to_owned()
        + EARLY
        + "\n"
        + EARLY_MAIN;
    assert_eq!(early.len(), 264);
    // Exact original / early source SHA256 cdf3786cd63ce989019c663ac01a07ae9548eff5e394a91d876f3bdfa80d3d1d
    // and 825d7de6ffcadb00516a0382b368cabecfd49a90b56209cff4dcaf6019432ae3.
    // Output only verifies the 14 predicate; cleanup remains independently
    // checked by the strict physical Codegen oracle.
    for (name, body, early) in [
        ("direct-factory-normal", original, false),
        ("direct-factory-argument-return", early.as_str(), true),
    ] {
        let (receipt, actual) = observe_actual_case(
            Case {
                name,
                original: body.as_bytes(),
                expected: b"ok\n",
            },
            "original-direct-factory",
        );
        let app = &receipt.entry_source_text;
        assert_eq!(&app[12..], body);
        assert_eq!(app.len(), if early { 276 } else { 191 });
        let ordinary = |authored: &str| {
            let start = app.find(authored).unwrap();
            let [row] = receipt
                .codegen
                .functions
                .iter()
                .filter(|row| {
                    !row.synthetic_origin
                        && row.origin.source_id() == receipt.entry_source
                        && row.origin.start() == start
                        && row.origin.end() == start + authored.len()
                })
                .collect::<Vec<_>>()[..]
            else {
                panic!("one actual ordinary authored function: {authored}");
            };
            exact_fragment(row.origin, receipt.entry_source, app, authored);
            let source = evidence(row);
            assert_eq!(source.source_unit, receipt.entry_source_unit);
            assert_eq!(source.role, ProjectSourceRole::Ordinary);
            assert_eq!(source.source_item, source.owner_root);
            assert_eq!(source.owner_span, row.origin);
            assert_eq!(source.lowering_span, row.origin);
            assert!(source.lambda.is_none());
            assert!(source.type_arguments.is_empty() && source.callable_arguments.is_empty());
            assert!(source.static_self.is_none());
            assert!(matches!(
                source.callable,
                UnitCallableTarget::Declaration(_)
            ));
            row
        };
        let maker = ordinary(MAKER);
        let main = ordinary(if early { EARLY_MAIN } else { NORMAL_MAIN });
        assert_eq!(main.id, receipt.codegen.entry);
        assert_eq!(
            evidence(main).callable,
            UnitCallableTarget::Declaration(receipt.entry_declaration)
        );
        let caller = if early { ordinary(EARLY) } else { main };
        assert_ne!(maker.id, caller.id);
        assert_ne!(evidence(maker).callable, evidence(caller).callable);
        let [factory_call] = maker.incoming.as_slice() else {
            panic!("unique actual factory dispatch");
        };
        assert_eq!(factory_call.caller, caller.id);
        assert_eq!(factory_call.role, IncomingRole::DirectCall);
        exact_fragment(factory_call.origin, receipt.entry_source, app, FACTORY);
        if early {
            let expected = ["run(true)", "run(false)"]
                .map(|fragment| {
                    let start = app.find(fragment).unwrap();
                    assert_eq!(app.matches(fragment).count(), 1);
                    (start, start + fragment.len())
                })
                .into_iter()
                .collect::<BTreeSet<_>>();
            assert_eq!(caller.incoming.len(), expected.len());
            let actual_calls = caller
                .incoming
                .iter()
                .map(|edge| {
                    assert_eq!(edge.caller, main.id);
                    assert_eq!(edge.role, IncomingRole::DirectCall);
                    assert_eq!(edge.origin.source_id(), receipt.entry_source);
                    (edge.origin.start(), edge.origin.end())
                })
                .collect::<BTreeSet<_>>();
            assert_eq!(actual_calls, expected);
        }

        let [thunk] = receipt
            .codegen
            .functions
            .iter()
            .filter(|row| {
                row.source.as_ref().is_some_and(|source| {
                    source.source_unit == receipt.entry_source_unit
                        && source.role == ProjectSourceRole::PlannedThunk
                        && source.owner_root == evidence(maker).owner_root
                })
            })
            .collect::<Vec<_>>()[..]
        else {
            panic!("one actual generated factory thunk");
        };
        let source = evidence(thunk);
        assert!(!thunk.synthetic_origin);
        assert_ne!(thunk.id, maker.id);
        assert_eq!(source.source_item, evidence(maker).source_item);
        assert_eq!(source.owner_span, maker.origin);
        assert_eq!(source.source_token, evidence(maker).source_token);
        assert_eq!(source.callable, evidence(maker).callable);
        assert!(source.type_arguments.is_empty() && source.callable_arguments.is_empty());
        assert!(source.static_self.is_none());
        let (lambda, span) = source.lambda.expect("actual lambda source evidence");
        assert_eq!(lambda.source_unit(), receipt.entry_source_unit);
        exact_fragment(span, receipt.entry_source, app, LAMBDA);
        assert_eq!(source.lowering_span, span);
        assert_eq!(thunk.origin, span);
        let [formation] = thunk.incoming.as_slice() else {
            panic!("one actual closure constructor association");
        };
        assert_eq!(formation.caller, maker.id);
        assert_eq!(formation.role, IncomingRole::ClosureThunk);
        exact_fragment(formation.origin, receipt.entry_source, app, LAMBDA);
        for row in [caller, main, maker, thunk] {
            assert_eq!(row.route, ProjectRoute::Refine);
            assert_eq!(actual.by_id[&physical(row)], Route::Refine);
        }
        assert!(
            actual.by_id.values().all(|route| *route == Route::Refine),
            "factory Project route incomplete: {:?}",
            actual.counts
        );
    }
}
