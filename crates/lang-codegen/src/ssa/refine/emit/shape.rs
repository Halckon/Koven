//! Block shape and liveness for SSA parameter transport.
use super::*;

pub(super) struct Shape {
    pub(super) reachable: Vec<BlockRef>,
    pub(super) live_in: BTreeMap<BlockRef, BTreeSet<Slot>>,
}

/// Upward-exposed uses and definitions of one block.
fn uses_and_defs(body: &RefinedBody, block: BlockRef) -> (BTreeSet<Slot>, BTreeSet<Slot>) {
    let data = &body.blocks[block.0];
    let mut defs: BTreeSet<Slot> = data.view.into_iter().collect();
    let mut uses: BTreeSet<Slot> = data
        .pinned
        .iter()
        .copied()
        .filter(|slot| !defs.contains(slot))
        .collect();
    for statement in &data.statements {
        for operand in statement.op.operands() {
            if !defs.contains(&operand) {
                uses.insert(operand);
            }
        }
        defs.extend(statement.results.iter().copied());
    }
    if let Some((terminator, _)) = &data.terminator {
        for operand in terminator.operands() {
            if !defs.contains(&operand) {
                uses.insert(operand);
            }
        }
    }
    (uses, defs)
}

fn abort_blocks(body: &RefinedBody, reachable: &[BlockRef]) -> BTreeSet<BlockRef> {
    let mut aborts: BTreeSet<BlockRef> = reachable
        .iter()
        .copied()
        .filter(|block| {
            let term = &body.blocks[block.0].terminator;
            matches!(term, Some((RTerm::Abort(_) | RTerm::Unreachable, _)))
        })
        .collect();
    while reachable.iter().rev().any(|&block| {
        !aborts.contains(&block)
            && body.blocks[block.0]
                .terminator
                .as_ref()
                .is_some_and(|(term, _)| {
                    let succs = term.successors();
                    !succs.is_empty() && succs.iter().all(|succ| aborts.contains(succ))
                })
            && aborts.insert(block)
    }) {}
    aborts
}

/// Abort blocks reached from a two-way branch, mapped to the branch block and the branch's other target.
fn abort_siblings(
    body: &RefinedBody,
    reachable: &[BlockRef],
    aborts: &BTreeSet<BlockRef>,
) -> BTreeMap<BlockRef, (BlockRef, BlockRef)> {
    let mut siblings = BTreeMap::new();
    for block in reachable {
        let Some((terminator, _)) = &body.blocks[block.0].terminator else {
            continue;
        };
        if let [first, second] = terminator.successors()[..] {
            for (abort, other) in [(first, second), (second, first)] {
                if aborts.contains(&abort) {
                    siblings.insert(abort, (*block, other));
                }
            }
        }
    }
    siblings
}

/// Successor of a checked-arithmetic branch mapped to its sibling abort block.
fn checked_arithmetic_siblings(
    body: &RefinedBody,
    reachable: &[BlockRef],
) -> BTreeMap<BlockRef, BlockRef> {
    let mut map = BTreeMap::new();
    for block in reachable {
        let Some((terminator, _)) = &body.blocks[block.0].terminator else {
            continue;
        };
        if let [first, second] = terminator.successors()[..] {
            for (abort, sibling) in [(first, second), (second, first)] {
                if matches!(
                    body.blocks[abort.0].terminator,
                    Some((RTerm::Abort(RAbort::CheckedArithmetic { .. }), _))
                ) {
                    map.insert(sibling, abort);
                }
            }
        }
    }
    map
}

fn excluded_abort_slots(body: &RefinedBody, pred: BlockRef, abort: BlockRef) -> BTreeSet<Slot> {
    let mut excluded = BTreeSet::new();
    if let Some((RTerm::Abort(RAbort::CheckedConversion { .. }), _)) =
        &body.blocks[abort.0].terminator
        && let Some(stmt) = body.blocks[pred.0].statements.last()
        && matches!(stmt.op, ROp::CheckedIntegerConvert { .. })
        && let Some(first) = stmt.results.first()
    {
        excluded.insert(*first);
    }
    excluded
}

