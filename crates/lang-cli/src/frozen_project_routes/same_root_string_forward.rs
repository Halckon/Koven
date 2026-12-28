//! D10-R01: actual same-root Shared forwarding migration, independent of the
//! frozen thirteen. Preserve the original canonical neighbor's source.
use super::{Case, Route, observe_actual_case, physical};
use lang_codegen::project_route_observation::{
    FunctionReceipt, IncomingRole, ProjectRoute, ProjectSourceRole, SourceEvidence,
};
use lang_frontend::{
    name_resolution::SourceUnitId,
    source::{SourceId, SourceMap, Span},
    type_checking::UnitCallableTarget,
};
use std::collections::BTreeSet;

const CANONICAL: &str = include_str!(
    "../../../lang-codegen/src/ssa/unit_lower/compatibility_census/canonical_std_graph.rs"
);
const FORWARD: &str = "fun forward(a: String, b: String): Int = worker(a, a)";
const WORKER: &str = "fun worker(a: String, b: String): Int = 1";
const MAIN: &str = r#"fun main(): Unit { if (forward("a", "b") == 1) { println("other") } }"#;

fn exact(span: Span, id: SourceId, text: &str, fragment: &str) -> bool {
    span.source_id() == id
        && text.matches(fragment).count() == 1
        && text.get(span.start()..span.end()) == Some(fragment)
}

fn ordinary_source<'a>(
    row: &'a FunctionReceipt,
    unit: SourceUnitId,
    id: SourceId,
    text: &str,
    fragment: &str,
) -> Option<&'a SourceEvidence> {
    let source = row.source.as_ref()?;
    (!row.synthetic_origin
        && exact(row.origin, id, text, fragment)
        && source.role == ProjectSourceRole::Ordinary
        && source.source_unit == unit
        && source.source_item.source_unit() == unit
        && source.owner_root.source_unit() == unit
        && source.owner_root == source.source_item
        && source.owner_span == row.origin
        && source.lowering_span == row.origin
        && source.lambda.is_none()
        && matches!(source.callable, UnitCallableTarget::Declaration(_)))
    .then_some(source)
}

fn linked(
    target: &FunctionReceipt,
    caller: &FunctionReceipt,
    id: SourceId,
    text: &str,
    fragment: &str,
) -> bool {
    matches!(target.incoming.as_slice(), [edge]
        if edge.caller == caller.id
            && edge.role == IncomingRole::DirectCall
            && exact(edge.origin,id,text,fragment))
}

#[test]
#[ignore = "D10-R01 opt-in actual original Project same-object all three Refine"]
fn original_same_root_string_forward_observes_actual_refine() {
    let original = CANONICAL
        .split_once("fn canonical_text_forwarders_reborrow_exact_incoming_loans_and_refine() {")
        .unwrap()
        .1
        .split_once("let other = r#\"")
        .unwrap()
        .1
        .split_once("\"#;")
        .unwrap()
        .0;
    // Original 166 B SHA-256 6af2a9fd4537b037bb78f50f407fdb2f21691aa12b9a6efe0a9cb382292ce074.
    // Package header + original 178 B SHA-256 f33454c72f2cc241695c77a3f85b3d7c99e9d14108264d64e033d671caec414c.
    // Expected 6 B SHA-256 7e4fa2eb8c7ac089739d5defc4489fad68a100d92082ca35c6b40a4524821f87.
    assert_eq!(original.len(), 166);
    let (receipt, actual) = observe_actual_case(
        Case {
            name: "same-root-string-forward",
            original: original.as_bytes(),
            expected: b"other\n",
        },
        "same-root-string-forward",
    );
    let text = &receipt.entry_source_text;
    assert_eq!(text.len(), 178);
    assert_eq!(&text[12..], original);
    let id = receipt.entry_source;
    let unit = receipt.entry_source_unit;
    let locate = |fragment| {
        let [row] = receipt
            .codegen
            .functions
            .iter()
            .filter(|row| ordinary_source(row, unit, id, text, fragment).is_some())
            .collect::<Vec<_>>()[..]
        else {
            panic!("one source-qualified ordinary emission: {fragment}")
        };
        row
    };
    let main = locate(MAIN);
    let forward = locate(FORWARD);
    let worker = locate(WORKER);
    assert_eq!(main.id, receipt.codegen.entry);
    assert_eq!(
        [main, forward, worker]
            .into_iter()
            .map(physical)
            .collect::<BTreeSet<_>>()
            .len(),
        3
    );
    let main_source = ordinary_source(main, unit, id, text, MAIN).unwrap();
    let forward_source = ordinary_source(forward, unit, id, text, FORWARD).unwrap();
    let worker_source = ordinary_source(worker, unit, id, text, WORKER).unwrap();
    assert_eq!(
        main_source.callable,
        UnitCallableTarget::Declaration(receipt.entry_declaration)
    );
    assert_ne!(main_source.callable, forward_source.callable);
    assert_ne!(main_source.callable, worker_source.callable);
    assert_ne!(forward_source.callable, worker_source.callable);
    assert_eq!(
        [
            main_source.source_token,
            forward_source.source_token,
            worker_source.source_token
        ]
        .into_iter()
        .collect::<BTreeSet<_>>()
        .len(),
        3
    );
    assert!(linked(forward, main, id, text, r#"forward("a", "b")"#));
    assert!(linked(worker, forward, id, text, "worker(a, a)"));
    assert!(
        actual
            .by_id
            .values()
            .all(|route| matches!(route, Route::Refine | Route::Compatibility)),
        "unexpected legacy/unclassified physical row: {:?}",
        actual.counts
    );

    // ca048 measured all three Compatibility; 5ed moved only forward.
    // Retain the same source/actual ingress and require all three complete
    // ordinary emissions now, not inferred from the native output.
    assert_eq!(
        forward.route,
        ProjectRoute::Refine,
        "actual route changed: {:?}",
        actual.counts
    );
    assert_eq!(actual.by_id[&physical(forward)], Route::Refine);
    for row in [main, worker] {
        assert_eq!(row.route, ProjectRoute::Refine);
        assert_eq!(actual.by_id[&physical(row)], Route::Refine);
    }

    // Fault injection affects only this same-object source/call oracle.
    let mut foreign = SourceMap::new();
    let foreign_id = foreign.add_source("unregistered.ko", FORWARD).unwrap();
    let foreign_span = foreign.span(foreign_id, 0, FORWARD.len()).unwrap();
    assert!(
        !receipt
            .codegen
            .sources
            .iter()
            .any(|source| source.source_id == foreign_id)
    );
    let mut wrong_origin = (*forward).clone();
    wrong_origin.origin = foreign_span;
    assert!(ordinary_source(&wrong_origin, unit, id, text, FORWARD).is_none());
    assert!(ordinary_source(worker, unit, id, text, FORWARD).is_none());
    let mut wrong_caller = (*worker).clone();
    wrong_caller.incoming[0].caller = main.id;
    assert!(!linked(&wrong_caller, forward, id, text, "worker(a, a)"));
    let mut wrong_span = (*worker).clone();
    wrong_span.incoming[0].origin = forward.incoming[0].origin;
    assert!(!linked(&wrong_span, forward, id, text, "worker(a, a)"));
    println!(
        "same-root-forward-authenticated main={:?} forward={:?} worker={:?} actual={:?}",
        physical(main),
        physical(forward),
        physical(worker),
        actual.counts
    );
}
