use std::{cell::Cell, fmt::Write};

thread_local! {
    static WORK: Cell<Option<(usize, usize)>> = const { Cell::new(None) };
    static FORWARDED: Cell<Option<[usize; 3]>> = const { Cell::new(None) };
}

pub(super) fn visit(building: bool) {
    if let Some((indexed, probes)) = WORK.get() {
        WORK.set(Some((
            indexed + usize::from(building),
            probes + usize::from(!building),
        )));
    }
}

pub(in crate::ssa::refine::drop_index) fn visit_forwarded(unique: Option<bool>) {
    if let Some(mut work) = FORWARDED.get() {
        let index = unique.map_or(0, |unique| if unique { 2 } else { 1 });
        work[index] += 1;
        FORWARDED.set(Some(work));
    }
}

fn measure<T>(run: impl FnOnce() -> T) -> (T, (usize, usize), [usize; 3]) {
    struct Reset;
    impl Drop for Reset {
        fn drop(&mut self) {
            WORK.set(None);
            FORWARDED.set(None);
        }
    }
    assert!(WORK.replace(Some((0, 0))).is_none());
    assert!(FORWARDED.replace(Some([0; 3])).is_none());
    let _reset = Reset;
    let result = run();
    (result, WORK.take().unwrap(), FORWARDED.take().unwrap())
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
        let ((lowered, routes), (rows, probes), [source_rows, first, unique]) =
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
        let sources = unit.ownership().borrow_results().forwarded_source_loans();
        assert_eq!(
            source_rows,
            sources.len(),
            "exactly one Unit-wide index build"
        );
        assert_eq!(
            first,
            2 * n,
            "both arms of each wrapper select their source"
        );
        assert_eq!(
            unique,
            2 * n,
            "each real production receipt checks its one source"
        );
        crate::llvm::render_verified_program_with_entry(&program, entry).unwrap();

        // Duplicate publication must not create receipt authority even when both rows
        // come from cloning an otherwise valid published source.
        let source = sources.first().unwrap();
        let repeated = [*source, *source];
        let index = super::super::RefineDropIndex::default();
        let first = index
            .forwarded_source(&repeated, source.call(), false)
            .unwrap();
        assert!(std::ptr::eq(first, &repeated[0]));
        assert!(
            index
                .forwarded_source(&repeated, source.call(), true)
                .is_none()
        );
    }
}

#[test]
fn forwarded_source_index_keeps_same_local_call_ids_in_distinct_units() {
    use crate::ssa::{
        refine::observe_routing,
        unit_lower::lower_scalar_unit_with_entry,
        unit_lower_test_support::{analyze, declaration, parsed},
    };
    use lang_frontend::{
        name_resolution::SourceUnitInput, source::SourceMap, type_checking::standard_environments,
    };

    const BODY: &str = "
fun view(s: String): borrow String from s = s
fun wrap(s: String, flag: Boolean): borrow String from s {
    if (flag) { return view(s) } else { return view(s) }
}
fun read(s: String): Unit {}
fun entry(flag: Boolean): Unit {
    val owner = \"local\"
    borrow val item = wrap(owner, flag)
    read(item)
}";
    let mut sources = SourceMap::new();
    let (p_id, p) = parsed(&mut sources, "p/main.ko", &format!("package p\n{BODY}"));
    let (q_id, q) = parsed(&mut sources, "q/main.ko", &format!("package q\n{BODY}"));
    let (main_id, main) = parsed(
        &mut sources,
        "r/main.ko",
        "package r\nfun main(): Unit { p.entry(true); q.entry(false) }",
    );
    let inputs = [
        SourceUnitInput::new("root", "p/main.ko", p_id, &p),
        SourceUnitInput::new("root", "q/main.ko", q_id, &q),
        SourceUnitInput::new("root", "r/main.ko", main_id, &main),
    ];
    let (name_env, type_env) = standard_environments();
    let (names, typed, owned) = analyze(&sources, &inputs, &name_env, &type_env);
    let actual = owned.ownership().borrow_results().forwarded_source_loans();
    let (left, right) = actual
        .iter()
        .find_map(|left| {
            actual
                .iter()
                .find(|right| {
                    left.call().expression() == right.call().expression()
                        && left.call().source_unit() != right.call().source_unit()
                })
                .map(|right| (left, right))
        })
        .expect("two independently published sources with exactly the same local call ID");
    assert_eq!(left.argument().expression(), right.argument().expression());

    // Real parallel facts with identical local IDs are individually unique.
    let index = super::super::RefineDropIndex::default();
    for source in [left, right] {
        assert!(std::ptr::eq(
            index.forwarded_source(actual, source.call(), true).unwrap(),
            source
        ));
    }

    // Repeating one row must not invalidate the other source's unique receipt.
    let repeated = [*left, *right, *left];
    let index = super::super::RefineDropIndex::default();
    assert!(
        index
            .forwarded_source(&repeated, left.call(), true)
            .is_none()
    );
    assert!(std::ptr::eq(
        index
            .forwarded_source(&repeated, left.call(), false)
            .unwrap(),
        &repeated[0]
    ));
    assert!(std::ptr::eq(
        index
            .forwarded_source(&repeated, right.call(), true)
            .unwrap(),
        &repeated[1]
    ));

    let entry = declaration(&names, "r", "main");
    let (lowered, routes) = observe_routing(|| {
        lower_scalar_unit_with_entry(&sources, &inputs, &names, &type_env, &typed, &owned, entry)
    });
    let (program, entry) = lowered.unwrap();
    for package in ["p", "q"] {
        assert!(
            routes
                .iter()
                .any(|name| name.starts_with(&format!("koven.{package}.wrap."))),
            "{routes:?}"
        );
    }
    crate::llvm::render_verified_program_with_entry(&program, entry).unwrap();
}
