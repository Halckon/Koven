//! D10-R03: exact old non-scalar signature bodies, each with a derived
//! executable driver. The old functions were standalone f entry probes.
use super::{Case, Route, observe_actual_case, physical};
use lang_codegen::project_route_observation::{
    FunctionReceipt, IncomingRole, ProjectRoute, ProjectSourceRole, SourceEvidence,
};
use lang_frontend::{
    name_resolution::SourceUnitId,
    source::{SourceId, Span},
    type_checking::UnitCallableTarget,
};
use std::collections::BTreeSet;

const LOOP: &str =
    include_str!("../../../lang-codegen/src/ssa/refine_subset_tests/scalar/bare_loop.rs");
const COMPOUND: &str =
    include_str!("../../../lang-codegen/src/ssa/refine_subset_tests/scalar/local_compound.rs");

fn original_function(file: &str, selector: &str) -> String {
    let original = file.split_once(selector).unwrap().1;
    let body = original
        .split_once("const BODY: &str = \"")
        .unwrap()
        .1
        .split_once("\";")
        .unwrap()
        .0;
    let template = original
        .split_once("let non_scalar = format!(\"")
        .unwrap()
        .1
        .split_once("\");")
        .unwrap()
        .0;
    assert_eq!(template.matches("{BODY}").count(), 1);
    template
        .replace("{BODY}", body)
        .replace("{{", "{")
        .replace("}}", "}")
}

fn range(text: &str, fragment: &str) -> Option<(usize, usize)> {
    let mut hits = text.match_indices(fragment);
    let (start, _) = hits.next()?;
    hits.next()
        .is_none()
        .then_some((start, start + fragment.len()))
}

fn exact(span: Span, id: SourceId, text: &str, fragment: &str) -> bool {
    span.source_id() == id && range(text, fragment) == Some((span.start(), span.end()))
}

fn source<'a>(
    row: &'a FunctionReceipt,
    unit: SourceUnitId,
    id: SourceId,
    text: &str,
    fragment: &str,
) -> Option<&'a SourceEvidence> {
    let evidence = row.source.as_ref()?;
    (!row.synthetic_origin
        && exact(row.origin, id, text, fragment)
        && evidence.role == ProjectSourceRole::Ordinary
        && evidence.source_unit == unit
        && evidence.source_item.source_unit() == unit
        && evidence.owner_root == evidence.source_item
        && evidence.owner_span == row.origin
        && evidence.lowering_span == row.origin
        && evidence.lambda.is_none()
        && matches!(evidence.callable, UnitCallableTarget::Declaration(_)))
    .then_some(evidence)
}

fn linked(
    target: &FunctionReceipt,
    caller: &FunctionReceipt,
    id: SourceId,
    text: &str,
    calls: [&str; 2],
) -> bool {
    let [Some(first), Some(second)] = calls.map(|fragment| range(text, fragment)) else {
        return false;
    };
    let expected = BTreeSet::from([first, second]);
    if expected.len() != 2 || target.incoming.len() != 2 || target.id == caller.id {
        return false;
    }
    let mut actual = BTreeSet::new();
    for edge in &target.incoming {
        if edge.caller != caller.id
            || edge.role != IncomingRole::DirectCall
            || edge.origin.source_id() != id
            || !actual.insert((edge.origin.start(), edge.origin.end()))
        {
            return false;
        }
    }
    actual == expected
}

