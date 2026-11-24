//! producer 必须证明实际新 descriptor 返回，caller 继承根 loan 而非借用 callee 局部。
use lang_frontend::{
    lexer::lex,
    name_resolution::{SourceUnitInput, index_compilation_unit, resolve_compilation_unit_names},
    ownership_checking::{
        BorrowBindingStorage, CompilationUnitOwnership, check_compilation_unit_ownership,
    },
    parser::parse_file,
    source::SourceMap,
    type_checking::{check_compilation_unit_types, standard_environments},
};

// Primary single-document consumer uses source-qualified Unit facts.
fn checked(
    text: &str,
) -> (
    SourceMap,
    CompilationUnitOwnership,
    CompilationUnitOwnership,
) {
    let mut sources = SourceMap::new();
    let source = sources.add_source("producer.ko", text).unwrap();
    let parsed = parse_file(&sources, &lex(&sources, source).unwrap()).unwrap();
    assert!(
        parsed.diagnostics().is_empty(),
        "{:?}",
        parsed.diagnostics()
    );
    let (environment, mut types) = standard_environments();
    types.authorize_range_source(&sources, source).unwrap();
    let inputs = [SourceUnitInput::memory_document(source, &parsed)];
    let index = index_compilation_unit(&sources, &inputs).unwrap();
    let names = resolve_compilation_unit_names(&sources, &inputs, &index, &environment).unwrap();
    assert!(names.diagnostics().is_empty(), "{:?}", names.diagnostics());
    let names = names.validate().unwrap();
    let typed = check_compilation_unit_types(&sources, &inputs, &names, &types).unwrap();
    assert!(typed.diagnostics().is_empty(), "{:?}", typed.diagnostics());
    let typed = typed.validate().unwrap();
    let single =
        check_compilation_unit_ownership(&sources, &inputs, &names, &types, &typed).unwrap();
    let inputs = [SourceUnitInput::new("std", "producer.ko", source, &parsed)];
    let index = index_compilation_unit(&sources, &inputs).unwrap();
    let names = resolve_compilation_unit_names(&sources, &inputs, &index, &environment)
        .unwrap()
        .validate()
        .unwrap();
    let typed = check_compilation_unit_types(&sources, &inputs, &names, &types)
        .unwrap()
        .validate()
        .unwrap();
    let unit = check_compilation_unit_ownership(&sources, &inputs, &names, &types, &typed).unwrap();
    (sources, single, unit)
}

#[test]
fn carrier_source_does_not_inherit_ordinary_nested_borrow_call_authority() {
    let prefix = "fun id(xs: List<Int>): borrow List<Int> from xs = xs\nfun observe(part: View<Int>): Unit {}\n";
    let (sources, memory, rooted) = checked(&format!(
        "{prefix}fun run(): Unit {{ val xs = listOf(1, 2); val bound = 1; borrow val part = rangeView(id(xs), 0, bound); observe(part) }}"
    ));
    for owned in [memory, rooted] {
        let diagnostic = owned
            .diagnostics()
            .iter()
            .find(|diagnostic| diagnostic.code().to_string() == "L0164")
            .expect("ordinary Borrow result cannot be forwarded into a Carrying result");
        let origin = sources.slice(diagnostic.primary_span()).unwrap();
        assert!(origin.contains("id(xs)"), "real rejected source: {origin}");
        assert!(owned.borrow_results().call_uses().is_empty());
        assert!(owned.clone().validate().is_err());
    }
    let (_, memory, rooted) = checked(&format!(
        "{prefix}fun run(): Unit {{ val xs = listOf(1, 2); observe(rangeView(rangeView(xs, 0, 2), 0, 1)) }}"
    ));
    for owned in [memory, rooted] {
        assert!(owned.diagnostics().is_empty(), "{:?}", owned.diagnostics());
        assert!(owned.validate().is_ok());
    }
}

