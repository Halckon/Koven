//! Test-only row counts. These are neither timings nor full compiler complexity.
use crate::ssa::unit_lower_test_support;
use lang_frontend::{
    name_resolution::SourceUnitInput, source::SourceMap, type_checking::standard_environments,
};
use std::{cell::Cell, collections::HashSet, fmt::Write};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(in crate::ssa::refine) struct Counts {
    pub(in crate::ssa::refine) emission_drop_index_rows: usize,
    pub(in crate::ssa::refine) emission_drop_rows: usize,
    pub(in crate::ssa::refine) emission_drop_queries: usize,
    pub(in crate::ssa::refine) emission_drop_full_scan_rows: usize,
    pub(in crate::ssa::refine) emission_conditional_index_rows: usize,
    pub(in crate::ssa::refine) binding_end_index_rows: usize,
    pub(in crate::ssa::refine) binding_end_rows: usize,
    pub(in crate::ssa::refine) binding_end_queries: usize,
    pub(in crate::ssa::refine) binding_end_full_scan_rows: usize,
    pub(in crate::ssa::refine) binding_marker_index_rows: usize,
    pub(in crate::ssa::refine) binding_marker_queries: usize,
    pub(in crate::ssa::refine) binding_marker_scan_rows: usize,
    pub(in crate::ssa::refine) binding_initializer_index_rows: usize,
    pub(in crate::ssa::refine) binding_initializer_queries: usize,
    pub(in crate::ssa::refine) binding_initializer_scan_rows: usize,
    pub(in crate::ssa::refine) invariant_loop_index_rows: usize,
    pub(in crate::ssa::refine) invariant_loop_candidate_rows: usize,
    pub(in crate::ssa::refine) invariant_loop_queries: usize,
    pub(in crate::ssa::refine) exact_call_loan_index_rows: usize,
    pub(in crate::ssa::refine) exact_call_loan_queries: usize,
    pub(in crate::ssa::refine) temporary_shared_call_loan_queries: usize,
    pub(in crate::ssa::refine) shared_operand_rows: usize,
    pub(in crate::ssa::refine) shared_operand_queries: usize,
    pub(in crate::ssa::refine) route_bindings: usize,
    pub(in crate::ssa::refine) route_ends: usize,
    pub(in crate::ssa::refine) route_drops: usize,
    pub(in crate::ssa::refine) precheck_ends: usize,
    pub(in crate::ssa::refine) receiver_rows: usize,
    pub(in crate::ssa::refine) receiver_probes: usize,
    pub(in crate::ssa::refine) conditional_receiver_rows: usize,
    pub(in crate::ssa::refine) conditional_receiver_probes: usize,
    pub(in crate::ssa::refine) conditional_receiver_hits: usize,
    pub(in crate::ssa::refine) subset_drop_index_rows: usize,
    pub(in crate::ssa::refine) subset_drop_rows: usize,
    pub(in crate::ssa::refine) subset_conditional_drop_index_rows: usize,
    pub(in crate::ssa::refine) subset_conditional_drop_rows: usize,
    pub(in crate::ssa::refine) subset_reference_probes: usize,
    pub(in crate::ssa::refine) subset_reference_rows: usize,
    pub(in crate::ssa::refine) declaration_rows: usize,
    pub(in crate::ssa::refine) region_rows: usize,
    pub(in crate::ssa::refine) drop_rows: usize,
    pub(in crate::ssa::refine) region_candidates: usize,
    pub(in crate::ssa::refine) drop_candidates: usize,
}

impl Counts {
    fn without_drop_prefilters(self) -> Self {
        Self {
            emission_drop_index_rows: 0,
            emission_drop_rows: 0,
            emission_drop_queries: 0,
            emission_drop_full_scan_rows: 0,
            emission_conditional_index_rows: 0,
            subset_drop_index_rows: 0,
            subset_drop_rows: 0,
            subset_conditional_drop_index_rows: 0,
            subset_conditional_drop_rows: 0,
            subset_reference_probes: 0,
            subset_reference_rows: 0,
            ..self
        }
    }
}

thread_local! {
    static COUNTS: Cell<Option<Counts>> = const { Cell::new(None) };
}

pub(in crate::ssa::refine) fn visit(record: impl FnOnce(&mut Counts)) {
    COUNTS.with(|counts| {
        if let Some(mut current) = counts.get() {
            record(&mut current);
            counts.set(Some(current));
        }
    });
}

