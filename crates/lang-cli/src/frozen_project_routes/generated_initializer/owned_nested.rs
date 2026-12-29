//! Actual Project route for the exact prior-thin owner carrier plus a driver.
//! This observes one existing route family, not a new owner/capture contract.
use super::super::{Case, HEADER, Route, observe_actual_case, physical};
use super::{evidence, exact_fragment};
use lang_codegen::project_route_observation::{
    FunctionReceipt, IncomingRole, ProjectRoute, ProjectSourceRole,
};
use lang_frontend::{source::SourceId, type_checking::UnitCallableTarget};
use sha2::{Digest, Sha256};
use std::collections::BTreeSet;

const ORIGINAL: &str = include_str!(
    "../../../../lang-codegen/src/ssa/refine/build/container_for/first_borrowed_rebind/owned_nested_loop/prior_thin/tests.rs"
);
const DRIVER: &str = "fun main(): Unit { val empty = listOf<Int>(); run(empty); val many = listOf(1, 2); run(many) }";

fn sha(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

fn fragment(text: &str, spelling: &str) -> Option<(usize, usize)> {
    let mut hits = text.match_indices(spelling);
    let (start, _) = hits.next()?;
    hits.next()
        .is_none()
        .then_some((start, start + spelling.len()))
}

fn caller_links(
    worker: &FunctionReceipt,
    caller: &FunctionReceipt,
    source: SourceId,
    text: &str,
) -> bool {
    let [Some(empty), Some(many)] =
        ["run(empty)", "run(many)"].map(|spelling| fragment(text, spelling))
    else {
        return false;
    };
    if empty == many || worker.id == caller.id || worker.incoming.len() != 2 {
        return false;
    }
    let mut observed = BTreeSet::new();
    let mut instructions = BTreeSet::new();
    for edge in &worker.incoming {
        if edge.caller != caller.id
            || edge.role != IncomingRole::DirectCall
            || edge.origin.source_id() != source
            || !instructions.insert(edge.instruction)
            || !observed.insert((edge.origin.start(), edge.origin.end()))
        {
            return false;
        }
    }
    observed == BTreeSet::from([empty, many])
}

#[test]
#[ignore = "D10-R09 original prior-thin body plus derived Project driver"]
fn original_prior_thin_owner_carrier_observes_actual_owned_nested() {
    // Decode the exact existing Rust string, including its authored newlines.
    // The original is a standalone Unit entry run, not a whole native fixture.
    const MARKER: &str = "const SOURCE: &str = \"";
    assert_eq!(ORIGINAL.matches(MARKER).count(), 1);
    let raw = ORIGINAL
        .split_once(MARKER)
        .unwrap()
        .1
        .split_once("\";")
        .unwrap()
        .0;
    let worker: String = serde_json::from_str(&format!("\"{raw}\"")).unwrap();
    assert_eq!(worker.len(), 170);
    assert_eq!(
        sha(worker.as_bytes()),
        "2fa90f8857763ee902b7e3c2f922f9ff83f2f252e860cb0d701aae71b719118c"
    );
    let source = format!("{worker}\n{DRIVER}");
    assert_eq!(source.len(), 265);
    assert_eq!(
        sha(source.as_bytes()),
        "77995c23d5f907ba07f0769adb8d142c8d968c7b0177d83c99d6cf26b442316f"
    );
    assert_eq!(
        sha(&[HEADER, source.as_bytes()].concat()),
        "1775b0b4ba03ce2f1f25a29364284dabc6486bbea64cc88c43a9b99c817b2b31"
    );
    // Both closures in the authored worker are silent. The derived driver
    // calls the zero- and two-iteration cases, without introducing effects.
    // Empty stdout and normal exit are reachability checks, NOT a memory
    // safety proof; retain both old exhaustive physical carrier oracles.
    let (receipt, inventory) = observe_actual_case(
        Case {
            name: "r09-prior-thin",
            original: source.as_bytes(),
            expected: b"",
        },
        "r09-owned-nested",
    );
    let text = &receipt.entry_source_text;
    assert_eq!(text.as_bytes(), &[HEADER, source.as_bytes()].concat());
    let source_id = receipt.entry_source;
    let select = |spelling| {
        let [row] = receipt
            .codegen
            .functions
            .iter()
            .filter(|row| {
                !row.synthetic_origin
                    && row.origin.source_id() == source_id
                    && fragment(text, spelling) == Some((row.origin.start(), row.origin.end()))
                    && row.source.as_ref().is_some_and(|source| {
                        source.source_unit == receipt.entry_source_unit
                            && source.source_item.source_unit() == receipt.entry_source_unit
                            && source.owner_root == source.source_item
                            && source.owner_span == row.origin
                            && source.lowering_span == row.origin
                            && source.lambda.is_none()
                            && matches!(source.callable, UnitCallableTarget::Declaration(_))
                    })
            })
            .collect::<Vec<_>>()[..]
        else {
            panic!(
                "one real declaration-backed source emission: {spelling}; actual {:?}",
                inventory.counts
            )
        };
        row
    };
    let target = select(worker.as_str());
    let entry = select(DRIVER);
    assert_eq!(entry.id, receipt.codegen.entry);
    let target_source = evidence(target);
    let entry_source = evidence(entry);
    assert_eq!(
        entry_source.callable,
        UnitCallableTarget::Declaration(receipt.entry_declaration)
    );
    assert_ne!(target_source.source_item, entry_source.source_item);
    assert_ne!(target_source.source_token, entry_source.source_token);
    exact_fragment(target_source.owner_span, source_id, text, &worker);
    exact_fragment(entry_source.owner_span, source_id, text, DRIVER);
    assert!(caller_links(target, entry, source_id, text));

    // Authenticate actual route completion and its physical role separately.
    // An unobserved source identity or missing receipt cannot be Refine.
    let route = match target.route {
        ProjectRoute::Refine => Route::Refine,
        ProjectRoute::Compatibility => Route::Compatibility,
        ProjectRoute::LegacyNoRefineEntry => Route::LegacyNoRefineEntry,
        ProjectRoute::Unclassified => Route::Unclassified,
    };
    assert_eq!(inventory.by_id[&physical(target)], route);
    println!(
        "r09-owned-nested-authenticated worker={:?} entry={:?} source={:?} route={:?} inventory={:?}",
        physical(target),
        physical(entry),
        target_source,
        route,
        inventory.counts
    );
    assert_eq!(target_source.role, ProjectSourceRole::OwnedNested);
    assert_ne!(route, Route::Unclassified, "missing actual completion");

    // Logical wrong-edge mutations over the same verified object only.
    let mut wrong = (*target).clone();
    wrong.incoming[0].caller = target.id;
    assert!(!caller_links(&wrong, entry, source_id, text));
    let mut duplicate = (*target).clone();
    duplicate.incoming[0].origin = duplicate.incoming[1].origin;
    assert!(!caller_links(&duplicate, entry, source_id, text));
    let mut wrong_instruction = (*target).clone();
    wrong_instruction.incoming[0].instruction = wrong_instruction.incoming[1].instruction;
    assert!(!caller_links(&wrong_instruction, entry, source_id, text));
}
