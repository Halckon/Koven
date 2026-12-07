//! Independently verify the finite local ownership join. Any future widening
//! must provide a new proof; no type alone marks a Pack as worker-local.
use super::*;
use crate::ssa::model::{
    Block, ClosureCaptureOperand, Edge, Instruction, LoanKind, PlaceAccess, ScalarConstant,
    SequentialContainerKind,
};

pub(super) fn is_int_list(module: &Module, ty: SsaTypeId) -> bool {
    matches!(module.type_kind(ty), Some(SsaTypeKind::SequentialContainer {
        kind: SequentialContainerKind::List, element
    }) if matches!(module.type_kind(*element), Some(SsaTypeKind::Integer { bits: 32, signed: true })))
}

pub(super) fn signature(module: &Module, f: &Function, parameters: &[EntityId]) -> bool {
    let (list_ok, carrier_ok, flag_ok) = match parameters {
        [list, incoming, flag] => (
            matches!(f.entity(*list).map(|v| v.ty), Some(EntityType::Value(ty)) if is_int_list(module, ty)),
            matches!(incoming, EntityId::Value(_)) && is_carrier(module, f, *incoming),
            matches!(f.entity(*flag).map(|v| v.ty), Some(EntityType::Loan { kind: LoanKind::Shared, target })
                if module.type_kind(target) == Some(&SsaTypeKind::Boolean)),
        ),
        _ => (false, false, false),
    };
    lang_codegen_kernel::rhs_join_gate::is_rhs_join_signature(
        parameters.len(),
        f.blocks.len(),
        list_ok,
        carrier_ok,
        flag_ok,
    )
}

fn receive(f: &Function, edge: &Edge, owner: EntityId) -> Option<EntityId> {
    let mut slots = edge
        .arguments
        .iter()
        .enumerate()
        .filter(|(_, id)| **id == owner);
    let (index, _) = slots.next()?;
    if slots.next().is_some() {
        return None;
    }
    f.block(edge.target)?.parameters.get(index).copied()
}

fn blocks_branch(block: &Block) -> Option<&Edge> {
    let term = block.terminator.as_ref()?;
    match &term.kind {
        TerminatorKind::Branch(edge) if term.abort.is_none() => Some(edge),
        _ => None,
    }
}

fn relevant<'a>(f: &'a Function, block: &Block) -> Option<Vec<&'a Instruction>> {
    let mut rows = Vec::new();
    for id in &block.instructions {
        let instruction = f.instruction(*id)?;
        if !matches!(
            instruction.operation,
            Operation::Constant(ScalarConstant::Unit)
        ) {
            rows.push(instruction);
        }
    }
    Some(rows)
}

fn formed_and_retired(
    module: &Module,
    f: &Function,
    arm: &Block,
    list: EntityId,
    cb: EntityId,
) -> Option<EntityId> {
    let rows = relevant(f, arm)?;
    if rows.len() != 3 {
        return None;
    }
    let locate = |predicate: &dyn Fn(&Operation) -> bool| {
        rows.iter()
            .copied()
            .find(|instruction| predicate(&instruction.operation))
    };
    let formation = locate(&|op| matches!(op, Operation::ClosureConstruct { .. }))?;
    let packed = locate(&|op| matches!(op, Operation::PackScopedOwningCallable { .. }))?;
    let retired = locate(&|op| matches!(op, Operation::Drop { .. }))?;
    let Operation::ClosureConstruct { ref captures, .. } = formation.operation else {
        return None;
    };
    if !matches!(captures.as_slice(), [ClosureCaptureOperand::Owned(owner)]
        if EntityId::Value(*owner) == list)
        || !matches!(retired.operation, Operation::Drop { owner } if EntityId::Value(owner) == cb)
        || !retired.results.is_empty()
    {
        return None;
    }
    let [EntityId::Value(payload)] = formation.results.as_slice() else {
        return None;
    };
    let [actual] = packed.results.as_slice() else {
        return None;
    };
    (packed.operation == (Operation::PackScopedOwningCallable { payload: *payload })
        && is_carrier(module, f, *actual))
    .then_some(*actual)
}

pub(super) fn verify(module: &Module, f: &Function) -> Option<()> {
    let entry = f.blocks.first()?;
    let [list, cb, EntityId::Loan(flag)] = entry.parameters.as_slice() else {
        return None;
    };
    let term = entry.terminator.as_ref()?;
    let TerminatorKind::Conditional {
        condition,
        when_true,
        when_false,
    } = &term.kind
    else {
        return None;
    };
    let entry_ops = relevant(f, entry)?;
    let [load] = entry_ops.as_slice() else {
        return None;
    };
    if term.abort.is_some()
        || load.operation
            != (Operation::Read {
                source: PlaceAccess::Loan(*flag),
            })
        || load.results.as_slice() != [EntityId::Value(*condition)]
    {
        return None;
    }

    let local = f.block(when_true.target)?;
    let incoming = f.block(when_false.target)?;
    let local_done = blocks_branch(local)?;
    let incoming_done = blocks_branch(incoming)?;
    if local_done.target != incoming_done.target {
        return None;
    }
    let done = f.block(local_done.target)?;
    if [entry.id, local.id, incoming.id, done.id]
        .into_iter()
        .collect::<std::collections::BTreeSet<_>>()
        .len()
        != 4
    {
        return None;
    }

    let local_list = receive(f, when_true, *list)?;
    let local_cb = receive(f, when_true, *cb)?;
    let incoming_list = receive(f, when_false, *list)?;
    let incoming_cb = receive(f, when_false, *cb)?;
    for (block, expected) in [(local, local_cb), (incoming, incoming_cb)] {
        if !is_carrier(module, f, expected)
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
    let constructed = formed_and_retired(module, f, local, local_list, local_cb)?;
    let false_ops = relevant(f, incoming)?;
    let [unchosen] = false_ops.as_slice() else {
        return None;
    };
    if !matches!(unchosen.operation, Operation::Drop { owner } if EntityId::Value(owner) == incoming_list)
        || !unchosen.results.is_empty()
    {
        return None;
    }

    let selected = receive(f, local_done, constructed)?;
    if receive(f, incoming_done, incoming_cb)? != selected
        || !is_carrier(module, f, selected)
        || done
            .parameters
            .iter()
            .copied()
            .filter(|id| is_carrier(module, f, *id))
            .count()
            != 1
    {
        return None;
    }
    let last = relevant(f, done)?;
    let [invoke, dispose] = last.as_slice() else {
        return None;
    };
    let terminator = done.terminator.as_ref()?;
    let (invoke_matches, invoke_args_empty) = match &invoke.operation {
        Operation::CallableInvoke {
            callable,
            arguments,
        } => (EntityId::Value(*callable) == selected, arguments.is_empty()),
        _ => (false, false),
    };
    let drop_matches = matches!(
        dispose.operation,
        Operation::Drop { owner } if EntityId::Value(owner) == selected
    );
    lang_codegen_kernel::rhs_join_gate::is_rhs_done_terminal_valid(
        invoke_matches,
        invoke_args_empty,
        invoke.results.is_empty(),
        drop_matches,
        dispose.results.is_empty(),
        terminator.abort.is_none(),
        matches!(&terminator.kind, TerminatorKind::Return { values } if values.is_empty()),
    )
    .then_some(())
}
