//! SPEC-0288 普通借用的实际来源、caller continuation 与权限恢复。

use lang_frontend::{
    lexer::lex,
    name_resolution::{SourceUnitInput, index_compilation_unit, resolve_compilation_unit_names},
    ownership_checking::{CompilationUnitOwnership, check_compilation_unit_ownership},
    parser::parse_file,
    source::SourceMap,
    type_checking::{check_compilation_unit_types, standard_environments},
};

fn checked(text: &str) -> [CompilationUnitOwnership; 2] {
    let mut sources = SourceMap::new();
    let source = sources.add_source("borrow_result.ko", text).unwrap();
    let file = parse_file(&sources, &lex(&sources, source).unwrap()).unwrap();
    assert!(file.diagnostics().is_empty(), "{:?}", file.diagnostics());
    let (environment, types) = standard_environments();
    [false, true].map(|rooted| {
        let inputs = [if rooted {
            SourceUnitInput::new("root", "borrow_result.ko", source, &file)
        } else {
            SourceUnitInput::memory_document(source, &file)
        }];
        let index = index_compilation_unit(&sources, &inputs).unwrap();
        let [indexed] = index.source_units() else {
            panic!("one original source")
        };
        assert_eq!(indexed.source_id(), source);
        match (rooted, indexed.key()) {
            (false, lang_frontend::name_resolution::SourceUnitKey::MemoryDocument) => {}
            (
                true,
                lang_frontend::name_resolution::SourceUnitKey::Rooted { root, logical_path },
            ) => {
                assert_eq!(root.as_str(), "root");
                assert_eq!(logical_path.as_str(), "borrow_result.ko");
            }
            _ => panic!("requested entry identity"),
        }
        let names = resolve_compilation_unit_names(&sources, &inputs, &index, &environment)
            .unwrap()
            .validate()
            .unwrap();
        let typed = check_compilation_unit_types(&sources, &inputs, &names, &types).unwrap();
        assert!(typed.diagnostics().is_empty(), "{:?}", typed.diagnostics());
        let typed = typed.validate().unwrap();
        check_compilation_unit_ownership(&sources, &inputs, &names, &types, &typed).unwrap()
    })
}

#[test]
fn ordinary_borrow_wrapper_and_local_scope_restore_source_permission() {
    for result in checked(
        "fun view(source: String): borrow String from source = source\nfun wrap(source: String): borrow String from source = view(source)\nfun consume(own source: String) {}\nfun run() { val source = \"kept\"; block { borrow val item = wrap(source); println(item) }; consume(source) }",
    ) {
        assert!(
            result.diagnostics().is_empty(),
            "{:?}",
            result.diagnostics()
        );
        assert!(result.deferred().is_empty(), "{:?}", result.deferred());
    }
}

#[test]
fn ordinary_borrow_return_rejects_actual_foreign_and_temporary_origin() {
    for text in [
        "fun view(source: String, other: String): borrow String from source = other",
        "fun view(source: String): borrow String from source = \"temporary\"",
        "fun view(source: String): borrow String from source { val local = \"local\"; return local }",
    ] {
        for result in checked(text) {
            assert!(
                result
                    .diagnostics()
                    .iter()
                    .any(|d| d.code().to_string() == "L0162"),
                "{text}: {:?}",
                result.diagnostics()
            );
        }
    }
}

#[test]
fn ordinary_borrow_result_prevents_source_move_until_its_use() {
    for result in checked(
        "fun view(source: String): borrow String from source = source\nfun consume(own source: String) {}\nfun run() { val source = \"kept\"; borrow val item = view(source); consume(source); println(item) }",
    ) {
        assert!(
            result
                .diagnostics()
                .iter()
                .any(|d| d.code().to_string() == "L0135"),
            "{:?}",
            result.diagnostics()
        );
    }
}

