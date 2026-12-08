//! Count actual visits at the two indexed ordinary backend guards.
use std::{cell::Cell, fmt::Write};

thread_local! {
    static COUNTS: Cell<Option<[usize; 7]>> = const { Cell::new(None) };
}
pub(super) fn add(lane: usize, amount: usize) {
    if let Some(mut counts) = COUNTS.get() {
        counts[lane] += amount;
        COUNTS.set(Some(counts));
    }
}

fn measure(action: impl FnOnce()) -> [usize; 7] {
    struct Restore;
    impl Drop for Restore {
        fn drop(&mut self) {
            COUNTS.set(None);
        }
    }
    assert!(COUNTS.replace(Some([0; 7])).is_none());
    let _restore = Restore;
    action();
    COUNTS.take().unwrap()
}

#[test]
fn ordinary_paired_returns_index_both_backend_frontiers_once() {
    use crate::{
        native_tests::boxed_enum_tests::unit_source::UnitSource, ssa::refine::observe_routing,
    };
    use lang_frontend::name_resolution::SymbolKind;

    let sample = |n| {
        let mut source = String::from(
            "package p
            fun id(xs: List<Int>): borrow List<Int> from xs = xs
            fun observe(xs: List<Int>, ys: List<Int>, own value: Int): Unit {}
            fun consume(own xs: List<Int>): Unit {}
",
        );
        for i in 0..n {
            writeln!(
                source,
                "fun paired{i}(stop: Boolean): Unit {{
                val xs = listOf(1, 2)
                val ys = listOf(3, 4, 5)
                observe(id(xs), id(ys), if (stop) {{ return }} else 1)
                consume(xs)
                consume(ys)
            }}"
            )
            .unwrap();
        }
        source += "fun entry(): Unit {
";
        for i in 0..n {
            writeln!(source, "paired{i}(false)").unwrap();
        }
        source += "}
";
        let unit = UnitSource::analyze_rooted("p/pair-backend-work.ko", &source).unwrap();
        unit.assert_frontend_clean();
        assert_eq!(unit.ownership().borrow_call_transports().len(), 2 * n);
        let actual = measure(|| {
            let (lowered, routes) = observe_routing(|| {
                unit.lower_entry(unit.declaration("entry", SymbolKind::Function))
            });
            let (program, entry) = lowered.unwrap();
            assert_eq!(
                routes
                    .iter()
                    .filter(|name| name.contains(".paired"))
                    .count(),
                n,
                "{routes:?}"
            );
            crate::llvm::render_verified_program_with_entry(&program, entry).unwrap();
        });
        if n != 0 {
            let ast = unit.parsed().ast();
            assert_eq!(
                actual[..3],
                [
                    ast.items().iter().count(),
                    ast.expressions().iter().count(),
                    ast.statements().iter().count(),
                ],
                "qualified source is indexed once"
            );
            assert_eq!(
                actual[3..],
                [2 * n, 4 * n, 2 * n, 0],
                "two actual borrows, their lexical if and return, and each producer argument"
            );
        }
        actual
    };
    let zero = sample(0);
    let small = sample(8);
    let large = sample(16);
    assert_eq!(zero, [0; 7], "no activation scans without a candidate");
    eprintln!(
        "paired backend [index items/expr/stmt, binding scopes/guards, argument queries/guards]: {small:?} -> {large:?}"
    );
    assert_eq!(
        large[3..],
        small[3..].iter().map(|count| count * 2).collect::<Vec<_>>()
    );
}

