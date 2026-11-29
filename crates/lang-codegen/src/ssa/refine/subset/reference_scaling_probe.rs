//! PR #506: verify `ssa::refine` reuses `CompilationUnitNames::references_at`
//! instead of scanning the full unit reference table on `package_qualifier`,
//! `object_name`, and `known_function` queries.

use crate::ssa::{
    refine::receiver_receipt::work_count,
    unit_lower_test_support::{analyze, parsed},
};
use lang_frontend::{
    name_resolution::SourceUnitInput, source::SourceMap, type_checking::standard_environments,
};
use std::fmt::Write;

fn measure_refine_reference_visits(member_count: usize) -> (usize, work_count::Counts) {
    let mut sources = SourceMap::new();
    let lib_text = "\
package lib
public object Singleton {
    public fun ping(): Int = 1
}
public value class Box(public val value: Int) {
    public fun get(): Int = this.value
}
";
    let mut main_text = String::from(
        "package app\nfun apply(f: (Int) -> Int, x: Int): Int = f(x)\nfun inc(x: Int): Int = x + 1\nfun entry(): Int {\n    var acc: Int = lib.Singleton.ping()\n",
    );
    for i in 0..member_count {
        writeln!(
            main_text,
            "    val x{i} = lib.Box(acc + lib.Singleton.ping())\n    acc = apply(inc, x{i}.value + x{i}.get())"
        )
        .unwrap();
    }
    main_text.push_str("    return acc\n}\n");
    let (lib_source, lib_file) = parsed(&mut sources, "lib/lib.ko", lib_text);
    let (main_source, main_file) = parsed(&mut sources, "app/main.ko", &main_text);
    let inputs = [
        SourceUnitInput::new("root", "lib/lib.ko", lib_source, &lib_file),
        SourceUnitInput::new("root", "app/main.ko", main_source, &main_file),
    ];
    let (environment, types) = standard_environments();
    let (names, typed, owned) = analyze(&sources, &inputs, &environment, &types);
    let entry = names
        .names()
        .index()
        .declarations()
        .iter()
        .find(|d| d.name() == "entry")
        .unwrap()
        .id();
    let total_refs = names.names().references().len();
    let ((lowered, routes), counts) = work_count::observe(|| {
        crate::ssa::refine::observe_routing(|| {
            crate::ssa::unit_lower::lower_scalar_unit_with_entry(
                &sources, &inputs, &names, &types, &typed, &owned, entry,
            )
        })
    });
    let (program, _) = lowered.expect("scaled Refine program must lower cleanly");
    crate::ssa::verify::verify_program(&program).unwrap();
    assert!(
        routes.iter().any(|name| name.contains("entry")),
        "entry must route through Refine: {routes:?}"
    );
    (total_refs, counts)
}

#[test]
fn refine_subset_reference_queries_scale_without_full_table_scan() {
    let (refs_small, counts_small) = measure_refine_reference_visits(16);
    let (refs_large, counts_large) = measure_refine_reference_visits(64);
    eprintln!(
        "N=16: total_refs={refs_small}, probes={}, rows={}; N=64: total_refs={refs_large}, probes={}, rows={}",
        counts_small.subset_reference_probes,
        counts_small.subset_reference_rows,
        counts_large.subset_reference_probes,
        counts_large.subset_reference_rows,
    );
    assert!(
        refs_large >= refs_small * 3,
        "reference table must scale with member count: {refs_small} -> {refs_large}"
    );
    assert!(
        counts_small.subset_reference_probes > 0 && counts_large.subset_reference_probes > 0,
        "Refine must exercise references_at probes"
    );
    assert!(
        counts_small.subset_reference_rows <= counts_small.subset_reference_probes * 2
            && counts_large.subset_reference_rows <= counts_large.subset_reference_probes * 2,
        "each binary range probe must inspect only O(1) matching rows, not the full table: small={counts_small:?}, large={counts_large:?}"
    );
    // Linear scaling: 4x input size must keep row visits bounded linearly (~4x, well below quadratic ~16x).
    assert!(
        counts_large.subset_reference_rows <= counts_small.subset_reference_rows * 5,
        "reference row visits must scale linearly rather than quadratically: small={}, large={}",
        counts_small.subset_reference_rows,
        counts_large.subset_reference_rows,
    );
}
