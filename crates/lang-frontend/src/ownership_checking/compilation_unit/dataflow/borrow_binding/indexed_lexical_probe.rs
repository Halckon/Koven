//! Historical BR-X04 lexical acquisition and retirement experiment.
//! The separate opt-in actual Checker and planner must agree
//! before this private test returns a usable handoff; no public SSA authority.
mod handoff;
use super::super::{Checker, State};
use crate::ownership_checking::{
    BorrowBindingFact, BorrowBindingStorage, CompilationUnitOwnership, OwnershipCheckingError,
    UnitDropPoint, UnitDropTarget, UnitIterationCleanupAction, UnitLoanAction, UnitLoanTarget,
};
#[cfg(all(test, feature = "loan-observation-test-support"))]
use crate::parser::VariableKind;
#[cfg(feature = "loan-observation-test-support")]
use crate::type_checking::{
    UnitAggregateProjectionDescriptor, UnitElementPlaceDescriptor, UnitItemId, UnitStatementId,
};
use crate::{
    ast::ExpressionId,
    name_resolution::{SourceUnitInput, UnitSymbolId, ValidatedCompilationUnitNames},
    parser::NameMarker,
    source::{SourceMap, Span},
    type_checking::{
        TypeEnvironment, UnitAggregateProjectionReceiver, UnitExpressionId,
        ValidatedCompilationUnitTypes,
    },
};
#[cfg(test)]
use crate::{ownership_checking::UnitLoweringFacts, parser::Item};
#[cfg(feature = "loan-observation-test-support")]
pub use handoff::{
    Brx04PrivateProjection, with_brx04_private_lowering_facts, with_brx04_private_projection,
};
use std::{cell::RefCell, collections::BTreeMap, sync::Arc};

struct ProbeInputs<'a, 'parsed> {
    sources: &'a SourceMap,
    inputs: &'a [SourceUnitInput<'parsed>],
    names: &'a ValidatedCompilationUnitNames,
    typed: &'a ValidatedCompilationUnitTypes,
    environment: &'a TypeEnvironment,
}
type Observation = (Span, Option<Candidate>);
use super::indexed_lexical::{Candidate, Index, Unique, candidate, committed_matches, unique};

struct Watch {
    index: Index,
    enabled: bool,
    observations: Vec<Observation>,
    committed: Unique<UnitExpressionId, Candidate>,
    planned_addresses: Unique<UnitExpressionId, ExpressionId>,
    product_owner: Option<Arc<()>>,
}
thread_local! {
    static WATCH: RefCell<Option<Watch>> = const { RefCell::new(None) };
}
fn capture_inputs(
    probe: &ProbeInputs<'_, '_>,
    enabled: bool,
    duplicate_field: Option<UnitExpressionId>,
) -> Result<(CompilationUnitOwnership, Watch), OwnershipCheckingError> {
    struct Reset;
    impl Drop for Reset {
        fn drop(&mut self) {
            WATCH.with(|slot| {
                slot.borrow_mut().take();
            });
        }
    }
    let mut index = Index::new(probe.typed.types(), probe.names.names(), probe.inputs);
    // The only negative injection is a duplicate of an actual typed field
    // row, before the analysis starts. No caller controls the analyzed or
    // returned product; the same invocation both records and owns the tape.
    if let Some(leaf) = duplicate_field {
        let field = index.fields.get(&leaf).copied().flatten().unwrap();
        unique(&mut index.fields, leaf, field);
        unique(&mut index.fields, leaf, field);
        assert_eq!(index.fields.get(&leaf), Some(&None));
    }
    WATCH.with(|slot| {
        assert!(
            slot.borrow_mut()
                .replace(Watch {
                    index,
                    enabled,
                    observations: Vec::new(),
                    committed: BTreeMap::new(),
                    planned_addresses: BTreeMap::new(),
                    product_owner: None,
                })
                .is_none()
        )
    });
    let _reset = Reset;
    let result = crate::ownership_checking::check_compilation_unit_ownership(
        probe.sources,
        probe.inputs,
        probe.names,
        probe.environment,
        probe.typed,
    )?;
    let mut observed = WATCH.with(|slot| slot.borrow_mut().take().unwrap());
    observed.product_owner = Some(result.mixed_loop_analysis_owner().clone());
    Ok((result, observed))
}