fn observe(
    name: &'static str,
    original: &str,
    driver: &str,
    calls: [&str; 2],
    expected_source_bytes: usize,
) {
    // Preserve f byte-for-byte. The appended main is a derived caller based
    // on the old scalar-only native driver, with only the required extra
    // Borrow String argument; this is not a historical whole native fixture.
    let raw = format!("{original}\n{driver}");
    assert_eq!(raw.len(), expected_source_bytes);
    let (receipt, actual) = observe_actual_case(
        Case {
            name,
            original: raw.as_bytes(),
            expected: b"ok\n",
        },
        "non-scalar-signature",
    );
    let text = &receipt.entry_source_text;
    assert_eq!(&text[12..], raw);
    let id = receipt.entry_source;
    let unit = receipt.entry_source_unit;
    let locate = |fragment| {
        let [row] = receipt
            .codegen
            .functions
            .iter()
            .filter(|row| source(row, unit, id, text, fragment).is_some())
            .collect::<Vec<_>>()[..]
        else {
            panic!("one actual ordinary source {fragment}")
        };
        row
    };
    let main = locate(driver);
    let target = locate(original);
    let main_source = source(main, unit, id, text, driver).unwrap();
    let target_source = source(target, unit, id, text, original).unwrap();
    assert_eq!(main.id, receipt.codegen.entry);
    assert_eq!(
        main_source.callable,
        UnitCallableTarget::Declaration(receipt.entry_declaration)
    );
    assert_ne!(main_source.callable, target_source.callable);
    assert_ne!(main_source.source_token, target_source.source_token);
    assert!(linked(target, main, id, text, calls));
    assert!(
        actual
            .by_id
            .values()
            .all(|route| matches!(route, Route::Refine | Route::Compatibility)),
        "actual legacy/unclassified route: {:?}",
        actual.counts
    );
    // Both original ordinary caller and non-scalar helper now use Refine.
    assert_eq!(
        target.route,
        ProjectRoute::Refine,
        "actual route: {:?}",
        actual.counts
    );
    assert_eq!(actual.by_id[&physical(target)], Route::Refine);
    assert_eq!(main.route, ProjectRoute::Refine);
    assert_eq!(actual.by_id[&physical(main)], Route::Refine);

    // Negative tests of this source/call oracle only, no additional lowering.
    assert!(source(main, unit, id, text, original).is_none());
    let mut wrong_source = (*target).clone();
    wrong_source.origin = main.origin;
    assert!(source(&wrong_source, unit, id, text, original).is_none());
    let mut wrong_caller = (*target).clone();
    wrong_caller.incoming[0].caller = target.id;
    assert!(!linked(&wrong_caller, main, id, text, calls));
    let mut duplicated_call = (*target).clone();
    duplicated_call.incoming[0].origin = duplicated_call.incoming[1].origin;
    assert!(!linked(&duplicated_call, main, id, text, calls));
    println!(
        "non-scalar-signature-authenticated {name} main={:?} target={:?} actual={:?}",
        physical(main),
        physical(target),
        actual.counts
    );
}

#[test]
#[ignore = "D10-R03 opt-in actual Project route of the exact old non-scalar local compound body"]
fn original_unused_shared_compound_observes_actual_refine() {
    let original = original_function(
        COMPOUND,
        "fn ordinary_local_compound_assignment_does_not_require_a_refine_anchor() {",
    );
    // Historical f 76 B d3be8af659f9695a0ccbeb977a838637af2e5f4294c8abefd1a54621b94856bb.
    // Derived executable source 154 B 4447afcea612a6fd062280308ff86ce391ac643a8e6461f330a783a85196a93b.
    // Packaged source 166 B c84ccace55980cb419aa86aa48d0cee43f2810fc06d83a299e572ee92f0d9b7a.
    assert_eq!(original.len(), 76);
    observe(
        "unused-shared-compound",
        &original,
        r#"fun main(): Unit { if (f(4, "a") == 5 && f(-1, "b") == 0) { println("ok") } }"#,
        [r#"f(4, "a")"#, r#"f(-1, "b")"#],
        154,
    );
}

#[test]
#[ignore = "D10-R03 opt-in actual Project route of the exact old non-scalar bare loop body"]
fn original_unused_shared_loop_observes_actual_refine() {
    let original = original_function(
        LOOP,
        "fn ordinary_scalar_bare_loop_routes_without_nullable_anchor() {",
    );
    // Historical f 107 B da213adbe09087a4893f7261d5fef31905f5b7a71734ce3a8eb57392ec448acc.
    // Derived executable source 184 B 3ae6c4839b14e516dae3d5520a6b9e7f6795c0a1759cda42acbdaa9fe9acaf3c.
    // Packaged source 196 B fa9f6227403d5984d83da990be3826134d448f0c8d15aa9284e38e4ac42da4b1.
    assert_eq!(original.len(), 107);
    observe(
        "unused-shared-loop",
        &original,
        r#"fun main(): Unit { if (f(5, "a") == 5 && f(0, "b") == 1) { println("ok") } }"#,
        [r#"f(5, "a")"#, r#"f(0, "b")"#],
        184,
    );
}
