//! `getOrNull` borrows before index evaluation and retains a temporary owner until return.

use lang_frontend::ownership_checking::{
    UnitCallArgumentOwnershipKind, UnitDropPoint, UnitDropTarget, UnitReceiverOwnershipKind,
    UnitReceiverOwnershipTarget, UnitValueDeliveryKind,
};

use super::mutable_unit;

#[test]
fn get_or_null_holds_temporary_receiver_through_index_copy() {
    mutable_unit::check_each(
        "fun read(own index: Int): Unit { val result = listOf(1).getOrNull(index) }",
        &[],
        |sources, _, unit, owned| {
            let [receiver] = owned.receiver_facts() else {
                panic!(
                    "one shared receiver for getOrNull: {:?}",
                    owned.receiver_facts()
                );
            };
            assert_eq!(receiver.kind(), UnitReceiverOwnershipKind::SharedLoan);
            let UnitReceiverOwnershipTarget::Temporary(temporary) = *receiver.target() else {
                panic!("listOf must stay live as the temporary receiver");
            };
            let call = receiver.call();
            assert_eq!(call.source_unit(), unit);
            assert_eq!(temporary.source_unit(), unit);
            assert_eq!(sources.slice(receiver.begin_span()), Ok("listOf(1)"));
            assert_eq!(
                sources.slice(receiver.end_span()),
                Ok("listOf(1).getOrNull(index)")
            );

            let arguments = owned.call_argument_contracts_for(call).collect::<Vec<_>>();
            let [argument] = arguments.as_slice() else {
                panic!("one index operand: {arguments:?}");
            };
            assert_eq!(argument.kind(), UnitCallArgumentOwnershipKind::Value);
            assert_eq!(sources.slice(argument.argument_span()), Ok("index"));
            assert!(owned.value_deliveries().iter().any(|fact| {
                fact.call() == call
                    && fact.argument() == argument.argument()
                    && fact.kind() == UnitValueDeliveryKind::Copy
            }));
            assert_eq!(owned.drops().len(), 1, "{:?}", owned.drops());
            assert_eq!(owned.drops()[0].point(), UnitDropPoint::CallReturn(call));
            assert_eq!(
                owned.drops()[0].target(),
                UnitDropTarget::Temporary(temporary)
            );
        },
    );
}

#[test]
fn get_or_null_permits_shared_index_reads_and_releases_before_next_mutation() {
    mutable_unit::check_each(
        "fun read(): Unit {\n\
             var values = mutableListOf(1)\n\
             val result = values.getOrNull(index = values.size)\n\
             values.add(1)\n\
         }",
        &[],
        |sources, _, _, owned| {
            assert!(owned.receiver_facts().iter().any(|receiver| {
                receiver.kind() == UnitReceiverOwnershipKind::SharedLoan
                    && sources.slice(receiver.end_span())
                        == Ok("values.getOrNull(index = values.size)")
            }));
        },
    );
}

#[test]
fn get_or_null_rejects_mutation_from_index_operand_while_receiver_is_borrowed() {
    mutable_unit::check_each(
        "fun read(): Unit {\n\
             var values = mutableListOf(1)\n\
             val result = values.getOrNull(values.removeAt(0))\n\
         }",
        &["L0135"],
        |_, _, _, _| {},
    );
}