#[cfg(test)]
fn capture(
    fixture: &Fixture,
    enabled: bool,
    duplicate_field: Option<UnitExpressionId>,
) -> (CompilationUnitOwnership, Watch) {
    let inputs = fixture.inputs();
    capture_inputs(
        &ProbeInputs {
            sources: &fixture.sources,
            inputs: &inputs,
            names: &fixture.names,
            typed: &fixture.typed,
            environment: &fixture.environment,
        },
        enabled,
        duplicate_field,
    )
    .unwrap()
}

pub(super) fn watching(checker: &Checker<'_>) -> bool {
    WATCH.with(|slot| {
        slot.borrow()
            .as_ref()
            .is_some_and(|watch| Arc::ptr_eq(&watch.index.analysis, checker.typed.analysis_owner()))
    })
}

// Actual checker acquisition; only a scoped test may select the narrow lane.
pub(super) fn observe(
    checker: &Checker<'_>,
    name: NameMarker,
    initializer: ExpressionId,
    marker: Span,
    state: &State,
) -> Option<Candidate> {
    WATCH.with(|slot| {
        let mut slot = slot.borrow_mut();
        let watch = slot.as_mut()?;
        if !Arc::ptr_eq(&watch.index.analysis, checker.typed.analysis_owner()) {
            return None;
        }
        let selected = candidate(checker, &watch.index, name, initializer, state);
        watch.observations.push((marker, selected));
        watch.enabled.then_some(selected).flatten()
    })
}

// Reuse the normal binder's actual Shared root acquisition. Record only an
// exact matching live loan and actual fact; no reconstruction from expected
// source or manipulation of diagnostic/deferred tables.
pub(super) fn committed(
    checker: &Checker<'_>,
    selected: Candidate,
    fact: &BorrowBindingFact<UnitExpressionId, UnitSymbolId, UnitLoanTarget>,
    state: &State,
) {
    if !committed_matches(selected, fact, state) {
        return;
    }
    WATCH.with(|slot| {
        let mut slot = slot.borrow_mut();
        if let Some(watch) = slot.as_mut()
            && watch.enabled
            && Arc::ptr_eq(&watch.index.analysis, checker.typed.analysis_owner())
        {
            unique(&mut watch.committed, selected.initializer, selected);
        }
    });
}

// Only the exact committed actual binding authorizes the one address in
// liveness and the cleanup planner. No generic element-field read permission.
pub(in crate::ownership_checking::compilation_unit::dataflow) fn address(
    checker: &Checker<'_>,
    expression: UnitExpressionId,
) -> Option<ExpressionId> {
    WATCH.with(|slot| {
        let slot = slot.borrow();
        let watch = slot.as_ref()?;
        if !watch.enabled
            || !Arc::ptr_eq(&watch.index.analysis, checker.typed.analysis_owner())
            || expression.source_unit() != checker.source_unit
        {
            return None;
        }
        let chosen = watch.committed.get(&expression)?.as_ref()?;
        Some(chosen.address.expression().expression())
    })
}

// A successful traversal of the actual indexed place, distinct from merely
// classifying its authored descriptor. This is still not an executed bounds
// check; that obligation belongs to the later physical ContainerElementPlace.
pub(in crate::ownership_checking::compilation_unit::dataflow) fn planner_completed_address(
    checker: &Checker<'_>,
    expression: UnitExpressionId,
    address: ExpressionId,
) {
    WATCH.with(|slot| {
        let mut slot = slot.borrow_mut();
        if let Some(watch) = slot.as_mut()
            && watch.enabled
            && Arc::ptr_eq(&watch.index.analysis, checker.typed.analysis_owner())
            && expression.source_unit() == checker.source_unit
            && watch
                .committed
                .get(&expression)
                .and_then(Option::as_ref)
                .is_some_and(|site| site.address.expression().expression() == address)
        {
            unique(&mut watch.planned_addresses, expression, address);
        }
    });
}

#[cfg(test)]
use super::super::super::formed_tests::Fixture;
#[cfg(test)]
const ORIGINAL: &str = r#"class Leaf(val label: String)
class Holder(val nested: Leaf, var target: Int)
fun exercise(): Unit {
    val source = listOf(Holder(Leaf("kept"), 0))
    borrow val live = source[0].nested.label
    println(live)
}
fun main(): Unit { exercise() }
"#;

#[cfg(test)]
fn fixture_for(text: &str, split: bool) -> Fixture {
    if split {
        let (classes, tail) = text.split_once("fun exercise").unwrap();
        let (worker, entry) = tail.split_once("fun main").unwrap();
        let classes = format!("package app\n{classes}");
        let worker = format!("package app\nfun exercise{worker}");
        let entry = format!("package app\nfun main{entry}");
        Fixture::new(&[
            ("app/Entry.ko", &entry),
            ("app/Work.ko", &worker),
            ("app/Holder.ko", &classes),
        ])
    } else {
        Fixture::new(&[("main.ko", text)])
    }
}

