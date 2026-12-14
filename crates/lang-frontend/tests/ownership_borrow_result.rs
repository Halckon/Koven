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
fn member_return_origin_uses_the_receiver_not_its_field_symbol() {
    let program = r#"
        class Left(val item: String) {
            borrow fun get(): borrow String from this = this.item
        }
        class Right<T>(val item: T) {
            borrow fun get(): borrow T from this = (this.item)
        }
        fun main(): Unit {}
    "#;
    for result in checked(program) {
        assert!(
            result.diagnostics().is_empty(),
            "{:?}",
            result.diagnostics()
        );
        assert!(result.deferred().is_empty(), "{:?}", result.deferred());
        let [left, right] = result.borrow_return_origins() else {
            panic!("expected exactly two receiver origins");
        };
        let (
            lang_frontend::ownership_checking::UnitLoanTarget::This(left_owner),
            lang_frontend::ownership_checking::UnitLoanTarget::This(right_owner),
        ) = (left.origin(), right.origin())
        else {
            panic!("expected receiver identities, not field-only places");
        };
        assert_ne!(left_owner, right_owner);
        assert_eq!(
            left.expression().source_unit(),
            right.expression().source_unit(),
        );
        assert_ne!(left.expression(), right.expression());
    }
}

#[test]
fn member_field_from_this_rejects_a_different_holder_of_the_same_type() {
    for result in checked(
        "class Holder(val item: String) { borrow fun get(other: Holder): borrow String from this = other.item }",
    ) {
        assert_eq!(
            result
                .diagnostics()
                .iter()
                .map(|d| d.code().to_string())
                .collect::<Vec<_>>(),
            ["L0162"],
        );
        assert!(result.borrow_return_origins().is_empty());
    }
}

#[test]
fn member_binding_transfers_the_actual_shared_receiver_until_binding_end() {
    use lang_frontend::ownership_checking::{
        LoanKind, UnitLoanTarget, UnitReceiverOwnershipTarget,
    };
    use lang_frontend::type_checking::UnitCallReceiverOrigin;
    for (class, ty) in [
        (
            "class Holder(val item: String) { borrow fun get(): borrow String from this = this.item }",
            "Holder",
        ),
        (
            "class Holder<T>(val item: T) { borrow fun get(): borrow T from this = this.item }",
            "Holder<String>",
        ),
    ] {
        let text = format!(
            "{class}\nfun consume(own x: {ty}): Unit {{}}\n\
             fun run(): Unit {{ val holder=Holder(\"kept\"); \
             block {{ borrow val leaf=holder.get(); println(leaf) }}; consume(holder) }}"
        );
        for unit in checked(&text) {
            assert!(unit.diagnostics().is_empty(), "{:?}", unit.diagnostics());
            assert!(unit.deferred().is_empty(), "{:?}", unit.deferred());
            let [binding] = unit.borrow_results().bindings() else {
                panic!("one binding")
            };
            let source = binding.source_loan().expect("actual receiver loan");
            assert_eq!(source.call(), binding.initializer());
            let receiver = unit.receiver_fact(source.call()).unwrap();
            assert_eq!(
                receiver.source(),
                UnitCallReceiverOrigin::Expression(source.argument())
            );
            let UnitLoanTarget::Place(place) = binding.origin() else {
                panic!("receiver root")
            };
            assert!(place.is_root());
            assert_eq!(
                receiver.target(),
                &UnitReceiverOwnershipTarget::Place(place.clone())
            );
            let [transport] = unit.borrow_binding_transports() else {
                panic!("one source retirement")
            };
            assert_eq!(transport.binding(), binding.binding());
            let loan = transport.source_loan();
            assert_eq!(loan.call(), source.call());
            assert_eq!(loan.argument(), source.argument());
            assert_eq!(loan.target(), binding.origin());
            assert_eq!(loan.kind(), LoanKind::Shared);
            assert_eq!(loan.begin_span(), receiver.begin_span());
            assert!(unit.loans().contains(loan));
            assert_ne!(transport.handoff_point(), transport.point());
            assert!(
                unit.borrow_results()
                    .ends()
                    .iter()
                    .any(|end| end.binding() == binding.binding()
                        && end.point() == transport.point())
            );
            assert!(
                !unit
                    .receiver_call_return_ends()
                    .iter()
                    .any(|end| end.receiver() == receiver)
            );
        }
    }
}

#[test]
fn member_result_blocks_receiver_move_and_owned_delivery() {
    for (body, code) in [
        (
            "borrow val leaf=holder.get(); consume(holder); println(leaf)",
            "L0135",
        ),
        ("val leaf=holder.get()", "L0163"),
    ] {
        let source = format!(
            "class Holder<T>(val item:T) {{ borrow fun get():borrow T from this = this.item }}\n\
             fun consume(own holder:Holder<String>):Unit {{}}\n\
             fun run():Unit {{ val holder=Holder(\"kept\"); {body} }}"
        );
        for unit in checked(&source) {
            assert!(
                unit.diagnostics()
                    .iter()
                    .any(|d| d.code().to_string() == code),
                "{body}: {:?}",
                unit.diagnostics()
            );
            assert!(unit.borrow_binding_transports().is_empty());
        }
    }
}
