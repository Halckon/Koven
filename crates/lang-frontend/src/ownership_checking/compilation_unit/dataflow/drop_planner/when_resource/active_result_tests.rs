//! Real typed ownership receipt for the original active Err source fixture.
use super::*;
use crate::ownership_checking::compilation_unit::formed_tests::Fixture;

fn active_err_source() -> String {
    let original = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../lang-codegen/tests/fixtures/joined_local_result.ko"
    ));
    let old = r#"    when (r) {
        is Ok -> { val taken = r.success; val closed = taken.close() }
        is Err -> println("failed")
    }"#;
    assert_eq!(original.matches(old).count(), 1);
    original.replace(
        old,
        r#"    when (r) {
        is Err -> { val taken = r.error; val closed = taken.close() }
        is Ok -> println("kept")
    }"#,
    )
}

#[test]
fn joined_active_err_when_seals_actual_case_field_and_retained_exit() {
    assert_active_err_receipt(&active_err_source(), (0, 1), true);
}

fn assert_active_err_receipt(source: &str, (consumed, retained): (usize, usize), same_type: bool) {
    use crate::type_checking::{UnitAggregateProjectionReceiver, UnitTypeRefId};
    for source_root in ["single", "src"] {
        let fixture = Fixture::standard_result_source("active-err.ko", source, source_root);
        let owned = fixture.shared();
        let row = owned
            .checked_when_resource(&fixture.typed)
            .expect("one actual sealed deferred when");
        assert!(owned.diagnostics().is_empty());
        assert_eq!(owned.deferred(), &[row.marker]);
        assert_eq!(row.result_test(), None);
        assert_eq!(row.root(), fixture.local(0, "r"));
        assert_eq!(row.consumed_entry(), consumed);
        assert_eq!(row.retained_entry(), retained);
        let unit = fixture.source(0);
        let payload = UnitExpressionId::new(unit, fixture.expression(0, "r.error"));
        assert_eq!(row.payload(), payload);
        let typed = fixture.typed.types();
        let projection = typed.aggregate_projection(payload).unwrap();
        let UnitAggregateProjectionReceiver::Expression(receiver) = projection.receiver() else {
            panic!("actual subject receiver")
        };
        let ast = fixture.parsed[0].ast();
        let Expression::When {
            subject: Some(subject),
            entries,
            ..
        } = ast
            .expressions()
            .get(row.control().expression())
            .unwrap()
            .payload()
        else {
            panic!("original when")
        };
        assert_eq!(
            typed.expression_type(UnitExpressionId::new(unit, *subject)),
            Some(row.resource())
        );
        let [
            WhenCondition::TypeTest {
                type_ref,
                negated: false,
                ..
            },
        ] = entries[consumed].conditions.as_slice()
        else {
            panic!("actual consumed selector")
        };
        let active = typed
            .type_ref_type(UnitTypeRefId::new(unit, *type_ref))
            .unwrap();
        assert_eq!(typed.expression_type(receiver), Some(active));
        let UnitTypeKind::EnumCase { root, case } = typed.types().get(active).unwrap() else {
            panic!("actual enum case")
        };
        assert_eq!(*root, row.resource());
        let UnitTypeKind::Nominal {
            declaration,
            arguments,
        } = typed.types().get(*root).unwrap()
        else {
            panic!("Result root")
        };
        assert_eq!(
            Some(*declaration),
            fixture.names.names().builtin_result_declaration(),
            "actual host-authorized Result declaration"
        );
        let [ok, error] = arguments.as_slice() else {
            panic!("two actual type arguments")
        };
        assert_eq!(
            ok == error,
            same_type,
            "actual instantiated payload types, independent of case identity"
        );
        assert_eq!(typed.symbol_type(fixture.local(0, "taken")), Some(*error));
        assert_eq!(projection.ty(), *error);
        let nominal = typed
            .signatures()
            .declaration(*declaration)
            .unwrap()
            .nominal()
            .unwrap();
        let [first, second] = nominal.type_parameters() else {
            panic!("two declared parameters")
        };
        assert_ne!(first, second);
        let active_case = nominal
            .enum_cases()
            .iter()
            .find(|row| row.type_symbol() == *case)
            .unwrap();
        let [field] = active_case.payloads() else {
            panic!("actual singleton payload")
        };
        assert_eq!(field.symbol(), projection.field());
        assert!(
            matches!(typed.types().get(field.ty()),Some(UnitTypeKind::TypeParameter(param)) if param==second)
        );
        assert_eq!(
            row.continuation(),
            UnitExpressionId::new(unit, fixture.expression(0, r#"println("joined")"#))
        );
        assert!(matches!(row.exit(), UnitDropPoint::AfterStatement(_)));
        assert!(row.ordered_preceding().next().is_none());
        assert!(
            owned
                .drops()
                .iter()
                .all(|drop| drop.target() != UnitDropTarget::Named(row.root()))
        );
        let foreign = Fixture::standard_result_source("active-err.ko", source, source_root);
        assert_ne!(
            fixture.parsed[0].source_id(),
            foreign.parsed[0].source_id(),
            "same text/path still has a distinct SourceMap identity"
        );
        assert!(owned.checked_when_resource(&foreign.typed).is_none());
        assert!(
            owned.validate().is_err(),
            "not ordinary ownership authority"
        );
    }
}

#[test]
fn active_err_when_receipt_does_not_certify_if_wrong_receiver_or_repeated_take() {
    let source = active_err_source();
    let original = r#"    when (r) {
        is Err -> { val taken = r.error; val closed = taken.close() }
        is Ok -> println("kept")
    }"#;
    let if_source = source.replace(
        original,
        r#"    if (r is Err) { val taken = r.error; val closed = taken.close() } else { println("kept") }"#,
    );
    let wrong_receiver = source.replace(
        "val closed = taken.close()",
        r#"val other = Guard("different"); val closed = other.close()"#,
    );
    let repeated = source.replace(
        "val closed = taken.close()",
        "val closed = taken.close(); val repeated = r.error; val twice = repeated.close()",
    );
    for (text, moved) in [
        (&if_source, false),
        (&wrong_receiver, false),
        (&repeated, true),
    ] {
        assert_ne!(*text, source);
        for source_root in ["single", "src"] {
            let fixture =
                Fixture::standard_result_source("active-err-refused.ko", text, source_root);
            let owned = fixture.shared();
            assert!(owned.checked_when_resource(&fixture.typed).is_none());
            if moved {
                assert!(
                    owned
                        .diagnostics()
                        .iter()
                        .any(|d| d.code().to_string() == "L0131"),
                    "{:?}",
                    owned.diagnostics()
                );
            } else {
                assert!(owned.diagnostics().is_empty(), "{:?}", owned.diagnostics());
            }
            assert!(owned.validate().is_err());
        }
    }
}

#[test]
fn active_err_when_distinct_resource_types_and_reversed_entry_order() {
    let source = active_err_source();
    let (guard, rest) = source.split_once("fun make(").unwrap();
    let error_guard = guard.replace("class Guard(", "class FailureGuard(");
    let rest = rest
        .replace("Result<Guard, Guard>", "Result<Guard, FailureGuard>")
        .replace("Err(Guard(", "Err(FailureGuard(");
    let distinct = format!("{guard}{error_guard}fun make({rest}");
    assert_active_err_receipt(&distinct, (0, 1), false);

    let entries = r#"        is Err -> { val taken = r.error; val closed = taken.close() }
        is Ok -> println("kept")"#;
    assert_eq!(distinct.matches(entries).count(), 1);
    let reversed = distinct.replace(
        entries,
        r#"        is Ok -> println("kept")
        is Err -> { val taken = r.error; val closed = taken.close() }"#,
    );
    assert_active_err_receipt(&reversed, (1, 0), false);
}

#[test]
fn active_err_when_does_not_use_an_independent_same_type_receiver() {
    use crate::{
        name_resolution::UnitReferenceTarget,
        ownership_checking::{UnitReceiverOwnershipKind, UnitReceiverOwnershipTarget},
        type_checking::UnitCallReceiverOrigin,
    };
    let source = active_err_source()
        .replace(
            "    val r = make(ok)",
            "    val r = make(ok)\n    val other = Guard(\"other\")",
        )
        .replace("val closed = taken.close()", "val closed = other.close()");
    for source_root in ["single", "src"] {
        let fixture =
            Fixture::standard_result_source("active-err-other-receiver.ko", &source, source_root);
        let typed = fixture.typed.types();
        let taken = fixture.local(0, "taken");
        let other = fixture.local(0, "other");
        assert_ne!(taken, other);
        let ty = typed.symbol_type(taken).unwrap();
        assert_eq!(typed.symbol_type(other), Some(ty));
        assert_eq!(typed.is_resource_type(ty), Some(true));
        assert_eq!(typed.copyability(ty), Copyability::MoveOnly);
        let unit = fixture.source(0);
        let name = fixture.expression(0, "other");
        let receiver = UnitExpressionId::new(unit, name);
        let span = fixture.parsed[0]
            .ast()
            .expressions()
            .get(name)
            .unwrap()
            .span();
        assert_eq!(typed.expression_type(receiver), Some(ty));
        assert!(
            fixture
                .names
                .names()
                .references_at(unit, span)
                .iter()
                .any(|reference| reference.target() == &UnitReferenceTarget::Symbol(other))
        );
        let call = UnitExpressionId::new(unit, fixture.expression(0, "other.close()"));
        assert_eq!(
            typed.call(call).unwrap().receiver().unwrap().origin(),
            UnitCallReceiverOrigin::Expression(receiver)
        );
        let owned = fixture.shared();
        assert!(owned.receiver_facts().iter().any(|fact| fact.call() == call
            && fact.kind() == UnitReceiverOwnershipKind::Move
            && matches!(fact.target(), UnitReceiverOwnershipTarget::Place(place)
                if place.is_root() && place.root() == other)));
        // The extra live root also violates the original singleton gate.
        // This is a product-level refusal, not an isolated helper mutation.
        assert!(owned.diagnostics().is_empty(), "{:?}", owned.diagnostics());
        assert!(owned.checked_when_resource(&fixture.typed).is_none());
        assert!(owned.validate().is_err());
    }
}