pub(super) fn shape(body: &RefinedBody, span: Span) -> Result<Shape, LoweringError> {
    let reachable = reachable(body, span)?;
    let local: BTreeMap<_, _> = reachable
        .iter()
        .map(|block| (*block, uses_and_defs(body, *block)))
        .collect();
    let aborts = abort_blocks(body, &reachable);
    let siblings = abort_siblings(body, &reachable, &aborts);
    let checked_siblings = checked_arithmetic_siblings(body, &reachable);
    let mut abort_preds: BTreeMap<BlockRef, Vec<(BlockRef, BTreeSet<Slot>)>> = BTreeMap::new();
    for &pred in &aborts {
        let retired: BTreeSet<Slot> = body.blocks[pred.0]
            .statements
            .iter()
            .flat_map(|s| s.op.retired_slots(&body.slots))
            .collect();
        if let Some((term, _)) = &body.blocks[pred.0].terminator {
            for succ in term.successors() {
                if aborts.contains(&succ) {
                    abort_preds
                        .entry(succ)
                        .or_default()
                        .push((pred, retired.clone()));
                }
            }
        }
    }
    let mut live_in: BTreeMap<BlockRef, BTreeSet<Slot>> = BTreeMap::new();
    loop {
        let mut changed = false;
        for block in reachable.iter().rev() {
            let (uses, defs) = &local[block];
            let mut live = uses.clone();
            if let Some(sibling) = body.blocks[block.0].carry_sibling {
                // The shared view is defined by the non-null edge, not carried from
                // its sibling. Ordinary If and receipt branches remain unchanged.
                live.extend(live_in.get(&sibling).into_iter().flatten().copied());
            }
            if let Some((pred, sibling)) = siblings.get(block) {
                let excluded = excluded_abort_slots(body, *pred, *block);
                for slot in live_in.get(sibling).into_iter().flatten() {
                    if !excluded.contains(slot) {
                        live.insert(*slot);
                    }
                }
            }
            if let Some(preds) = abort_preds.get(block) {
                // Extra abort transport is only valid for slots still present on
                // every incoming path. A value local to an inner branch cannot
                // be required from an unrelated arm at their eventual join.
                let mut common: Option<BTreeSet<Slot>> = None;
                for (pred, retired) in preds {
                    let excluded = excluded_abort_slots(body, *pred, *block);
                    let available = live_in
                        .get(pred)
                        .into_iter()
                        .flatten()
                        .chain(local[pred].1.iter().filter(|slot| {
                            matches!(
                                body.slots[slot.0],
                                crate::ssa::model::EntityType::Loan { .. }
                            )
                        }))
                        .filter(|slot| {
                            !retired.contains(slot)
                                && !excluded.contains(slot)
                                && !matches!(
                                    body.slots[slot.0],
                                    crate::ssa::model::EntityType::Place(_)
                                )
                        })
                        .copied();
                    if preds.len() == 1 {
                        live.extend(available);
                    } else if let Some(common) = &mut common {
                        let available: BTreeSet<_> = available.collect();
                        common.retain(|slot| available.contains(slot));
                    } else {
                        common = Some(available.collect());
                    }
                }
                live.extend(common.into_iter().flatten());
            }
            if let Some(abort) = checked_siblings.get(block) {
                for slot in live_in.get(abort).into_iter().flatten() {
                    live.insert(*slot);
                }
            }
            let (terminator, _) = body.blocks[block.0].terminator.as_ref().expect("reachable");
            for successor in terminator.successors() {
                for slot in live_in.get(&successor).into_iter().flatten() {
                    if !defs.contains(slot) {
                        live.insert(*slot);
                    }
                }
            }
            if live_in.get(block) != Some(&live) {
                live_in.insert(*block, live);
                changed = true;
            }
        }
        if !changed {
            break;
        }
    }
    let parameters: BTreeSet<_> = body.parameters.iter().copied().collect();
    if !live_in[&BlockRef(0)].is_subset(&parameters) {
        // A slot is read on some path before any definition reaches it.
        return Err(error(LoweringErrorKind::InvalidModel, span));
    }
    Ok(Shape { reachable, live_in })
}
