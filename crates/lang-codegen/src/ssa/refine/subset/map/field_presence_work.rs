use std::{cell::Cell, fmt::Write};

thread_local! {
    static COUNTS: Cell<Option<(usize, usize, usize)>> = const { Cell::new(None) };
}

fn update(change: impl FnOnce(&mut (usize, usize, usize))) {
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

pub(super) fn visit(exact: bool) {
    update(|work| {
        work.1 += 1;
        work.2 += usize::from(!exact);
    });
}

#[test]
fn temporary_string_field_presence_only_checks_exact_drop_rows() {
    use crate::{
        native_tests::boxed_enum_tests::unit_source::UnitSource,
        ssa::{model::Operation, refine::observe_routing},
    };
    use lang_frontend::name_resolution::SymbolKind;

    for size in [8, 16] {
        let mut source = String::from(
            "class Leaf(val label: String?) {}\nclass Parent(val leaf: Leaf) {}\nfun make(): Parent = Parent(Leaf(\"\".clone()))\n",
        );
        for i in 0..size {
            writeln!(source, "fun unrelated{i}(own lost: Parent): Unit {{}}").unwrap();
            writeln!(source, "fun check{i}(): Unit {{ if ((make()).leaf.label != null) {{ println(\"present\") }} }}").unwrap();
        }
        source += "fun entry(): Unit {\n";
        for i in 0..size {
            writeln!(source, "unrelated{i}(make())\ncheck{i}()").unwrap();
        }
        source += "}";
        let unit = UnitSource::analyze("temporary-string-field-work.ko", &source).unwrap();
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
        let checks = program.modules[0]
            .functions
            .iter()
            .filter(|f| f.name.contains(".check"));
        assert_eq!(checks.clone().count(), size);
        for function in checks {
            assert!(routes.contains(&function.name), "{routes:?}");
            assert!(
                function
                    .instructions
                    .iter()
                    .any(|i| matches!(i.operation, Operation::Drop { .. }))
            );
        }
        crate::ssa::verify::verify_program(&program).unwrap();
        crate::llvm::render_verified_program_with_entry(&program, entry).unwrap();
        assert_eq!(
            COUNTS.with(|counts| counts.take().unwrap()),
            (size, size, 0)
        );
    }
}
