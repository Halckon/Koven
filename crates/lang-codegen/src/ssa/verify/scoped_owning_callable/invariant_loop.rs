//! Recognize and check the actual finite List cursor CFG, independently of
//! source admission. Only block parameters can carry the affine owner.
use super::*;
use crate::ssa::model::{
    BinaryOperator, Block, ComparisonOperator, Edge, Instruction, LoanKind, ScalarConstant,
    SequentialContainerKind,
};

pub(super) fn list_parameter(module: &Module, f: &Function, loan: EntityId) -> bool {
    matches!(f.entity(loan).map(|data| data.ty),
        Some(EntityType::Loan { kind: LoanKind::Shared, target })
        if matches!(module.type_kind(target),
            Some(SsaTypeKind::SequentialContainer { kind: SequentialContainerKind::List, element })
            if module.type_kind(*element) == Some(&SsaTypeKind::Boolean)))
}

fn receive(f: &Function, edge: &Edge, source: EntityId) -> Option<EntityId> {
    let mut slots = edge
        .arguments
        .iter()
        .enumerate()
        .filter(|(_, entity)| **entity == source);
    let (slot, _) = slots.next()?;
    if slots.next().is_some() {
        return None;
    }
    f.block(edge.target)?.parameters.get(slot).copied()
}

fn branch(block: &Block) -> Option<&Edge> {
    let term = block.terminator.as_ref()?;
    match &term.kind {
        TerminatorKind::Branch(edge) if term.abort.is_none() => Some(edge),
        _ => None,
    }
}

fn instructions<'a>(f: &'a Function, block: &Block) -> Option<Vec<&'a Instruction>> {
    block
        .instructions
        .iter()
        .map(|id| f.instruction(*id))
        .collect()
}

fn scalar(instruction: &Instruction) -> bool {
    matches!(
        instruction.operation,
        Operation::Constant(
            ScalarConstant::Integer(_) | ScalarConstant::Boolean(_) | ScalarConstant::Unit
        )
    )
}

