use super::*;
use crate::{lexer::lex, parser::parse_file, source::SourceMap};

fn parse(sources: &mut SourceMap, path: &str, text: &str) -> ParsedFile {
    let source = sources.add_source(path, text).unwrap();
    let lexed = lex(sources, source).unwrap();
    assert!(lexed.diagnostics().is_empty());
    let parsed = parse_file(sources, &lexed).unwrap();
    assert!(
        parsed.diagnostics().is_empty(),
        "{:?}",
        parsed.diagnostics()
    );
    parsed
}

fn oracle(parsed: &ParsedFile, call: ExpressionId, nothing: Option<ExpressionId>) -> bool {
    crate::ownership_checking::borrow_result::call_use_is_straight_line(parsed, call)
        && !parsed.ast().expressions().iter().any(|(id, node)| {
            let span = parsed.ast().expressions().get(call).unwrap().span();
            span.start() <= node.span().start()
                && node.span().end() <= span.end()
                && Some(id) == nothing
        })
}

#[test]
fn every_call_matches_original_predicate_and_nothing_overlay() {
    let mut sources = SourceMap::new();
    for (i, body) in [
        "count(view(source))",
        "count((view(source)))",
        "count(view(source)); count(view(source))",
        "if (true) { count(view(source)) } else { count(view(source)) }",
        "when (true) { true -> count(view(source)); else -> count(view(source)) }",
        "return count(view(source))",
        "count(view(source)) + 1",
        "count(-view(source))",
        "count(view(source)!!)",
        "while (false) { count(view(source)) }",
        "loop { count(view(source)); break }",
        "for (item in source) { count(view(item)) }",
        "val nested = { if (true) { count(view(source)) } else { 1 } }; count(view(source))",
        "val closure = { count(view(source)) }; count(view(source))",
        "return 1; count(view(source))",
    ]
    .iter()
    .enumerate()
    {
        let text = format!("fun run(source:String):Int {{ {body} }}\nfun other():Int=1");
        let parsed = parse(&mut sources, &format!("case{i}.ko"), &text);
        // Every possible Nothing placement includes outside-call and nested-call controls.
        for nothing in
            std::iter::once(None).chain(parsed.ast().expressions().iter().map(|(id, _)| Some(id)))
        {
            let index = AdmissionIndex::new(&parsed, |id| Some(id) == nothing);
            for (id, node) in parsed.ast().expressions().iter() {
                if matches!(node.payload(), Expression::Call { .. }) {
                    assert_eq!(
                        index.allows(&parsed, id),
                        oracle(&parsed, id, nothing),
                        "{text}, {id:?}, {nothing:?}"
                    );
                }
            }
        }
    }
}

fn visits_for_calls(n: usize) -> (usize, usize) {
    let mut sources = SourceMap::new();
    let text = format!(
        "fun run(source:String):Unit {{ {} }}",
        "count(view(source));".repeat(n)
    );
    let parsed = parse(&mut sources, "visits.ko", &text);
    let index = AdmissionIndex::new(&parsed, |_| false);
    let ast_nodes = parsed.ast().items().iter().count()
        + parsed.ast().expressions().iter().count()
        + parsed.ast().statements().iter().count();
    assert_eq!(index.visits.get(), ast_nodes, "one build traversal");
    let mut calls = 0;
    for (id, node) in parsed.ast().expressions().iter() {
        if matches!(node.payload(), Expression::Call { .. }) {
            assert!(index.allows(&parsed, id));
            assert!(oracle(&parsed, id, None));
            calls += 1;
        }
    }
    assert_eq!(calls, 2 * n);
    assert_eq!(
        index.visits.get(),
        ast_nodes + calls,
        "one candidate function per query, no full AST re-scan"
    );
    // Original positive path visits all items/expressions/statements plus Nothing scan per call.
    let old = calls * (ast_nodes + parsed.ast().expressions().iter().count());
    (index.visits.get(), old)
}

#[test]
fn repeated_straight_line_calls_visit_linear_candidates() {
    let (small, old_small) = visits_for_calls(32);
    let (large, old_large) = visits_for_calls(64);
    assert!(large <= 2 * small);
    assert!(old_large > 3 * old_small);
    assert!(large < old_large);
}