#[test]
fn ordinary_val_does_not_implicitly_own_a_borrowed_call_result() {
    for result in checked(
        "fun view(source: Int): borrow Int from source = source\nfun observe(own item: Int) {}\nfun run() { val source = 1; val item = view(source); observe(item) }",
    ) {
        assert!(
            result
                .diagnostics()
                .iter()
                .any(|d| d.code().to_string() == "L0163"),
            "{:?}",
            result.diagnostics()
        );
    }
}

#[test]
fn nullable_conversion_cannot_supply_existing_borrow_result_storage() {
    for text in [
        "fun run() { val n: Int = 7; borrow val item: Int? = n }",
        "fun view(source: Int): borrow Int from source = source\nfun run() { var n: Int = 7; borrow val item: Int? = view(n); n = 8 }",
        "fun wrap(source: Int): borrow Int? from source = source",
        "fun view(aux: Int, source: Int?): borrow Int? from source = source\nfun run() { val n: Int = 7; borrow val item = view(source = (n), aux = 0) }",
        "fun view(source: Int?): borrow Int? from source = source\nfun wrap(source: Int): borrow Int? from source = view(source)",
        "enum class E { A, B }\nfun run() { val n = E.A; borrow val item: E? = n }",
        "fun wrap(source: Nothing?): borrow Int? from source = source",
    ] {
        let units = checked(text);
        for diagnostics in units.iter().map(|unit| unit.diagnostics()) {
            let [diagnostic] = diagnostics else {
                panic!("{text}: expected a single diagnostic, got {diagnostics:?}");
            };
            assert_eq!(diagnostic.code().to_string(), "L0162", "{text}");
        }
        for unit in units {
            assert!(unit.borrow_return_origins().is_empty(), "{text}");
            assert!(unit.borrow_results().bindings().is_empty(), "{text}");
            assert!(
                unit.borrow_results().forwarded_source_loans().is_empty(),
                "{text}"
            );
        }
    }
}

#[test]
fn actual_nullable_storage_remains_a_borrow_source_after_narrowing() {
    let text = "fun view(source: Int?): borrow Int? from source = source\nfun run() { val n: Int? = 7; if (n != null) { borrow val item = view((n)); borrow val direct: Int? = (n) } }";
    for unit in checked(text) {
        assert!(unit.diagnostics().is_empty(), "{:?}", unit.diagnostics());
        assert_eq!(unit.borrow_results().bindings().len(), 2);
    }
}

#[test]
fn matching_nullable_borrow_sources_still_forward_and_handoff() {
    let text = "fun view(source: Int?): borrow Int? from source = source\nfun wrap(source: Int?): borrow Int? from source { if (source != null) { return view((source)) }; return source }\nfun observe(value: Int?): Unit {}\nfun run(source: Int?) { observe(wrap((source))) }";
    for unit in checked(text) {
        assert!(unit.diagnostics().is_empty(), "{:?}", unit.diagnostics());
        assert_eq!(unit.borrow_results().forwarded_source_loans().len(), 1);
        assert_eq!(unit.borrow_results().call_uses().len(), 1);
    }
}

#[test]
fn enum_case_read_keeps_its_declared_nullable_borrow_storage() {
    let text = "enum class E { A, B }\nfun run(source: E?): Unit { when (source) { is E.A -> { borrow val item: E? = (source) }; else -> {} } }";
    for unit in checked(text) {
        assert!(unit.diagnostics().is_empty(), "{:?}", unit.diagnostics());
        assert_eq!(unit.borrow_results().bindings().len(), 1);
    }
}

#[test]
fn synchronous_borrow_continuation_cannot_alias_a_promoted_source() {
    let text = "fun view(source: Int?): borrow Int? from source = source\nfun observe(value: Int?): Unit {}\nfun run() { val n: Int = 7; observe(view(n)) }";
    let units = checked(text);
    for diagnostics in units.iter().map(|unit| unit.diagnostics()) {
        let [diagnostic] = diagnostics else {
            panic!("expected an unsupported source handoff, got {diagnostics:?}");
        };
        assert_eq!(diagnostic.code().to_string(), "L0164");
    }
    for unit in units {
        assert!(unit.borrow_results().call_uses().is_empty());
    }
}

