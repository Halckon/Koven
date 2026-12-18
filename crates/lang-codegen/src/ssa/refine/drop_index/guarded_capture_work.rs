//! Targeted row counts for real guarded callable cleanup, not whole compiler complexity.
use std::{cell::Cell, fmt::Write};

#[derive(Clone, Copy, Debug, Default)]
pub(in crate::ssa::refine) struct Counts {
    pub(in crate::ssa::refine) exact_rows: usize,
    pub(in crate::ssa::refine) layout_candidates: usize,
}
thread_local! {
    static COUNTS: Cell<Option<Counts>> = const { Cell::new(None) };
}
pub(in crate::ssa::refine) fn visit(update: impl FnOnce(&mut Counts)) {
    COUNTS.with(|slot| {
        if let Some(mut counts) = slot.get() {
            update(&mut counts);
            slot.set(Some(counts));
        }
    });
}

fn measured(n: usize) -> Counts {
    use crate::native_tests::boxed_enum_tests::unit_source::UnitSource;
    use lang_frontend::name_resolution::SymbolKind;
    let mut src = String::from("fun read(n: Int) {}\n");
    for i in 0..n {
        writeln!(
            src,
            "fun f{i}(xs: List<Int>, flag: Boolean) {{ for (n in xs) {{
var g: () -> Unit = {{}}
if (flag) {{ g = ({{ read(n) }}) }} else {{ g = ({{}}) }}
val f: move () -> Unit = move {{ g() }}
val used = f()
break }} }}"
        )
        .unwrap();
    }
    src.push_str("fun entry(xs: List<Int>, flag: Boolean) {\n");
    for i in 0..n {
        writeln!(src, "f{i}(xs, flag)").unwrap();
    }
    src.push_str("}\n");
    let unit = UnitSource::analyze("guarded-scale.ko", &src).unwrap();
    unit.assert_frontend_clean();
    let entry = unit.declaration("entry", SymbolKind::Function);
    struct Reset;
    impl Drop for Reset {
        fn drop(&mut self) {
            COUNTS.with(|slot| slot.set(None));
        }
    }
    let _reset = Reset;
    COUNTS.with(|slot| assert!(slot.replace(Some(Counts::default())).is_none()));
    let (program, _) = unit.lower_entry(entry).expect("all guarded callers lower");
    let counts = COUNTS.with(|slot| slot.take().unwrap());
    crate::ssa::verify::verify_program(&program).unwrap();
    counts
}

#[test]
fn guarded_cleanup_dropout_looks_at_only_the_local_point_and_plan() {
    let small = measured(4);
    let large = measured(8);
    assert!(
        small.exact_rows >= 4 * 4 && small.exact_rows <= 4 * 6,
        "{small:?}"
    );
    assert_eq!(
        large.exact_rows,
        2 * small.exact_rows,
        "{small:?}, {large:?}"
    );
    assert_eq!(small.layout_candidates, 4, "{small:?}");
    assert_eq!(large.layout_candidates, 8, "{large:?}");
}

/// Count candidate rows visited by exact drop-ordinal lookups in Refine.
fn measured_preformed(n: usize) -> Counts {
    use crate::native_tests::boxed_enum_tests::unit_source::UnitSource;
    use lang_frontend::name_resolution::SymbolKind;
    let mut src =
        String::from("fun read(xs: List<Int>) {}\nfun invoke(f: () -> Unit) { val used = f() }\n");
    for i in 0..n {
        writeln!(
            src,
            "fun f{i}(own xs: List<Int>, own ys: List<Int>, flag: Boolean) {{
    val one: () -> Unit = {{ read(xs) }}
    val two: () -> Unit = {{ read(ys) }}
    val selected = if (flag) one else two
    val used = invoke(selected)
}}"
        )
        .unwrap();
    }
    src.push_str("fun entry(flag: Boolean) {\n");
    for i in 0..n {
        writeln!(src, "f{i}(listOf(7), listOf(9), flag)").unwrap();
    }
    src.push_str("}\n");
    let unit = UnitSource::analyze("preformed-scale.ko", &src).unwrap();
    unit.assert_frontend_clean();
    let entry = unit.declaration("entry", SymbolKind::Function);
    struct Reset;
    impl Drop for Reset {
        fn drop(&mut self) {
            COUNTS.with(|slot| slot.set(None));
        }
    }
    let _reset = Reset;
    COUNTS.with(|slot| assert!(slot.replace(Some(Counts::default())).is_none()));
    let (program, _) = unit
        .lower_entry(entry)
        .expect("all preformed callers lower");
    let counts = COUNTS.with(|slot| slot.take().unwrap());
    crate::ssa::verify::verify_program(&program).unwrap();
    counts
}

#[test]
fn preformed_cleanup_visits_only_indexed_point_rows_as_sites_double() {
    let small = measured_preformed(8);
    let large = measured_preformed(16);
    // This counts only rows considered by exact_drop_ordinal. It does not
    // measure FE loan walks, index construction, ordinary drop emission,
    // or end-to-end compiler time.
    assert!((4 * 8..=12 * 8).contains(&small.exact_rows), "{small:?}");
    assert_eq!(
        large.exact_rows,
        2 * small.exact_rows,
        "{small:?} / {large:?}"
    );
}