#[test]
fn ordinary_borrow_handoff_for_the_same_range_backing_value_stays_synchronous() {
    use lang_frontend::ownership_checking::{UnitDropPoint, UnitLoanTarget};

    let text = "fun id(xs: List<Int>): borrow List<Int> from xs = xs\nfun observe(xs: List<Int>): Unit {}\nfun run(): Unit { val xs = listOf(1, 2); observe(id(xs)) }";
    let (sources, memory, rooted) = checked(text);
    for owned in [memory, rooted] {
        assert!(owned.diagnostics().is_empty(), "{:?}", owned.diagnostics());
        let [handoff] = owned.borrow_results().call_uses() else {
            panic!("one synchronous use of the borrowed List value");
        };
        assert_ne!(handoff.expression(), handoff.call());
        assert_eq!(handoff.argument(), handoff.expression());
        assert_eq!(
            handoff.end_point(),
            UnitDropPoint::CallReturn(handoff.call())
        );
        assert!(handoff.parent().is_none());
        assert!(matches!(handoff.origin(), UnitLoanTarget::Place(place) if place.is_root()));
        let source = handoff.source_loan();
        let matches = owned
            .loans()
            .iter()
            .filter(|loan| loan.call() == source.call() && loan.argument() == source.argument())
            .collect::<Vec<_>>();
        let [loan] = matches.as_slice() else {
            panic!("the exact source loan is published once");
        };
        assert_eq!(loan.target(), handoff.origin());
        assert_eq!(sources.slice(loan.begin_span()), Ok("xs"));
        assert!(owned.borrow_results().range_uses().is_empty());
        assert!(owned.validate().is_ok());
    }
}

#[test]
fn direct_generic_producer_continues_root_and_releases_before_owner_move() {
    for (element, value) in [("String", "\"kept\""), ("Item", "Item(7)")] {
        let (_, single, unit) = checked(&format!(
            "class Item(val number: Int) {{}}\nfun <T> prefix(source: List<T>, count: Int): View<T> from source {{ return rangeView(source, 0, count) }}\nfun observe(source: View<{element}>): Unit {{}}\nfun consume(own source: List<{element}>): Unit {{}}\nfun run(): Unit {{ val source = listOf({value}); borrow val part = prefix(source, 1); observe(part); consume(source) }}"
        ));
        assert!(
            single.diagnostics().is_empty(),
            "{:?}",
            single.diagnostics()
        );
        assert!(unit.diagnostics().is_empty(), "{:?}", unit.diagnostics());
        let [binding] = single.borrow_results().bindings() else {
            panic!("single result")
        };
        assert_eq!(binding.storage(), BorrowBindingStorage::NewRangeDescriptor);
        let loan = binding.source_loan().unwrap();
        assert_eq!(
            single
                .loans()
                .iter()
                .find(|l| l.call() == loan.call() && l.argument() == loan.argument())
                .unwrap()
                .target(),
            binding.origin()
        );
        assert_eq!(
            single.borrow_results().ends()[0].binding(),
            binding.binding()
        );
        assert_eq!(single.borrow_results().forwarded_source_loans().len(), 1);
        assert_eq!(single.borrow_results().range_return_origins().len(), 1);
        assert!(
            single.borrow_return_origins().is_empty(),
            "new descriptor must not use borrow-return ABI"
        );
        let [binding] = unit.borrow_results().bindings() else {
            panic!("unit result")
        };
        assert_eq!(binding.storage(), BorrowBindingStorage::NewRangeDescriptor);
        let loan = binding.source_loan().unwrap();
        assert_eq!(
            unit.loans()
                .iter()
                .find(|l| l.call() == loan.call() && l.argument() == loan.argument())
                .unwrap()
                .target(),
            binding.origin()
        );
        assert_eq!(unit.borrow_results().ends()[0].binding(), binding.binding());
        assert_eq!(unit.borrow_results().forwarded_source_loans().len(), 1);
        assert_eq!(unit.borrow_results().range_return_origins().len(), 1);
        assert!(unit.borrow_return_origins().is_empty());
    }
}

