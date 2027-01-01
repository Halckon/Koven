//! Opt-in ordinary Unit SSA census; does not alter or force routing.
use super::*;
use crate::native_tests::boxed_enum_tests::unit_source::UnitSource;
use std::{cell::RefCell, collections::BTreeSet, path::Path};

mod box_capture;
#[cfg(feature = "loan-observation-test-support")]
mod brx04_lexical;
mod brx04_ordinary;
mod c1_asymmetric_nullable;
pub(in crate::ssa) mod canonical_std_graph;
mod cb_prebound_map;
mod cf_guarded_complementary;
mod cf_x04_early_return;
mod companion_factory;
mod cross_file_value_if;
pub(in crate::ssa) use cross_file_value_if::assert_original_cross_file_value_if;
mod dead_callable_returning_if;
mod direct_factory_callee;
mod direct_unit_abi;
mod dormant_prefix;
pub(crate) use dormant_prefix::assert_original_dormant_prefix_native;
mod equatable_bound;
mod factory_array_formal_return;
mod first_class_range_when;
mod gds010_field_receiver;
pub(in crate::ssa::unit_lower) mod generated_routes;
mod generic_inout_list;
mod generic_nullable_container;
mod grouped_prefix_while_return;
mod instance_links;
mod loop_replay;
mod map_replacement_instance;
mod mixed_linear;
mod n08_inout_propagation;
mod n09_scalar_condition;
mod named_output_middle;
mod narrowed_sibling_1387;
mod nested_borrowed_depth;
mod nested_while_break;
mod non_last_borrowed_forward;
mod old_positive_raw_routes;
pub(in crate::ssa) use old_positive_raw_routes::assert_original_ordinary_presence_sources;
mod operand_bypass;
mod ordinary_catalog;
mod ordinary_neighbor_routes;
mod pending_copyable_snapshot;
pub(in crate::ssa) use pending_copyable_snapshot::assert_original_pending_copyable_rooted;
mod r04_entry_cleanup;
mod r05_named_neighbors;
mod r06_projection_factory;
mod rcb_result_lexical;
mod read_then_clear_nested;
mod receiver_prefix_exit;
mod result_read_elvis;
mod result_temporary_borrow;
mod shadowed_debug;
mod spec1424_nested_key;
mod tm_x04_static_generic;
#[cfg(feature = "loan-observation-test-support")]
mod v1_1498_private_lexical;
mod v1_borrow_try_1501;
mod v1_delivery;
mod v1_indexed_method_1498;
mod v1_leveldb_this_map;
mod v1_lines_1499;
mod v1_map_boundary;

pub(in crate::ssa) type Counts = BTreeMap<&'static str, BTreeSet<(String, usize, usize)>>;

thread_local! {
    static COMPLETED: RefCell<Option<Counts>> = const { RefCell::new(None) };
}

pub(super) fn completed(path: &'static str, function: &crate::ssa::model::Function) {
    COMPLETED.with(|slot| {
        if let Some(counts) = slot.borrow_mut().as_mut() {
            let span = function.origin.span();
            counts.entry(path).or_default().insert((
                function.name.clone(),
                span.start(),
                span.end(),
            ));
        }
    });
}

pub(in crate::ssa) fn observe<T>(lower: impl FnOnce() -> T) -> (T, Counts) {
    COMPLETED.with(|slot| assert!(slot.replace(Some(BTreeMap::new())).is_none()));
    let lowered = lower();
    let completed = COMPLETED.with(|slot| slot.take().unwrap());
    (lowered, completed)
}

