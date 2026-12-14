use crate::native_tests::boxed_enum_tests::unit_source::UnitSource;
use lang_frontend::name_resolution::SymbolKind;
use std::{cell::Cell, fmt::Write as _};

thread_local! { static VISITS: Cell<Option<[usize; 3]>> = const { Cell::new(None) }; }

pub(super) fn visit(column: usize) {
    VISITS.with(|slot| {
        if let Some(mut current) = slot.get() {
            current[column] += 1;
            slot.set(Some(current));
        }
    });
}

pub(super) fn ordinary_lexical_range_unit(scopes: usize) -> UnitSource {
    let mut source = include_str!("../../../../../lang-std/koven/algorithms/ranges.ko")
        .strip_prefix("package koven.algorithms\n")
        .unwrap()
        .to_owned();
    source.push_str("\nfun read(view:View<String>):Unit{}\n");
    for i in 0..scopes {
        writeln!(
            source,
            r#"
fun scan{i}(flag:Boolean):Unit {{
    val root=listOf("first","second")
    borrow val parent=take(root,1)
    block {{
        borrow val child=(parent)
        if(flag){{read(child)}}
        read((child))
    }}
    read(parent)
}}
"#
        )
        .unwrap();
    }
    source.push_str("fun main():Unit {\n");
    for i in 0..scopes {
        writeln!(source, "scan{i}(true)").unwrap();
    }
    source.push_str("}\n");
    let unit = UnitSource::analyze_with_type_environment(
        "range-lexical-end.ko",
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
    assert_eq!(unit.ownership().borrow_results().ends().len(), scopes * 2);
    unit
}

fn measure(scopes: usize) -> [usize; 3] {
    let unit = ordinary_lexical_range_unit(scopes);
    let entry = unit.declaration("main", SymbolKind::Function);
    assert!(VISITS.with(|slot| slot.replace(Some([0; 3]))).is_none());
    let lowered = unit.lower_entry(entry);
    let counts = VISITS.with(|slot| slot.replace(None)).unwrap();
    let (program, _) = lowered.expect("real ordinary applicable lexical scope");
    crate::ssa::verify::verify_program(&program).unwrap();
    let actual = unit.ownership().borrow_results().ends();
    let mut duplicates = actual.to_vec();
    if let Some(first) = actual.first() {
        duplicates.push(*first);
    }
    let index = super::lexical_end::LexicalEnds::build(actual);
    let with_duplicate = super::lexical_end::LexicalEnds::build(&duplicates);
    for (i, end) in actual.iter().enumerate() {
        assert!(index.ends_at(end.binding(), end.point()));
        assert_eq!(
            super::lexical_end::walk_point(actual, end.binding()),
            index.point(end.binding())
        );
        assert_eq!(
            super::lexical_end::walk_point(&duplicates, end.binding()),
            with_duplicate.point(end.binding())
        );
        assert_eq!(super::lexical_end::walk_point(&[], end.binding()), None);
        assert_eq!(with_duplicate.ends_at(end.binding(), end.point()), i != 0);
        if let Some(other) = actual.iter().find(|other| other.point() != end.point()) {
            assert!(!index.ends_at(end.binding(), other.point()));
        }
    }
    counts
}

#[test]
fn actual_lexical_scope_end_fact_visits() {
    let counts = [0, 8, 16].map(measure);
    eprintln!("ordinary lexical end queries, row visits, real boundary hits: {counts:?}");
    assert_eq!(counts, [[0, 0, 0], [48, 16, 48], [96, 32, 96]]);
}
