//! Count real Refine Range rows and probes, not timed rebuilds.
use std::{cell::Cell, fmt::Write};

#[derive(Clone, Copy, Default, Debug)]
pub(in crate::ssa::refine) struct Work {
    pub(super) rows: usize,
    pub(super) probes: [usize; 3],
    pub(in crate::ssa::refine) named_binding_probes: usize,
}

thread_local! {
    static WORK: Cell<Option<Work>> = const { Cell::new(None) };
}

pub(in crate::ssa::refine) fn visit(update: impl FnOnce(&mut Work)) {
    WORK.with(|counter| {
        if let Some(mut work) = counter.get() {
            update(&mut work);
            counter.set(Some(work));
        }
    });
}

fn measure(code: impl FnOnce()) -> Work {
    struct Reset;
    impl Drop for Reset {
        fn drop(&mut self) {
            WORK.with(|work| work.set(None));
        }
    }
    WORK.with(|work| assert!(work.replace(Some(Work::default())).is_none()));
    let _reset = Reset;
    code();
    WORK.with(|work| work.take().unwrap())
}

#[test]
fn ordinary_range_use_queries_scale_with_exact_roles() {
    let count = |total| {
        let mut source = String::from(
            "package app\nimport koven.algorithms.take\n\
             fun id(xs: List<Int>): borrow List<Int> from xs = xs\n\
             fun useView(v: View<Int>): Unit {}\nfun useInt(i: Int): Unit {}\n",
        );
        for i in 0..total {
            writeln!(
                source,
                "fun call{i}(): Unit {{ val xs = listOf(7,9); useView(take(id(xs), 1)) }}"
            )
            .unwrap();
            writeln!(source, "fun loop{i}(): Unit {{ val xs = listOf(7,9); for (i in take(id(xs), 1)) {{ useInt(i) }} }}").unwrap();
        }
        source += "fun main(): Unit {\n";
        for i in 0..total {
            writeln!(source, "call{i}(); loop{i}()").unwrap();
        }
        source += "}";
        let counts = measure(|| {
            let (program, entry) =
                crate::ssa::range_lowering_tests::unit_with_provider_order(&source, "", true);
            let module = program.module(entry.module()).unwrap();
            let ranges = module
                .functions
                .iter()
                .filter(|function| {
                    function.instructions.iter().any(|inst| {
                        matches!(
                            inst.operation,
                            crate::ssa::model::Operation::RangeCall { .. }
                        )
                    })
                })
                .count();
            assert_eq!(ranges, 2 * total);
            crate::llvm::render_verified_program_with_entry(&program, entry).unwrap();
        });
        eprintln!("{total} call/iteration pairs: {counts:?}");
        counts
    };
    let small = count(8);
    let large = count(16);
    assert_eq!(
        (small.rows, large.rows),
        (16, 32),
        "one index traversal of actual facts"
    );
    for (small, large) in small.probes.into_iter().zip(large.probes) {
        assert!(small >= 8, "each real semantic role was exercised");
        assert!((2 * small - 8..=2 * small).contains(&large));
    }
}

#[test]
fn named_range_binding_admission_reuses_the_unit_binding_index() {
    use crate::ssa::{
        model::Operation,
        refine::{observe_routing, receiver_receipt::work_count},
    };

    for total in [4, 8] {
        let mut source = String::from(
            "package app\nimport koven.algorithms.take\nfun read(v: View<Int>): Unit { val n = v.size }\n",
        );
        for i in 0..total {
            writeln!(
                source,
                "fun scan{i}(): Unit {{ val root = listOf(7, 9); borrow val part = take(root, 1); read(part) }}"
            )
            .unwrap();
        }
        source += "fun main(): Unit {\n";
        for i in 0..total {
            writeln!(source, "scan{i}()").unwrap();
        }
        source += "}";
        let (counts, work) = work_count::observe(|| {
            measure(|| {
                let ((program, entry), routes) = observe_routing(|| {
                    crate::ssa::range_lowering_tests::unit_with_provider_order(&source, "", true)
                });
                let functions = &program.module(entry.module()).unwrap().functions;
                for i in 0..total {
                    let worker = functions
                        .iter()
                        .find(|worker| worker.name.contains(&format!(".scan{i}.")))
                        .expect("real reachable worker");
                    assert!(routes.contains(&worker.name), "{routes:?}");
                    assert_eq!(
                        worker
                            .instructions
                            .iter()
                            .filter(|inst| {
                                matches!(inst.operation, Operation::RangeCall { .. })
                            })
                            .count(),
                        1
                    );
                }
                crate::llvm::render_verified_program_with_entry(&program, entry).unwrap();
            })
        });
        assert_eq!(work.binding_initializer_index_rows, total, "{work:?}");
        assert_eq!(counts.named_binding_probes, total, "{counts:?}");
    }
}

#[test]
fn ambiguous_inline_range_still_reports_presence_without_granting_source() {
    use super::{RangeRole, RefineDropIndex};
    use crate::native_tests::boxed_enum_tests::unit_source::UnitSource;
    use lang_frontend::ownership_checking::RangeUseSite;
    let std = include_str!("../../../../../lang-std/koven/algorithms/ranges.ko")
        .strip_prefix("package koven.algorithms\n")
        .unwrap();
    let source = format!(
        "{std}
        fun id(xs: List<Int>): borrow List<Int> from xs = xs
        fun useView(v: View<Int>): Unit {{}}
        fun useInt(i: Int): Unit {{}}
        fun first(): Unit {{ val xs = listOf(7,9); useView(take(id(xs), 1)) }}
        fun second(): Unit {{ val xs = listOf(7,9); for (i in take(id(xs), 1)) {{ useInt(i) }} }}"
    );
    let unit = UnitSource::analyze_with_type_environment(
        "range-index-rows.ko",
        &source,
        |sources, source, types| {
            types.authorize_range_source(sources, source).unwrap();
            types
                .authorize_range_extension_source(sources, source)
                .unwrap();
        },
    )
    .unwrap();
    let rows = unit.ownership().borrow_results().range_uses();
    let [call, iteration] = rows else {
        panic!("two real Range-use roles");
    };
    let RangeUseSite::Call(consumer) = call.site() else {
        panic!("first use is synchronous");
    };
    assert_eq!(iteration.site(), RangeUseSite::Iteration);
    assert!(call.upstream_source_loan().is_some());
    assert!(iteration.upstream_source_loan().is_some());
    let index = RefineDropIndex::default();
    let rows = [call.clone(), iteration.clone(), call.clone()];
    assert!(index.inline_range(&rows, call.expression()).is_none());
    assert_eq!(
        index.inline_range(&rows, iteration.expression()),
        Some(iteration)
    );
    assert!(index.has_range_use(&rows, call.expression(), RangeRole::ImmediateSource));
    assert!(!index.has_range_use(&rows, iteration.expression(), RangeRole::ImmediateSource));
    assert!(index.has_range_use(&rows, iteration.expression(), RangeRole::IterationSource));
    assert!(!index.has_range_use(&rows, call.expression(), RangeRole::IterationSource));
    assert!(index.has_range_use(&rows, consumer, RangeRole::CallConsumer));
    assert!(!index.has_range_use(&rows, call.expression(), RangeRole::CallConsumer));
}
