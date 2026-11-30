use crate::ssa::unit_lower_test_support::{analyze, declaration, parsed};
use lang_frontend::{
    name_resolution::SourceUnitInput, source::SourceMap, type_checking::standard_environments,
};
use std::{cell::Cell, collections::HashSet, fmt::Write as _};

thread_local! {
    static VISITS: Cell<Option<[usize; 3]>> = const { Cell::new(None) };
}

pub(super) fn visit(column: usize) {
    VISITS.with(|slot| {
        if let Some(mut current) = slot.get() {
            current[column] += 1;
            slot.set(Some(current));
        }
    });
}

fn measure(binding_sources: usize) -> [usize; 3] {
    let mut sources = SourceMap::new();
    let (std_id, provider) = parsed(
        &mut sources,
        "ranges.ko",
        include_str!("../../../../../lang-std/koven/algorithms/ranges.ko"),
    );
    let mut main_text = String::from("package app\n");
    let mut callers = String::new();
    let mut files = Vec::new();
    // Keep real parsed sources present even when zero bindings are used.
    for i in 0..binding_sources.max(8) {
        let name = format!("p{i:02}");
        let logical = format!("app/{name}/unit.ko");
        writeln!(main_text, "import app.{name}.run{i:02}").unwrap();
        writeln!(callers, "    run{i:02}()").unwrap();
        let body = if i < binding_sources {
            "val xs = listOf(7,9); borrow val part = take(xs,1); read(part)"
        } else {
            ""
        };
        let text = format!(
            "package app.{name}\nimport koven.algorithms.take\nfun read(part: View<Int>): Unit {{}}\nfun run{i:02}(): Unit {{ {body} }}\n"
        );
        let (id, parsed) = parsed(&mut sources, &logical, &text);
        files.push((logical, id, parsed));
    }
    write!(main_text, "fun main(): Unit {{\n{callers}}}\n").unwrap();
    let (app_id, app) = parsed(&mut sources, "main.ko", &main_text);
    let mut inputs = vec![
        SourceUnitInput::new("std", "koven/algorithms/ranges.ko", std_id, &provider),
        SourceUnitInput::new("app", "app/main.ko", app_id, &app),
    ];
    inputs.extend(
        files
            .iter()
            .map(|(path, id, source)| SourceUnitInput::new("app", path, *id, source)),
    );

    assert_eq!(inputs.len(), binding_sources.max(8) + 2);
    let (environment, mut types) = standard_environments();
    types.authorize_range_source(&sources, std_id).unwrap();
    types
        .authorize_range_extension_source(&sources, std_id)
        .unwrap();
    let (names, typed, owned) = analyze(&sources, &inputs, &environment, &types);
    let rows = owned.ownership().borrow_results().bindings();
    assert_eq!(rows.len(), binding_sources);
    assert_eq!(
        rows.iter()
            .map(|row| row.binding().source_unit())
            .collect::<HashSet<_>>()
            .len(),
        binding_sources,
    );
    // Exact equal byte offsets occur across real independently rooted packages.
    if let Some(first) = rows.first() {
        assert!(
            rows.iter()
                .all(|row| row.marker_span().start() == first.marker_span().start())
        );
    }
    let main = declaration(&names, "app", "main");
    assert!(VISITS.with(|slot| slot.replace(Some([0; 3]))).is_none());
    let lowered = crate::ssa::unit_lower::lower_scalar_unit_with_entry(
        &sources, &inputs, &names, &types, &typed, &owned, main,
    );
    let counts = VISITS.with(|slot| slot.replace(None)).unwrap();
    let (program, _) = lowered.expect("real rooted ordinary range bindings");
    crate::ssa::verify::verify_program(&program).unwrap();
    counts
}

#[test]
fn actual_rooted_binding_source_lookup_work() {
    let [none, few, many] = [0, 8, 16].map(measure);
    eprintln!(
        "ordinary binding source queries, parsed-file visits, hits (10/10/18 files): {none:?} {few:?} {many:?}"
    );
    assert_eq!([none, few, many], [[0, 0, 0], [8, 10, 8], [16, 18, 16]]);

    let mut first_map = SourceMap::new();
    let mut second_map = SourceMap::new();
    let text = "fun same(): Unit {}";
    let (first_id, first) = parsed(&mut first_map, "same.ko", text);
    let (foreign_id, foreign) = parsed(&mut second_map, "same.ko", text);
    let lexed = lang_frontend::lexer::lex(&first_map, first_id).unwrap();
    let duplicate = lang_frontend::parser::parse_file(&first_map, &lexed).unwrap();
    assert_eq!(first_id, duplicate.source_id());
    assert_ne!(first_id, foreign_id);
    let index = super::binding_parsed_sources(&[&first, &foreign, &duplicate]);
    assert_eq!(index.len(), 2);
    assert!(std::ptr::eq(index[&first_id], &first));
    assert!(std::ptr::eq(index[&foreign_id], &foreign));
    let index = super::binding_parsed_sources(&[&duplicate, &first, &foreign]);
    assert!(std::ptr::eq(index[&first_id], &duplicate));
}