#[test]
#[ignore = "explicit ordinary Unit conformance route census (SSA only)"]
fn census_conformance_ordinary_unit() {
    let corpus = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../conformance");
    let probes = std::fs::read_dir(corpus.join("probes"))
        .unwrap()
        .map(|p| p.unwrap().path())
        .filter(|p| p.extension().is_some_and(|ext| ext == "ko"));
    let programs = std::fs::read_dir(corpus.join("programs"))
        .unwrap()
        .map(|p| p.unwrap().path().join("main.ko"))
        .filter(|p| p.is_file());
    let mut cases = probes.chain(programs).collect::<Vec<_>>();
    cases.sort();
    assert!(!cases.is_empty());
    let mut totals = BTreeMap::<(_, _), usize>::new();
    let mut ledger = ordinary_catalog::Ledger::new();
    for file in cases {
        let relative = file.strip_prefix(&corpus).unwrap().to_str().unwrap();
        let family = if relative.starts_with("probes/") {
            "probes"
        } else {
            "programs"
        };
        let source = std::fs::read_to_string(&file).unwrap();
        // Each conformance source is a separate compilation and has no package.
        // Corpus directories are an inventory label, not a Koven package path.
        let logical_file = file.file_name().unwrap().to_str().unwrap();
        let unit = match UnitSource::analyze_rooted(logical_file, &source) {
            Ok(unit) => unit,
            Err(error) => {
                *totals.entry((family, "frontend-rejected")).or_default() += 1;
                let first = error
                    .report
                    .diagnostics
                    .first()
                    .map(|(stage, diagnostic)| format!("{stage}:{}", diagnostic.code()))
                    .unwrap_or_else(|| "no diagnostic".into());
                println!("case\t{relative}\tfrontend-rejected\t{first}");
                ledger.frontend(relative, &source, &error);
                continue;
            }
        };
        let entries = unit
            .names()
            .names()
            .index()
            .declarations()
            .iter()
            .filter(|d| {
                d.name() == "main"
                    && d.kind() == SymbolKind::Function
                    && unit.parsed().roots().contains(&d.root())
            })
            .map(|d| d.id())
            .collect::<Vec<_>>();
        let [entry] = entries.as_slice() else {
            *totals.entry((family, "no-unique-main")).or_default() += 1;
            println!("case\t{relative}\tno-unique-main");
            ledger.record(relative, "no-unique-main");
            continue;
        };
        let ((lowered, completed), generated) =
            generated_routes::observe(|| observe(|| unit.lower_entry(*entry)));
        let (program, entry) = match lowered {
            Ok(result) => result,
            Err(error) => {
                *totals.entry((family, "ssa-rejected")).or_default() += 1;
                println!("case\t{relative}\tssa-rejected\t{:?}", error.kind);
                ledger.record(relative, "ssa-rejected");
                continue;
            }
        };
        if let Err(error) = crate::ssa::verify::verify_program(&program) {
            *totals.entry((family, "ssa-invalid")).or_default() += 1;
            println!("case\t{relative}\tssa-invalid\t{error:?}");
            ledger.record(relative, "ssa-invalid");
            continue;
        }
        *totals.entry((family, "ssa-verified")).or_default() += 1;
        ledger.record(relative, "ssa-verified");
        let module = program.module(entry.module()).unwrap();
        let count = completed.values().map(BTreeSet::len).sum::<usize>();
        let observed = completed.values().flatten().collect::<BTreeSet<_>>();
        assert_eq!(
            count,
            observed.len(),
            "one route per observed instance: {relative}"
        );
        assert!(module.functions.len() >= count, "{relative}");
        let unclassified = module.functions.len() - count;
        *totals
            .entry((family, "other-or-generated-instances"))
            .or_default() += unclassified;
        println!("case\t{relative}\tssa-verified\t{count}\t{unclassified}");
        // The existing observer records (name, start, end), not FunctionId.
        // Authenticate a unique final record for every observed tuple in this
        // single-source census before treating the remaining final IDs as
        // unclassified. A collision, missing key, or different source is
        // explicit uncertainty, never an inferred lowering route.
        let record_key = |function: &crate::ssa::model::Function| {
            let span = function.origin.span();
            (function.name.clone(), span.start(), span.end())
        };
        let mut final_records = BTreeMap::<_, Vec<_>>::new();
        for function in &module.functions {
            final_records
                .entry(record_key(function))
                .or_default()
                .push(function);
        }
        let mut identities_available = true;
        for key in &observed {
            let matches = final_records.get(*key).map(Vec::as_slice).unwrap_or(&[]);
            if !matches!(matches, [function] if function.origin.span().source_id()
                == unit.parsed().source_id())
            {
                identities_available = false;
                println!(
                    "unclassified-identity-unavailable\t{relative}\t{key:?}\t{:?}",
                    matches
                        .iter()
                        .map(|function| (function.id(), &function.origin))
                        .collect::<Vec<_>>()
                );
            }
        }
        if identities_available {
            let mut reported = 0;
            let mut unclassified_ids = BTreeSet::new();
            for function in &module.functions {
                if observed.contains(&record_key(function)) {
                    continue;
                }
                reported += 1;
                assert!(unclassified_ids.insert(function.id()));
                let span = function.origin.span();
                // Inspect registered roles directly where the model carries
                // them; a missing observer record alone proves no role.
                let deinit_types: Vec<_> = module
                    .deinits
                    .iter()
                    .filter_map(|(ty, &id)| (id == function.id()).then_some(ty.index()))
                    .collect();
                println!(
                    "unclassified-instance\t{relative}\t{}\t{}\t{}\t{:?}\t{}\t{}\t{:?}\tregistered-deinit-type-indices={deinit_types:?}",
                    function.id().module().index(),
                    function.id().index(),
                    function.name,
                    span.source_id(),
                    span.start(),
                    span.end(),
                    function.origin,
                );
            }
            assert_eq!(
                reported, unclassified,
                "{relative}: exact unclassified final identities"
            );
            instance_links::report(
                relative,
                "ordinary rooted Unit",
                &program,
                std::slice::from_ref(unit.parsed()),
                &unclassified_ids,
                &generated,
            );
        } else {
            println!(
                "generated-route-summary\t{relative}\tordinary rooted Unit\tidentity-unavailable\tobserved-events={}\tverified-refine=unavailable",
                generated.len()
            );
        }
        let mut compatibility = false;
        for (path, entries) in completed {
            compatibility |= matches!(path, "compatibility" | "legacy-no-refine-entry");
            *totals.entry((family, path)).or_default() += entries.len();
            for (name, start, end) in entries {
                println!("instance\t{relative}\t{path}\t{name}\t{start}\t{end}");
            }
        }
        if compatibility {
            *totals
                .entry((family, "verified-cases-using-legacy-body"))
                .or_default() += 1;
        }
    }
    for ((family, name), total) in totals {
        println!("total\t{family}\t{name}\t{total}");
    }
    ledger.finish();
}
