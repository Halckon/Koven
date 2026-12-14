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
fn terminal_map_if_keeps_both_direct_receiver_loans_in_authored_order() {
    let source = r#"
class Row(val n: Int) { deinit() {} }
fun lookup(borrow source: MutableMap<Int, Row>, a: Int, b: Int, first: Boolean): borrow Row from source {
    return if (first) source.requireValue(a) else source.requireValue(b)
}"#;
    for result in checked(source) {
        assert!(
            result.diagnostics().is_empty(),
            "{:?}",
            result.diagnostics()
        );
        assert!(result.deferred().is_empty(), "{:?}", result.deferred());
        let [split] = result.borrow_results().terminal_map_splits() else {
            panic!("one checked return")
        };
        let [left, right] = split.arms();
        assert_ne!(split.control(), split.exit());
        assert_ne!(left.call(), right.call());
        assert_ne!(left.argument(), right.argument());

        assert_eq!(
            result.borrow_results().forwarded_source_loans(),
            &[left, right]
        );
        let origins = result.borrow_return_origins();
        assert_eq!(origins.len(), 2);
        assert_eq!(origins[0].origin(), origins[1].origin());
        for (arm, lookup) in split
            .arms()
            .into_iter()
            .zip(["source.requireValue(a)", "source.requireValue(b)"])
        {
            assert!(origins.iter().any(|row| row.expression() == arm.call()));
            let loan = result
                .loans()
                .iter()
                .find(|loan| {
                    loan.call() == arm.call()
                        && loan.argument() == arm.argument()
                        && loan.target() == origins[0].origin()
                })
                .expect("exact receiver loan");
            assert_eq!(loan.begin_span().start(), source.find(lookup).unwrap());
        }
        assert!(
            result.drops().is_empty(),
            "borrowed rows must not be dropped"
        );
    }
}

#[test]
fn terminal_map_when_keeps_authored_arm_order_and_boolean_polarity() {
    for (selection, first_value) in [
        (
            "when (first) { false -> source.requireValue(a); true -> source.requireValue(b) }",
            false,
        ),
        (
            "when (first) { true -> source.requireValue(a); else -> source.requireValue(b) }",
            true,
        ),
    ] {
        let src = format!(
            "class Row(val n: Int)\nfun lookup(borrow source: MutableMap<Int, Row>, a: Int, b: Int, first: Boolean): borrow Row from source {{ return {selection} }}"
        );
        for result in checked(&src) {
            assert!(
                result.diagnostics().is_empty(),
                "{:?}",
                result.diagnostics()
            );
            assert!(result.deferred().is_empty(), "{:?}", result.deferred());
            let [split] = result.borrow_results().terminal_map_splits() else {
                panic!("one terminal decision")
            };
            assert_eq!(split.first_value(), first_value);
            assert_ne!(split.guard(), split.control());
            assert_eq!(
                result.borrow_results().forwarded_source_loans(),
                split.arms()
            );
            let origins = result.borrow_return_origins();
            assert_eq!(origins.len(), 2);
            assert_eq!(origins[0].origin(), origins[1].origin());
            for (row, arm) in origins.iter().zip(split.arms()) {
                assert_eq!(row.expression(), arm.call());
            }
        }
    }
}

#[test]
fn terminal_map_if_rejects_partial_or_unproved_selections() {
    for (selection, code) in [
        (
            "if (first) source.requireValue(a) else other.requireValue(b)",
            "L0162",
        ),
        (
            "if (first) other.requireValue(a) else source.requireValue(b)",
            "L0162",
        ),
        (
            "if (first) source.requireValue(a) else source.requireValue(b+1)",
            "L0164",
        ),
        (
            "if (first) source.requireValue(a) else if (first) source.requireValue(a) else source.requireValue(b)",
            "L0164",
        ),
        (
            "when (first) { false -> other.requireValue(a); true -> source.requireValue(b) }",
            "L0162",
        ),
        (
            "when (first) { true -> source.requireValue(a); else -> other.requireValue(b) }",
            "L0162",
        ),
        (
            "when (first) { true -> source.requireValue(a); false -> source.requireValue(b+1) }",
            "L0164",
        ),
        (
            "when (!first) { false -> source.requireValue(a); true -> source.requireValue(b) }",
            "L0164",
        ),
        (
            "when { first -> source.requireValue(a); else -> source.requireValue(b) }",
            "L0164",
        ),
    ] {
        let text = format!(
            "class Row(val n: Int)\nfun lookup(borrow source: MutableMap<Int, Row>, borrow other: MutableMap<Int, Row>, a: Int, b: Int, first: Boolean): borrow Row from source {{ return {selection} }}"
        );
        for result in checked(&text) {
            let diagnostics: Vec<_> = result
                .diagnostics()
                .iter()
                .map(|d| d.code().to_string())
                .collect();
            assert_eq!(diagnostics, [code], "{selection}");
            assert!(result.borrow_results().terminal_map_splits().is_empty());
            assert!(result.borrow_results().forwarded_source_loans().is_empty());
            assert!(result.borrow_return_origins().is_empty());
        }
    }
}