#[test]
fn copyable_nullable_borrow_uses_a_temporary_instead_of_lending_the_source() {
    use lang_frontend::ownership_checking::{LoanKind, UnitLoanTarget};

    let text = "fun deliver(value: Int?, inout output: Int): Unit { output = 9 }\nfun run() { var n: Int = 7; deliver(value = (n), output = &n) }";
    for unit in checked(text) {
        assert!(unit.diagnostics().is_empty(), "{:?}", unit.diagnostics());
        let [shared, exclusive] = unit.loans() else {
            panic!("expected two operand loans")
        };
        assert_eq!(shared.kind(), LoanKind::Shared);
        assert_eq!(
            shared.target(),
            &UnitLoanTarget::Temporary(shared.argument())
        );
        assert_eq!(exclusive.kind(), LoanKind::Exclusive);
        assert!(matches!(exclusive.target(), UnitLoanTarget::Place(place) if place.is_root()));
    }
}

#[test]
fn nullable_borrow_copies_preserve_real_storage_conflicts() {
    for text in [
        "fun deliver(value: Int?, inout output: Int?): Unit { output = null }\nfun run() { var n: Int? = 7; if (n != null) { deliver(value = (n), output = &n) } }",
        "fun deliver(inout output: Int, value: Int?): Unit { output = 9 }\nfun run() { var n: Int = 7; deliver(output = &n, value = (n)) }",
    ] {
        let units = checked(text);
        for diagnostics in units.iter().map(|unit| unit.diagnostics()) {
            let [diagnostic] = diagnostics else {
                panic!("{text}: expected an overlap, got {diagnostics:?}");
            };
            assert_eq!(diagnostic.code().to_string(), "L0135");
        }
    }
}

#[test]
fn nullable_copy_loan_end_witness_covers_call_return_and_later_argument_exit() {
    use lang_frontend::ownership_checking::{UnitDropPoint, UnitLoanTarget};

    let text = "fun accept(value: Int?, own marker: Int): Unit {}\nfun exercise(own flag: Boolean): Unit { val n: Int = 7; accept((n), if (flag) { return } else 8) }";
    for unit in checked(text) {
        assert!(unit.diagnostics().is_empty(), "{:?}", unit.diagnostics());
        let ends = unit.direct_call_loan_ends();
        assert_eq!(ends.len(), 2, "{ends:?}");
        assert_eq!(ends[0].loan(), ends[1].loan());
        let loan = ends[0].loan();
        assert_eq!(loan.target(), &UnitLoanTarget::Temporary(loan.argument()));
        assert!(
            ends.iter()
                .any(|end| end.point() == UnitDropPoint::CallReturn(loan.call()))
        );
        assert!(
            ends.iter()
                .any(|end| matches!(end.point(), UnitDropPoint::ControlTransfer(_)))
        );
    }
}

#[test]
fn generic_receiver_borrow_from_this_accepts_valid_forms_and_restores_permission() {
    let text = r#"
class Inner(val label: String)
class Holder<T>(var item: T) {
    fun get(): borrow T from this = this.item
    fun implicit(): borrow T from this = item
    fun forwarded(): borrow T from this = this.get()
    fun identity(): borrow Holder<T> from this = this
    inout fun set(own next: T): Unit { this.item = next }
}
class Outer(val inner: Inner) {
    fun nested(): borrow String from this = this.inner.label
}
value class Wrap<T>(val value: T) {
    fun peek(): borrow T from this = this.value
}
class Pair<A, B>(val first: A, val second: B) {
    fun getFirst(offset: Int): borrow A from this = this.first
}
fun forwardParam(borrow p: Pair<String, Int>): borrow String from p = p.getFirst(7)
fun run() {
    var h = Holder("a")
    println(h.get())
    block {
        borrow val x = h.implicit()
        println(x)
    }
    h.set("b")
    println(h.forwarded())
    borrow val selfRef = h.identity()
    println(selfRef.item)
    val o = Outer(Inner("deep"))
    println(o.nested())
    val w = Wrap("wrapped")
    println(w.peek())
    val pair = Pair("k", 1)
    println(forwardParam(pair))
}
"#;
    for unit in checked(text) {
        assert!(unit.diagnostics().is_empty(), "{:?}", unit.diagnostics());
        assert!(unit.deferred().is_empty(), "{:?}", unit.deferred());
    }
}

