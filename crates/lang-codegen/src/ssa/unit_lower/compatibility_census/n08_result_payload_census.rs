//! Actual borrowed Result String payload and distinct nested cleanup.
use crate::ssa::{
    borrow_memory_test_support::borrowed_cleanup_carrier::{incoming, result},
    model::{
        BlockId, ComparisonOperator, EntityId, Function, Instruction, InstructionId, LoanKind,
        Operation, ScalarConstant, TerminatorKind,
    },
    refine_subset_tests::from_same_producer,
};
use lang_frontend::source::{SourceMap, Span};
use std::collections::BTreeSet;

pub(super) fn assert_boolean_argument(
    caller: &Function,
    producer: &Instruction,
    source: Span,
    expected: bool,
) {
    let Operation::DirectCall { arguments, .. } = &producer.operation else {
        panic!("actual producer call");
    };
    let [argument] = arguments.as_slice() else {
        panic!("one actual Boolean argument")
    };
    let same = |actual, expected| from_same_producer(caller, actual, expected);
    let constants: Vec<_> = caller
        .instructions
        .iter()
        .filter(|row| {
            row.operation == Operation::Constant(ScalarConstant::Boolean(expected))
                && row.origin.span() == source
        })
        .collect();
    let [constant] = constants.as_slice() else {
        panic!("one constant for authored Boolean {expected} at {source:?}");
    };
    let [value @ EntityId::Value(_)] = constant.results.as_slice() else {
        panic!("actual Boolean value");
    };
    match *argument {
        EntityId::Value(_) => assert!(same(*argument, *value), "exact authored Boolean operand"),
        EntityId::Loan(_) => {
            let loans: Vec<_> = caller
                .instructions
                .iter()
                .filter_map(|row| {
                    let Operation::BorrowBegin {
                        place,
                        kind: LoanKind::Shared,
                    } = row.operation
                    else {
                        return None;
                    };
                    let [loan @ EntityId::Loan(_)] = row.results.as_slice() else {
                        return None;
                    };
                    same(*argument, *loan).then_some(place)
                })
                .collect();
            let [place] = loans.as_slice() else {
                panic!("one actual Boolean loan")
            };
            let roots: Vec<_> = caller
                .instructions
                .iter()
                .filter_map(|row| {
                    let Operation::RootPlace { owner } = row.operation else {
                        return None;
                    };
                    let [root @ EntityId::Place(_)] = row.results.as_slice() else {
                        return None;
                    };
                    same(EntityId::Place(*place), *root).then_some(owner)
                })
                .collect();
            let [owner] = roots.as_slice() else {
                panic!("one actual Boolean loan root")
            };
            assert!(
                same(EntityId::Value(*owner), *value),
                "exact authored borrowed Boolean operand"
            );
        }
        other => panic!("unexpected actual Boolean operand {other:?}"),
    }
    println!("tm02-boolean-operand\t{source:?}\t{expected}\t{argument:?}");
}

fn assert_selected_arm(
    function: &Function,
    start: BlockId,
    stages: &[InstructionId],
    selected: bool,
) {
    // Both selected and opposite arms are acyclic in these exact fixtures.
    // Track each path independently, including reconvergence, so an early
    // cleanup, skipped print or alternate exit cannot satisfy a mere count.
    let mut pending = vec![(start, 0, BTreeSet::new())];
    let mut terminals = 0;
    while let Some((current, mut next, mut path)) = pending.pop() {
        assert!(
            path.insert(current),
            "unexpected cycle in authored Result arm"
        );
        let block = function.block(current).unwrap();
        for id in &block.instructions {
            if stages.contains(id) {
                assert!(
                    selected,
                    "opposite discriminant edge reaches selected payload stage"
                );
                assert_eq!(
                    stages.get(next),
                    Some(id),
                    "actual payload stages out of order"
                );
                next += 1;
            }
        }
        let term = &block.terminator.as_ref().unwrap().kind;
        match term {
            TerminatorKind::Branch(_) | TerminatorKind::Conditional { .. } => {
                for target in term.targets() {
                    pending.push((target, next, path.clone()));
                }
            }
            TerminatorKind::Return { .. } => {
                assert_eq!(
                    next,
                    if selected { stages.len() } else { 0 },
                    "actual normal arm cleanup"
                );
                terminals += 1;
            }
            TerminatorKind::Abort | TerminatorKind::Unreachable if !selected => {
                assert_eq!(next, 0, "selected payload stage on opposite abort edge");
                terminals += 1;
            }
            other => panic!("unexpected authored arm exit {other:?}"),
        }
    }
    assert!(terminals > 0, "actual arm reaches a terminal");
}

fn assert_tagged_guard(
    consumer: &Function,
    imported: EntityId,
    payload_row: &Instruction,
    variant: usize,
    stages: &[InstructionId],
) {
    let same = |actual, expected| from_same_producer(consumer, actual, expected);
    let Operation::SharedTaggedPayloadLoan {
        base,
        variant: actual,
    } = payload_row.operation
    else {
        panic!("actual tagged loan");
    };
    assert_eq!(actual, variant);
    let preds = incoming(consumer, payload_row.block);
    let [(guard, _)] = preds.as_slice() else {
        panic!("one actual discriminant predecessor")
    };
    let guard = consumer.block(*guard).unwrap();
    let TerminatorKind::Conditional {
        condition,
        when_true,
        when_false,
    } = &guard.terminator.as_ref().unwrap().kind
    else {
        panic!("actual positive discriminant branch")
    };
    assert_eq!(when_true.target, payload_row.block);
    assert_ne!(when_false.target, payload_row.block);
    let parameters = &consumer.block(payload_row.block).unwrap().parameters;
    let index = parameters
        .iter()
        .position(|id| *id == EntityId::Loan(base))
        .expect("actual selected payload source parameter");
    let EntityId::Loan(guard_source) = when_true.arguments[index] else {
        panic!("actual positive-edge source loan");
    };
    assert!(same(EntityId::Loan(guard_source), imported));
    let compare = result(consumer, EntityId::Value(*condition)).expect("actual tag predicate");
    assert_eq!(compare.block, guard.id);
    let Operation::Compare {
        operator: ComparisonOperator::Equal,
        left,
        right,
    } = compare.operation
    else {
        panic!("actual positive tag comparison");
    };
    let tag_pair = |tag, constant| {
        let tag = result(consumer, EntityId::Value(tag)).expect("actual guard operand");
        let constant = result(consumer, EntityId::Value(constant)).expect("actual guard operand");
        tag.block == guard.id
            && constant.block == guard.id
            && tag.operation
                == Operation::BorrowedTaggedDiscriminant {
                    source: guard_source,
                }
            && constant.operation
                == Operation::Constant(ScalarConstant::Integer(i128::try_from(variant).unwrap()))
    };
    assert!(
        tag_pair(left, right) || tag_pair(right, left),
        "actual authored Result variant polarity"
    );
    assert_eq!(
        compare.origin.span().source_id(),
        consumer.origin.span().source_id()
    );
    assert_selected_arm(consumer, when_true.target, stages, true);
    assert_selected_arm(consumer, when_false.target, stages, false);
}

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
    assert_tagged_guard(
        consumer,
        EntityId::Loan(*imported),
        payload_row,
        variant,
        &[
            payload_row.id,
            field.id,
            output.id,
            child_end.id,
            payload_end.id,
        ],
    );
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
