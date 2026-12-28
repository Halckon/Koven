//! A separate same-object Project receipt for SPEC-1109's original private
//! initializer. This is not one of the frozen 13 acceptance programs and
//! does not change their generated-instance counts or public behavior.
use super::{Case, Route, actual_rows, observe_actual_case, physical, reduce};
use lang_codegen::project_route_observation::{
    FunctionReceipt, IncomingRole, ProjectRoute, ProjectSourceRole, SourceEvidence,
};
use lang_frontend::{
    source::{SourceId, SourceMap, Span},
    type_checking::UnitCallableTarget,
};
use std::collections::BTreeSet;

const NATIVE: &str = include_str!("../../tests/native_cli/collection_algorithms.rs");
const RANGES: &str = include_str!("../../../lang-std/koven/algorithms/ranges.ko");
const MAP_OWNER: &str = "fun <T, R> View<T>.map(transform: (T) -> R): List<R> =\n    List<R>(this.size) { index -> transform(this[index]) }";
const INITIALIZER: &str = "{ index -> transform(this[index]) }";
const GENERATE: &str = "List<R>(this.size) { index -> transform(this[index]) }";
const INVOKE: &str = "transform(this[index])";
const MAP_CALL: &str = "xs.drop(1).map { x ->\n      calls = calls + 1\n      x * 2\n  }";
const APP_LAMBDA: &str = "{ x ->\n      calls = calls + 1\n      x * 2\n  }";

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
        .expect("actual route completion must retain source identity")
}

fn one_call(
    callee: &FunctionReceipt,
    caller: &FunctionReceipt,
    role: IncomingRole,
    source_id: SourceId,
    source: &str,
    fragment: &str,
) {
    let [edge] = callee.incoming.as_slice() else {
        panic!(
            "expected one verified incoming operation for {:?}",
            physical(callee)
        );
    };
    assert_eq!(edge.caller, caller.id);
    assert_eq!(edge.role, role);
    exact_fragment(edge.origin, source_id, source, fragment);
}