pub(in crate::ssa::refine) fn observe<T>(run: impl FnOnce() -> T) -> (T, Counts) {
    struct Reset;
    impl Drop for Reset {
        fn drop(&mut self) {
            COUNTS.with(|counts| counts.set(None));
        }
    }
    COUNTS.with(|counts| assert!(counts.replace(Some(Counts::default())).is_none()));
    let _reset = Reset;
    let result = run();
    (result, COUNTS.with(|counts| counts.take().unwrap()))
}

fn count(n: usize) -> Counts {
    let mut text = String::from("class Node() { fun touch(): Int = 1 }\n");
    for i in 0..n {
        writeln!(text, "fun run{i}(own node: Node): Unit {{ node.touch() }}").unwrap();
    }
    if n == 0 {
        text.push_str("fun neighbor(own node: Node): Unit { node.touch(); node.touch() }\n");
    }
    text.push_str("fun entry(): Unit {\n");
    if n == 0 {
        text.push_str("neighbor(Node())\n");
    }
    for i in 0..n {
        writeln!(text, "run{i}(Node())").unwrap();
    }
    text.push_str("}\n");
    let mut sources = SourceMap::new();
    let (source, parsed) =
        unit_lower_test_support::parsed(&mut sources, "single_receiver_count.ko", &text);
    let inputs = [SourceUnitInput::memory_document(source, &parsed)];
    let (environment, types) = standard_environments();
    let (names, typed, owned) =
        unit_lower_test_support::analyze(&sources, &inputs, &environment, &types);
    let entry = names
        .names()
        .index()
        .declarations()
        .iter()
        .find(|declaration| declaration.name() == "entry")
        .unwrap()
        .id();
    let ((lowered, receipts), counts) = observe(|| {
        super::observe(|| {
            crate::ssa::unit_lower::lower_scalar_unit_with_entry(
                &sources, &inputs, &names, &types, &typed, &owned, entry,
            )
        })
    });
    let (program, entry) = lowered.expect("reach real Unit lowering, not just AST admission");
    crate::ssa::verify::verify_program(&program).unwrap();
    #[cfg(feature = "loan-observation-test-support")]
    if n != 0 {
        use lang_frontend::ownership_checking::{
            check_compilation_unit_ownership, legacy_ownership_eq, with_loan_observation,
        };
        let off = with_loan_observation(false, || {
            check_compilation_unit_ownership(&sources, &inputs, &names, &types, &typed)
                .unwrap()
                .validate()
                .unwrap()
        });
        assert!(off.ownership().loan_action_observations().is_empty());
        assert!(legacy_ownership_eq(owned.ownership(), off.ownership()));
        let entry_decl = names
            .names()
            .index()
            .declarations()
            .iter()
            .find(|declaration| declaration.name() == "entry")
            .unwrap()
            .id();
        let (((off_program, off_routes), off_receipts), off_counts) = observe(|| {
            super::observe(|| {
                crate::ssa::refine::observe_routing(|| {
                    crate::ssa::unit_lower::lower_scalar_unit_with_entry(
                        &sources, &inputs, &names, &types, &typed, &off, entry_decl,
                    )
                })
            })
        });
        eprintln!("OFF N={n}: {off_counts:?}");
        assert_eq!(
            off_counts.without_drop_prefilters(),
            Counts {
                region_rows: 0,
                drop_rows: 0,
                region_candidates: 0,
                drop_candidates: 0,
                precheck_ends: 0,
                declaration_rows: 0,
                receiver_probes: 4 * n,
                ..counts.without_drop_prefilters()
            }
        );
        assert!(off_receipts.is_empty());
        assert_eq!(
            off_routes
                .iter()
                .filter(|name| name.starts_with("koven.run"))
                .count(),
            n
        );
        let (off_program, off_entry) = off_program.unwrap();
        crate::ssa::verify::verify_program(&off_program).unwrap();
        assert_eq!(
            crate::ssa::render_program(&program),
            crate::ssa::render_program(&off_program)
        );
        assert_eq!(
            crate::llvm::render_verified_program_with_entry(&program, entry).unwrap(),
            crate::llvm::render_verified_program_with_entry(&off_program, off_entry).unwrap()
        );
    }
    #[cfg(not(feature = "loan-observation-test-support"))]
    let _ = entry;
    assert_eq!(
        receipts.len(),
        n,
        "one actual receipt per reachable candidate"
    );
    let callers: HashSet<_> = receipts.iter().map(|receipt| receipt.caller).collect();
    assert_eq!(callers.len(), n);
    for receipt in receipts {
        assert_eq!(receipt.ids.len(), 3, "actual Complete2 source actions");
        assert_eq!(receipt.instructions.len(), 5);
        assert_eq!(receipt.entities.len(), 3);
    }
    counts
}

