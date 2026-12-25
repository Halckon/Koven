//! Original ordinary FE diagnostic: report actual evidence, never manufacture a receipt.
use super::*;
use crate::{
    name_resolution::UnitReferenceTarget,
    ownership_checking::{
        UnitCallArgumentOwnershipKind, UnitReceiverOwnershipKind, UnitReceiverOwnershipTarget,
        compilation_unit::formed_tests::Fixture,
    },
    type_checking::{UnitAggregateProjectionReceiver, UnitCallReceiverOrigin, UnitTypeRefId},
};

#[test]
fn original_joined_result_reports_active_err_receipt_boundary() {
    let original = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../lang-codegen/tests/fixtures/joined_local_result.ko"
    ));
    let old = r#"    when (r) {
        is Ok -> { val taken = r.success; val closed = taken.close() }
        is Err -> println("failed")
    }"#;
    let inverse = r#"    when (r) {
        is Err -> { val taken = r.error; val closed = taken.close() }
        is Ok -> println("kept")
    }"#;
    assert_eq!(original.matches(old).count(), 1);
    let active_err = original.replace(old, inverse);
    for (is_err, text, field_text) in [
        (false, original, "r.success"),
        (true, active_err.as_str(), "r.error"),
    ] {
        // A real Result provider is an ordinary additional rooted source.
        // Match the established FE single-file and project source layouts,
        // not the single-source-only MemoryDocument key.
        for source_root in ["single", "src"] {
            let fixture = Fixture::standard_result_source("main.ko", text, source_root);
            let unit = fixture.source(0);
            let ast = fixture.parsed[0].ast();
            assert_eq!(
                fixture.sources.source_text(fixture.parsed[0].source_id()),
                Ok(text)
            );
            let expression = |text| UnitExpressionId::new(unit, fixture.expression(0, text));
            let control = expression(if is_err {
                inverse.trim_start()
            } else {
                old.trim_start()
            });
            let typed = fixture.typed.types();
            let Expression::When {
                subject: Some(subject),
                entries,
                ..
            } = ast
                .expressions()
                .get(control.expression())
                .unwrap()
                .payload()
            else {
                panic!("original direct when")
            };
            assert_eq!(entries.len(), 2);
            assert_eq!(typed.when_closed_after(control), Some(2));
            let root_symbol = fixture.local(0, "r");
            let root = typed.symbol_type(root_symbol).unwrap();
            assert_eq!(
                typed.expression_type(UnitExpressionId::new(unit, *subject)),
                Some(root)
            );
            let [
                WhenCondition::TypeTest {
                    type_ref,
                    negated: false,
                    ..
                },
            ] = entries[0].conditions.as_slice()
            else {
                panic!("actual active selector")
            };
            let active = typed
                .type_ref_type(UnitTypeRefId::new(unit, *type_ref))
                .unwrap();
            let UnitTypeKind::EnumCase {
                root: case_root,
                case,
            } = typed.types().get(active).unwrap()
            else {
                panic!("actual enum selector type")
            };
            assert_eq!(*case_root, root);
            let UnitTypeKind::Nominal {
                declaration,
                arguments,
            } = typed.types().get(root).unwrap()
            else {
                panic!("actual Result owner")
            };
            assert_eq!(
                Some(*declaration),
                fixture.names.names().builtin_result_declaration()
            );
            let [ok, err] = arguments.as_slice() else {
                panic!("two instantiated payload types")
            };
            assert_eq!(
                ok, err,
                "this fixture deliberately uses the same resource type"
            );
            let nominal = typed
                .signatures()
                .declaration(*declaration)
                .unwrap()
                .nominal()
                .unwrap();
            let [first, second] = nominal.type_parameters() else {
                panic!("two declared type parameters")
            };
            assert_ne!(first, second);
            let projection = typed.aggregate_projection(expression(field_text)).unwrap();
            let UnitAggregateProjectionReceiver::Expression(receiver) = projection.receiver()
            else {
                panic!("actual explicit receiver")
            };
            assert_eq!(typed.expression_type(receiver), Some(active));
            let assert_symbol =
                |id: UnitExpressionId, symbol| {
                    let span = ast.expressions().get(id.expression()).unwrap().span();
                    assert!(fixture.names.names().references_at(unit, span).iter().any(
                        |reference| { reference.target() == &UnitReferenceTarget::Symbol(symbol) }
                    ));
                };
            assert_symbol(receiver, root_symbol);
            assert_symbol(UnitExpressionId::new(unit, *subject), root_symbol);
            let declared_case = nominal
                .enum_cases()
                .iter()
                .find(|row| row.type_symbol() == *case)
                .unwrap();
            let [field] = declared_case.payloads() else {
                panic!("actual single active payload")
            };
            assert_eq!(projection.field(), field.symbol());
            let expected_param = if is_err { second } else { first };
            assert!(
                matches!(typed.types().get(field.ty()), Some(UnitTypeKind::TypeParameter(param)) if param == expected_param)
            );
            let extracted = fixture.local(0, "taken");
            assert_eq!(typed.symbol_type(extracted), Some(*ok));
            assert_eq!(projection.ty(), *ok);
            assert_eq!(typed.copyability(*ok), Copyability::MoveOnly);
            assert_eq!(typed.is_resource_type(*ok), Some(true));
            // Evaluate the old first-parameter predicate on real admitted type
            // facts; this is not an observation of Candidate::observe reaching it.
            let first_parameter_gate = nominal.enum_cases().iter().any(|case| {
                matches!(case.payloads(), [p] if p.symbol() == projection.field()
                    && matches!(typed.types().get(p.ty()), Some(UnitTypeKind::TypeParameter(param)) if param == first))
            });
            assert_eq!(first_parameter_gate, !is_err);

            let call = expression("taken.close()");
            let typed_receiver = typed.call(call).unwrap().receiver().unwrap();
            let UnitCallReceiverOrigin::Expression(receiver) = typed_receiver.origin() else {
                panic!("actual bound receiver")
            };
            assert_symbol(receiver, extracted);
            let parts = fixture.prepublication_parts();
            assert!(
                parts
                    .receivers
                    .iter()
                    .any(|contract| contract.call() == call
                        && contract.source() == UnitCallReceiverOrigin::Expression(receiver)
                        && contract.kind() == UnitCallArgumentOwnershipKind::Value
                        && contract.receiver_type() == *ok)
            );
            let flow = fixture.dataflow(&parts);
            let planner_receipt = flow.when_observation.as_deref();
            let raw_move = flow.receiver_facts.iter().any(|fact| {
                fact.call() == call
                    && fact.kind() == UnitReceiverOwnershipKind::Move
                    && matches!(fact.target(), UnitReceiverOwnershipTarget::Place(place)
                    if place.is_root() && place.root() == extracted)
            });
            let owned = fixture.shared();
            let published = owned.deferred_when_resource(&fixture.typed);
            let checked = owned.checked_when_resource(&fixture.typed);
            let marker =
                UnitOwnershipDeferredFact::new(control, OwnershipDeferredReason::ResourceLifetime);
            println!(
                "active-err-baseline root={source_root} err={is_err} first-parameter-gate={first_parameter_gate} raw-move={raw_move} marker={marker:?} raw-markers={:?} published-markers={:?} raw-receipt={} published-receipt={} checked-receipt={}",
                flow.deferred,
                owned.deferred(),
                planner_receipt.is_some(),
                published.is_some(),
                checked.is_some(),
            );
            assert!(owned.diagnostics().is_empty(), "{:?}", owned.diagnostics());
            assert_eq!(flow.deferred, [marker]);
            assert_eq!(owned.deferred(), &[marker]);
            assert!(raw_move, "active payload must supply its real move");
            for row in [
                planner_receipt.expect("active payload must have a raw planner receipt"),
                published.expect("active payload must have a published receipt"),
                checked.expect("active payload must have a checked receipt"),
            ] {
                assert_eq!(row.marker, marker);
                assert_eq!(row.root(), root_symbol);
                assert_eq!(row.payload(), expression(field_text));
                assert_eq!(row.consumed_entry(), 0);
                assert_eq!(row.retained_entry(), 1);
                assert_eq!(row.continuation(), expression(r#"println("joined")"#));
            }
            assert!(
                owned.validate().is_err(),
                "receipt is not ordinary ownership authority"
            );
        }
    }
}
