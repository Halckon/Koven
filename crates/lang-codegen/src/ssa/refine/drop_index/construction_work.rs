//! Count constructor-plan rows and probes, not elapsed time or other work.
use std::{cell::Cell, fmt::Write};

thread_local! {
    static COUNTS: Cell<Option<(usize, usize)>> = const { Cell::new(None) };
}

pub(super) fn visit(update: impl FnOnce(&mut (usize, usize))) {
    COUNTS.with(|counts| {
        if let Some(mut current) = counts.get() {
            update(&mut current);
            counts.set(Some(current));
        }
    });
}

fn measure(work: impl FnOnce()) -> (usize, usize) {
    struct Reset;
    impl Drop for Reset {
        fn drop(&mut self) {
            COUNTS.with(|counts| counts.set(None));
        }
    }
    COUNTS.with(|counts| assert!(counts.replace(Some((0, 0))).is_none()));
    let _reset = Reset;
    work();
    COUNTS.with(|counts| counts.take().unwrap())
}

#[test]
fn ordinary_constructor_plans_index_once_at_eight_and_sixteen_callers() {
    use crate::{
        native_tests::boxed_enum_tests::unit_source::UnitSource, ssa::refine::observe_routing,
    };
    use lang_frontend::name_resolution::SymbolKind;

    let count = |callers| {
        let mut source = String::from("class Node {}\nfun see(node: Node): Unit {}\n");
        for i in 0..callers {
            writeln!(source, "fun overwrite{i}(own input: Node?): Unit {{ var x = input\nwhen(x) {{ null -> {{}}\nelse -> {{ x = Node()\nif(x != null) {{ see(x) }} }} }} }}").unwrap();
        }
        source += "fun entry(): Unit {\n";
        for i in 0..callers {
            writeln!(source, "overwrite{i}(null)").unwrap();
        }
        source += "}";
        let unit = UnitSource::analyze("constructor-plan-work.ko", &source).unwrap();
        unit.assert_frontend_clean();
        let facts = unit.ownership().construction_plans();
        assert_eq!(facts.len(), callers, "just the distinct RHS constructions");
        let counts = measure(|| {
            let (lowered, routes) = observe_routing(|| {
                unit.lower_entry(unit.declaration("entry", SymbolKind::Function))
            });
            let (program, entry) = lowered.unwrap();
            assert_eq!(
                routes
                    .iter()
                    .filter(|name| name.contains(".overwrite"))
                    .count(),
                callers,
                "{routes:?}"
            );
            crate::ssa::verify::verify_program(&program).unwrap();
            crate::llvm::render_verified_program_with_entry(&program, entry).unwrap();
        });
        assert_eq!(counts.0, facts.len(), "one scan for the entire Unit");
        assert!(
            counts.1 >= 2 * callers,
            "both slot and constructor gates probe the index"
        );
        counts
    };
    let small = count(8);
    let large = count(16);
    assert_eq!(large, (2 * small.0, 2 * small.1));
}

#[test]
fn duplicate_constructor_rows_are_rejected_without_masking_another_plan() {
    use crate::native_tests::boxed_enum_tests::unit_source::UnitSource;
    let unit = UnitSource::analyze(
        "duplicate-construction-plan.ko",
        "class Node {}\nfun entry(): Unit { val left = Node(); val right = Node() }",
    )
    .unwrap();
    let [first, other] = unit.ownership().construction_plans() else {
        panic!("two actual frontend constructor facts");
    };
    let facts = [first.clone(), other.clone(), first.clone()];
    let index = super::RefineDropIndex::default();
    assert!(
        index
            .unique_construction_plan(&facts, first.construction())
            .is_none()
    );
    assert_eq!(
        index.unique_construction_plan(&facts, other.construction()),
        Some(other)
    );
}

#[test]
fn terminated_constructors_probe_once_per_caller_without_allocating() {
    use crate::{
        native_tests::boxed_enum_tests::unit_source::UnitSource,
        ssa::{model::Operation, refine::observe_routing},
    };
    use lang_frontend::name_resolution::SymbolKind;
    for callers in [8, 16] {
        let mut source =
            String::from("class Node(val first: Int, val second: Int)\nfun prefix(): Int = 1\n");
        for index in 0..callers {
            writeln!(
                source,
                "fun terminate{index}(flag: Boolean): Unit {{ val result = Node(prefix(), if (flag) {{ loop {{ return }}; 1 }} else {{ loop {{ return }}; 2 }}) }}"
            )
            .unwrap();
        }
        source += "fun entry(): Unit {\n";
        for index in 0..callers {
            writeln!(source, "terminate{index}(true)").unwrap();
        }
        source += "}";
        let unit = UnitSource::analyze("terminated-constructor-work.ko", &source).unwrap();
        unit.assert_frontend_clean();
        let rows = unit.ownership().construction_plans();
        assert_eq!(rows.len(), callers);
        assert!(rows.iter().all(|row| {
            row.root_obligation().is_none()
                && row.terminating_operand().is_some()
                && row.deliveries().len() == 1
        }));
        let counts = measure(|| {
            let ((program, entry), routes) = {
                let (lowered, routes) = observe_routing(|| {
                    unit.lower_entry(unit.declaration("entry", SymbolKind::Function))
                });
                (lowered.unwrap(), routes)
            };
            let module = program.module(entry.module()).unwrap();
            let prefix = module
                .functions
                .iter()
                .find(|fun| fun.name.contains(".prefix."))
                .unwrap();
            let lowered = module
                .functions
                .iter()
                .filter(|fun| fun.name.contains(".terminate"));
            assert_eq!(lowered.clone().count(), callers);
            for fun in lowered {
                assert!(routes.contains(&fun.name), "{routes:?}");
                assert_eq!(fun.instructions.iter().filter(|op| matches!(
                    op.operation, Operation::DirectCall { callee, .. } if callee == prefix.id
                )).count(), 1);
                assert!(!fun.instructions.iter().any(|op| matches!(
                    op.operation,
                    Operation::HeapAllocate { .. } | Operation::Drop { .. }
                )));
            }
            crate::ssa::verify::verify_program(&program).unwrap();
            crate::llvm::render_verified_program_with_entry(&program, entry).unwrap();
        });
        assert_eq!(
            counts,
            (callers, callers),
            "one Unit scan and one probe per caller"
        );
    }
}