/// Enforce one Unit table pass and one exact candidate inspection per real receipt.
#[test]
fn default_single_receiver_receipt_scan_work_8_and_16() {
    let n = 8;
    // The two-call neighbor shares receiver lookups but cannot publish a single-call receipt.
    assert_eq!(
        count(0).without_drop_prefilters(),
        Counts {
            receiver_rows: 2,
            receiver_probes: 6,
            ..Default::default()
        }
    );
    let small = count(n);
    let large = count(2 * n);
    eprintln!("N={n}: {small:?}; 2N: {large:?}");
    for (callers, counts) in [(n, small), (2 * n, large)] {
        assert_eq!(
            counts.without_drop_prefilters(),
            Counts {
                region_rows: 2 * callers,
                drop_rows: callers,
                region_candidates: callers,
                drop_candidates: callers,
                shared_operand_rows: 0,
                shared_operand_queries: 0,
                exact_call_loan_index_rows: 0,
                exact_call_loan_queries: 0,
                temporary_shared_call_loan_queries: 0,
                route_bindings: callers,
                route_ends: callers,
                route_drops: callers,
                precheck_ends: callers,
                declaration_rows: callers,
                receiver_rows: callers,
                receiver_probes: 5 * callers,
                conditional_receiver_rows: 0,
                conditional_receiver_probes: 0,
                conditional_receiver_hits: 0,
                emission_drop_index_rows: 0,
                emission_drop_rows: 0,
                emission_drop_queries: 0,
                emission_drop_full_scan_rows: 0,
                emission_conditional_index_rows: 0,
                binding_end_index_rows: 0,
                binding_end_rows: 0,
                binding_end_queries: 0,
                binding_end_full_scan_rows: 0,
                binding_marker_index_rows: 0,
                binding_marker_queries: 0,
                binding_marker_scan_rows: 0,
                binding_initializer_index_rows: 0,
                binding_initializer_queries: 0,
                binding_initializer_scan_rows: 0,
                invariant_loop_index_rows: 0,
                invariant_loop_candidate_rows: 0,
                invariant_loop_queries: 0,
                subset_drop_index_rows: 0,
                subset_drop_rows: 0,
                subset_conditional_drop_index_rows: 0,
                subset_conditional_drop_rows: 0,
                subset_reference_probes: 0,
                subset_reference_rows: 0,
            }
        );
    }
}

/// Prior full scans visited 80/288 rows; count setup and in-scope visits separately.
#[test]
fn single_source_refine_subset_drop_prefilter_work_8_and_16() {
    for callers in [8, 16] {
        let counts = count(callers);
        eprintln!(
            "N={callers}: ordinary visits={}, conditional visits={}",
            counts.subset_drop_rows, counts.subset_conditional_drop_rows
        );
        assert_eq!(counts.subset_drop_index_rows, callers, "{counts:?}");
        assert_eq!(counts.subset_drop_rows, callers, "{counts:?}");
        assert_eq!(counts.subset_conditional_drop_rows, 0, "{counts:?}");
    }
}

#[test]
fn single_receiver_receipt_decl_lookup_preserves_cross_source_item_identity() {
    let mut sources = SourceMap::new();
    let receiver = "class Node() { fun touch(): Int = 1 }\nfun run(own node: Node): Unit { node.touch() }\nfun probe(): Unit { run(Node()) }";
    let (left, left_unit) = unit_lower_test_support::parsed(
        &mut sources,
        "left/receiver.ko",
        &format!("package left\n{receiver}"),
    );
    let (right, right_unit) = unit_lower_test_support::parsed(
        &mut sources,
        "right/receiver.ko",
        &format!("package right\n{receiver}"),
    );
    let (main, main_unit) = unit_lower_test_support::parsed(
        &mut sources,
        "app/main.ko",
        "package app\nimport left.probe as leftProbe\nimport right.probe as rightProbe\nfun entry(): Unit { leftProbe(); rightProbe() }",
    );
    let inputs = [
        SourceUnitInput::new("root", "right/receiver.ko", right, &right_unit),
        SourceUnitInput::new("root", "app/main.ko", main, &main_unit),
        SourceUnitInput::new("root", "left/receiver.ko", left, &left_unit),
    ];
    let (environment, types) = standard_environments();
    let (names, typed, owned) =
        unit_lower_test_support::analyze(&sources, &inputs, &environment, &types);
    let declarations = names.names().index().declarations();
    assert!(
        declarations
            .iter()
            .enumerate()
            .all(|(slot, d)| d.id().index() == slot)
    );
    let runs = declarations
        .iter()
        .filter(|d| d.name() == "run")
        .collect::<Vec<_>>();
    let [left, right] = runs.as_slice() else {
        panic!("two declarations, one per source");
    };
    assert_eq!(left.root(), right.root(), "same parsed local ItemId");
    assert_ne!(left.id(), right.id(), "different global DeclarationId");
    assert_ne!(left.source_unit(), right.source_unit());
    let entry = declarations
        .iter()
        .find(|d| d.name() == "entry")
        .unwrap()
        .id();
    let ((lowered, receipts), counts) = observe(|| {
        super::observe(|| {
            crate::ssa::unit_lower::lower_scalar_unit_with_entry(
                &sources, &inputs, &names, &types, &typed, &owned, entry,
            )
        })
    });
    let (program, entry) = lowered.unwrap();
    crate::ssa::verify::verify_program(&program).unwrap();
    crate::llvm::render_verified_program_with_entry(&program, entry).unwrap();
    assert_eq!(counts.declaration_rows, 2);
    assert_eq!(receipts.len(), 2);
    let expected: HashSet<_> = [left, right]
        .into_iter()
        .map(|d| lang_frontend::type_checking::UnitItemId::new(d.source_unit(), d.root()))
        .collect();
    assert_eq!(
        receipts.iter().map(|r| r.callable).collect::<HashSet<_>>(),
        expected
    );
    assert_ne!(receipts[0].caller, receipts[1].caller);
    assert_eq!(receipts[0].call.expression(), receipts[1].call.expression());
    assert_ne!(receipts[0].call, receipts[1].call);
}