#[test]
fn indexed_argument_guard_keeps_first_legacy_diagnostic_in_arena_order() {
    use super::Frontier;
    use lang_frontend::{lexer::lex, parser::parse_file, source::SourceMap};

    let text = "fun first(a: Int?) { consume(-a!!, -30) }
fun second() { consume(-40) }";
    let mut sources = SourceMap::new();
    let source = sources.add_source("frontier-order.ko", text).unwrap();
    let parsed = parse_file(&sources, &lex(&sources, source).unwrap()).unwrap();
    let index = Frontier::build(&parsed, source);
    for snippet in ["-a!!", "consume(-a!!, -30)", "-40", "30", "second"] {
        let start = text.find(snippet).unwrap();
        let span = sources.span(source, start, start + snippet.len()).unwrap();
        let old = super::super::argument(&parsed, span).err();
        let new = index.argument(span).err();
        assert_eq!(
            old.map(|error| (error.kind, error.span)),
            new.map(|error| (error.kind, error.span)),
            "{snippet}"
        );
    }
}

#[test]
fn indexed_binding_resolves_real_function_around_lambda_and_preserves_rejection_order() {
    use super::{Frontier, contains};
    use lang_frontend::{
        lexer::lex,
        parser::{Expression, Item, parse_file},
        source::SourceMap,
    };
    use std::collections::BTreeSet;

    let text = r#"
fun produce(n: Int): Int = n
class Fixture {
    fun permit(stop: Boolean): Unit {
        val thunk: () -> Int = { -> produce(1) }
        if (stop) { return }
    }
    fun ordered(stop: Boolean): Unit {
        while (stop) { break }
        val thunk: () -> Int = { -> produce(2) }
        if (stop) { return }
    }
}
"#;
    let mut sources = SourceMap::new();
    let source = sources
        .add_source("frontier-binding-order.ko", text)
        .unwrap();
    let parsed = parse_file(&sources, &lex(&sources, source).unwrap()).unwrap();
    assert!(
        parsed.diagnostics().is_empty(),
        "{:?}",
        parsed.diagnostics()
    );
    let index = Frontier::build(&parsed, source);
    for (name, marker, has_loop) in [
        ("permit", "produce(1)", false),
        ("ordered", "produce(2)", true),
    ] {
        let start = text.find(marker).unwrap();
        let marker = sources.span(source, start, start + marker.len()).unwrap();
        let scope = index
            .containing_function(marker)
            .expect("actual function containing lambda");
        assert!(
            sources
                .slice(scope)
                .unwrap()
                .starts_with(&format!("fun {name}("))
        );
        assert!(parsed.ast().items().iter().any(|(_, node)| {
            matches!(node.payload(), Item::Function { .. }) && node.span() == scope
        }));
        let mut exact = BTreeSet::new();
        let mut if_only = BTreeSet::new();
        let mut return_only = BTreeSet::new();
        for (id, node) in parsed
            .ast()
            .expressions()
            .iter()
            .filter(|(_, node)| contains(scope, node.span()))
        {
            match node.payload() {
                Expression::If { .. } => {
                    if_only.insert(id.index());
                }
                Expression::Return { .. } => {
                    return_only.insert(id.index());
                }
                _ => {}
            }
        }
        assert_eq!((if_only.len(), return_only.len()), (1, 1));
        exact.extend(if_only.iter().chain(&return_only).copied());
        let legacy = |allowed| {
            super::super::binding(
                &parsed,
                marker,
                false,
                &[],
                &[],
                allowed,
                None,
                |_| None,
                |_, _| false,
                |_| false,
            )
        };
        let indexed = |allowed| index.ordinary_binding(marker, allowed);
        for (allowed, wanted) in [
            (None, Some("return")),
            (Some(&if_only), Some("return")),
            (Some(&return_only), Some("if (stop) { return }")),
            (Some(&exact), has_loop.then_some("while (stop) { break }")),
        ] {
            let old = legacy(allowed).err().map(|err| (err.kind, err.span));
            let new = indexed(allowed).err().map(|err| (err.kind, err.span));
            assert_eq!(new, old);
            assert_eq!(
                new.and_then(|(_, span)| span)
                    .map(|span| sources.slice(span).unwrap()),
                wanted
            );
        }
    }
}
