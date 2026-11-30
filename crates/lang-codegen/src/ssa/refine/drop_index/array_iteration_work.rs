use std::{cell::Cell, fmt::Write};

thread_local! {
    static WORK: Cell<Option<(usize, usize, usize)>> = const { Cell::new(None) };
}

pub(super) fn observe(change: impl FnOnce(&mut (usize, usize, usize))) {
    WORK.with(|work| {
        if let Some(mut value) = work.get() {
            change(&mut value);
            work.set(Some(value));
        }
    });
}

#[test]
fn ordinary_array_iteration_plan_queries_follow_shared_unit_index() {
    use crate::{
        native_tests::boxed_enum_tests::unit_source::UnitSource,
        ssa::{model::Operation, refine::observe_routing},
    };
    use lang_frontend::name_resolution::SymbolKind;

    for size in [8, 16] {
        let mut source = String::new();
        for i in 0..size {
            writeln!(source, "fun scan{i}(): Unit {{ for (item in arrayOf(1, 2)) {{ if (item == 2) {{ println(\"two\") }} }} }}").unwrap();
        }
        source += "fun entry(): Unit {\n";
        for i in 0..size {
            writeln!(source, "scan{i}()").unwrap();
        }
        source += "}";
        let unit = UnitSource::analyze("ordinary-array-index-work.ko", &source).unwrap();
        unit.assert_frontend_clean();
        struct Reset;
        impl Drop for Reset {
            fn drop(&mut self) {
                WORK.with(|work| work.set(None));
            }
        }
        WORK.with(|work| assert!(work.replace(Some((0, 0, 0))).is_none()));
        let _reset = Reset;
        let (result, routes) =
            observe_routing(|| unit.lower_entry(unit.declaration("entry", SymbolKind::Function)));
        let (program, entry) = result.unwrap();
        let loops = program.modules[0]
            .functions
            .iter()
            .filter(|f| f.name.contains(".scan"));
        assert_eq!(loops.clone().count(), size);
        for function in loops {
            assert!(routes.contains(&function.name), "{routes:?}");
            assert!(
                function
                    .instructions
                    .iter()
                    .any(|i| matches!(i.operation, Operation::ContainerElementPlace { .. }))
            );
        }
        crate::ssa::verify::verify_program(&program).unwrap();
        crate::llvm::render_verified_program_with_entry(&program, entry).unwrap();
        assert_eq!(
            WORK.with(|work| work.take().unwrap()),
            (3 * size, size, 3 * size)
        );
    }
}
