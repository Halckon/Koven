//! Actual borrowed Result String payload and distinct nested cleanup.
use crate::ssa::{
    model::{EntityId, Function, Operation},
    refine_subset_tests::from_same_producer,
};
use lang_frontend::source::SourceMap;

pub(super) fn assert_string_payload_cleanup(
    consumer: &Function,
    sources: &SourceMap,
    variant: usize,
) {
    let parameters = &consumer
        .block(consumer.entry_block().unwrap())
        .unwrap()
        .parameters;
    let [EntityId::Loan(imported)] = parameters.as_slice() else {
        panic!("actual borrowed Result parameter");
    };
    let same = |actual, expected| from_same_producer(consumer, actual, expected);
    let payloads: Vec<_> = consumer
        .instructions
        .iter()
        .filter_map(|row| {
            let Operation::SharedTaggedPayloadLoan {
                base,
                variant: actual,
            } = row.operation
            else {
                return None;
            };
            if actual != variant || !same(EntityId::Loan(base), EntityId::Loan(*imported)) {
                return None;
            }
            let [EntityId::Loan(payload)] = row.results.as_slice() else {
                panic!("actual tagged payload loan");
            };
            Some((row, *payload))
        })
        .collect();
    let mut printed_children = Vec::new();
    for (payload_row, payload) in payloads {
        for field in &consumer.instructions {
            let Operation::SharedFieldLoan { base, field: 0 } = field.operation else {
                continue;
            };
            if !same(EntityId::Loan(base), EntityId::Loan(payload)) {
                continue;
            }
            let [EntityId::Loan(child)] = field.results.as_slice() else {
                panic!("actual String field loan");
            };
            for output in &consumer.instructions {
                let Operation::PrintString { value } = output.operation else {
                    continue;
                };
                if same(EntityId::Loan(value), EntityId::Loan(*child)) {
                    printed_children.push((payload_row, payload, field, *child, output));
                }
            }
        }
    }
    let [(payload_row, payload, field, child, output)] = printed_children.as_slice() else {
        panic!(
            "expected one printed actual String payload for variant {variant}, function {:?}; found {}",
            consumer.origin,
            printed_children.len()
        );
    };
    let spelling = if variant == 0 { "x.success" } else { "x.error" };
    assert_eq!(sources.slice(field.origin.span()), Ok(spelling));
    assert_eq!(
        output.origin.span().source_id(),
        consumer.origin.span().source_id()
    );
    let end = |loan| {
        let rows: Vec<_> = consumer
            .instructions
            .iter()
            .filter(|row| {
                matches!(row.operation, Operation::BorrowEnd { loan: actual }
                if same(EntityId::Loan(actual), EntityId::Loan(loan)))
            })
            .collect();
        let [row] = rows.as_slice() else {
            panic!(
                "expected one physical end for actual loan {loan:?}; found {}",
                rows.len()
            );
        };
        *row
    };
    let child_end = end(*child);
    let payload_end = end(*payload);
    // These straight authored arms have no user branch between the output
    // and cleanup. The verified CFG also proves no active child survives return.
    let block = consumer.block(output.block).unwrap();
    let pos = |row| block.instructions.iter().position(|id| *id == row);
    let child_at = pos(field.id).expect("actual field in printed arm");
    let output_at = pos(output.id).expect("actual print in arm");
    let child_end_at = pos(child_end.id).expect("actual child loan end in printed arm");
    assert!(child_at < output_at && output_at < child_end_at);
    if let Some(payload_at) = pos(payload_row.id) {
        assert!(payload_at < child_at);
    }
    if let Some(payload_end_at) = pos(payload_end.id) {
        assert!(child_end_at < payload_end_at);
    }
    assert!(
        !consumer
            .instructions
            .iter()
             .any(|row| matches!(row.operation, Operation::BorrowEnd { loan } if same(EntityId::Loan(loan), EntityId::Loan(*imported))))
    );
    println!(
        "tm02-payload-receipt\t{}\tvariant={variant}\t{spelling}\tchild-end=1\tpayload-end=1",
        consumer.name
    );
}
