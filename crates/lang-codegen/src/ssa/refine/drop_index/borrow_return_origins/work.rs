use std::{cell::Cell, fmt::Write};

thread_local! {
    static WORK: Cell<Option<(usize, usize)>> = const { Cell::new(None) };
}

pub(super) fn visit(building: bool) {
    if let Some((indexed, probes)) = WORK.get() {
        WORK.set(Some((
            indexed + usize::from(building),
            probes + usize::from(!building),
        )));
    }
}

fn measure<T>(run: impl FnOnce() -> T) -> (T, (usize, usize)) {
    struct Reset;
    impl Drop for Reset {
        fn drop(&mut self) {
            WORK.set(None);
        }
    }
    assert!(WORK.replace(Some((0, 0))).is_none());
    let _reset = Reset;
    let result = run();
    (result, WORK.take().unwrap())
}

#[test]
fn ordinary_branch_returns_share_the_published_origin_index() {
    use crate::{
        native_tests::boxed_enum_tests::unit_source::UnitSource,
        ssa::{model::Operation, refine::observe_routing},
    };
    use lang_frontend::name_resolution::SymbolKind;

    for n in [4, 8] {
        let mut source = String::from(
            "fun view(s: String): borrow String from s = s\nfun consume(s: String): Unit {}\n",
        );
        for i in 0..n {
            writeln!(
                source,
                "fun wrap{i}(s: String, flag: Boolean): borrow String from s {{ if (flag) {{ return view(s) }} else {{ return view(s) }} }}"
            ).unwrap();
            writeln!(
                source,
                "fun run{i}(flag: Boolean): Unit {{ val owner = \"kept\"; borrow val item = wrap{i}(owner, flag); consume(item) }}"
            ).unwrap();
        }
        source += "fun main(): Unit { ";
        for i in 0..n {
            write!(source, "run{i}(true); ").unwrap();
        }
        source += "}";

        let unit = UnitSource::analyze("indexed-branch-return-origins.ko", &source).unwrap();
        unit.assert_frontend_clean();
        let main = unit.declaration("main", SymbolKind::Function);
        let ((lowered, routes), (rows, probes)) =
            measure(|| observe_routing(|| unit.lower_entry(main)));
        let (program, entry) = lowered.unwrap();
        let functions = &program.module(entry.module()).unwrap().functions;
        for i in 0..n {
            let function = functions
                .iter()
                .find(|f| f.name.contains(&format!(".wrap{i}.")))
                .expect("one reachable wrapper for each caller");
            assert!(routes.contains(&function.name), "{routes:?}");
            assert_eq!(
                function
                    .instructions
                    .iter()
                    .filter(|inst| { matches!(inst.operation, Operation::BorrowCall { .. }) })
                    .count(),
                2
            );
        }
        assert_eq!(rows, unit.ownership().borrow_return_origins().len());
        assert_eq!(
            probes,
            2 * (2 * n + 1),
            "admission and lowering each query two arms per wrapper plus the shared view"
        );
        crate::llvm::render_verified_program_with_entry(&program, entry).unwrap();
    }
}