#[test]
fn generic_receiver_borrow_from_this_rejects_invalid_origins_escape_conflict_and_receivers() {
    let cases = [
        (
            "class Holder<T>(val item: T) { fun get(): borrow T from this = this.item }\nfun run() { val h = Holder(\"x\"); val x = h.get(); println(x) }",
            "L0163",
        ),
        (
            "class Holder<T>(val item: T) { fun bad(): borrow String from this = \"temp\" }",
            "L0162",
        ),
        (
            "class Holder<T>(val item: T) { fun bad(other: String): borrow String from this = other }",
            "L0162",
        ),
        (
            "class Holder<T>(var item: T) { fun get(): borrow T from this = this.item\n inout fun set(own v: T): Unit { this.item = v } }\nfun run() { var h = Holder(\"a\"); borrow val x = h.get(); h.set(\"b\"); println(x) }",
            "L0135",
        ),
        (
            "class Holder<T>(val item: T) { fun get(): borrow T from this = this.item }\nfun run() { println(Holder(\"x\").get()) }",
            "L0164",
        ),
        (
            "class Holder<T>(var item: T) { inout fun bad(): borrow T from this = this.item }",
            "L0164",
        ),
    ];

    for (text, expected_code) in cases {
        for unit in checked(text) {
            assert!(
                unit.diagnostics()
                    .iter()
                    .any(|d| d.code().to_string() == expected_code),
                "{text}: expected {expected_code}, got {:?}",
                unit.diagnostics()
            );
        }
    }
}

