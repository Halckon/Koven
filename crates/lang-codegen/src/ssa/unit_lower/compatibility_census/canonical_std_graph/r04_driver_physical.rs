//! Same three owning constructor operands, actual owning result and local drop.
use super::r03_driver_physical::{authored, borrowed_operand};
use crate::ssa::model::{
    EntityId, EntityType, Function, FunctionId, Operation, Origin, TerminatorKind, ValueId,
};
use lang_frontend::source::{SourceMap, Span};
use std::collections::BTreeSet;

fn one_value(row: &crate::ssa::model::Instruction) -> Option<ValueId> {
    let [EntityId::Value(id)] = row.results.as_slice() else {
        return None;
    };
    Some(*id)
}
fn oracle(
    function: &Function,
    target: FunctionId,
    sources: &SourceMap,
    call: Span,
    constructors: [Span; 3],
) -> Option<()> {
    let entry = function.entry_block()?;
    let [block] = function.blocks.as_slice() else {
        return None;
    };
    if block.id != entry || !block.parameters.is_empty() {
        return None;
    }
    let rows = block
        .instructions
        .iter()
        .map(|id| function.instruction(*id))
        .collect::<Option<Vec<_>>>()?;
    let [a0, a1, b0, b1, c0, c1, invoke, retire, tail @ ..] = rows.as_slice() else {
        return None;
    };
    let mut values = Vec::new();
    let mut ty = None;
    for ((aggregate, heap), span) in [(*a0, *a1), (*b0, *b1), (*c0, *c1)]
        .into_iter()
        .zip(constructors)
    {
        if aggregate.origin != Origin::Source(span)
            || heap.origin != Origin::Source(span)
            || !matches!(&aggregate.operation,Operation::AggregateConstruct{fields,..} if fields.is_empty())
        {
            return None;
        }
        let payload = one_value(aggregate)?;
        let owner = one_value(heap)?;
        let Operation::HeapAllocate {
            owner: layout,
            payload: actual,
        } = heap.operation
        else {
            return None;
        };
        if actual != payload
            || ty.is_some_and(|ty| ty != layout)
            || function.entity(EntityId::Value(owner))?.ty != EntityType::Value(layout)
        {
            return None;
        }
        ty = Some(layout);
        values.push(owner);
    }
    if constructors
        .into_iter()
        .map(|span| (span.start(), span.end()))
        .collect::<BTreeSet<_>>()
        .len()
        != 3
        || values.iter().copied().collect::<BTreeSet<_>>().len() != 3
    {
        return None;
    }
    if invoke.origin != Origin::Source(call)
        || !matches!(&invoke.operation,Operation::DirectCall{callee,receiver:None,arguments} if *callee==target&&arguments.iter().copied().eq(values.iter().copied().map(EntityId::Value)))
    {
        return None;
    }
    let returned = one_value(invoke)?;
    if values.contains(&returned)
        || function.entity(EntityId::Value(returned))?.ty != EntityType::Value(ty?)
        || !matches!(retire.operation,Operation::Drop{owner} if owner==returned)
        || !authored(function, sources, retire, "result")
        || !retire.results.is_empty()
    {
        return None;
    }
    match tail {
        [only]
            if matches!(&only.operation,Operation::PrintLiteral{bytes} if bytes==b"kept\n")
                && authored(function, sources, only, r#"println("kept")"#) => {}
        [a, b, c, print, end, drop] => {
            let (owner, loan) = borrowed_operand(
                function,
                sources,
                &[*a, *b, *c],
                r#""kept""#,
                |op| matches!(op,Operation::StringLiteral{bytes,..} if bytes==b"kept"),
            )?;
            if !matches!(print.operation,Operation::PrintString{value} if value==loan)
                || !matches!(end.operation,Operation::BorrowEnd{loan:actual} if actual==loan)
                || !matches!(drop.operation,Operation::Drop{owner:actual} if actual==owner)
                || !authored(function, sources, print, r#"println("kept")"#)
                || !authored(function, sources, end, r#"println("kept")"#)
                || !authored(function, sources, drop, r#""kept""#)
            {
                return None;
            }
        }
        _ => return None,
    }
    matches!(&block.terminator.as_ref()?.kind,TerminatorKind::Return{values} if values.is_empty())
        .then_some(())
}
pub(super) fn assert_original(
    function: &Function,
    target: FunctionId,
    sources: &SourceMap,
    call: Span,
    constructors: [Span; 3],
) {
    oracle(function,target,sources,call,constructors).expect("three distinct exact constructors, lexical Value argument order, returned local retirement before literal output");
    let mut wrong = function.clone();
    let invoke = wrong
        .instructions
        .iter_mut()
        .find(|row| matches!(row.operation,Operation::DirectCall{callee,..}if callee==target))
        .unwrap();
    let Operation::DirectCall { arguments, .. } = &mut invoke.operation else {
        unreachable!()
    };
    arguments.swap(0, 2);
    let EntityId::Value(original) = arguments[0] else {
        unreachable!()
    };
    assert!(
        oracle(&wrong, target, sources, call, constructors).is_none(),
        "same-type constructor argument swap"
    );
    let mut wrong = function.clone();
    let drop = wrong
        .instructions
        .iter_mut()
        .find(|row| matches!(row.operation, Operation::Drop { .. }))
        .unwrap();
    drop.operation = Operation::Drop { owner: original };
    assert!(
        oracle(&wrong, target, sources, call, constructors).is_none(),
        "wrong caller retirement instead of returned owner"
    );
    let mut wrong = function.clone();
    let heap = wrong
        .instructions
        .iter_mut()
        .find(|row| matches!(row.operation, Operation::HeapAllocate { .. }))
        .unwrap();
    heap.origin = Origin::Source(constructors[1]);
    assert!(
        oracle(&wrong, target, sources, call, constructors).is_none(),
        "same-spelled wrong constructor origin"
    );
}