#[test]
fn proven_forwarding_is_independent_of_declaration_order_and_keeps_root_live() {
    for run in [
        "observe(part); consume(source)",
        "consume(source); observe(part)",
    ] {
        let (_, single, unit) = checked(&format!(
            "fun forward(source: List<String>): View<String> from source = prefix(source, 1)\nfun observe(source: View<String>): Unit {{}}\nfun consume(own source: List<String>): Unit {{}}\nfun run(): Unit {{ val source = listOf(\"kept\"); borrow val part = forward(source); {run} }}\nfun prefix(source: List<String>, count: Int): View<String> from source = rangeView(source, 0, count)"
        ));
        if run.starts_with("observe") {
            assert!(
                single.diagnostics().is_empty(),
                "{:?}",
                single.diagnostics()
            );
            assert!(unit.diagnostics().is_empty(), "{:?}", unit.diagnostics());
            assert_eq!(single.borrow_results().forwarded_source_loans().len(), 2);
            assert_eq!(single.borrow_results().range_return_origins().len(), 2);
            assert_eq!(unit.borrow_results().forwarded_source_loans().len(), 2);
            assert_eq!(unit.borrow_results().range_return_origins().len(), 2);
        } else {
            for diagnostics in [single.diagnostics(), unit.diagnostics()] {
                assert!(
                    diagnostics.iter().any(|d| d.code().to_string() == "L0135"),
                    "{diagnostics:?}"
                );
            }
            assert!(single.borrow_results().bindings().is_empty());
            assert!(unit.borrow_results().bindings().is_empty());
        }
    }
}

#[test]
fn producer_cannot_substitute_a_sibling_or_local_root() {
    for text in [
        "fun wrong(source: List<String>, sibling: List<String>): View<String> from source = rangeView(sibling, 0, 0)",
        "fun wrong(source: List<String>): View<String> from source { val local = listOf(\"local\"); return rangeView(local, 0, 0) }",
    ] {
        let (sources, single, unit) = checked(text);
        for diagnostics in [single.diagnostics(), unit.diagnostics()] {
            let d = diagnostics
                .iter()
                .find(|d| d.code().to_string() == "L0162")
                .unwrap_or_else(|| panic!("{diagnostics:?}"));
            assert!(
                sources
                    .slice(d.primary_span())
                    .unwrap()
                    .starts_with("rangeView(")
            );
        }
        assert!(single.borrow_results().forwarded_source_loans().is_empty());
        assert!(unit.borrow_results().forwarded_source_loans().is_empty());
    }
}

#[test]
fn declarations_and_recursive_forwarding_do_not_fabricate_construction_proof() {
    for text in [
        "fun left(source: List<String>): View<String> from source = right(source)\nfun right(source: List<String>): View<String> from source = left(source)",
        "fun metadata(source: View<String>): View<String> from source = source",
    ] {
        let (_, single, unit) = checked(text);
        for diagnostics in [single.diagnostics(), unit.diagnostics()] {
            assert!(
                diagnostics.iter().any(|d| d.code().to_string() == "L0164"),
                "{diagnostics:?}"
            );
        }
        assert!(single.borrow_results().forwarded_source_loans().is_empty());
        assert!(unit.borrow_results().forwarded_source_loans().is_empty());
    }
}

#[test]
fn an_invalid_producer_body_atomically_revokes_caller_and_return_facts() {
    let (_, single, unit) = checked(
        "fun consume(own source: List<String>): Unit {}\nfun inspect(source: View<String>): Unit {}\nfun invalid(source: List<String>): View<String> from source { consume(source); return rangeView(source, 0, 0) }\nfun run(): Unit { val source = listOf(\"kept\"); borrow val part = invalid(source); inspect(part) }",
    );
    for diagnostics in [single.diagnostics(), unit.diagnostics()] {
        assert!(
            diagnostics.iter().any(|d| d.code().to_string() == "L0133"),
            "{diagnostics:?}"
        );
    }
    assert!(single.borrow_results().bindings().is_empty());
    assert!(single.borrow_results().range_return_origins().is_empty());
    assert!(single.borrow_results().forwarded_source_loans().is_empty());
    assert!(unit.borrow_results().bindings().is_empty());
    assert!(unit.borrow_results().range_return_origins().is_empty());
    assert!(unit.borrow_results().forwarded_source_loans().is_empty());
}

