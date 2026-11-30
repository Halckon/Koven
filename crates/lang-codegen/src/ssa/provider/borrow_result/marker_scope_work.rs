use lang_frontend::name_resolution::SymbolKind;
use std::cell::Cell;

thread_local! { static VISITS: Cell<Option<[usize; 3]>> = const { Cell::new(None) }; }

pub(super) fn visit(column: usize) {
    VISITS.with(|slot| {
        if let Some(mut current) = slot.get() {
            current[column] += 1;
            slot.set(Some(current));
        }
    });
}

fn measure(scopes: usize) -> [usize; 3] {
    let unit = super::lexical_end_work::ordinary_lexical_range_unit(scopes);
    let rows = unit.ownership().borrow_results().bindings();
    assert_eq!(rows.len(), scopes * 2);
    for row in rows {
        let spelling = unit.sources().slice(row.marker_span()).unwrap();
        assert_eq!(spelling, "borrow");
    }
    let main = unit.declaration("main", SymbolKind::Function);
    assert!(VISITS.with(|slot| slot.replace(Some([0; 3]))).is_none());
    let lowered = unit.lower_entry(main);
    let counts = VISITS.with(|slot| slot.replace(None)).unwrap();
    let (program, _) = lowered.expect("ordinary exact lexical source");
    crate::ssa::verify::verify_program(&program).unwrap();
    let mut repeated = rows.to_vec();
    if let Some(first) = rows.first().cloned() {
        repeated.push(first);
    }
    let index = super::lexical_marker::LexicalMarkers::build(&repeated);
    let mut foreign = lang_frontend::source::SourceMap::new();
    let same_positions = " ".repeat(
        rows.iter()
            .map(|row| row.marker_span().end())
            .max()
            .unwrap_or_default(),
    );
    let source = foreign.add_source("foreign.ko", &same_positions).unwrap();
    for (ordinal, original) in rows.iter().enumerate() {
        let marker = original.marker_span();
        assert_eq!(
            index.ordinal(marker),
            Some(ordinal),
            "same spelling does not merge distinct binders"
        );
        let mismatched = foreign.span(source, marker.start(), marker.end()).unwrap();
        assert_ne!(marker, mismatched);
        assert_eq!(
            index.ordinal(mismatched),
            None,
            "same offsets in a foreign SourceMap cannot match"
        );
    }
    counts
}

#[test]
fn actual_lexical_binding_marker_lookup_work() {
    let counts = [0, 8, 16].map(measure);
    eprintln!("ordinary exact marker queries, binding row visits, hits: {counts:?}");
    assert_eq!(counts, [[0, 0, 0], [32, 16, 32], [64, 32, 64]]);
}