#[test]
fn imported_receiver_admission_indexes_unit_rows_once_at_8_and_16_callers() {
    assert_imported_receiver_index_growth(1, "node.touch()");
}

#[test]
fn repeated_imported_receiver_route_indexes_unit_rows_once_at_8_and_16_callers() {
    assert_imported_receiver_index_growth(
        4,
        "node.touch(); node.touch(); node.touch(); node.touch()",
    );
}

// This checks lookup work only, not wall-clock time or full compiler work.
fn assert_imported_receiver_index_growth(calls_per_body: usize, body: &str) {
    use crate::ssa::model::{EntityId, Operation};

    for n in [8, 16] {
        let mut text = String::from("class Node { fun touch(): Int = 1 }\n");
        for i in 0..n {
            writeln!(text, "fun forward{i}(node: Node): Unit {{ {body} }}").unwrap();
        }
        text.push_str("fun entry(): Unit { val node = Node()\n");
        for i in 0..n {
            writeln!(text, "forward{i}(node)").unwrap();
        }
        text.push_str("}\n");
        let mut sources = SourceMap::new();
        let (source, parsed) =
            unit_lower_test_support::parsed(&mut sources, "imported_receiver_count.ko", &text);
        let inputs = [SourceUnitInput::memory_document(source, &parsed)];
        let (environment, types) = standard_environments();
        let (names, typed, owned) =
            unit_lower_test_support::analyze(&sources, &inputs, &environment, &types);
        let decl = names
            .names()
            .index()
            .declarations()
            .iter()
            .find(|decl| decl.name() == "entry")
            .unwrap()
            .id();
        let (((result, routes), receipts), counts) = observe(|| {
            super::observe(|| {
                crate::ssa::refine::observe_routing(|| {
                    crate::ssa::unit_lower::lower_scalar_unit_with_entry(
                        &sources, &inputs, &names, &types, &typed, &owned, decl,
                    )
                })
            })
        });
        let (program, entry) = result.unwrap();
        assert_eq!(
            routes
                .iter()
                .filter(|name| name.starts_with("koven.forward"))
                .count(),
            n,
            "{routes:?}"
        );
        assert!(
            receipts.is_empty(),
            "borrowed entry is not an owned receiver proof"
        );
        assert_eq!(counts.route_bindings, owned.ownership().bindings().len());
        let total_calls = calls_per_body * n;
        assert_eq!(owned.ownership().receiver_facts().len(), total_calls);
        assert_eq!(counts.receiver_rows, total_calls, "{counts:?}");
        // Body checking, imported-route admission and emission each probe once.
        // Counting only setup would also pass with an unindexed body check.
        assert_eq!(counts.receiver_probes, 3 * total_calls, "{counts:?}");
        assert_eq!(counts.route_ends, 0, "{counts:?}");
        let module = program.module(entry.module()).unwrap();
        let forwarders = module
            .functions
            .iter()
            .filter(|function| function.name.starts_with("koven.forward"))
            .collect::<Vec<_>>();
        assert_eq!(forwarders.len(), n);
        for function in forwarders {
            let [EntityId::Loan(imported)] = function.blocks[0].parameters.as_slice() else {
                panic!("{} must import its single receiver loan", function.name);
            };
            let direct_calls = function
                .instructions
                .iter()
                .filter_map(|inst| {
                    if let Operation::DirectCall {
                        receiver,
                        arguments,
                        ..
                    } = &inst.operation
                    {
                        Some((*receiver, arguments.as_slice()))
                    } else {
                        None
                    }
                })
                .collect::<Vec<_>>();
            assert_eq!(direct_calls.len(), calls_per_body);
            assert!(direct_calls.iter().all(|(receiver, args)| *receiver
                == Some(EntityId::Loan(*imported))
                && args.is_empty()));
        }
        crate::ssa::verify::verify_program(&program).unwrap();
        crate::llvm::render_verified_program_with_entry(&program, entry).unwrap();
    }
}

