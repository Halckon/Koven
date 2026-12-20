//! Straight-line CFG folding with receipt relocation.
use super::*;

use crate::ssa::debug_locals::DebugLocalUpdate;

pub(super) fn record_slot_def(
    slot_defs: &mut BTreeMap<Slot, Vec<DebugLocalUpdate>>,
    slot: Slot,
    update: DebugLocalUpdate,
) {
    let list = slot_defs.entry(slot).or_default();
    if list.last().is_some_and(|prev| {
        prev.entity == update.entity
            && prev.block == update.block
            && prev.after_instruction == update.after_instruction
    }) {
        return;
    }
    list.push(update);
}

pub(super) fn new_emitter<'f>(function: &'f mut Function) -> Emitter<'f> {
    Emitter {
        function,
        current: BTreeMap::new(),
        defined: BTreeMap::new(),
        slot_defs: BTreeMap::new(),
        scoped_snapshots: Default::default(),
    }
}

pub(super) fn enter_block(
    emitter: &mut Emitter<'_>,
    body: &RefinedBody,
    block: BlockRef,
    target: BlockId,
    slots: &[Slot],
    entities: &[EntityId],
    span: Span,
) {
    emitter.current = slots
        .iter()
        .copied()
        .zip(entities.iter().copied())
        .collect();
    emitter
        .defined
        .extend(emitter.current.iter().map(|(k, v)| (*k, *v)));
    let origin = Origin::Source(body.blocks[block.0].origin.unwrap_or(span));
    for (&slot, &entity) in slots.iter().zip(entities.iter()) {
        record_slot_def(
            &mut emitter.slot_defs,
            slot,
            DebugLocalUpdate {
                entity,
                block: Some(target),
                after_instruction: None,
                origin: origin.clone(),
            },
        );
    }
}

pub(super) fn emit_debug_locals(
    body: &RefinedBody,
    defined: &BTreeMap<Slot, EntityId>,
    slot_defs: &BTreeMap<Slot, Vec<DebugLocalUpdate>>,
    function: &mut Function,
) {
    for (name, slot, arg_index, span) in &body.debug_locals {
        if let Some(updates) = slot_defs.get(slot)
            && let Some(first) = updates.first()
        {
            function.add_debug_local_with_updates(
                name.clone(),
                first.entity,
                updates.clone(),
                *arg_index,
                Origin::Source(*span),
            );
        } else if let Some(&entity) = defined.get(slot) {
            function.add_debug_local(name.clone(), entity, *arg_index, Origin::Source(*span));
        }
    }
}

pub(super) fn reachable(body: &RefinedBody, span: Span) -> Result<Vec<BlockRef>, LoweringError> {
    let mut seen = BTreeSet::new();
    let mut stack = vec![BlockRef(0)];
    while let Some(block) = stack.pop() {
        if !seen.insert(block) {
            continue;
        }
        let (terminator, _) = body.blocks[block.0]
            .terminator
            .as_ref()
            .ok_or_else(|| error(LoweringErrorKind::InvalidModel, span))?;
        stack.extend(terminator.successors().into_iter().rev());
    }
    Ok(seen.into_iter().collect())
}

/// Folds a block into its `Goto` predecessor when that predecessor is its only one, so
/// no SSA block merely forwards its parameters.
pub(super) fn merge_straight_lines(
    body: &RefinedBody,
    span: Span,
) -> Result<RefinedBody, LoweringError> {
    let mut body = body.clone();
    loop {
        let reachable = reachable(&body, span)?;
        let mut predecessors: BTreeMap<BlockRef, usize> = BTreeMap::new();
        for block in &reachable {
            let (terminator, _) = body.blocks[block.0].terminator.as_ref().expect("reachable");
            for successor in terminator.successors() {
                *predecessors.entry(successor).or_default() += 1;
            }
        }
        let candidate = reachable.iter().find_map(|block| {
            match body.blocks[block.0].terminator.as_ref().expect("reachable") {
                (RTerm::Goto(successor), _)
                    if successor != block
                        && successor.0 != 0
                        && predecessors.get(successor) == Some(&1)
                        && body.blocks[successor.0].view.is_none()
                        && !body.blocks[successor.0].preserve_header =>
                {
                    Some((*block, *successor))
                }
                _ => None,
            }
        });
        let Some((block, successor)) = candidate else {
            return Ok(body);
        };
        let prefix_len = body.blocks[block.0].statements.len();
        body.child_cycle_plans
            .fold(block, successor, prefix_len, span)?;
        body.nested_body_plans
            .fold(block, successor, prefix_len, span)?;
        body.nested_resume_plans
            .fold(block, successor, prefix_len, span)?;
        body.nested_exit_plans
            .fold(block, successor, prefix_len, span)?;
        body.owner_bridge_plans
            .fold(block, successor, prefix_len, span)?;
        let folded = std::mem::take(&mut body.blocks[successor.0]);
        let target = &mut body.blocks[block.0];
        if target.origin.is_none() {
            target.origin = folded.origin;
        }
        for slot in folded.pinned {
            if !target.pinned.contains(&slot) {
                target.pinned.push(slot);
            }
        }
        target.statements.extend(folded.statements);
        target.terminator = folded.terminator;
        body.branch_plans.fold(block, successor, span)?;
        body.nested_plans.fold(block, successor, span)?;
        body.bounded_plans.fold(block, successor, span)?;
        body.single_plans.fold(block, successor, span)?;
        body.multi_plans.fold(block, successor, span)?;
        body.loop_plans.fold(block, successor, span)?;
        body.fresh_loop_plans.fold(block, successor, span)?;
        body.arm_loop_plans.fold(block, successor, prefix_len);
    }
}