/// Diagnostic only: a successful probe is not a support receipt. Record the
/// first actual stage on each layout, independently of other representatives.
#[test]
#[ignore = "G-DS-009 receiver field element borrow: diagnostic-only stage observation"]
fn gds009_receiver_field_element_borrow_observes_frontend_stage() {
    use lang_frontend::ownership_checking::{ElementIndexIdentity, UnitLoanTarget};
    use lang_frontend::type_checking::UnitAggregateProjectionKind;

    for (container, category, declaration, actuals, read) in [
        ("Array", "Int", "", "arrayOf(7, 9)", "\"${q}\""),
        ("List", "String", "", "listOf(\"first\", \"second\")", "q"),
        (
            "MutableList",
            "Tracked",
            "class Tracked(val id: Int) { deinit() { println(\"drop ${this.id}\") } }\n",
            "mutableListOf(Tracked(7), Tracked(9))",
            "\"${q.id}\"",
        ),
    ] {
        let text = format!(
            "{declaration}class Holder<T>(val data: {container}<T>) {{\n    fun peek(): borrow T from this = this.data[1]\n}}\nfun run(): Unit {{\n    val h = Holder<{category}>({actuals})\n    block {{ borrow val q = h.peek(); println({read}) }}\n    println(\"${{h.data.size}}\")\n}}\n"
        );
        let mut sources = SourceMap::new();
        let source = sources.add_source("gds009.ko", &text).unwrap();
        let file = parse_file(&sources, &lex(&sources, source).unwrap()).unwrap();
        assert!(file.diagnostics().is_empty(), "valid representative syntax");
        let (environment, types) = standard_environments();
        for rooted in [false, true] {
            let input = if rooted {
                SourceUnitInput::new("root", "gds009.ko", source, &file)
            } else {
                SourceUnitInput::memory_document(source, &file)
            };
            let inputs = [input];
            let index = index_compilation_unit(&sources, &inputs).unwrap();
            let [indexed] = index.source_units() else {
                panic!("one exact source")
            };
            assert_eq!(indexed.source_id(), source);
            assert_eq!(
                rooted,
                matches!(
                    indexed.key(),
                    lang_frontend::name_resolution::SourceUnitKey::Rooted { .. }
                )
            );
            let label = format!("GDS009 {container}<{category}> rooted={rooted}");
            let names =
                resolve_compilation_unit_names(&sources, &inputs, &index, &environment).unwrap();
            if let Some(diagnostic) = names.diagnostics().first() {
                assert_eq!(diagnostic.primary_span().source_id(), source);
                eprintln!(
                    "{label} first=name {} {:?}",
                    diagnostic.code(),
                    diagnostic.primary_span()
                );
                continue;
            }
            let names = names.validate().unwrap();
            let typed = check_compilation_unit_types(&sources, &inputs, &names, &types).unwrap();
            if let Some(diagnostic) = typed.diagnostics().first() {
                assert_eq!(diagnostic.primary_span().source_id(), source);
                eprintln!(
                    "{label} first=type {} {:?}",
                    diagnostic.code(),
                    diagnostic.primary_span()
                );
                continue;
            }
            let [element] = typed.element_places() else {
                panic!("one actual source index")
            };
            for id in [element.expression(), element.receiver(), element.index()] {
                assert_eq!(id.source_unit(), indexed.id());
            }
            let span = |id: lang_frontend::type_checking::UnitExpressionId| {
                file.ast()
                    .expressions()
                    .get(id.expression())
                    .unwrap()
                    .span()
            };
            assert_eq!(
                sources.slice(span(element.expression())),
                Ok("this.data[1]")
            );
            assert_eq!(sources.slice(span(element.receiver())), Ok("this.data"));
            assert_eq!(sources.slice(span(element.index())), Ok("1"));
            assert_eq!(
                typed.expression_type(element.expression()),
                Some(element.element_type())
            );
            let field = typed
                .aggregate_projection(element.receiver())
                .expect("actual field container");
            assert_eq!(field.kind(), UnitAggregateProjectionKind::Field);
            assert_eq!(field.field().source_unit(), indexed.id());
            let field = field.field();
            let element_id = element.expression();
            let element_span = span(element_id);
            let typed = typed.validate().unwrap();
            let unit = check_compilation_unit_ownership(&sources, &inputs, &names, &types, &typed)
                .unwrap();
            if let Some(diagnostic) = unit.diagnostics().first() {
                assert_eq!(diagnostic.primary_span().source_id(), source);
                eprintln!(
                    "{label} first=ownership {} {:?} primary={:?} all={:?} origins={:?}",
                    diagnostic.code(),
                    diagnostic.primary_span(),
                    sources.slice(diagnostic.primary_span()),
                    unit.diagnostics(),
                    unit.borrow_return_origins()
                );
                continue;
            }
            if !unit.deferred().is_empty() {
                eprintln!("{label} first=deferred {:?}", unit.deferred());
                continue;
            }
            let [origin] = unit.borrow_return_origins() else {
                panic!("{label} admitted without unique return origin")
            };
            assert_eq!(origin.expression(), element_id);
            assert_eq!(origin.declaration_span().source_id(), source);
            let UnitLoanTarget::Place(place) = origin.origin() else {
                panic!("{label} actual element origin must not collapse to the receiver root")
            };
            assert_eq!(place.root(), field);
            assert_eq!(
                place.as_terminal_element_path(),
                Some((&[][..], &[ElementIndexIdentity::Known(1)][..]))
            );
            eprintln!(
                "{label} observed FE origin {:?} at {:?}, bindings={:?}, ends={:?}; CG/native not run",
                origin,
                element_span,
                unit.borrow_results().bindings(),
                unit.borrow_results().ends()
            );
        }
    }

    // The trusted direct receiver contract already supports List<T>.first().
    // Authenticate the actual standard-source test declaration separately; do
    // not give the ordinary Holder sources any trusted-source capabilities.
    let mut sources = SourceMap::new();
    let standard = sources
        .add_source(
            "koven-std/koven/algorithms/ranges.ko",
            "package koven.algorithms\nborrow fun <T> List<T>.first(): borrow T from this = this[0]",
        )
        .unwrap();
    let parsed = parse_file(&sources, &lex(&sources, standard).unwrap()).unwrap();
    assert!(parsed.diagnostics().is_empty());
    let (environment, mut types) = standard_environments();
    types.authorize_range_source(&sources, standard).unwrap();
    types
        .authorize_range_extension_source(&sources, standard)
        .unwrap();
    for rooted in [false, true] {
        let inputs = [if rooted {
            SourceUnitInput::new("std", "koven/algorithms/ranges.ko", standard, &parsed)
        } else {
            SourceUnitInput::memory_document(standard, &parsed)
        }];
        let index = index_compilation_unit(&sources, &inputs).unwrap();
        let [indexed] = index.source_units() else {
            panic!("one trusted source")
        };
        assert_eq!(indexed.source_id(), standard);
        let names = resolve_compilation_unit_names(&sources, &inputs, &index, &environment)
            .unwrap()
            .validate()
            .unwrap();
        let typed = check_compilation_unit_types(&sources, &inputs, &names, &types).unwrap();
        assert!(typed.diagnostics().is_empty(), "{:?}", typed.diagnostics());
        let [element] = typed.element_places() else {
            panic!("direct receiver element")
        };
        let expression = element.expression();
        assert_eq!(expression.source_unit(), indexed.id());
        let typed = typed.validate().unwrap();
        let unit =
            check_compilation_unit_ownership(&sources, &inputs, &names, &types, &typed).unwrap();
        assert!(unit.diagnostics().is_empty(), "{:?}", unit.diagnostics());
        assert!(unit.deferred().is_empty(), "{:?}", unit.deferred());
        let [fact] = unit.borrow_return_origins() else {
            panic!("direct receiver origin")
        };
        assert_eq!(fact.expression(), expression);
        let UnitLoanTarget::Place(place) = fact.origin() else {
            panic!("trusted receiver place")
        };
        let symbol = place.root();
        assert_eq!(symbol.source_unit(), indexed.id());
        let receiver = &names.names().source_units()[symbol.source_unit().index()]
            .resolution()
            .symbols()[symbol.symbol().index()];
        assert_eq!(receiver.name(), "this");
        assert!(receiver.is_synthetic());
        assert_eq!(receiver.span().source_id(), standard);
        eprintln!("GDS009 trusted direct root control rooted={rooted} observed FE {fact:?}");
    }

    // Existing field-return contract remains the independent positive control.
    for unit in
        checked("class Holder<T>(val item: T) { fun get(): borrow T from this = this.item }")
    {
        assert!(unit.diagnostics().is_empty());
        assert!(unit.deferred().is_empty());
        assert_eq!(unit.borrow_return_origins().len(), 1);
    }
    // The field-element change must not convert a foreign source into `this`,
    // or turn an owned nullable return into permission to move a String element.
    for (text, allowed_codes) in [
        (
            "class Holder(val data: List<String>) { fun bad(other: List<String>): borrow String from this = other[0] }",
            &["L0162", "L0136"][..],
        ),
        (
            "class Holder(val data: List<String>) { fun bad(): String? = this.data[0] }",
            &["L0136"][..],
        ),
    ] {
        for unit in checked(text) {
            assert!(
                unit.diagnostics()
                    .iter()
                    .any(|d| allowed_codes.contains(&d.code().to_string().as_str())),
                "{text}: {:?}",
                unit.diagnostics()
            );
            assert!(unit.borrow_return_origins().is_empty(), "{text}");
        }
    }
}