#[test]
#[ignore = "opt-in Project same-object generated initializer observation (SPEC-1109)"]
fn original_mutating_view_map_observes_actual_generated_initializer() {
    // Exact historically delivered native source and output. The old
    // native dual-entry test is unchanged; add only normal Project packaging.
    let test = NATIVE
        .split_once("fn mutating_list_callback_visits_the_selected_view() {")
        .unwrap()
        .1;
    let (original, after) = test
        .split_once("r#\"")
        .unwrap()
        .1
        .split_once("\"#")
        .unwrap();
    assert!(after.starts_with(",\n        b\"4 6 2\\n\","));
    assert_eq!(original.len(), 197);
    // Original SHA256 140e82c3f731c00b10fa7893d6cc8e39deabac54a9f86a8f013c3fffb6b52f08.
    // Package app + original SHA256 4fdd5794892c52b97867dd3049a220a89ee0bc33a7f45f3e1796bac0dc467cc0.
    // Expected SHA256 adca1d5c17757d1f9a49dc38915eacfed2eecd9616f5e5d4f580be7f27d3aee4.
    let (receipt, actual) = observe_actual_case(
        Case {
            name: "spec1109-mutating-view-map-initializer",
            original: original.as_bytes(),
            expected: b"4 6 2\n",
        },
        "generated-initializer-control",
    );
    let app = &receipt.entry_source_text;
    assert_eq!(app.len(), 209);
    assert_eq!(&app[12..], original);
    let [ranges] = receipt
        .codegen
        .sources
        .iter()
        .filter(|source| {
            source.root_identity.as_deref() == Some("koven-std")
                && source.logical_path.as_deref() == Some("koven/algorithms/ranges.ko")
        })
        .collect::<Vec<_>>()[..]
    else {
        panic!("expected the actual unique standard range source");
    };
    // Actual registry bytes, not a guessed source id or function name.
    assert_eq!(ranges.text, RANGES);
    assert_ne!(ranges.source_id, receipt.entry_source);
    assert_ne!(ranges.source_unit, receipt.entry_source_unit);

    let generated = |role: ProjectSourceRole| {
        let [function] = receipt
            .codegen
            .functions
            .iter()
            .filter(|row| {
                row.source
                    .as_ref()
                    .is_some_and(|source| source.role == role)
            })
            .collect::<Vec<_>>()[..]
        else {
            panic!("expected a unique actual generated emission for {role:?}");
        };
        assert_eq!(function.route, ProjectRoute::Refine);
        assert_eq!(actual.by_id[&physical(function)], Route::Refine);
        assert!(!function.synthetic_origin);
        // The private generated signatures have the same authored caller
        // lambda origin; the actual lowering bodies are not all in that source.
        exact_fragment(function.origin, receipt.entry_source, app, APP_LAMBDA);
        function
    };
    let worker = generated(ProjectSourceRole::DirectBorrowedWorker);
    let initializer = generated(ProjectSourceRole::DirectBorrowedInitializer);
    let thunk = generated(ProjectSourceRole::DirectBorrowedThunk);
    let [entry] = receipt
        .codegen
        .functions
        .iter()
        .filter(|row| row.id == receipt.codegen.entry)
        .collect::<Vec<_>>()[..]
    else {
        panic!("expected the actual program entry");
    };
    assert_eq!(
        [worker, initializer, thunk, entry]
            .into_iter()
            .map(physical)
            .collect::<BTreeSet<_>>()
            .len(),
        4
    );

    // Both generated standard bodies must identify the real View.map
    // declaration and its same concrete callable instance, not a suffix
    // or the user lambda's origin. The modified root is distinct from
    // its unwrapped function item.
    let worker_source = evidence(worker);
    let initializer_source = evidence(initializer);
    for source in [worker_source, initializer_source] {
        assert_eq!(source.source_unit, ranges.source_unit);
        assert_ne!(source.owner_root, source.source_item);
        exact_fragment(source.owner_span, ranges.source_id, RANGES, MAP_OWNER);
        assert!(matches!(
            source.callable,
            UnitCallableTarget::Declaration(_)
        ));
        assert_eq!(source.type_arguments.len(), 2);
        assert!(source.static_self.is_none());
        assert!(source.callable_arguments.is_empty());
    }
    assert_eq!(worker_source.owner_root, initializer_source.owner_root);
    assert_eq!(worker_source.source_item, initializer_source.source_item);
    assert_eq!(worker_source.callable, initializer_source.callable);
    assert_eq!(worker_source.source_token, initializer_source.source_token);
    assert_eq!(
        worker_source.type_arguments,
        initializer_source.type_arguments
    );
    // The authenticated worker lowers the planned Modified declaration,
    // not just the unwrapped function body. Preserve both real locations.
    exact_fragment(
        worker_source.lowering_span,
        ranges.source_id,
        RANGES,
        &format!("borrow {MAP_OWNER}"),
    );
    assert_ne!(worker_source.lowering_span, worker_source.owner_span);
    assert!(worker_source.lambda.is_none());
    let (lambda, lambda_span) = initializer_source
        .lambda
        .expect("actual standard initializer lowering lambda");
    assert_eq!(lambda.source_unit(), ranges.source_unit);
    assert_eq!(initializer_source.lowering_span, lambda_span);
    exact_fragment(lambda_span, ranges.source_id, RANGES, INITIALIZER);

    let thunk_source = evidence(thunk);
    let entry_source = evidence(entry);
    assert_eq!(entry_source.role, ProjectSourceRole::Ordinary);
    assert_eq!(entry_source.source_unit, receipt.entry_source_unit);
    assert_eq!(
        entry_source.callable,
        UnitCallableTarget::Declaration(receipt.entry_declaration)
    );
    assert_eq!(thunk_source.source_unit, receipt.entry_source_unit);
    assert_eq!(thunk_source.callable, entry_source.callable);
    assert_eq!(thunk_source.owner_root, entry_source.owner_root);
    assert_eq!(thunk_source.source_item, entry_source.source_item);
    assert_eq!(thunk_source.owner_span, entry_source.owner_span);
    assert_eq!(thunk_source.source_token, entry_source.source_token);
    let (thunk_lambda, thunk_span) = thunk_source.lambda.expect("actual caller thunk lambda");
    assert_eq!(thunk_lambda.source_unit(), receipt.entry_source_unit);
    assert_eq!(thunk_source.lowering_span, thunk_span);
    exact_fragment(thunk_span, receipt.entry_source, app, APP_LAMBDA);

    // Each edge is collected from the *same* successfully verified Program.
    // The worker's ContainerGenerate must name that physical initializer,
    // which in turn invokes the caller's private thunk.
    one_call(
        worker,
        entry,
        IncomingRole::DirectCall,
        receipt.entry_source,
        app,
        MAP_CALL,
    );
    one_call(
        initializer,
        worker,
        IncomingRole::ContainerInitializer,
        ranges.source_id,
        RANGES,
        GENERATE,
    );
    one_call(
        thunk,
        initializer,
        IncomingRole::DirectCall,
        ranges.source_id,
        RANGES,
        INVOKE,
    );
    assert!(
        !actual
            .by_id
            .values()
            .any(|route| *route == Route::Unclassified),
        "actual generated initializer control has unclassified final rows: {:?}",
        actual.counts
    );
    // Mutate only the reducer input; no new code generation or native run.
    // The actual caller lambda is not interchangeable with the whole call
    // span, a foreign source identity, another caller, or an ordinary role.
    let mut foreign = SourceMap::new();
    let foreign_id = foreign.add_source("unregistered.ko", APP_LAMBDA).unwrap();
    let foreign_origin = foreign.span(foreign_id, 0, APP_LAMBDA.len()).unwrap();
    assert!(
        !receipt
            .codegen
            .sources
            .iter()
            .any(|source| source.source_id == foreign_id)
    );
    for original in [worker, initializer] {
        let mut wrong_source = original.clone();
        wrong_source.origin = foreign_origin;
        let mut wrong_span = original.clone();
        wrong_span.origin = worker.incoming[0].origin;
        let mut wrong_caller = original.clone();
        wrong_caller.incoming[0].caller = thunk.id;
        let mut wrong_role = original.clone();
        wrong_role.source.as_mut().unwrap().role = ProjectSourceRole::Ordinary;
        for (label, malformed) in [
            ("foreign source", wrong_source),
            ("wrong caller lambda span", wrong_span),
            ("wrong actual caller", wrong_caller),
            ("wrong source role", wrong_role),
        ] {
            let result = reduce(
                &receipt.codegen,
                actual_rows(&receipt.codegen).map(|(row, route, source)| {
                    if row.id == original.id {
                        (&malformed, route, malformed.source.as_ref())
                    } else {
                        (row, route, source)
                    }
                }),
            );
            assert!(
                result.is_err(),
                "{label}: actual cross-source signature must not authenticate"
            );
        }
    }
    println!(
        "generated-initializer-control-authenticated worker={:?} initializer={:?} thunk={:?} source-unit={:?} lowering-lambda={:?} origins={:?} actual={:?}",
        physical(worker),
        physical(initializer),
        physical(thunk),
        ranges.source_unit,
        lambda,
        (worker.origin, initializer.origin, thunk.origin),
        actual.counts
    );
}

#[path = "generated_initializer/scoped_worker.rs"]
mod scoped_worker;

#[path = "generated_initializer/owned_nested.rs"]
mod owned_nested;
