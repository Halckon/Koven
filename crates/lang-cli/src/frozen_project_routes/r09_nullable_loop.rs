//! R09 same-object Project observation of the original local-nullable early emitter.
//! No missing completion event is assigned a route from its source, name or output.
use super::{Case, HEADER, Route, observe_actual_case, physical};
use lang_codegen::project_route_observation::{IncomingRole, ProjectRoute, ProjectSourceRole};
use lang_frontend::{
    source::{SourceId, Span},
    type_checking::UnitCallableTarget,
};
use sha2::{Digest, Sha256};
use std::collections::BTreeSet;

const ORIGINAL: &str =
    include_str!("../../../lang-codegen/src/ssa/unit_lower/orchestrate/local_nullable_intake.rs");

fn sha(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

fn unique_range(text: &str, portion: &str) -> (usize, usize) {
    let [row] = text.match_indices(portion).collect::<Vec<_>>()[..] else {
        panic!("unique exact authored source fragment {portion}");
    };
    (row.0, row.0 + portion.len())
}

fn exact(span: Span, source: SourceId, text: &str, portion: &str) -> bool {
    span.source_id() == source && unique_range(text, portion) == (span.start(), span.end())
}

#[test]
#[ignore = "R09 original local nullable owned loop same-object Project route census only"]
fn original_owned_nullable_recurrence_observes_actual_project_emitters() {
    const MARKER: &str = "fn ordinary_owned_nullable_recurrence_and_exact_borrowed_rejection() {";
    assert_eq!(ORIGINAL.matches(MARKER).count(), 1);
    let source = ORIGINAL
        .split_once(MARKER)
        .unwrap()
        .1
        .split_once("const SOURCE: &str = r#\"")
        .unwrap()
        .1
        .split_once("\"#;")
        .unwrap()
        .0;
    assert_eq!(source.len(), 600);
    assert_eq!(
        sha(source.as_bytes()),
        "9fc850bbedeca10ed2b0ad6657e9e52e4a5578fa260f5c6cf6c6f543063fc671"
    );
    let wrapped = [HEADER, source.as_bytes()].concat();
    assert_eq!(wrapped.len(), 612);
    assert_eq!(
        sha(&wrapped),
        "3fcefc6b654d18aff20910c65ace2688e85e8927f8ebe3150b1478b4252459be"
    );
    let (read, rest) = source.split_once("\nfun run").unwrap();
    let (run_tail, main_tail) = rest.split_once("\nfun main").unwrap();
    let run = format!("fun run{run_tail}");
    let main = format!("fun main{main_tail}");
    // The original native CG fixture adds a C release-counter line. No hook
    // here: the source's original visible three lines, not an allocation oracle.
    let (receipt, inventory) = observe_actual_case(
        Case {
            name: "r09-local-nullable",
            original: source.as_bytes(),
            expected: b"zero returned\nread-old\ntwo returned\n",
        },
        "r09-local-nullable",
    );
    let text = receipt.entry_source_text.as_str();
    let source_id = receipt.entry_source;
    assert_eq!(text.as_bytes(), wrapped);
    let body = |fragment: &str| {
        let [row] = receipt
            .codegen
            .functions
            .iter()
            .filter(|row| !row.synthetic_origin && exact(row.origin, source_id, text, fragment))
            .collect::<Vec<_>>()[..]
        else {
            panic!(
                "one actual emitted authored declaration span: {fragment}; inventory={:?}",
                inventory.counts
            );
        };
        if let Some(evidence) = &row.source {
            assert_eq!(evidence.source_unit, receipt.entry_source_unit);
            assert_eq!(
                evidence.source_item.source_unit(),
                receipt.entry_source_unit
            );
            assert_eq!(evidence.owner_root, evidence.source_item);
            assert_eq!(evidence.owner_span, row.origin);
            assert_eq!(evidence.lowering_span, row.origin);
            assert!(
                evidence.lambda.is_none()
                    && matches!(evidence.callable, UnitCallableTarget::Declaration(_))
            );
        } else {
            assert_eq!(inventory.by_id[&physical(row)], Route::Unclassified);
        }
        row
    };
    let main = body(&main);
    let run = body(&run);
    let read = body(read);
    assert_eq!(main.id, receipt.codegen.entry);
    if let Some(evidence) = &main.source {
        assert_eq!(
            evidence.callable,
            UnitCallableTarget::Declaration(receipt.entry_declaration)
        );
    }
    assert_ne!(main.id, run.id);
    assert_ne!(main.id, read.id);
    assert_ne!(run.id, read.id);
    let mut run_calls = BTreeSet::new();
    let mut instruction_ids = BTreeSet::new();
    for edge in &run.incoming {
        assert_eq!(edge.caller, main.id);
        assert_eq!(edge.role, IncomingRole::DirectCall);
        assert_eq!(edge.origin.source_id(), source_id);
        assert!(instruction_ids.insert((edge.block, edge.instruction)));
        assert!(run_calls.insert((edge.origin.start(), edge.origin.end())));
    }
    assert_eq!(
        run_calls,
        BTreeSet::from([
            unique_range(text, "run(empty)"),
            unique_range(text, "run(flags)")
        ])
    );
    // The actual thunk association is inspected independently of its completion
    // role. In particular, no assumption that the named nullable emitter Refines.
    let [thunk] = receipt
        .codegen
        .functions
        .iter()
        .filter(|row| {
            row.incoming
                .iter()
                .any(|edge| edge.caller == run.id && edge.role == IncomingRole::ClosureThunk)
        })
        .collect::<Vec<_>>()[..]
    else {
        panic!(
            "one actual closure formation from original run; inventory={:?}",
            inventory.counts
        );
    };
    assert_ne!(thunk.id, run.id);
    assert_ne!(thunk.id, main.id);
    assert_ne!(thunk.id, read.id);
    let [formation] = thunk
        .incoming
        .iter()
        .filter(|edge| edge.caller == run.id && edge.role == IncomingRole::ClosureThunk)
        .collect::<Vec<_>>()[..]
    else {
        panic!("one actual run-to-thunk formation edge");
    };
    let lambda = unique_range(text, "move { read(xs_local) }");
    assert_eq!(formation.origin.source_id(), source_id);
    assert!(formation.origin.start() < lambda.1 && lambda.0 < formation.origin.end());
    assert!(
        run.origin.start() <= formation.origin.start()
            && formation.origin.end() <= run.origin.end()
    );
    let [read_call] = read.incoming.as_slice() else {
        panic!("one actual reader dispatch in the original generated closure");
    };
    assert_eq!(read_call.caller, thunk.id);
    assert_eq!(read_call.role, IncomingRole::DirectCall);
    assert!(exact(read_call.origin, source_id, text, "read(xs_local)"));

    // The named recurrence must now report its own successful completion,
    // not a route guessed from successful compilation or source identity.
    assert_eq!(run.route, ProjectRoute::Refine);
    assert_eq!(inventory.by_id[&physical(run)], Route::Refine);

    // The separately preplanned false seed's thunk is emitted but has no
    // incoming edge. Keep it in the denominator and explicitly unclassified.
    let [dead_seed] = receipt
        .codegen
        .functions
        .iter()
        .filter(|row| !row.synthetic_origin && exact(row.origin, source_id, text, "move {}"))
        .collect::<Vec<_>>()[..]
    else {
        panic!("one exact emitted dead seed thunk");
    };
    assert_ne!(dead_seed.id, thunk.id);
    let dead_source = dead_seed.source.as_ref().expect("planned seed source");
    let run_source = run.source.as_ref().expect("authenticated run source");
    assert_eq!(dead_source.role, ProjectSourceRole::PlannedThunk);
    assert_eq!(dead_source.source_unit, run_source.source_unit);
    assert_eq!(dead_source.owner_root, run_source.owner_root);
    assert_eq!(dead_source.source_item, run_source.source_item);
    assert_eq!(dead_source.source_token, run_source.source_token);
    assert_eq!(dead_source.owner_span, run_source.owner_span);
    assert_eq!(dead_source.callable, run_source.callable);
    assert_eq!(dead_source.lowering_span, dead_seed.origin);
    let (_, lambda_span) = dead_source.lambda.expect("exact seed lambda source");
    assert_eq!(lambda_span, dead_seed.origin);
    assert!(dead_seed.incoming.is_empty());
    assert_eq!(dead_seed.route, ProjectRoute::Unclassified);
    assert_eq!(inventory.by_id[&physical(dead_seed)], Route::Unclassified);
    assert_eq!(inventory.by_id.len(), 5);

    for (label, row) in [
        ("main", main),
        ("run", run),
        ("reader", read),
        ("thunk", thunk),
        ("dead-seed-thunk", dead_seed),
    ] {
        let route = inventory.by_id[&physical(row)];
        // This is the actual recorded route, including Unclassified even with
        // a valid planned source. No source role is used to infer completion.
        println!(
            "R09 nullable-loop actor={label} id={:?} actual-origin={:?} actual-route={route:?} raw-route={:?} planned-source={:?} incoming={:?}",
            row.id, row.origin, row.route, row.source, row.incoming
        );
    }
    println!(
        "R09 nullable-loop census only actual={:?}; no global route closure or physical cleanup claim",
        inventory.counts
    );
}