#[test]
fn map_consume_receiver_admission_indexes_unit_rows_once_at_8_and_16_callers() {
    use crate::ssa::model::Operation;

    for n in [8, 16] {
        let mut text = String::new();
        for i in 0..n {
            writeln!(
                text,
                "fun freeze{i}(): Unit {{ val original = mutableMapOf<Int, Int>(); original.consume() }}"
            ).unwrap();
        }
        text.push_str("fun entry(): Unit {\n");
        for i in 0..n {
            writeln!(text, "freeze{i}()").unwrap();
        }
        text.push_str("}\n");
        let mut sources = SourceMap::new();
        let (source, parsed) =
            unit_lower_test_support::parsed(&mut sources, "map_receiver_count.ko", &text);
        let inputs = [SourceUnitInput::memory_document(source, &parsed)];
        let (environment, types) = standard_environments();
        let (names, typed, owned) =
            unit_lower_test_support::analyze(&sources, &inputs, &environment, &types);
        let decl = names
            .names()
            .index()
            .declarations()
            .iter()
            .find(|decl| decl.name() == "entry")
            .unwrap()
            .id();
        let ((result, routes), counts) = observe(|| {
            crate::ssa::refine::observe_routing(|| {
                crate::ssa::unit_lower::lower_scalar_unit_with_entry(
                    &sources, &inputs, &names, &types, &typed, &owned, decl,
                )
            })
        });
        let (program, entry) = result.unwrap();
        assert_eq!(
            routes
                .iter()
                .filter(|name| name.starts_with("koven.freeze"))
                .count(),
            n
        );
        assert_eq!(
            program
                .modules
                .iter()
                .flat_map(|m| &m.functions)
                .flat_map(|f| &f.instructions)
                .filter(|inst| matches!(inst.operation, Operation::MapConsume { .. }))
                .count(),
            n,
        );
        assert_eq!(counts.receiver_rows, n, "{counts:?}");
        assert_eq!(counts.receiver_probes, n, "{counts:?}");
        crate::ssa::verify::verify_program(&program).unwrap();
        crate::llvm::render_verified_program_with_entry(&program, entry).unwrap();
    }
}