#[test]
fn qualified_unit_forwarding_preserves_origin_across_sources_and_input_order() {
    let mut sources = SourceMap::new();
    let mut parsed = Vec::new();
    for (path, text) in [
        (
            "lib/Producer.ko",
            "package lib\nfun prefix(source: List<String>): View<String> from source = rangeView(source, 0, 1)",
        ),
        (
            "api/Wrapper.ko",
            "package api\nimport lib.prefix\nfun forward(source: List<String>): View<String> from source = prefix(source)",
        ),
        (
            "app/Main.ko",
            "package app\nimport api.forward\nfun inspect(source: View<String>): Unit {}\nfun run(): Unit { val source = listOf(\"kept\"); borrow val part = forward(source); inspect(part) }",
        ),
    ] {
        let source = sources.add_source(path, text).unwrap();
        parsed.push((
            path,
            source,
            parse_file(&sources, &lex(&sources, source).unwrap()).unwrap(),
        ));
    }
    let (environment, mut types) = standard_environments();
    for (_, source, _) in &parsed[..2] {
        types.authorize_range_source(&sources, *source).unwrap();
    }
    for reverse in [false, true] {
        let mut inputs: Vec<_> = parsed
            .iter()
            .map(|(path, source, parsed)| SourceUnitInput::new("root", path, *source, parsed))
            .collect();
        if reverse {
            inputs.reverse();
        }
        let index = index_compilation_unit(&sources, &inputs).unwrap();
        let names = resolve_compilation_unit_names(&sources, &inputs, &index, &environment)
            .unwrap()
            .validate()
            .unwrap();
        let typed = check_compilation_unit_types(&sources, &inputs, &names, &types)
            .unwrap()
            .validate()
            .unwrap();
        let unit =
            check_compilation_unit_ownership(&sources, &inputs, &names, &types, &typed).unwrap();
        assert!(unit.diagnostics().is_empty(), "{:?}", unit.diagnostics());
        assert_eq!(unit.borrow_results().range_return_origins().len(), 2);
        let [binding] = unit.borrow_results().bindings() else {
            panic!("caller")
        };
        let source = binding.source_loan().unwrap();
        assert_eq!(
            unit.loans()
                .iter()
                .find(|l| l.call() == source.call() && l.argument() == source.argument())
                .unwrap()
                .target(),
            binding.origin()
        );
        assert_eq!(unit.borrow_results().ends()[0].binding(), binding.binding());
        for fact in unit.borrow_results().range_return_origins() {
            assert_eq!(sources.slice(fact.declaration_span()).unwrap(), "from");
        }
    }
}

#[test]
fn inline_source_short_range_keeps_a_separate_custody_chain_until_the_consumer() {
    use lang_frontend::ownership_checking::{
        RangeUseSite, UnitDropPoint, UnitDropTarget, UnitLoanTarget,
    };

    for consume_after in [false, true] {
        let suffix = if consume_after { "; consume(xs)" } else { "" };
        let text = format!(
            "fun id(xs: List<Int>): borrow List<Int> from xs = xs
            fun observe(part: View<Int>): Unit {{}}
            fun consume(own source: List<Int>): Unit {{}}
            fun run(): Unit {{ val xs = listOf(1, 2); observe(rangeView(id(xs), 0, 1)){suffix} }}"
        );
        let (sources, memory, rooted) = checked(&text);
        for owned in [memory, rooted] {
            assert!(owned.diagnostics().is_empty(), "{:?}", owned.diagnostics());
            assert!(
                owned.borrow_results().call_uses().is_empty(),
                "not a synchronous producer-to-Carrier Borrow call"
            );
            let [usage] = owned.borrow_results().range_uses() else {
                panic!("one completed short-lived Range result");
            };
            let RangeUseSite::Call(consumer) = usage.site() else {
                panic!("the temporary Range belongs to a real synchronous consumer");
            };
            let UnitLoanTarget::Place(place) = usage.origin() else {
                panic!("actual root place")
            };
            assert!(place.is_root());
            assert_ne!(usage.expression(), consumer);
            let source = usage.source_loan();
            let upstream = usage
                .upstream_source_loan()
                .expect("separate inline source proof");
            assert_eq!(source.call(), usage.expression());
            assert_eq!(upstream.call(), source.argument());
            assert_ne!(source, upstream);
            for (identity, spelling) in [(upstream, "xs"), (source, "id(xs)")] {
                let [loan] = owned
                    .loans()
                    .iter()
                    .filter(|loan| {
                        loan.call() == identity.call() && loan.argument() == identity.argument()
                    })
                    .collect::<Vec<_>>()[..]
                else {
                    panic!("one actual shared loan per link in the proof");
                };
                assert_eq!(loan.target(), usage.origin());
                assert_eq!(sources.slice(loan.begin_span()), Ok(spelling));
            }
            let drops = owned
                .drops()
                .iter()
                .filter(|fact| fact.target() == UnitDropTarget::Named(place.root()))
                .collect::<Vec<_>>();
            if consume_after {
                assert!(
                    drops.is_empty(),
                    "the original list is moved, not dropped by the caller"
                );
            } else {
                let [drop] = drops.as_slice() else {
                    panic!("one actual root drop")
                };
                assert_eq!(drop.point(), UnitDropPoint::CallReturn(consumer));
            }
            assert!(owned.validate().is_ok());
        }
    }
}

