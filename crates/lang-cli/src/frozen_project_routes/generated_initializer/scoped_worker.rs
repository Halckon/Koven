//! Same-object source-qualified diagnostic of the existing opaque scoped worker.
//! No new production route and no changes to the original counted-allocation test.
use super::super::{Case, HEADER, Route, observe_actual_case, physical};
use lang_codegen::project_route_observation::{
    FunctionReceipt, IncomingRole, ProjectRoute, ProjectSourceRole, SourceEvidence,
};
use lang_frontend::{
    name_resolution::SourceUnitId,
    source::{SourceId, Span},
    type_checking::UnitCallableTarget,
};
use sha2::{Digest, Sha256};
use std::collections::BTreeSet;

const ORIGINAL: &str = include_str!(
    "../../../../lang-codegen/src/ssa/guarded_capture_unit_retirement_tests/invariant_action.rs"
);

fn sha(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

fn extract<'a>(text: &'a str, prefix: &str, suffix: &str) -> &'a str {
    assert_eq!(text.matches(prefix).count(), 1);
    text.split_once(prefix)
        .unwrap()
        .1
        .split_once(suffix)
        .unwrap()
        .0
}

fn range(text: &str, fragment: &str) -> Option<(usize, usize)> {
    let mut matches = text.match_indices(fragment);
    let (start, _) = matches.next()?;
    matches
        .next()
        .is_none()
        .then_some((start, start + fragment.len()))
}

fn exact(span: Span, source: SourceId, text: &str, fragment: &str) -> bool {
    span.source_id() == source && range(text, fragment) == Some((span.start(), span.end()))
}

// Locate the actual physical emission by its authenticated declaration,
// rather than by the observer's expected role or an emitted name.
fn body<'a>(
    row: &'a FunctionReceipt,
    unit: SourceUnitId,
    source: SourceId,
    text: &str,
    fragment: &str,
) -> Option<&'a SourceEvidence> {
    let evidence = row.source.as_ref()?;
    (!row.synthetic_origin
        && exact(row.origin, source, text, fragment)
        && evidence.source_unit == unit
        && evidence.source_item.source_unit() == unit
        && evidence.owner_root == evidence.source_item
        && evidence.owner_span == row.origin
        && evidence.lowering_span == row.origin
        && evidence.lambda.is_none()
        && matches!(evidence.callable, UnitCallableTarget::Declaration(_)))
    .then_some(evidence)
}

fn calls(
    target: &FunctionReceipt,
    caller: &FunctionReceipt,
    source: SourceId,
    text: &str,
    fragments: [&str; 2],
) -> bool {
    let [Some(first), Some(second)] = fragments.map(|fragment| range(text, fragment)) else {
        return false;
    };
    if first == second || target.id == caller.id || target.incoming.len() != 2 {
        return false;
    }
    let mut actual = BTreeSet::new();
    let mut instructions = BTreeSet::new();
    for edge in &target.incoming {
        if edge.caller != caller.id
            || edge.role != IncomingRole::DirectCall
            || edge.origin.source_id() != source
            || !instructions.insert(edge.instruction)
            || !actual.insert((edge.origin.start(), edge.origin.end()))
        {
            return false;
        }
    }
    actual == BTreeSet::from([first, second])
}