#[test]
fn static_self_receiver_delivery_indexes_unit_rows_once_at_8_and_16_calls() {
    use crate::ssa::model::{EntityId, Operation};

    for n in [8, 16] {
        let mut text = String::from("interface Finishable { own fun terminal(): Int = 40\n");
        for i in 0..n {
            if i % 2 == 0 {
                writeln!(text, "own fun relay{i}(): Int = terminal()").unwrap();
            } else {
                writeln!(text, "own fun relay{i}(): Int = this.terminal()").unwrap();
            }
        }
        text.push_str("}\nclass Resource: Finishable {}\nfun entry(): Unit {\n");
        for i in 0..n {
            writeln!(text, "Resource().relay{i}()").unwrap();
        }
        text.push_str("}\n");
        let mut sources = SourceMap::new();
        let (source, parsed) =
            unit_lower_test_support::parsed(&mut sources, "conditional_receiver_count.ko", &text);
        let inputs = [SourceUnitInput::memory_document(source, &parsed)];
        let (environment, types) = standard_environments();
        let (names, typed, owned) =
            unit_lower_test_support::analyze(&sources, &inputs, &environment, &types);
        let decl = names
            .names()
            .index()
            .declarations()
            .iter()
            .find(|decl| decl.name() == "entry")
            .unwrap()
            .id();
        assert_eq!(owned.ownership().conditional_receiver_deliveries().len(), n);
        let ((result, routes), counts) = observe(|| {
            crate::ssa::refine::observe_routing(|| {
                crate::ssa::unit_lower::lower_scalar_unit_with_entry(
                    &sources, &inputs, &names, &types, &typed, &owned, decl,
                )
            })
        });
        let (program, entry) = result.unwrap();
        assert_eq!(
            routes
                .iter()
                .filter(|name| name.contains(".Finishable.relay"))
                .count(),
            n,
            "{routes:?}"
        );
        let relays = program
            .modules
            .iter()
            .flat_map(|m| &m.functions)
            .filter(|f| f.name.contains(".Finishable.relay"))
            .collect::<Vec<_>>();
        assert_eq!(relays.len(), n);
        for relay in relays {
            let [EntityId::Value(owner)] = relay.blocks[0].parameters.as_slice() else {
                panic!("each relay must receive the by-value receiver");
            };
            assert!(relay.instructions.iter().any(|inst| matches!(inst.operation,
                Operation::DirectCall { receiver: Some(EntityId::Value(value)), .. } if value == *owner
            )));
            assert!(
                !relay
                    .instructions
                    .iter()
                    .any(|inst| matches!(inst.operation, Operation::Drop { .. }))
            );
        }
        let conditional_drop_facts = owned.ownership().conditional_receiver_drops().len();
        assert!(conditional_drop_facts > 0);
        assert_eq!(
            counts.subset_conditional_drop_index_rows, conditional_drop_facts,
            "{counts:?}"
        );
        assert_eq!(
            counts.subset_conditional_drop_rows, conditional_drop_facts,
            "{counts:?}"
        );
        eprintln!(
            "N={n}: conditional drops {{rows: {}, in-scope candidates: {}}}",
            counts.subset_conditional_drop_index_rows, counts.subset_conditional_drop_rows
        );
        assert_eq!(counts.conditional_receiver_rows, n, "{counts:?}");
        // Each relay's delegation has one body check and one emission hit.
        // The concrete receiver call in entry is a miss at those same two sites.
        assert_eq!(counts.conditional_receiver_probes, 4 * n, "{counts:?}");
        assert_eq!(counts.conditional_receiver_hits, 2 * n, "{counts:?}");
        eprintln!(
            "N={n}: conditional deliveries {{rows: {}, probes: {}, hits: {}}}",
            counts.conditional_receiver_rows,
            counts.conditional_receiver_probes,
            counts.conditional_receiver_hits
        );

        crate::ssa::verify::verify_program(&program).unwrap();
        crate::llvm::render_verified_program_with_entry(&program, entry).unwrap();
    }
}

#[test]
fn borrowed_field_checks_index_shared_operands_once_at_8_and_16_calls() {
    for n in [8, 16] {
        let mut text = String::from("value class Packet(val label: String)\n");
        for i in 0..n {
            if i % 2 == 0 {
                writeln!(
                    text,
                    "fun show{i}(p: Packet): Unit {{ println((p.label)) }}"
                )
                .unwrap();
            } else {
                writeln!(text, "fun show{i}(p: Packet): Unit {{ println(p.label) }}").unwrap();
            }
        }
        text.push_str("fun entry(): Unit {\n");
        for i in 0..n {
            writeln!(text, "show{i}(Packet(\"msg\".clone()))").unwrap();
        }
        text.push_str("}\n");
        let mut sources = SourceMap::new();
        let (source, parsed) =
            unit_lower_test_support::parsed(&mut sources, "shared_field_count.ko", &text);
        let inputs = [SourceUnitInput::memory_document(source, &parsed)];
        let (environment, types) = standard_environments();
        let (names, typed, owned) =
            unit_lower_test_support::analyze(&sources, &inputs, &environment, &types);
        let decl = names
            .names()
            .index()
            .declarations()
            .iter()
            .find(|decl| decl.name() == "entry")
            .unwrap()
            .id();
        let ((result, routes), counts) = observe(|| {
            crate::ssa::refine::observe_routing(|| {
                crate::ssa::unit_lower::lower_scalar_unit_with_entry(
                    &sources, &inputs, &names, &types, &typed, &owned, decl,
                )
            })
        });
        let (program, entry) = result.unwrap();
        assert_eq!(
            routes
                .iter()
                .filter(|name| name.starts_with("koven.show"))
                .count(),
            n,
            "{routes:?}"
        );
        let facts = owned.ownership().loans().len() + owned.ownership().receiver_facts().len();
        assert!(facts >= n);
        assert_eq!(counts.shared_operand_rows, facts, "{counts:?}");
        assert_eq!(counts.shared_operand_queries, n, "{counts:?}");
        eprintln!("N={n}: shared operand index rows={facts}, queries={n}");
        crate::ssa::verify::verify_program(&program).unwrap();
        crate::llvm::render_verified_program_with_entry(&program, entry).unwrap();
    }
}