#[cfg(test)]
fn inspect(text: &str, split: bool, expected: Option<u32>) {
    let fixture = fixture_for(text, split);
    let (product, watch) = capture(&fixture, false, None);
    assert!(watch.committed.is_empty());
    let observations = watch.observations;
    let [(marker, observed)] = observations.as_slice() else {
        panic!("one actual lexical binding: {observations:?}");
    };
    let code = crate::diagnostic::codes::catalog()
        .unwrap()
        .resolve(crate::diagnostic::codes::INVALID_BORROW_CONTRACT)
        .unwrap();
    assert!(
        product
            .diagnostics()
            .iter()
            .any(|row| row.code() == code && row.primary_span() == *marker),
        "disabled private observer stable-place refusal remains: {:?}",
        product.diagnostics()
    );
    assert!(
        product.borrow_results().bindings().is_empty(),
        "no published binding from the dormant check"
    );
    assert!(product.validate().is_err());
    assert_eq!(observed.map(|row| row.index), expected);
    if let Some(proof) = observed {
        let file = usize::from(split);
        assert_eq!(
            proof.conflicting_move_control,
            text.contains("val moved = source")
        );
        assert_eq!(proof.owner, fixture.local(file, "source"));
        assert_eq!(proof.binding, fixture.local(file, "live"));
        let id = |text| UnitExpressionId::new(fixture.source(file), fixture.expression(file, text));
        assert_eq!(proof.formation, id("listOf(Holder(Leaf(\"kept\"), 0))"));
        assert_eq!(
            proof.initializer,
            id(if proof.index == 0 {
                "source[0].nested.label"
            } else {
                "source[1].nested.label"
            })
        );
        assert_eq!(
            proof.address.expression(),
            id(if proof.index == 0 {
                "source[0]"
            } else {
                "source[1]"
            })
        );
        assert_eq!(
            proof.fields[0].expression(),
            id(if proof.index == 0 {
                "source[0].nested"
            } else {
                "source[1].nested"
            })
        );
        assert_eq!(proof.fields[1].expression(), proof.initializer);
        assert_eq!(proof.function.source_unit(), fixture.source(file));
        assert_eq!(
            proof.fields[0].field(),
            fixture.symbol(if split { 2 } else { 0 }, "nested")
        );
        assert_eq!(
            proof.fields[1].field(),
            fixture.symbol(if split { 2 } else { 0 }, "label")
        );
    }
}

#[test]
fn brx04_observes_actual_lexical_acquisition_without_publication() {
    for split in [false, true] {
        inspect(ORIGINAL, split, Some(0));
        inspect(&ORIGINAL.replace("source[0]", "source[1]"), split, Some(1));
        // The move is intentionally before the last use. In this disabled
        // private observation L0162 masks L0135; the actual ordinary
        // and enabled private loan-conflict controls are separate.
        inspect(
            &ORIGINAL.replace(
                "    println(live)",
                "    val moved = source\n    println(live)",
            ),
            split,
            Some(0),
        );
    }
}

