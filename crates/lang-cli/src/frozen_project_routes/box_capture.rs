//! Independent one-build Project evidence for RCB-04, outside frozen13.
use super::{Case, Route, observe_actual_case, physical};
use lang_codegen::project_route_observation::{IncomingRole, ProjectRoute, ProjectSourceRole};
use lang_frontend::type_checking::UnitCallableTarget;

const BODY: &str = include_str!("../../../lang-codegen/tests/fixtures/rcb04-box-capture/main.ko");

#[test]
#[ignore = "RCB-04 actual one-build Project/native route, pending archived-gap verification"]
fn owned_box_capture_projection_actual_project_routes() {
    assert_eq!(BODY.len(), 210);
    let (receipt, actual) = observe_actual_case(
        Case {
            name: "rcb04-owned-box-capture",
            original: BODY.as_bytes(),
            expected: b"ok\n",
        },
        "rcb04-box-capture",
    );
    let source = &receipt.entry_source_text;
    assert_eq!(&source[12..], BODY);
    let reader_start = source.find("fun readTwice()").unwrap();
    let reader_end = source.find("\nfun main()").unwrap();
    let [reader] = receipt
        .codegen
        .functions
        .iter()
        .filter(|row| {
            !row.synthetic_origin
                && row.origin.source_id() == receipt.entry_source
                && (row.origin.start(), row.origin.end()) == (reader_start, reader_end)
        })
        .collect::<Vec<_>>()[..]
    else {
        panic!("one actual source-qualified reader");
    };
    let [main] = receipt
        .codegen
        .functions
        .iter()
        .filter(|row| row.id == receipt.codegen.entry)
        .collect::<Vec<_>>()[..]
    else {
        panic!("actual entry");
    };
    let reader_source = reader
        .source
        .as_ref()
        .expect("actual reader source identity");
    let main_source = main.source.as_ref().expect("actual entry source identity");
    assert_eq!(reader_source.role, ProjectSourceRole::Ordinary);
    assert_eq!(main_source.role, ProjectSourceRole::Ordinary);
    assert_eq!(
        main_source.callable,
        UnitCallableTarget::Declaration(receipt.entry_declaration)
    );
    assert_eq!(reader_source.source_unit, receipt.entry_source_unit);
    assert_eq!(reader_source.owner_span, reader.origin);
    assert_eq!(reader_source.source_item, reader_source.owner_root);
    assert_ne!(reader_source.callable, main_source.callable);
    let [call] = reader.incoming.as_slice() else {
        panic!("one actual reader call");
    };
    assert_eq!(call.caller, main.id);
    assert_eq!(call.role, IncomingRole::DirectCall);
    assert_eq!(call.origin.source_id(), receipt.entry_source);
    let (call_start, call_end) = (call.origin.start(), call.origin.end());
    assert_eq!(&source[call_start..call_end], "readTwice()");
    assert!(main.origin.start() <= call_start && call_end <= main.origin.end());
    let lambda_start = source.find("move { b.value.x }").unwrap();
    let lambda_end = lambda_start + "move { b.value.x }".len();
    let [thunk] = receipt
        .codegen
        .functions
        .iter()
        .filter(|row| {
            row.source.as_ref().is_some_and(|identity| {
                identity.source_unit == receipt.entry_source_unit
                    && identity.owner_root == reader_source.owner_root
                    && identity.lambda.is_some_and(|(_, span)| {
                        span.start() == lambda_start && span.end() == lambda_end
                    })
            })
        })
        .collect::<Vec<_>>()[..]
    else {
        panic!("one actual generated thunk of the authored capture");
    };
    let identity = thunk.source.as_ref().unwrap();
    assert_eq!(identity.role, ProjectSourceRole::PlannedThunk);
    assert!(!thunk.synthetic_origin);
    assert_ne!(thunk.id, reader.id);
    assert_ne!(thunk.id, main.id);
    assert_eq!(identity.source_token, reader_source.source_token);
    assert_eq!(identity.source_item, reader_source.source_item);
    assert_eq!(identity.callable, reader_source.callable);
    assert_eq!(identity.owner_span, reader.origin);
    let (lambda, lambda_span) = identity.lambda.unwrap();
    assert_eq!(lambda.source_unit(), receipt.entry_source_unit);
    assert_eq!(lambda_span.source_id(), receipt.entry_source);
    assert_eq!(identity.lowering_span, lambda_span);
    assert_eq!(thunk.origin, lambda_span);
    let [formation] = thunk.incoming.as_slice() else {
        panic!("one actual closure construction");
    };
    assert_eq!(formation.caller, reader.id);
    assert_eq!(formation.role, IncomingRole::ClosureThunk);
    assert_eq!(formation.origin, lambda_span);
    for row in [main, reader, thunk] {
        assert_eq!(row.route, ProjectRoute::Refine);
        assert_eq!(actual.by_id[&physical(row)], Route::Refine);
    }
    assert!(
        actual.by_id.values().all(|route| *route == Route::Refine),
        "RCB-04 actual Project not all Refine: {:?}",
        actual.counts
    );
}