#[test]
fn bound_inline_source_keeps_the_original_list_protected_until_its_last_use() {
    use lang_frontend::ownership_checking::{BorrowBindingStorage, UnitDropTarget, UnitLoanTarget};

    let prefix = "fun id(xs: List<Int>): borrow List<Int> from xs = xs
        fun observe(part: View<Int>): Unit {}
        fun consume(own source: List<Int>): Unit {}";
    for (suffix, moves, rejected) in [
        ("observe(part)", false, false),
        ("observe(part); consume(xs)", true, false),
        ("consume(xs); observe(part)", true, true),
    ] {
        let text = format!(
            "{prefix}\nfun run(): Unit {{
            val xs = listOf(1, 2)
            borrow val part = rangeView(id(xs), 0, 1)
            {suffix}
        }}"
        );
        let (sources, memory, rooted) = checked(&text);
        for owned in [memory, rooted] {
            if rejected {
                assert!(
                    owned
                        .diagnostics()
                        .iter()
                        .any(|d| d.code().to_string() == "L0135"
                            && sources.slice(d.primary_span()) == Ok("xs")),
                    "{:?}",
                    owned.diagnostics()
                );
                assert!(owned.borrow_results().bindings().is_empty());
                assert!(owned.borrow_results().range_uses().is_empty());
                assert!(owned.validate().is_err());
                continue;
            }
            assert!(owned.diagnostics().is_empty(), "{:?}", owned.diagnostics());
            let [binding] = owned.borrow_results().bindings() else {
                panic!("one explicit Range binding");
            };
            assert_eq!(binding.storage(), BorrowBindingStorage::NewRangeDescriptor);
            assert!(binding.parent().is_none());
            let incoming = binding
                .upstream_range_source()
                .expect("the separate upstream proof");
            let carrier = binding.source_loan().expect("the real Range source");
            assert_eq!(carrier.call(), binding.initializer());
            assert_eq!(incoming.call(), carrier.argument());
            assert!(owned.borrow_results().range_uses().is_empty());
            assert!(owned.borrow_results().call_uses().is_empty());
            let [end] = owned.borrow_results().ends() else {
                panic!("one binding retirement");
            };
            assert_eq!(end.binding(), binding.binding());
            let UnitLoanTarget::Place(place) = binding.origin() else {
                panic!("real root");
            };
            let drops = owned
                .drops()
                .iter()
                .filter(|d| d.target() == UnitDropTarget::Named(place.root()))
                .collect::<Vec<_>>();
            if moves {
                assert!(drops.is_empty(), "one move, no caller drop");
            } else {
                let [drop] = drops.as_slice() else {
                    panic!("root dropped after the bound Range");
                };
                assert_eq!(drop.point(), end.point());
            }
            assert!(owned.validate().is_ok());
        }
    }
}