#[test]
fn brx04_source_observation_refuses_adjacent_unapproved_shapes() {
    let mutation = ORIGINAL.replace("val source =", "var source =").replace(
        "    println(live)",
        "    source = listOf(Holder(Leaf(\"changed\"), 0))\n    println(live)",
    );
    let fingerprint = mutation.bytes().fold(0xcbf29ce484222325u64, |hash, byte| {
        (hash ^ u64::from(byte)).wrapping_mul(0x100000001b3)
    });
    assert_eq!(mutation.len(), 295);
    assert_eq!(fingerprint, 0x352e66d48d9b9200);
    for split in [false, true] {
        for source in [
            ORIGINAL.replace("val source =", "var source ="),
            ORIGINAL.replace("source[0]", "source[0 + 0]"),
            ORIGINAL.replace(
                "class Holder(val nested: Leaf, var target: Int)",
                "class Holder<T>(val nested: Leaf, var target: T)",
            ),
            ORIGINAL.replace("class Holder(val nested:", "class Holder(var nested:"),
            ORIGINAL.replace(
                "class Leaf(val label: String)",
                "class Leaf(val label: String) { deinit() {} }",
            ),
            ORIGINAL.replace("val source =", "var source =").replace(
                "    println(live)",
                "    source = listOf(Holder(Leaf(\"changed\"), 0))\n    println(live)",
            ),
        ] {
            inspect(&source, split, None);
            let fixture = fixture_for(&source, split);
            let (product, watch) = capture(&fixture, true, None);
            assert!(watch.committed.is_empty());
            let [(marker, None)] = watch.observations.as_slice() else {
                panic!("actual adjacent acquisition remains refused");
            };
            let old = crate::diagnostic::codes::catalog()
                .unwrap()
                .resolve(crate::diagnostic::codes::INVALID_BORROW_CONTRACT)
                .unwrap();
            assert!(
                product
                    .diagnostics()
                    .iter()
                    .any(|row| row.code() == old && row.primary_span() == *marker)
            );
            assert!(product.validate().is_err());
            let ordinary = fixture.shared();
            assert!(
                ordinary
                    .diagnostics()
                    .iter()
                    .any(|row| row.code() == old && row.primary_span() == *marker),
                "ordinary adjacent rejection: {:?}",
                ordinary.diagnostics()
            );
            assert!(ordinary.indexed_lexical_borrows.is_empty());
            assert!(ordinary.validate().is_err());
        }
    }
}

#[cfg(test)]
fn one_committed(watch: &Watch) -> Candidate {
    let [(_, Some(observed))] = watch.observations.as_slice() else {
        panic!("one real selected acquisition");
    };
    let mut registered = watch.committed.values();
    assert_eq!(registered.next(), Some(&Some(*observed)));
    assert!(registered.next().is_none());
    *observed
}

#[test]
fn brx04_private_actual_loan_and_retirement_keep_exact_source_root() {
    for split in [false, true] {
        for index in [0, 1] {
            let text = ORIGINAL.replace("source[0]", &format!("source[{index}]"));
            let fixture = fixture_for(&text, split);
            let (product, watch) = capture(&fixture, true, None);
            let proof = one_committed(&watch);
            assert_eq!(proof.index, index);
            assert!(!proof.conflicting_move_control);
            assert!(
                product.diagnostics().is_empty(),
                "{:?}",
                product.diagnostics()
            );
            assert!(product.deferred().is_empty(), "{:?}", product.deferred());
            let [binding] = product.borrow_results().bindings() else {
                panic!("one actual borrow binding");
            };
            assert_eq!(binding.binding(), proof.binding);
            assert_eq!(binding.initializer(), proof.initializer);
            assert!(
                matches!(binding.origin(), UnitLoanTarget::Place(place) if place.is_root() && place.root() == proof.owner)
            );
            assert_eq!(binding.storage(), BorrowBindingStorage::BorrowedStorage);
            assert!(binding.parent().is_none() && binding.source_loan().is_none());
            let [end] = product.borrow_results().ends() else {
                panic!("one actual retirement");
            };
            assert_eq!(end.binding(), proof.binding);
            assert_eq!(end.point(), UnitDropPoint::AfterStatement(proof.output));
            let [drop] = product
                .drops()
                .iter()
                .filter(|row| row.target() == UnitDropTarget::Named(proof.owner))
                .collect::<Vec<_>>()[..]
            else {
                panic!("one actual root drop");
            };
            assert_eq!(drop.point(), end.point());
            assert!(!drop.is_conditional_temporary());
            let source_row = fixture.names.names().source_units()
                [proof.owner.source_unit().index()]
            .resolution();
            let owner_name = source_row.symbols()[proof.owner.symbol().index()].span();
            assert_eq!(drop.value_origin(), owner_name);
            assert!(product.formed_owned_locals().contains(&proof.owner));
            let source = product
                .loan_action_observations()
                .iter()
                .filter(|row| row.source() == proof.owner.source_unit())
                .collect::<Vec<_>>();
            let [source] = source.as_slice() else {
                panic!("one actual source action catalog");
            };
            let end_indices = source
                .actions()
                .iter()
                .enumerate()
                .filter_map(|(i, row)| {
                    matches!(row, UnitLoanAction::BorrowBindingEnd(actual) if actual==end)
                        .then_some(i)
                })
                .collect::<Vec<_>>();
            let drop_indices = source.actions().iter().enumerate().filter_map(|(i,row)| matches!(row, UnitLoanAction::Cleanup { point, action: UnitIterationCleanupAction::Drop(actual) } if *point == end.point() && actual == drop).then_some(i)).collect::<Vec<_>>();
            let ([end_index], [drop_index]) = (end_indices.as_slice(), drop_indices.as_slice())
            else {
                panic!("unique actual retirement and owner cleanup actions");
            };
            assert!(end_index < drop_index);
            assert!(product.clone().validate().is_ok());
            // The old feature-only acquisition remains isolated; the explicitly
            // approved ordinary route now independently proves this exact site.
            assert!(
                product
                    .indexed_lexical_borrow(fixture.typed.types(), proof.function)
                    .is_none()
            );
            let ordinary = fixture.shared();
            let receipt = ordinary
                .indexed_lexical_borrow(fixture.typed.types(), proof.function)
                .expect("ordinary same-analysis receipt");
            assert_eq!(receipt.owner(), proof.owner);
            assert_eq!(receipt.binding(), proof.binding);
            assert_eq!(receipt.index(), index);
            let [catalog] = ordinary
                .loan_action_observations()
                .iter()
                .filter(|row| row.source() == proof.owner.source_unit())
                .collect::<Vec<_>>()[..]
            else {
                panic!("actual catalog")
            };
            let [end_id, drop_id] = receipt.actions();
            assert!(
                matches!(catalog.action(end_id),Some(UnitLoanAction::BorrowBindingEnd(end)) if end.binding()==proof.binding && end.point()==UnitDropPoint::AfterStatement(proof.output))
            );
            assert!(
                matches!(catalog.action(drop_id),Some(UnitLoanAction::Cleanup{action:UnitIterationCleanupAction::Drop(row),point}) if row.target()==UnitDropTarget::Named(proof.owner)&&*point==UnitDropPoint::AfterStatement(proof.output))
            );
            assert!(
                source.action(end_id).is_none() && source.action(drop_id).is_none(),
                "distinct actual catalogs"
            );
            assert!(ordinary.validate().is_ok());
        }
    }
}

