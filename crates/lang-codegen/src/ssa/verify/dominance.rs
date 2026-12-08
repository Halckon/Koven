//! Definition-before-use and deterministic CFG dominance verification.

use super::{
    BlockId, Definition, EntityId, Function, Origin, VerifyError, VerifyErrorKind, VerifyLocation,
};
use std::collections::BTreeSet;

pub(in crate::ssa) fn verify_dominance(function: &Function, errors: &mut Vec<VerifyError>) {
    super::tagged_take::verify_tagged_takes(function, errors);
    let dominators = compute_dominators(function);
    let instruction_positions = instruction_positions(function);
    let borrowed_tags = function
        .instructions
        .iter()
        .any(|instruction| {
            matches!(
                instruction.operation,
                crate::ssa::model::Operation::SharedTaggedPayloadLoan { .. }
            )
        })
        .then(|| super::borrowed_tag::Proofs::new(function));
    for block in &function.blocks {
        for (position, instruction_id) in block.instructions.iter().enumerate() {
            let instruction = function
                .instruction(*instruction_id)
                .expect("structure phase proved instruction existence");
            if let crate::ssa::model::Operation::SharedTaggedPayloadLoan { base, variant } =
                instruction.operation
                && !borrowed_tags
                    .as_ref()
                    .is_some_and(|proofs| proofs.proves(function, block.id, base, variant))
            {
                errors.push(VerifyError {
                    kind: VerifyErrorKind::OperationContract {
                        reason: "shared tagged payload requires the exact true discriminant edge",
                    },
                    location: VerifyLocation::Instruction(instruction.id),
                    origin: Some(instruction.origin.clone()),
                });
            }
            for entity in instruction.operation.entities() {
                verify_entity_dominates(
                    function,
                    entity,
                    block.id,
                    Some(position),
                    &dominators,
                    &instruction_positions,
                    VerifyLocation::Instruction(instruction.id),
                    &instruction.origin,
                    errors,
                );
            }
        }
        let terminator = block
            .terminator
            .as_ref()
            .expect("structure phase proved terminator existence");
        for entity in terminator.kind.entities() {
            verify_entity_dominates(
                function,
                entity,
                block.id,
                None,
                &dominators,
                &instruction_positions,
                VerifyLocation::Terminator(block.id),
                &terminator.origin,
                errors,
            );
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn verify_entity_dominates(
    function: &Function,
    entity: EntityId,
    use_block: BlockId,
    use_position: Option<usize>,
    dominators: &[BTreeSet<usize>],
    instruction_positions: &[usize],
    location: VerifyLocation,
    origin: &Origin,
    errors: &mut Vec<VerifyError>,
) {
    let definition = function
        .entity(entity)
        .expect("structure phase proved entity existence")
        .definition;
    let (definition_block, definition_position) = match definition {
        Definition::BlockParameter { block, .. } => (block, None),
        Definition::InstructionResult { instruction, .. } => {
            let block = function
                .instruction(instruction)
                .expect("structure phase proved definition existence")
                .block;
            (block, Some(instruction_positions[instruction.index()]))
        }
    };
    let same_block = definition_block == use_block;
    let def_dominates_use =
        !same_block && dominators[use_block.index()].contains(&definition_block.index());
    match lang_codegen_kernel::dominance_order_gate::check_entity_dominance(
        same_block,
        definition_position,
        use_position,
        def_dominates_use,
    ) {
        lang_codegen_kernel::dominance_order_gate::DominanceVerdict::Valid => {}
        lang_codegen_kernel::dominance_order_gate::DominanceVerdict::UseBeforeDefinition => {
            errors.push(VerifyError {
                kind: VerifyErrorKind::UseBeforeDefinition { entity },
                location,
                origin: Some(origin.clone()),
            });
        }
        lang_codegen_kernel::dominance_order_gate::DominanceVerdict::NonDominatingUse => {
            errors.push(VerifyError {
                kind: VerifyErrorKind::NonDominatingUse { entity },
                location,
                origin: Some(origin.clone()),
            });
        }
    }
}

fn instruction_positions(function: &Function) -> Vec<usize> {
    let mut positions = vec![0; function.instructions.len()];
    for block in &function.blocks {
        for (position, instruction) in block.instructions.iter().enumerate() {
            positions[instruction.index()] = position;
        }
    }
    positions
}

pub(in crate::ssa) fn compute_dominators(function: &Function) -> Vec<BTreeSet<usize>> {
    let block_count = function.blocks.len();
    let mut predecessors = vec![Vec::new(); block_count];
    for block in &function.blocks {
        let terminator = block
            .terminator
            .as_ref()
            .expect("structure phase proved terminator existence");
        for target in terminator.kind.targets() {
            predecessors[target.index()].push(block.id.index());
        }
    }
    for predecessor_list in &mut predecessors {
        predecessor_list.sort_unstable();
        predecessor_list.dedup();
    }

    let (reachable, reverse_postorder) = reachable_reverse_postorder(function);
    let all_reachable = reachable
        .iter()
        .enumerate()
        .filter_map(|(index, reachable)| reachable.then_some(index))
        .collect::<BTreeSet<_>>();
    let mut dominators = (0..block_count)
        .map(|index| {
            if index == 0 || !reachable[index] {
                BTreeSet::from([index])
            } else {
                all_reachable.clone()
            }
        })
        .collect::<Vec<_>>();

    loop {
        let mut changed = false;
        // In this order forward predecessors have already transferred their
        // sets in the same pass. Backedges still converge to the same fixpoint.
        for &block in reverse_postorder.iter().skip(1) {
            let mut incoming = predecessors[block]
                .iter()
                .filter(|predecessor| reachable[**predecessor]);
            let mut next = incoming
                .next()
                .map(|predecessor| dominators[*predecessor].clone())
                .unwrap_or_default();
            for predecessor in incoming {
                next = next
                    .intersection(&dominators[*predecessor])
                    .copied()
                    .collect();
            }
            next.insert(block);
            if next != dominators[block] {
                dominators[block] = next;
                changed = true;
            }
        }
        if !changed {
            break;
        }
    }
    dominators
}

enum Visit {
    Enter(usize),
    Exit(usize),
}

fn reachable_reverse_postorder(function: &Function) -> (Vec<bool>, Vec<usize>) {
    let mut reachable = vec![false; function.blocks.len()];
    let mut postorder = Vec::new();
    let mut pending = vec![Visit::Enter(0)];
    while let Some(visit) = pending.pop() {
        let block_index = match visit {
            Visit::Enter(index) => index,
            Visit::Exit(index) => {
                postorder.push(index);
                continue;
            }
        };
        if reachable[block_index] {
            continue;
        }
        reachable[block_index] = true;
        pending.push(Visit::Exit(block_index));
        let block = &function.blocks[block_index];
        let terminator = block
            .terminator
            .as_ref()
            .expect("structure phase proved terminator existence");
        let mut targets = terminator.kind.targets();
        targets.sort_by_key(|target| target.index());
        for target in targets.into_iter().rev() {
            pending.push(Visit::Enter(target.index()));
        }
    }
    postorder.reverse();
    (reachable, postorder)
}
