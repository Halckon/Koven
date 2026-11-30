use std::{cell::Cell, fmt::Write};

thread_local! {
    static COUNTS: Cell<Option<(usize, usize)>> = const { Cell::new(None) };
}

fn update(change: impl FnOnce(&mut (usize, usize))) {
    COUNTS.with(|counts| {
        if let Some(mut work) = counts.get() {
            change(&mut work);
            counts.set(Some(work));
        }
    });
}

pub(super) fn probe() {
    update(|work| work.0 += 1);
}

pub(super) fn visit() {
    update(|work| work.1 += 1);
}

#[test]
fn element_compound_assignment_drop_proofs_do_not_visit_unrelated_rows() {
    use crate::{
        native_tests::boxed_enum_tests::unit_source::UnitSource,
        ssa::{model::Operation, refine::observe_routing},
    };
    use lang_frontend::name_resolution::SymbolKind;

    for size in [8, 16] {
        let mut source = String::from("class Node {}\n");
        for i in 0..size {
            writeln!(source, "fun unrelated{i}(own dropped: Node): Unit {{}}").unwrap();
        }
        source += "fun change(): Unit {\nvar xs = mutableListOf(10)\n";
        for _ in 0..size {
            source += "xs[0] += 1\n";
        }
        source += "}\nfun entry(): Unit {\n";
        for i in 0..size {
            writeln!(source, "unrelated{i}(Node())").unwrap();
        }
        source += "change()\n}";
        let unit = UnitSource::analyze("compound-drop-work.ko", &source).unwrap();
        unit.assert_frontend_clean();
        struct Reset;
        impl Drop for Reset {
            fn drop(&mut self) {
                COUNTS.with(|counts| counts.set(None));
            }
        }
        COUNTS.with(|counts| assert!(counts.replace(Some((0, 0))).is_none()));
        let _reset = Reset;
        let (result, routes) =
            observe_routing(|| unit.lower_entry(unit.declaration("entry", SymbolKind::Function)));
        let (program, entry) = result.unwrap();
        let change = program.modules[0]
            .functions
            .iter()
            .find(|f| f.name.contains(".change"))
            .unwrap();
        assert!(routes.contains(&change.name), "{routes:?}");
        assert_eq!(
            change
                .instructions
                .iter()
                .filter(|instruction| matches!(
                    instruction.operation,
                    Operation::ContainerReplace { .. }
                ))
                .count(),
            size,
        );
        crate::ssa::verify::verify_program(&program).unwrap();
        crate::llvm::render_verified_program_with_entry(&program, entry).unwrap();
        assert_eq!(COUNTS.with(|counts| counts.take().unwrap()), (size, 0));
    }
}
