//! RCB05: the same actual Project artifact and native cleanup as the public
//! control sources. This is an acceptance probe, not proof of implementation.
use super::{Case, ProjectAdmission, Route, observe_actual_case, physical};
use lang_codegen::project_route_observation::{IncomingRole, ProjectRoute, ProjectSourceRole};
use lang_frontend::type_checking::UnitCallableTarget;

const FIXTURE: &str = include_str!("../../tests/native_cli/generic_own_callable.rs");
const EXPECTED: &[u8] = b"7 7\ndrop 7\ntail\n";

fn original() -> &'static str {
    let marker = "const SOURCE: &str = r#\"";
    assert_eq!(FIXTURE.matches(marker).count(), 1);
    FIXTURE
        .split_once(marker)
        .unwrap()
        .1
        .split_once("\"#;")
        .unwrap()
        .0
}

#[test]
#[ignore = "RCB05 true Project route acceptance; no production admission yet"]
fn generic_owned_identity_actual_project_routes() {
    let source = original();
    assert_eq!(source.len(), 262);
    assert_eq!(source.matches("id(move { d.n })").count(), 1);
    let explicit = source.replace("id(move { d.n })", "id<move () -> Int>(move { d.n })");
    let prebound = source.replace(
        "val f: move () -> Int = id(move { d.n })",
        "val payload: move () -> Int = move { d.n }\n        val f: move () -> Int = id(payload)",
    );
    let expression = explicit.replace(
        "fun <T> id(own x: T): T { return x }",
        "fun <T> id(own x: T): T = x",
    );
    for (name, body, ingress) in [
        (
            "rcb05-explicit",
            explicit.as_str(),
            "id<move () -> Int>(move { d.n })",
        ),
        ("rcb05-prebound", prebound.as_str(), "id(payload)"),
        (
            "rcb05-expression-body",
            expression.as_str(),
            "id<move () -> Int>(move { d.n })",
        ),
    ] {
        let (receipt, actual) = observe_actual_case(
            Case {
                name,
                original: body.as_bytes(),
                expected: EXPECTED,
            },
            "rcb05-ordinary-identity",
        );
        assert_eq!(receipt.admission, ProjectAdmission::Basic);
        let source = &receipt.entry_source_text;
        assert_eq!(&source[12..], body);
        let worker_start = source.find("fun <T> id(").unwrap();
        let worker_end = source.find("\nfun main()").unwrap();
        let [worker] = receipt
            .codegen
            .functions
            .iter()
            .filter(|row| {
                !row.synthetic_origin
                    && row.origin.source_id() == receipt.entry_source
                    && (row.origin.start(), row.origin.end()) == (worker_start, worker_end)
            })
            .collect::<Vec<_>>()[..]
        else {
            panic!("one actual specialized generic identity worker");
        };
        let [main] = receipt
            .codegen
            .functions
            .iter()
            .filter(|row| row.id == receipt.codegen.entry)
            .collect::<Vec<_>>()[..]
        else {
            panic!("actual main entry");
        };
        let worker_source = worker
            .source
            .as_ref()
            .expect("actual specialized worker source");
        let main_source = main.source.as_ref().expect("actual main source");
        assert_eq!(worker_source.role, ProjectSourceRole::Ordinary);
        assert_eq!(main_source.role, ProjectSourceRole::Ordinary);
        assert_eq!(
            main_source.callable,
            UnitCallableTarget::Declaration(receipt.entry_declaration)
        );
        assert_eq!(worker_source.source_unit, receipt.entry_source_unit);
        assert_eq!(worker_source.source_item, worker_source.owner_root);
        assert_eq!(worker_source.owner_span, worker.origin);
        assert_eq!(worker_source.lowering_span, worker.origin);
        assert_ne!(worker_source.callable, main_source.callable);
        assert!(matches!(
            worker_source.callable,
            UnitCallableTarget::Declaration(_)
        ));
        assert!(worker_source.lambda.is_none());
        assert!(worker_source.static_self.is_none());
        assert_eq!(worker_source.type_arguments.len(), 1);
        assert!(matches!(
            worker_source.callable_arguments.as_slice(),
            [(0, _)]
        ));
        let [call] = worker.incoming.as_slice() else {
            panic!("one actual owning worker ingress");
        };
        assert_eq!(call.caller, main.id);
        assert_eq!(call.role, IncomingRole::DirectCall);
        assert_eq!(call.origin.source_id(), receipt.entry_source);
        assert_eq!(&source[call.origin.start()..call.origin.end()], ingress);

        let lambda_start = source.find("move { d.n }").unwrap();
        let lambda_end = lambda_start + "move { d.n }".len();
        let [thunk] = receipt
            .codegen
            .functions
            .iter()
            .filter(|row| {
                row.source.as_ref().is_some_and(|identity| {
                    identity.source_unit == receipt.entry_source_unit
                        && identity.owner_root == main_source.owner_root
                        && identity.lambda.is_some_and(|(_, span)| {
                            span.source_id() == receipt.entry_source
                                && (span.start(), span.end()) == (lambda_start, lambda_end)
                        })
                })
            })
            .collect::<Vec<_>>()[..]
        else {
            panic!("one actual source-qualified closure thunk");
        };
        let thunk_source = thunk.source.as_ref().unwrap();
        assert_eq!(thunk_source.role, ProjectSourceRole::PlannedThunk);
        assert!(!thunk.synthetic_origin);
        assert_ne!(thunk.id, worker.id);
        assert_ne!(thunk.id, main.id);
        assert_eq!(thunk_source.source_token, main_source.source_token);
        assert_eq!(thunk_source.source_item, main_source.source_item);
        assert_eq!(thunk_source.callable, main_source.callable);
        assert_eq!(thunk_source.owner_span, main.origin);
        let (lambda, span) = thunk_source.lambda.unwrap();
        assert_eq!(lambda.source_unit(), receipt.entry_source_unit);
        assert_eq!(span, thunk.origin);
        assert_eq!(span, thunk_source.lowering_span);
        let [formation] = thunk.incoming.as_slice() else {
            panic!("one actual closure formation");
        };
        assert_eq!(formation.caller, main.id);
        assert_eq!(formation.role, IncomingRole::ClosureThunk);
        assert_eq!(formation.origin, span);
        for row in [main, worker, thunk] {
            assert_eq!(row.route, ProjectRoute::Refine);
            assert_eq!(actual.by_id[&physical(row)], Route::Refine);
        }
        // The existing resource deinit is separately observed; no new
        // deinit migration or all-Unit route claim is inferred from stdout.
        let [deinit] = receipt
            .codegen
            .functions
            .iter()
            .filter(|row| {
                row.source.as_ref().is_some_and(|identity| {
                    identity.role == ProjectSourceRole::Deinit
                        && identity.source_unit == receipt.entry_source_unit
                })
            })
            .collect::<Vec<_>>()[..]
        else {
            panic!("actual nominal resource deinit");
        };
        assert_ne!(deinit.id, main.id);
        assert_ne!(deinit.id, worker.id);
        assert_ne!(deinit.id, thunk.id);
        println!(
            "RCB05 actual verified deinit route {:?}",
            actual.by_id[&physical(deinit)]
        );
    }
}
