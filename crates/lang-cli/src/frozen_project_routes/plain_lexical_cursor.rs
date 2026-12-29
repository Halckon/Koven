//! SPEC-1493 / BR-X02: same one real Project object and published executable
//! for the already verified exact lexical borrow chain followed by cursor.
use super::{Case, HEADER, ProjectAdmission, Route, observe_actual_case, physical};
use lang_codegen::project_route_observation::{FunctionReceipt, IncomingRole, ProjectSourceRole};
use lang_frontend::{source::SourceId, type_checking::UnitCallableTarget};
use sha2::{Digest, Sha256};

const TEST: &str = include_str!("../../tests/borrow_cursor_cli/plain_alias_probe.rs");
const EXPECTED: &[u8] = b"9\n1\n2\nconsumed\n";
const CONSUME: &str = r#"fun consume(own list: Chain): Unit { println("consumed") }"#;

fn fixture() -> &'static str {
    const MARKER: &str = "const SOURCE: &str = r#\"";
    assert_eq!(TEST.matches(MARKER).count(), 1);
    TEST.split_once(MARKER)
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

fn linked(consume: &FunctionReceipt, main: &FunctionReceipt, source: SourceId, app: &str) -> bool {
    const CALL: &str = "consume(list)";
    let [edge] = consume.incoming.as_slice() else {
        return false;
    };
    let [start] = app
        .match_indices(CALL)
        .map(|(start, _)| start)
        .collect::<Vec<_>>()[..]
    else {
        return false;
    };
    edge.role == IncomingRole::DirectCall
        && edge.caller == main.id
        && consume.id != main.id
        && edge.origin.source_id() == source
        && edge.origin.start() == start
        && edge.origin.end() == start + CALL.len()
}

#[test]
#[ignore = "SPEC-1493 original lexical chain + cursor; same-object Project route acceptance"]
fn plain_lexical_cursor_observes_actual_project_entry_and_owned_consumer() {
    let body = fixture();
    assert_eq!(body.len(), 521);
    assert_eq!(
        sha(body.as_bytes()),
        "2bd9bd84721631153d8755295d791d779e09be2f001bddffd665023c5670936f"
    );
    assert_eq!(
        sha(&[HEADER, body.as_bytes()].concat()),
        "3ba0d21c15732cddadde72c0bcc7deb071fc5b97cfeb0f582b3eb27aa321a5c7"
    );
    assert_eq!(
        sha(EXPECTED),
        "5edd79e0271b871e24cfd411723996e64f1426187bd906f1cd9bd659760fb40a"
    );
    let (receipt, actual) = observe_actual_case(
        Case {
            name: "spec1493-plain-lexical-cursor",
            original: body.as_bytes(),
            expected: EXPECTED,
        },
        "plain-lexical-cursor-project",
    );
    assert_eq!(
        receipt.admission,
        ProjectAdmission::Basic,
        "ordinary Unit, not prepared route"
    );
    let app = receipt.entry_source_text.as_str();
    let source = receipt.entry_source;
    let qualified = |fragment: &str| {
        let [start] = app
            .match_indices(fragment)
            .map(|(start, _)| start)
            .collect::<Vec<_>>()[..]
        else {
            panic!("one exact authored fragment")
        };
        let [row] = receipt
            .codegen
            .functions
            .iter()
            .filter(|row| {
                !row.synthetic_origin
                    && row.origin.source_id() == source
                    && row.origin.start() == start
                    && row.origin.end() == start + fragment.len()
            })
            .collect::<Vec<_>>()[..]
        else {
            panic!("one actual ordinary physical function: {fragment}")
        };
        let evidence = row.source.as_ref().expect("actual source-plan identity");
        assert_eq!(evidence.source_unit, receipt.entry_source_unit);
        assert_eq!(evidence.source_item, evidence.owner_root);
        assert_eq!(evidence.owner_span, row.origin);
        assert_eq!(evidence.lowering_span, row.origin);
        assert_eq!(evidence.role, ProjectSourceRole::Ordinary);
        assert!(
            evidence.lambda.is_none()
                && evidence.type_arguments.is_empty()
                && evidence.callable_arguments.is_empty()
        );
        assert!(evidence.static_self.is_none());
        assert!(matches!(
            evidence.callable,
            UnitCallableTarget::Declaration(_)
        ));
        row
    };
    let main_fragment = body[body.find("fun main(): Unit").unwrap()..].trim_end();
    let main = qualified(main_fragment);
    let consume = qualified(CONSUME);
    assert_eq!(main.id, receipt.codegen.entry);
    assert_eq!(
        main.source.as_ref().unwrap().callable,
        UnitCallableTarget::Declaration(receipt.entry_declaration)
    );
    assert_ne!(
        main.source.as_ref().unwrap().callable,
        consume.source.as_ref().unwrap().callable
    );
    assert!(
        linked(consume, main, source, app),
        "actual authored owning call from main"
    );
    assert!(
        !linked(main, consume, source, app),
        "swapping physical caller and consumer cannot certify ingress"
    );
    // Mutate the observer's copied incoming evidence, never the actual object.
    let mut wrong = (*consume).clone();
    wrong.incoming[0].origin = main.origin;
    assert!(!linked(&wrong, main, source, app));
    let mut wrong = (*consume).clone();
    wrong.incoming[0].role = IncomingRole::FunctionAddress;
    assert!(!linked(&wrong, main, source, app));
    for row in [main, consume] {
        assert_eq!(
            actual.by_id[&physical(row)],
            Route::Refine,
            "actual ordinary source route"
        );
    }
    assert!(
        actual.by_id.values().all(|route| *route == Route::Refine),
        "no unidentified emitted function: {:?}",
        actual.counts
    );
}
