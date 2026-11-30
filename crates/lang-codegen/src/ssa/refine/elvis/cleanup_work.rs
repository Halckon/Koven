//! Actual ordinary-Unit Elvis cleanup selection work, not whole SSA work.
use std::{cell::Cell, fmt::Write};

thread_local! {
    static COUNTS: Cell<Option<(usize, usize, usize)>> = const { Cell::new(None) };
}

fn update(change: impl FnOnce(&mut (usize, usize, usize))) {
    COUNTS.with(|counts| {
        if let Some(mut values) = counts.get() {
            change(&mut values);
            counts.set(Some(values));
        }
    });
}

pub(super) fn probe() {
    update(|counts| counts.0 += 1);
}

pub(super) fn visit(matched: bool) {
    update(|counts| {
        counts.1 += 1;
        counts.2 += usize::from(!matched);
    });
}

#[test]
fn ordinary_owned_elvis_cleanup_visits_only_exact_return_rows() {
    use crate::{
        native_tests::boxed_enum_tests::unit_source::UnitSource,
        ssa::{
            model::{Operation, TerminatorKind},
            refine::observe_routing,
        },
    };
    use lang_frontend::name_resolution::SymbolKind;

    for size in [8, 16] {
        let mut source =
            String::from("class Node {}\nfun make(): Node? = Node()\nfun read(x: Node) {}\n");
        for index in 0..size {
            writeln!(
                source,
                "fun unrelated{index}(own dropped: Node?): Unit {{}}"
            )
            .unwrap();
            writeln!(source, "fun unwrap{index}() {{ val selected = ((make())) ?: return\n val used = read(selected) }}").unwrap();
        }
        source += "fun entry(): Unit {\n";
        for index in 0..size {
            writeln!(source, "unrelated{index}(null)\nunwrap{index}()").unwrap();
        }
        source += "}";
        let unit = UnitSource::analyze("ordinary-elvis-work.ko", &source).unwrap();
        unit.assert_frontend_clean();
        struct Reset;
        impl Drop for Reset {
            fn drop(&mut self) {
                COUNTS.with(|counts| counts.set(None));
            }
        }
        COUNTS.with(|counts| assert!(counts.replace(Some((0, 0, 0))).is_none()));
        let _reset = Reset;
        let (result, routes) =
            observe_routing(|| unit.lower_entry(unit.declaration("entry", SymbolKind::Function)));
        let (program, entry) = result.unwrap();
        let unwraps = program.modules[0]
            .functions
            .iter()
            .filter(|f| f.name.contains(".unwrap"));
        assert_eq!(unwraps.clone().count(), size);
        for function in unwraps {
            assert!(routes.contains(&function.name), "{routes:?}");
            assert!(function.blocks.iter().any(|block| matches!(
                block.terminator.as_ref().map(|term| &term.kind),
                Some(TerminatorKind::NullableBranch { .. })
            )));
            assert_eq!(
                function
                    .instructions
                    .iter()
                    .filter(|instruction| matches!(
                        instruction.operation,
                        Operation::NullableTake { .. }
                    ))
                    .count(),
                1
            );
        }
        crate::ssa::verify::verify_program(&program).unwrap();
        crate::llvm::render_verified_program_with_entry(&program, entry).unwrap();

        assert_eq!(
            COUNTS.with(|counts| counts.take().unwrap()),
            (2 * size, 2 * size, 0)
        );
    }
}
