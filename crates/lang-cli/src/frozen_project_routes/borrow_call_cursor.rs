//! Separate opt-in same-object Project observation of the authorized narrow
//! BorrowCall cursor rebind. The actual native fixture and oracle are reused
//! verbatim; no frozen corpus is rerun.
use super::{Case, HEADER, Route, observe_actual_case, physical};
use lang_codegen::project_route_observation::{IncomingRole, ProjectSourceRole};
use lang_frontend::type_checking::UnitCallableTarget;
use sha2::{Digest, Sha256};
use std::collections::BTreeSet;

const TEST: &str = include_str!("../../tests/borrow_cursor_cli/borrow_call_cursor.rs");

fn fixture(name: &str) -> &str {
    let marker = format!("const {name}: &str = r#\"");
    assert_eq!(TEST.matches(marker.as_str()).count(), 1);
    TEST.split_once(marker.as_str())
        .unwrap()
        .1
        .split_once("\"#;")
        .unwrap()
        .0
}

fn sha(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

#[test]
#[ignore = "opt-in original narrow BorrowCall cursor same-object Project route evidence"]
fn borrow_call_cursor_walks_actual_source_qualified_callees() {
    let body = fixture("WALK");
    let expected = fixture("EXPECTED");
    assert_eq!(
        sha(body.as_bytes()),
        "cae5871d207da51664bd2b98995ddf8ad16f938d5fc1fec30074cc3572fdac72"
    );
    assert_eq!(
        sha(&[HEADER, body.as_bytes()].concat()),
        "f6367a82254b991d601ab519aceed6daf689a1c1c8e767141a04409247d83f4a"
    );
    assert_eq!(
        sha(expected.as_bytes()),
        "d99b2a320c28dce553dcb796cdd703d84ffd31dd27de5431c4c09174e6761c43"
    );
    let (receipt, actual) = observe_actual_case(
        Case {
            name: "spec1381-borrow-call-cursor",
            original: body.as_bytes(),
            expected: expected.as_bytes(),
        },
        "borrow-call-cursor-project",
    );
    let app = receipt.entry_source_text.as_str();
    let source = receipt.entry_source;
    let qualified = |prefix: &str| {
        assert_eq!(app.matches(prefix).count(), 1);
        let start = app.find(prefix).unwrap();
        let [row] = receipt
            .codegen
            .functions
            .iter()
            .filter(|row| {
                !row.synthetic_origin
                    && row.origin.source_id() == source
                    && row.origin.start() == start
                    && row.origin.end() >= start + prefix.len()
            })
            .collect::<Vec<_>>()[..]
        else {
            panic!("one actual authored emission for {prefix}");
        };
        let evidence = row.source.as_ref().expect("actual source-plan evidence");
        assert_eq!(evidence.source_unit, receipt.entry_source_unit);
        assert_eq!(evidence.source_item, evidence.owner_root);
        assert_eq!(evidence.owner_span, row.origin);
        assert_eq!(evidence.lowering_span, row.origin);
        assert_eq!(evidence.role, ProjectSourceRole::Ordinary);
        assert!(evidence.lambda.is_none());
        assert!(evidence.type_arguments.is_empty() && evidence.callable_arguments.is_empty());
        assert!(evidence.static_self.is_none());
        assert!(matches!(
            evidence.callable,
            UnitCallableTarget::Declaration(_)
        ));
        row
    };
    let next = qualified("fun next(");
    let walk = qualified("fun walk(");
    let local = qualified("fun local(");
    let main = qualified("fun main(");
    assert_eq!(main.id, receipt.codegen.entry);
    assert_eq!(
        main.source.as_ref().unwrap().callable,
        UnitCallableTarget::Declaration(receipt.entry_declaration)
    );
    let authored = [next, walk, local, main];
    assert_eq!(
        authored
            .iter()
            .map(|row| physical(row))
            .collect::<BTreeSet<_>>()
            .len(),
        authored.len()
    );
    let calls = app
        .match_indices("next(cur)")
        .map(|(start, call)| (start, start + call.len()))
        .collect::<BTreeSet<_>>();
    assert_eq!(calls.len(), 2);
    let actual_calls = next
        .incoming
        .iter()
        .map(|edge| {
            assert_eq!(edge.role, IncomingRole::BorrowCall);
            assert_eq!(edge.origin.source_id(), source);
            let caller = [walk, local]
                .into_iter()
                .find(|row| row.id == edge.caller)
                .expect("actual walk or local BorrowCall caller");
            assert!(
                caller.origin.start() <= edge.origin.start()
                    && edge.origin.end() <= caller.origin.end()
            );
            (edge.origin.start(), edge.origin.end())
        })
        .collect::<BTreeSet<_>>();
    assert_eq!(next.incoming.len(), 2);
    assert_eq!(actual_calls, calls);
    for caller in [walk, local] {
        assert_eq!(
            next.incoming
                .iter()
                .filter(|edge| edge.caller == caller.id)
                .count(),
            1
        );
        // The new supported assignment must use actual Refine lowering.
        // The measured route, not the source role/name, supplies identity.
        assert_eq!(
            actual.by_id[&physical(caller)],
            Route::Refine,
            "actual rebind caller route: {:?}",
            caller.route
        );
    }
    for row in authored {
        println!(
            "borrow-call-cursor-authenticated id={:?} source={:?} actual-route={:?}",
            physical(row),
            row.source,
            actual.by_id[&physical(row)]
        );
    }
    // All emitted functions, including next and any generated helpers, are
    // recorded by the common reducer. Do not claim blanket D10 retirement.
}