#[test]
#[ignore = "D10-R09 original scoped worker same-object Project observation"]
fn original_invariant_opaque_action_observes_actual_scoped_worker() {
    // Extract the original two constants without modifying their contents.
    // WORKER contains physical line breaks (no escaped characters); CALLERS
    // is a Rust raw string. The old native oracle remains mandatory.
    let worker = extract(ORIGINAL, "const WORKER: &str = \"", "\";");
    let callers = extract(ORIGINAL, "const CALLERS: &str = r#\"", "\"#;");
    let marker =
        "fn ordinary_invariant_opaque_action_carries_one_original_owner_across_the_real_header() {";
    assert_eq!(ORIGINAL.matches(marker).count(), 1);
    let native = ORIGINAL.split_once(marker).unwrap().1;
    let output = extract(native, "assert_success(&run, b\"", "\");");
    let expected: String = serde_json::from_str(&format!("\"{output}\"")).unwrap();
    let original = format!("{worker}{callers}");
    assert_eq!(worker.len(), 150);
    assert_eq!(original.len(), 672);
    assert_eq!(
        sha(original.as_bytes()),
        "09607899a64359d7e569a04de1133240535f8cbff590843c4c1702d28cd31945"
    );
    assert_eq!(
        sha(&[HEADER, original.as_bytes()].concat()),
        "9d3a31412ec4ef58c6a3e52e7dbc44662f3a771fbec28be63e83816801e5bd77"
    );
    assert_eq!(expected.as_bytes(), b"left\nright\nextra\n");
    assert_eq!(
        sha(expected.as_bytes()),
        "f1f7707039593a98d0497024fe0d7c039f01470def63fa8f167679e099c727f3"
    );
    let (receipt, inventory) = observe_actual_case(
        Case {
            name: "r09-invariant-opaque-action",
            original: original.as_bytes(),
            expected: expected.as_bytes(),
        },
        "r09-scoped-worker",
    );
    let text = &receipt.entry_source_text;
    assert_eq!(text.as_bytes(), &[HEADER, original.as_bytes()].concat());
    let source = receipt.entry_source;
    let unit = receipt.entry_source_unit;
    let (choose, main_suffix) = callers
        .strip_prefix('\n')
        .unwrap()
        .split_once("\nfun main()")
        .unwrap();
    let main_fragment = format!("fun main(){main_suffix}");
    let locate = |fragment| {
        let [row] = receipt
            .codegen
            .functions
            .iter()
            .filter(|row| body(row, unit, source, text, fragment).is_some())
            .collect::<Vec<_>>()[..]
        else {
            panic!(
                "one real declaration-backed emission: {fragment}; actual {:?}",
                inventory.counts
            )
        };
        row
    };
    let target = locate(worker);
    let caller = locate(choose);
    let entry = locate(&main_fragment);
    assert_eq!(entry.id, receipt.codegen.entry);
    let target_source = body(target, unit, source, text, worker).unwrap();
    let caller_source = body(caller, unit, source, text, choose).unwrap();
    let entry_source = body(entry, unit, source, text, &main_fragment).unwrap();
    assert_eq!(
        entry_source.callable,
        UnitCallableTarget::Declaration(receipt.entry_declaration)
    );
    assert_ne!(target_source.source_item, caller_source.source_item);
    assert_ne!(target_source.source_token, caller_source.source_token);
    assert_ne!(caller_source.source_item, entry_source.source_item);
    assert_ne!(caller_source.source_token, entry_source.source_token);
    assert_eq!(
        [target, caller, entry]
            .map(physical)
            .into_iter()
            .collect::<BTreeSet<_>>()
            .len(),
        3
    );
    assert!(calls(
        target,
        caller,
        source,
        text,
        ["run(left, flags)", "run(right, flags)"]
    ));
    assert!(calls(
        caller,
        entry,
        source,
        text,
        ["choose(true, empty)", "choose(false, many)"]
    ));

    // Authenticate the actual emitter role and report actual observed route,
    // rather than filling a presumed Refine row from a matching name.
    let classified = match target.route {
        ProjectRoute::Refine => Route::Refine,
        ProjectRoute::Compatibility => Route::Compatibility,
        ProjectRoute::LegacyNoRefineEntry => Route::LegacyNoRefineEntry,
        ProjectRoute::Unclassified => Route::Unclassified,
    };
    assert_eq!(inventory.by_id[&physical(target)], classified);
    println!(
        "r09-scoped-worker-authenticated worker={:?} caller={:?} entry={:?} source={:?} route={:?} inventory={:?}",
        physical(target),
        physical(caller),
        physical(entry),
        target_source,
        classified,
        inventory.counts
    );
    assert_eq!(
        target_source.role,
        ProjectSourceRole::ScopedWorker,
        "actual scoped role, not inferred from source or output"
    );
    assert_ne!(
        classified,
        Route::Unclassified,
        "missing actual route evidence"
    );

    // Independent source/edge mutations only, not new compilation or proof.
    assert!(body(caller, unit, source, text, worker).is_none());
    let mut wrong = (*target).clone();
    wrong.source.as_mut().unwrap().owner_root = caller_source.owner_root;
    assert!(body(&wrong, unit, source, text, worker).is_none());
    let mut wrong = (*target).clone();
    wrong.incoming[0].caller = entry.id;
    assert!(!calls(
        &wrong,
        caller,
        source,
        text,
        ["run(left, flags)", "run(right, flags)"]
    ));
    let mut duplicate = (*target).clone();
    duplicate.incoming[0].origin = duplicate.incoming[1].origin;
    assert!(!calls(
        &duplicate,
        caller,
        source,
        text,
        ["run(left, flags)", "run(right, flags)"]
    ));
}