#[test]
fn drop_emission_preselects_exact_points_instead_of_rescanning_unit() {
    let small = count(8);
    let large = count(16);
    for (n, c) in [(8, small), (16, large)] {
        assert_eq!(c.emission_drop_index_rows, n, "{c:?}");
        assert!(c.emission_drop_rows >= n, "{c:?}");
        assert!(c.emission_drop_queries >= n, "{c:?}");
        assert_eq!(c.emission_drop_full_scan_rows, n * c.emission_drop_queries);
        assert!(
            c.emission_drop_index_rows + c.emission_drop_rows < c.emission_drop_full_scan_rows,
            "{c:?}"
        );
        eprintln!(
            "N={n}: emission setup={}, candidates={}, probes={}, former full-scan visits={}",
            c.emission_drop_index_rows,
            c.emission_drop_rows,
            c.emission_drop_queries,
            c.emission_drop_full_scan_rows
        );
    }
    assert_eq!(large.emission_drop_rows, 2 * small.emission_drop_rows);
}

#[test]
fn borrow_binding_end_emission_visits_only_exact_point_rows() {
    let count = |n| {
        let mut text =
            String::from("fun view(source: String): borrow String from source = source\n");
        for i in 0..n {
            writeln!(text, "fun show{i}(source: String): Unit {{ block {{ borrow val item = view(source); println((item)) }} }}").unwrap();
        }
        text.push_str("fun entry(): Unit {\n");
        for i in 0..n {
            writeln!(text, "show{i}(\"msg\")").unwrap();
        }
        text.push_str("}\n");
        let mut sources = SourceMap::new();
        let (source, parsed) =
            unit_lower_test_support::parsed(&mut sources, "binding_end_count.ko", &text);
        let inputs = [SourceUnitInput::memory_document(source, &parsed)];
        let (environment, types) = standard_environments();
        let (names, typed, owned) =
            unit_lower_test_support::analyze(&sources, &inputs, &environment, &types);
        let decl = names
            .names()
            .index()
            .declarations()
            .iter()
            .find(|decl| decl.name() == "entry")
            .unwrap()
            .id();
        let ((result, routes), counts) = observe(|| {
            crate::ssa::refine::observe_routing(|| {
                crate::ssa::unit_lower::lower_scalar_unit_with_entry(
                    &sources, &inputs, &names, &types, &typed, &owned, decl,
                )
            })
        });
        let (program, entry) = result.unwrap();
        assert_eq!(
            routes
                .iter()
                .filter(|name| name.starts_with("koven.show"))
                .count(),
            n,
            "{routes:?}"
        );
        let facts = owned.ownership().borrow_results().ends().len();
        assert_eq!(facts, n, "{counts:?}");
        assert_eq!(counts.binding_end_index_rows, n, "{counts:?}");
        assert_eq!(counts.binding_end_rows, n, "{counts:?}");
        assert_eq!(owned.ownership().borrow_results().bindings().len(), n);
        assert_eq!(counts.binding_marker_index_rows, n, "{counts:?}");
        assert_eq!(counts.binding_marker_queries, n, "{counts:?}");
        assert_eq!(counts.binding_marker_scan_rows, 0, "{counts:?}");
        assert_eq!(counts.binding_initializer_index_rows, n, "{counts:?}");
        assert_eq!(counts.binding_initializer_queries, 2 * n, "{counts:?}");
        assert_eq!(counts.binding_initializer_scan_rows, 0, "{counts:?}");
        assert!(counts.binding_end_queries >= n, "{counts:?}");
        assert_eq!(
            counts.binding_end_full_scan_rows,
            n * counts.binding_end_queries
        );
        assert!(
            counts.binding_end_index_rows + counts.binding_end_rows
                < counts.binding_end_full_scan_rows
        );
        eprintln!("N={n}: borrow binding end counts {counts:?}");
        crate::ssa::verify::verify_program(&program).unwrap();
        crate::llvm::render_verified_program_with_entry(&program, entry).unwrap();
        counts
    };
    let small = count(8);
    let large = count(16);
    assert_eq!(large.binding_end_rows, 2 * small.binding_end_rows);
}

