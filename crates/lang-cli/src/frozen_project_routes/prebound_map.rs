//! Independent same-object Project observation of the approved narrow CB consumer.
use super::{Case, Route, observe_actual_case, physical};
use lang_codegen::project_route_observation::{IncomingRole, ProjectRoute, ProjectSourceRole};
use lang_frontend::type_checking::UnitCallableTarget;
use std::collections::BTreeSet;

const ORIGINAL_TEST: &str = include_str!("../../tests/native_cli/runtime_constructor.rs");
const OUTPUT: &[u8] = b"left\nfirst\nhit\nmiss\nleft\nthird\nlast\nleft\nright\nright\nfirst\nhit\nmiss\nright\nthird\nlast\nleft\nright\n";
const REVERSED_OUTPUT: &[u8] = b"right\nfirst\nhit\nmiss\nright\nthird\nlast\nleft\nright\nleft\nfirst\nhit\nmiss\nleft\nthird\nlast\nleft\nright\n";

#[test]
#[ignore = "opt-in actual three-site retained Map Project Refine acceptance"]
fn prebound_map_choice_observes_actual_visit_and_thunks() {
    let original = ORIGINAL_TEST
        .split_once("const PREBOUND_MAP_CHOICE: &str = r#\"")
        .unwrap()
        .1
        .split_once("\"#;")
        .unwrap()
        .0;
    let renamed = original
        .replace("onLeft", "leftHandler")
        .replace("onRight", "rightHandler")
        .replace("selected", "chosen");
    let reversed = original.replace(
        "if (flag) onLeft else onRight",
        "if (flag) onRight else onLeft",
    );
    assert_ne!(original, renamed);
    assert_ne!(original, reversed);
    assert_eq!(
        [original.len(), renamed.len(), reversed.len()],
        [839, 851, 839]
    );
    for (name, body, output) in [
        ("prebound-map-original", original, OUTPUT),
        ("prebound-map-renamed", renamed.as_str(), OUTPUT),
        ("prebound-map-reversed", reversed.as_str(), REVERSED_OUTPUT),
    ] {
        let (receipt, actual) = observe_actual_case(
            Case {
                name,
                original: body.as_bytes(),
                expected: output,
            },
            "prebound-map-choice",
        );
        let app = &receipt.entry_source_text;
        assert_eq!(&app[12..], body);
        let visit_text = body.split_once("\nfun example(").unwrap().0;
        let start = app.find(visit_text).unwrap();
        assert_eq!(app.matches(visit_text).count(), 1);
        let [visit] = receipt
            .codegen
            .functions
            .iter()
            .filter(|row| {
                !row.synthetic_origin
                    && row.origin.source_id() == receipt.entry_source
                    && (row.origin.start(), row.origin.end()) == (start, start + visit_text.len())
            })
            .collect::<Vec<_>>()[..]
        else {
            panic!("one actual authored visit")
        };
        let owner = visit
            .source
            .as_ref()
            .expect("actual visit source-plan identity");
        assert_eq!(owner.source_unit, receipt.entry_source_unit);
        assert_eq!(owner.role, ProjectSourceRole::Ordinary);
        assert_eq!(owner.source_item, owner.owner_root);
        assert_eq!(owner.owner_span, visit.origin);
        assert_eq!(owner.lowering_span, visit.origin);
        assert!(owner.lambda.is_none());
        assert!(matches!(owner.callable, UnitCallableTarget::Declaration(_)));
        assert_eq!(visit.route, ProjectRoute::Refine);
        assert_eq!(actual.by_id[&physical(visit)], Route::Refine);
        let mut actual_thunks = BTreeSet::new();
        let mut formation_instructions = BTreeSet::new();
        let mut lambda_ids = BTreeSet::new();
        for lambda_text in [
            "{ item -> println(left); println(item) }",
            "{ item -> println(right); println(item) }",
        ] {
            assert_eq!(app.matches(lambda_text).count(), 1);
            let start = app.find(lambda_text).unwrap();
            let [thunk] = receipt
                .codegen
                .functions
                .iter()
                .filter(|row| {
                    !row.synthetic_origin
                        && row.origin.source_id() == receipt.entry_source
                        && (row.origin.start(), row.origin.end())
                            == (start, start + lambda_text.len())
                        && row.source.as_ref().is_some_and(|src| src.lambda.is_some())
                })
                .collect::<Vec<_>>()[..]
            else {
                panic!("one actual authored lambda emitter")
            };
            let evidence = thunk.source.as_ref().unwrap();
            let (lambda, span) = evidence.lambda.expect("actual lambda coordinate");
            assert_eq!(lambda.source_unit(), receipt.entry_source_unit);
            assert_eq!(span, thunk.origin);
            assert_eq!(evidence.lowering_span, span);
            assert_eq!(evidence.source_unit, receipt.entry_source_unit);
            assert_eq!(evidence.role, ProjectSourceRole::PlannedThunk);
            assert_eq!(evidence.source_item, owner.source_item);
            assert_eq!(evidence.source_token, owner.source_token);
            assert_eq!(evidence.callable, owner.callable);
            assert_eq!(evidence.owner_root, owner.owner_root);
            assert_eq!(evidence.owner_span, visit.origin);
            assert_ne!(thunk.id, visit.id);
            let [formation] = thunk.incoming.as_slice() else {
                panic!("one actual physical closure formation")
            };
            assert_eq!(formation.caller, visit.id);
            assert_eq!(formation.role, IncomingRole::ClosureThunk);
            assert_eq!(formation.origin, span);
            assert!(actual_thunks.insert(thunk.id));
            assert!(formation_instructions.insert(formation.instruction));
            assert!(lambda_ids.insert(lambda));
            assert_eq!(thunk.route, ProjectRoute::Refine);
            assert_eq!(actual.by_id[&physical(thunk)], Route::Refine);
        }
        let emitted_thunks = receipt
            .codegen
            .functions
            .iter()
            .filter(|row| {
                row.incoming
                    .iter()
                    .any(|edge| edge.caller == visit.id && edge.role == IncomingRole::ClosureThunk)
            })
            .map(|row| row.id)
            .collect::<BTreeSet<_>>();
        assert_eq!(
            emitted_thunks, actual_thunks,
            "exact actual visit closure targets"
        );
        assert!(
            actual.by_id.values().all(|route| *route == Route::Refine),
            "{name}: non-Refine actual emitted functions: {:?}",
            actual.counts
        );
    }
}
