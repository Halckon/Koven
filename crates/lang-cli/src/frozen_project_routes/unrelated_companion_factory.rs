//! D10-R02: original unrelated-companion control, not the already-verified
//! p28 same-nominal factory.
use super::{Case, Route, observe_actual_case, physical};
use lang_codegen::project_route_observation::{
    FunctionReceipt, IncomingRole, ProjectRoute, ProjectSourceRole, SourceEvidence,
};
use lang_frontend::{
    name_resolution::SourceUnitId,
    source::{SourceId, Span},
    type_checking::UnitCallableTarget,
};

const CENSUS: &str = include_str!(
    "../../../lang-codegen/src/ssa/unit_lower/compatibility_census/companion_factory.rs"
);
const RESULT: &str = "class P(val x: Int)";
const QUALIFIER: &str = "class Q { companion { fun origin(): P = P(0) } }";
const MEMBER: &str = "fun origin(): P = P(0)";
const MAIN: &str =
    r#"fun main(): Unit { val p = Q.origin(); if (p.x == 0) { println("companion") } }"#;
const CALL: &str = "Q.origin()";

fn unique_range(text: &str, fragment: &str) -> Option<std::ops::Range<usize>> {
    let mut found = text.match_indices(fragment);
    let (start, _) = found.next()?;
    found
        .next()
        .is_none()
        .then_some(start..start + fragment.len())
}

fn exact(span: Span, id: SourceId, text: &str, fragment: &str) -> bool {
    span.source_id() == id && unique_range(text, fragment) == Some(span.start()..span.end())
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
        && source.owner_root == source.source_item
        && source.owner_span == row.origin
        && source.lowering_span == row.origin
        && source.lambda.is_none()
        && source.static_self.is_none()
        && source.type_arguments.is_empty()
        && source.callable_arguments.is_empty())
    .then_some(source)
}

fn companion_source<'a>(
    row: &'a FunctionReceipt,
    unit: SourceUnitId,
    id: SourceId,
    text: &str,
    authored_class: &str,
) -> Option<&'a SourceEvidence> {
    let source = ordinary_source(row, unit, id, text, MEMBER)?;
    let class = unique_range(text, authored_class)?;
    let UnitCallableTarget::Symbol(symbol) = source.callable else {
        return None;
    };
    (symbol.source_unit() == unit
        && class.start <= source.owner_span.start()
        && source.owner_span.end() <= class.end)
        .then_some(source)
}

fn linked(
    factory: &FunctionReceipt,
    main: &FunctionReceipt,
    id: SourceId,
    text: &str,
    call: &str,
) -> bool {
    factory.id != main.id
        && matches!(factory.incoming.as_slice(), [edge]
        if edge.caller == main.id
            && edge.role == IncomingRole::DirectCall
            && exact(edge.origin,id,text,call))
}

#[test]
#[ignore = "D10-R02 opt-in original unrelated-companion actual Project Refine migration"]
fn original_unrelated_companion_factory_observes_actual_refine() {
    let original = CENSUS
        .split_once("const OTHER: &str = r#\"")
        .unwrap()
        .1
        .split_once("\"#;")
        .unwrap()
        .0;
    // Original 149 B SHA-256 beace1a55f4689b45cae897b256247810a8bb4440ff56e3609e6cfc4ebf31c19.
    // Package header + original 161 B SHA-256 21c9d68d969851021f3e321ee314135d11a2fdcdafc84e6219c889c63035e115.
    // Expected 10 B SHA-256 29b816634bcb3a139e4570009ebb4cf949c512c6622fe7a19816303c655f636f.
    assert_eq!(original.len(), 149);
    let (receipt, actual) = observe_actual_case(
        Case {
            name: "unrelated-companion-factory",
            original: original.as_bytes(),
            expected: b"companion\n",
        },
        "unrelated-companion-factory",
    );
    let text = &receipt.entry_source_text;
    assert_eq!(text.len(), 161);
    assert_eq!(&text[12..], original);
    let id = receipt.entry_source;
    let unit = receipt.entry_source_unit;
    let [main] = receipt
        .codegen
        .functions
        .iter()
        .filter(|row| ordinary_source(row, unit, id, text, MAIN).is_some())
        .collect::<Vec<_>>()[..]
    else {
        panic!("one actual source-qualified entry")
    };
    let [factory] = receipt
        .codegen
        .functions
        .iter()
        .filter(|row| companion_source(row, unit, id, text, QUALIFIER).is_some())
        .collect::<Vec<_>>()[..]
    else {
        panic!("one actual Q-owned companion source with P result syntax")
    };
    let main_source = ordinary_source(main, unit, id, text, MAIN).unwrap();
    let factory_source = companion_source(factory, unit, id, text, QUALIFIER).unwrap();
    assert_eq!(main.id, receipt.codegen.entry);
    assert_ne!(main.id, factory.id);
    assert_eq!(
        main_source.callable,
        UnitCallableTarget::Declaration(receipt.entry_declaration)
    );
    assert_ne!(main_source.source_token, factory_source.source_token);
    assert!(linked(factory, main, id, text, CALL));
    assert!(
        actual
            .by_id
            .values()
            .all(|route| matches!(route, Route::Refine | Route::Compatibility)),
        "unexpected legacy/unclassified physical row: {:?}",
        actual.counts
    );

    // ca048 authenticated both old Compatibility bodies. The new factory and
    // qualified caller each have a separate exact nomination and route check.
    for row in [main, factory] {
        assert_eq!(
            row.route,
            ProjectRoute::Refine,
            "actual route changed: {:?}",
            actual.counts
        );
        assert_eq!(actual.by_id[&physical(row)], Route::Refine);
    }

    // The result classifier P is not the authored owner Q. Do not authenticate
    // an unrelated member just because its name or result type appears to match.
    assert!(companion_source(factory, unit, id, text, RESULT).is_none());
    assert!(!linked(factory, main, id, text, "P.origin()"));
    let mut wrong_target = (*factory).clone();
    wrong_target.source.as_mut().unwrap().callable = main_source.callable;
    assert!(companion_source(&wrong_target, unit, id, text, QUALIFIER).is_none());
    let mut wrong_owner = (*factory).clone();
    wrong_owner.source.as_mut().unwrap().owner_root = main_source.owner_root;
    wrong_owner.source.as_mut().unwrap().owner_span = main_source.owner_span;
    assert!(companion_source(&wrong_owner, unit, id, text, QUALIFIER).is_none());
    let mut wrong_caller = (*factory).clone();
    wrong_caller.incoming[0].caller = factory.id;
    assert!(!linked(&wrong_caller, main, id, text, CALL));
    println!(
        "unrelated-companion-authenticated main={:?} factory={:?} actual={:?}",
        physical(main),
        physical(factory),
        actual.counts
    );
}