#[test]
fn invariant_loop_emission_admits_each_binding_row_once() {
    for n in [8, 16] {
        let mut text = String::from(
            "fun view(source: String): borrow String from source = source\nfun consume(item: String): Unit {}\n",
        );
        for i in 0..n {
            writeln!(text, "fun run{i}(source: String, flag: Boolean): Unit {{ borrow val item = view(source); while (flag) {{ consume(item); break }} }}").unwrap();
        }
        text.push_str("fun entry(): Unit {\n");
        for i in 0..n {
            writeln!(text, "run{i}(\"msg\", true)").unwrap();
        }
        text.push_str("}\n");
        let mut sources = SourceMap::new();
        let (source, parsed) =
            unit_lower_test_support::parsed(&mut sources, "invariant_count.ko", &text);
        let inputs = [SourceUnitInput::memory_document(source, &parsed)];
        let (environment, types) = standard_environments();
        let (names, typed, owned) =
            unit_lower_test_support::analyze(&sources, &inputs, &environment, &types);
        let decl = names
            .names()
            .index()
            .declarations()
            .iter()
            .find(|decl| decl.name() == "entry")
            .unwrap()
            .id();
        let ((result, routes), counts) = observe(|| {
            crate::ssa::refine::observe_routing(|| {
                crate::ssa::unit_lower::lower_scalar_unit_with_entry(
                    &sources, &inputs, &names, &types, &typed, &owned, decl,
                )
            })
        });
        let (program, entry) = result.unwrap();
        assert_eq!(
            routes
                .iter()
                .filter(|name| name.starts_with("koven.run"))
                .count(),
            n
        );
        assert_eq!(owned.ownership().borrow_results().bindings().len(), n);
        assert_eq!(counts.invariant_loop_index_rows, n, "{counts:?}");
        assert_eq!(counts.invariant_loop_candidate_rows, n, "{counts:?}");
        assert_eq!(counts.invariant_loop_queries, 2 * n, "{counts:?}");
        eprintln!(
            "N={n}: setup={n}, admission candidates={n}, emission inquiries={}",
            2 * n
        );
        crate::ssa::verify::verify_program(&program).unwrap();
        crate::llvm::render_verified_program_with_entry(&program, entry).unwrap();
    }
}

#[test]
fn named_class_double_borrow_builds_one_exact_loan_index_and_rejects_duplicates() {
    fn measure(n: usize, borrows: usize) -> (usize, Counts) {
        let mut text = String::from("class Node {}\nfun inspect(node: Node): Unit {}\n");
        text.push_str("fun marker(): Unit {}\n");
        for i in 0..n.max(1) {
            let statements = if n == 0 {
                // The final operation is not a borrow of the same owner:
                // this must not enroll the function in the bounded sequence.
                "inspect(node); inspect(node); marker()".to_owned()
            } else {
                vec!["inspect(node)"; borrows].join("; ")
            };
            writeln!(text, "fun run{i}(own node: Node): Unit {{ {statements} }}").unwrap();
        }
        text.push_str("fun entry(): Unit {\n");
        for i in 0..n.max(1) {
            writeln!(text, "run{i}(Node())").unwrap();
        }
        text.push_str("}\n");

        let mut sources = SourceMap::new();
        let (source, parsed) =
            unit_lower_test_support::parsed(&mut sources, "named-class-count.ko", &text);
        let inputs = [SourceUnitInput::memory_document(source, &parsed)];
        let (environment, types) = standard_environments();
        let (names, typed, owned) =
            unit_lower_test_support::analyze(&sources, &inputs, &environment, &types);
        let entry = names
            .names()
            .index()
            .declarations()
            .iter()
            .find(|d| d.name() == "entry")
            .unwrap()
            .id();
        let ((lowered, routes), counts) = observe(|| {
            crate::ssa::refine::observe_routing(|| {
                crate::ssa::unit_lower::lower_scalar_unit_with_entry(
                    &sources, &inputs, &names, &types, &typed, &owned, entry,
                )
            })
        });
        let (program, _) = lowered.expect("real ordinary Unit");
        crate::ssa::verify::verify_program(&program).unwrap();
        assert_eq!(
            routes.iter().filter(|name| name.contains(".run")).count(),
            n
        );

        let loans = owned.ownership().loans();
        if n != 0 {
            let loan = &loans[0];
            assert!(
                super::super::RefineDropIndex::default()
                    .exact_call_loan(loan.call(), loan.argument(), loans)
                    .is_some()
            );
            let mut duplicate = loans.to_vec();
            duplicate.push(loan.clone());
            assert!(
                super::super::RefineDropIndex::default()
                    .exact_call_loan(loan.call(), loan.argument(), &duplicate)
                    .is_none()
            );
        }
        (loans.len(), counts)
    }

    let (_, none) = measure(0, 0);
    assert_eq!(none.exact_call_loan_index_rows, 0);
    assert_eq!(none.exact_call_loan_queries, 0);
    for (n, borrows) in [(8, 2), (16, 2), (8, 3)] {
        let (loans, counts) = measure(n, borrows);
        assert_eq!(
            counts.exact_call_loan_index_rows, loans,
            "one Unit index build"
        );
        assert_eq!(
            counts.exact_call_loan_queries,
            borrows * n,
            "one lookup per actual borrow"
        );
    }
}