pub(super) fn verify(module: &Module, f: &Function, orig: EntityId) -> Option<()> {
    // Ordinary Refine folds exhaustion+return so this closed graph has exactly
    // four blocks. Reject arbitrary cycles, extra normal/abnormal exits, and
    // any unaccounted block; no source claim can bypass this check.
    if f.blocks.len() != 4 {
        return None;
    }
    let entry = f.blocks.first()?;
    let [_, outer_loan @ EntityId::Loan(_)] = entry.parameters.as_slice() else {
        return None;
    };
    let into_header = branch(entry)?;
    let header = f.block(into_header.target)?;
    let term = header.terminator.as_ref()?;
    let TerminatorKind::Conditional {
        condition,
        when_true,
        when_false,
    } = &term.kind
    else {
        return None;
    };
    if term.abort.is_some() {
        return None;
    }
    let body = f.block(when_true.target)?;
    let done = f.block(when_false.target)?;
    let back = branch(body)?;
    let ret = done.terminator.as_ref()?;
    if [entry.id, header.id, body.id, done.id]
        .into_iter()
        .collect::<std::collections::BTreeSet<_>>()
        .len()
        != 4
        || back.target != header.id
        || ret.abort.is_some()
        || !matches!(&ret.kind, TerminatorKind::Return { values } if values.is_empty())
    {
        return None;
    }

    let h_owner = receive(f, into_header, orig)?;
    let b_owner = receive(f, when_true, h_owner)?;
    let d_owner = receive(f, when_false, h_owner)?;
    if receive(f, back, b_owner)? != h_owner {
        return None;
    }
    for (block, current) in [
        (entry, orig),
        (header, h_owner),
        (body, b_owner),
        (done, d_owner),
    ] {
        if !is_carrier(module, f, current)
            || block
                .parameters
                .iter()
                .copied()
                .filter(|id| is_carrier(module, f, *id))
                .count()
                != 1
        {
            return None;
        }
    }

    let entry_ops = instructions(f, entry)?;
    let only = |predicate: &dyn Fn(&Instruction) -> bool| {
        let mut selected = entry_ops.iter().copied().filter(|i| predicate(i));
        let instruction = selected.next()?;
        selected.next().is_none().then_some(instruction)
    };
    let provider = only(&|i| {
        matches!(i.operation, Operation::SharedReborrow { source }
        if EntityId::Loan(source) == *outer_loan)
    })?;
    let [provider] = provider.results.as_slice() else {
        return None;
    };
    let length = only(
        &|i| matches!(i.operation, Operation::ContainerLength { owner } if owner == *provider),
    )?;
    let [length] = length.results.as_slice() else {
        return None;
    };
    if entry_ops.iter().any(|i| {
        !scalar(i)
            && !matches!(i.operation,
        Operation::SharedReborrow { source } if EntityId::Loan(source) == *outer_loan)
            && !matches!(i.operation, Operation::ContainerLength { owner } if owner == *provider)
    }) {
        return None;
    }

    let header_ops = instructions(f, header)?;
    let [test] = header_ops.as_slice() else {
        return None;
    };
    let Operation::Compare {
        operator: ComparisonOperator::LessThan,
        left,
        right,
    } = test.operation
    else {
        return None;
    };
    let h_cursor = EntityId::Value(left);
    let h_length = receive(f, into_header, *length)?;
    let h_provider = receive(f, into_header, *provider)?;
    if test.results.as_slice() != [EntityId::Value(*condition)]
        || EntityId::Value(right) != h_length
        || !entry_ops.iter().any(|i| matches!(i.operation, Operation::Constant(ScalarConstant::Integer(0)))
            && matches!(i.results.as_slice(), [zero] if receive(f, into_header, *zero) == Some(h_cursor)))
    { return None; }

    let b_cursor = receive(f, when_true, h_cursor)?;
    let b_length = receive(f, when_true, h_length)?;
    let b_provider = receive(f, when_true, h_provider)?;
    let body_ops = instructions(f, body)?;
    let mut projected = None;
    let mut element = None;
    let mut ended = false;
    let mut advanced = false;
    for instruction in body_ops {
        match instruction.operation {
            Operation::ContainerElementPlace { owner, index }
                if owner == b_provider
                    && EntityId::Value(index) == b_cursor
                    && projected.is_none() =>
            {
                let [place @ EntityId::Place(_)] = instruction.results.as_slice() else {
                    return None;
                };
                projected = Some(*place);
            }
            Operation::BorrowBegin {
                place,
                kind: LoanKind::Shared,
            } if projected == Some(EntityId::Place(place)) && element.is_none() => {
                let [loan @ EntityId::Loan(_)] = instruction.results.as_slice() else {
                    return None;
                };
                element = Some(*loan);
            }
            Operation::BorrowEnd { loan } if element == Some(EntityId::Loan(loan)) && !ended => {
                ended = true
            }
            Operation::Binary {
                operator: BinaryOperator::Add,
                left,
                right,
            } if EntityId::Value(left) == b_cursor && ended && !advanced => {
                let [next] = instruction.results.as_slice() else {
                    return None;
                };
                if receive(f, back, *next) != Some(h_cursor)
                        || !entry_ops.iter().any(|i| matches!(i.operation, Operation::Constant(ScalarConstant::Integer(1)))
                            && matches!(i.results.as_slice(), [one]
                                if receive(f, into_header, *one).and_then(|step| receive(f, when_true, step)) == Some(EntityId::Value(right))
                                && receive(f, back, EntityId::Value(right)) == receive(f, into_header, *one)))
                    { return None; }
                advanced = true;
            }
            _ if scalar(instruction) => {}
            _ => return None,
        }
    }
    if !advanced
        || receive(f, back, b_length) != Some(h_length)
        || receive(f, back, b_provider) != Some(h_provider)
    {
        return None;
    }

    let d_provider = receive(f, when_false, h_provider)?;
    let mut phase = 0;
    for instruction in instructions(f, done)? {
        match instruction.operation {
            Operation::BorrowEnd { loan } if EntityId::Loan(loan) == d_provider && phase == 0 => {
                phase = 1
            }
            Operation::CallableInvoke {
                callable,
                ref arguments,
            } if EntityId::Value(callable) == d_owner && arguments.is_empty() && phase == 1 => {
                phase = 2
            }
            Operation::Drop { owner } if EntityId::Value(owner) == d_owner && phase == 2 => {
                phase = 3
            }
            _ if scalar(instruction) => {}
            _ => return None,
        }
    }
    (phase == 3).then_some(())
}