#[test]
fn brx04_private_actual_shared_loan_rejects_live_root_move() {
    let changed = ORIGINAL.replace(
        "    println(live)",
        "    val moved = source\n    println(live)",
    );
    for split in [false, true] {
        let fixture = fixture_for(&changed, split);
        let (product, watch) = capture(&fixture, true, None);
        let proof = one_committed(&watch);
        assert!(proof.conflicting_move_control);
        let catalog = crate::diagnostic::codes::catalog().unwrap();
        let loan = catalog
            .resolve(crate::diagnostic::codes::LOAN_CONFLICT)
            .unwrap();
        let old = catalog
            .resolve(crate::diagnostic::codes::INVALID_BORROW_CONTRACT)
            .unwrap();
        let file = &fixture.parsed[usize::from(split)];
        let ast = file.ast();
        let [attempt] = ast
            .items()
            .iter()
            .filter_map(|(_, node)| {
                let Item::Variable {
                    name: NameMarker::Present(span),
                    initializer,
                    ..
                } = node.payload()
                else {
                    return None;
                };
                (fixture.sources.slice(*span) == Ok("moved"))
                    .then(|| ast.expressions().get(*initializer).unwrap().span())
            })
            .collect::<Vec<_>>()[..]
        else {
            panic!("one actual root-moving operand");
        };
        assert!(
            product
                .diagnostics()
                .iter()
                .any(|row| row.code() == loan && row.primary_span() == attempt),
            "{:?}",
            product.diagnostics()
        );
        assert!(!product.diagnostics().iter().any(|row| row.code() == old));
        assert!(product.validate().is_err());
        let ordinary = fixture.shared();
        assert!(
            ordinary
                .diagnostics()
                .iter()
                .any(|row| row.code() == loan && row.primary_span() == attempt)
        );
        assert!(!ordinary.diagnostics().iter().any(|row| row.code() == old));
        assert!(
            ordinary
                .indexed_lexical_borrow(fixture.typed.types(), proof.function)
                .is_none()
        );
        assert!(ordinary.validate().is_err());
    }
}

#[test]
fn brx04_private_duplicate_index_rows_refuse_without_authority() {
    let fixture = fixture_for(ORIGINAL, true);
    let leaf = UnitExpressionId::new(
        fixture.source(1),
        fixture.expression(1, "source[0].nested.label"),
    );
    let (product, watch) = capture(&fixture, true, Some(leaf));
    assert_eq!(watch.index.fields.get(&leaf), Some(&None));
    assert!(watch.committed.is_empty());
    assert!(matches!(watch.observations.as_slice(), [(_, None)]));
    assert!(product.validate().is_err());
}
