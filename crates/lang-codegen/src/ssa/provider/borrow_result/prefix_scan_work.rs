use crate::native_tests::boxed_enum_tests::unit_source::UnitSource;
use lang_frontend::{name_resolution::SymbolKind, ownership_checking::RangeUseSite};
use std::{cell::Cell, fmt::Write as _};

thread_local! {
    static VISITS: Cell<Option<[usize; 2]>> = const { Cell::new(None) };
}

pub(super) fn visit(column: usize) {
    VISITS.with(|visits| {
        if let Some(mut counts) = visits.get() {
            counts[column] += 1;
            visits.set(Some(counts));
        }
    });
}

fn measure(pairs: usize) -> [usize; 2] {
    let mut source = include_str!("../../../../../lang-std/koven/algorithms/ranges.ko")
        .strip_prefix("package koven.algorithms\n")
        .unwrap()
        .to_owned();
    source.push_str(
        "\nfun observe(view: View<Int>): Unit { if (view.size==1) {println(\"one\")} }\n",
    );
    for i in 0..pairs {
        writeln!(source,
            "fun named{i}(): Unit {{ val xs=listOf(7,9); borrow val part=take(xs,1); observe(part) }}\n\
             fun inline{i}(): Unit {{ val ys=listOf(8,9); observe(take(ys,1)) }}").unwrap();
    }
    source.push_str("fun main(): Unit {\n");
    for i in 0..pairs {
        writeln!(source, "named{i}(); inline{i}()").unwrap();
    }
    source.push_str("}\n");
    let unit = UnitSource::analyze_with_type_environment(
        "actual-range-prefixes.ko",
        &source,
        |sources, source, types| {
            types.authorize_range_source(sources, source).unwrap();
            types
                .authorize_range_extension_source(sources, source)
                .unwrap();
        },
    )
    .unwrap();
    unit.assert_frontend_clean();
    let borrow_results = unit.ownership().borrow_results();
    assert_eq!(
        borrow_results.bindings().len(),
        pairs,
        "actual named descriptors"
    );
    assert_eq!(
        borrow_results
            .range_uses()
            .iter()
            .filter(|row| matches!(row.site(), RangeUseSite::Call(_)))
            .count(),
        pairs,
        "actual inline synchronous prefixes"
    );
    let main = unit.declaration("main", SymbolKind::Function);
    assert!(VISITS.with(|visits| visits.replace(Some([0; 2]))).is_none());
    let lowered = unit.lower_entry(main);
    let counts = VISITS.with(|visits| visits.replace(None)).unwrap();
    let (program, _) = lowered.expect("real ordinary supported source");
    crate::ssa::verify::verify_program(&program).unwrap();
    // The production query must match the old ordered full selector test,
    // including duplicate occurrences, not merely return no unrelated rows.
    let mut rows = borrow_results.range_uses().to_vec();
    if let Some(first) = rows.first().cloned() {
        rows.push(first);
    }
    let index = super::range_prefix::CallPrefixes::build(&rows);
    for row in &rows {
        let RangeUseSite::Call(call) = row.site() else {
            continue;
        };
        assert_eq!(
            index.matching(call.source_unit(), row.origin()),
            super::range_prefix::walk_matching(&rows, call.source_unit(), row.origin())
        );
        assert!(
            index
                .matching(call.source_unit(), row.origin())
                .contains(&call)
        );
    }
    for row in borrow_results.bindings() {
        assert!(
            index
                .matching(row.binding().source_unit(), row.origin())
                .is_empty()
        );
    }
    counts
}

#[test]
fn actual_prefix_scope_rows_are_indexed_once_per_unit() {
    let counts = [0, 8, 16].map(measure);
    eprintln!("actual ordinary prefix queries and row visits: {counts:?}");
    assert_eq!(counts, [[0, 0], [8, 8], [16, 16]]);
}