#[test]
fn terminal_map_short_key_retains_only_the_receiver_and_excludes_non_nullary_calls() {
    const SRC: &str = r#"
class Row(val n: Int)
fun choose(): Int = 2
fun echo(k:Int): Int = k
fun lookup(borrow source: MutableMap<Int, Row>, first: Boolean): borrow Row from source {
    return if (first) source.requireValue(choose()) else source.requireValue(1)
}
"#;
    for result in checked(SRC) {
        assert!(
            result.diagnostics().is_empty(),
            "{:?}",
            result.diagnostics()
        );
        assert!(result.deferred().is_empty(), "{:?}", result.deferred());
        let [split] = result.borrow_results().terminal_map_splits() else {
            panic!("one terminal decision")
        };
        assert_eq!(
            result.borrow_results().forwarded_source_loans(),
            split.arms()
        );
        for arm in split.arms() {
            let mut temporary = result
                .loans()
                .iter()
                .filter(|l| l.call() == arm.call() && l.argument() != arm.argument());
            let loan = temporary.next().unwrap();
            assert_eq!(
                loan.target(),
                &lang_frontend::ownership_checking::UnitLoanTarget::Temporary(loan.argument())
            );
            assert!(temporary.next().is_none());
        }
    }
    for result in checked(&SRC.replace("requireValue(choose())", "requireValue(echo(2))")) {
        let codes: Vec<_> = result
            .diagnostics()
            .iter()
            .map(|d| d.code().to_string())
            .collect();
        assert_eq!(codes, ["L0164"]);
        assert!(result.borrow_results().terminal_map_splits().is_empty());
    }
}

#[test]
fn terminal_map_integer_formals_keep_exact_map_source() {
    const MODEL: &str = r#"
class Row(val n: Int)
fun lookup(borrow source: MutableMap<KEY, Row>, borrow other: MutableMap<KEY, Row>, a: KEY, b: KEY, first: Boolean): borrow Row from source {
    return if (first) source.requireValue(a) else source.requireValue(b)
}
"#;
    for key in [
        "Byte", "Short", "Int", "Long", "UByte", "UShort", "UInt", "ULong",
    ] {
        let text = MODEL.replace("KEY", key);
        for result in checked(&text) {
            assert!(
                result.diagnostics().is_empty(),
                "{key}: {:?}",
                result.diagnostics()
            );
            assert!(
                result.deferred().is_empty(),
                "{key}: {:?}",
                result.deferred()
            );
            let [split] = result.borrow_results().terminal_map_splits() else {
                panic!("{key}: expected one terminal decision")
            };
            assert_eq!(
                result.borrow_results().forwarded_source_loans(),
                split.arms()
            );
            let origins = result.borrow_return_origins();
            assert_eq!(origins.len(), 2);
            assert_eq!(origins[0].origin(), origins[1].origin());
        }
        let wrong = text.replace("source.requireValue(b)", "other.requireValue(b)");
        for result in checked(&wrong) {
            let codes: Vec<_> = result
                .diagnostics()
                .iter()
                .map(|d| d.code().to_string())
                .collect();
            assert_eq!(codes, ["L0162"], "{key}");
            assert!(result.borrow_results().terminal_map_splits().is_empty());
            assert!(result.borrow_results().forwarded_source_loans().is_empty());
            assert!(result.borrow_return_origins().is_empty());
        }
    }
    let temporary = MODEL
        .replace("KEY", "Long")
        .replace("requireValue(b)", "requireValue(1L)");
    for result in checked(&temporary) {
        let codes: Vec<_> = result
            .diagnostics()
            .iter()
            .map(|d| d.code().to_string())
            .collect();
        assert_eq!(codes, ["L0164"]);
        assert!(result.borrow_results().terminal_map_splits().is_empty());
    }
}