#[test]
fn blocker_lookup_preserves_source_qualification_and_crossing_span_containment() {
    let mut sources = SourceMap::new();
    let source = sources.add_source("same.ko", "abcdefgh").unwrap();
    let mut foreign = SourceMap::new();
    let other = foreign.add_source("same.ko", "abcdefgh").unwrap();
    let spans = [
        sources.span(source, 0, 5).unwrap(),
        sources.span(source, 2, 6).unwrap(),
        sources.span(source, 2, 8).unwrap(),
        sources.span(source, 5, 5).unwrap(),
        foreign.span(other, 3, 4).unwrap(),
    ];
    let mut offset_only = OffsetBlockers::default();
    let mut qualified = SourceBlockers::default();
    for span in spans {
        qualified.push(span);
        offset_only.push(span);
    }
    qualified.finish();
    offset_only.finish();
    for (map, id) in [(&sources, source), (&foreign, other)] {
        for start in 0..=8 {
            for end in start..=8 {
                let outer = map.span(id, start, end).unwrap();
                assert_eq!(
                    qualified.within(outer, || {}),
                    spans.iter().any(|&span| contains(outer, span))
                );
                assert_eq!(
                    offset_only.within(outer, || {}),
                    spans
                        .iter()
                        .any(|span| start <= span.start() && span.end() <= end)
                );
            }
        }
    }
}

#[test]
fn unrelated_blockers_do_not_require_a_full_scan_per_call() {
    let mut sources = SourceMap::new();
    for n in [32, 64] {
        let text = format!(
            "fun run(source:String):Unit {{ {} }}\nfun other():Unit {{ {} }}",
            "count(view(source));".repeat(n),
            "val a = 1 + 2; val b = -1; val c = absent!!;".repeat(n)
        );
        let parsed = parse(&mut sources, &format!("blockers{n}.ko"), &text);
        let is_nothing = |id| {
            let node = parsed.ast().expressions().get(id).unwrap();
            sources.slice(node.span()).unwrap() == "absent"
        };
        let index = AdmissionIndex::new(&parsed, is_nothing);
        let before = index.visits.get();
        let mut calls = 0;
        for (id, node) in parsed.ast().expressions().iter() {
            if matches!(node.payload(), Expression::Call { .. }) {
                assert!(index.allows(&parsed, id));
                calls += 1;
            }
        }
        let visits = index.visits.get() - before;
        assert_eq!(calls, 2 * n);
        assert!(
            visits <= calls * 32,
            "{n} blockers: {visits} candidate visits"
        );
        assert!(
            visits < calls * (2 + 4 * n),
            "must avoid the old full scans"
        );
        eprintln!("{n} blocker groups: {visits} candidate visits for {calls} queries");
    }
}

#[test]
fn function_span_search_preserves_original_selection_on_overlap_and_ties() {
    let mut sources = SourceMap::new();
    let source = sources.add_source("function.ko", "abcdefgh").unwrap();
    let mut other = SourceMap::new();
    let foreign = other.add_source("function.ko", "abcdefgh").unwrap();
    let local = |start, end| sources.span(source, start, end).unwrap();
    let foreign_span = other.span(foreign, 1, 3).unwrap();
    for functions in [
        vec![local(6, 8), local(0, 2), local(3, 4)],
        vec![local(2, 6), local(1, 5), local(0, 8)],
        vec![local(3, 6), local(3, 4), local(0, 3)],
        vec![local(0, 4), foreign_span, local(5, 7)],
    ] {
        let index = FunctionSpans::new(functions.clone());
        for (map, id) in [(&sources, source), (&other, foreign)] {
            for start in 0..=8 {
                for end in start..=8 {
                    let call = map.span(id, start, end).unwrap();
                    let expected = functions
                        .iter()
                        .copied()
                        .filter(|&f| contains(f, call))
                        .min_by_key(|span| span.end() - span.start());
                    assert_eq!(index.enclosing(call, || {}), expected, "{call:?}");
                }
            }
        }
    }
}

#[test]
fn disjoint_function_admission_avoids_scanning_every_function_per_call() {
    use std::fmt::Write;
    let mut sources = SourceMap::new();
    for n in [32, 64] {
        let mut text = String::new();
        for i in 0..n {
            writeln!(
                text,
                "fun run{i}(source:String):Unit {{ count(view(source)) }}"
            )
            .unwrap();
        }
        let parsed = parse(&mut sources, &format!("functions{n}.ko"), &text);
        let index = AdmissionIndex::new(&parsed, |_| false);
        assert!(matches!(&index.functions, FunctionSpans::Disjoint(rows) if rows.len() == n));
        let before = index.visits.get();
        let mut calls = 0;
        for (id, node) in parsed.ast().expressions().iter() {
            if matches!(node.payload(), Expression::Call { .. }) {
                assert!(index.allows(&parsed, id));
                assert!(oracle(&parsed, id, None));
                calls += 1;
            }
        }
        let visits = index.visits.get() - before;
        assert_eq!(calls, 2 * n);
        assert!(
            visits <= calls * 9,
            "{n} functions: {visits} candidate visits"
        );
        assert!(visits < n * calls);
        eprintln!("{n} disjoint functions: {visits} candidate visits for {calls} queries");
    }
}
