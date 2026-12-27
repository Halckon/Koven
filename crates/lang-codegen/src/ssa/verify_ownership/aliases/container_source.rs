//! Distinguish an iteration source from a separately carried container.
//! May-origin sets alone conflate successive generations of a loop-carried list.
use super::*;

/// Only invoked for a potential conflict. A different live MoveOnly owner must
/// accompany this shared loan on every incoming edge, including backedges.
pub(in crate::ssa::verify_ownership) fn independent(
    function: &Function,
    aliases: &AliasRoots,
    state: &BlockState,
    target: ValueId,
    loan: LoanId,
) -> bool {
    let access = EntityId::Loan(loan);
    let origins = &aliases.roots[&access];
    if origins.is_empty() || loan_kind(function, loan) != LoanKind::Shared {
        return false;
    }
    state.values.iter().copied().any(|source| {
        source != target
            && &aliases.roots[&EntityId::Value(source)] == origins
            && paired(function, source, access)
    })
}

fn paired(function: &Function, source: ValueId, access: EntityId) -> bool {
    let mut pending = vec![(source, access)];
    let mut seen = BTreeSet::new();
    let mut grounded = false;
    while let Some((source, access)) = pending.pop() {
        if !seen.insert((source, access)) {
            continue;
        }
        match function.entity(access).expect("verified access").definition {
            Definition::BlockParameter { block, index } => {
                let Definition::BlockParameter {
                    block: owner_block,
                    index: owner_index,
                } = function
                    .entity(EntityId::Value(source))
                    .expect("verified source")
                    .definition
                else {
                    return false;
                };
                if owner_block != block {
                    return false;
                }
                let incoming = root_exchange::incoming_edges(function, block);
                if incoming.is_empty() {
                    return false;
                }
                for edge in incoming {
                    let EntityId::Value(owner) = edge.arguments[owner_index] else {
                        return false;
                    };
                    pending.push((owner, edge.arguments[index]));
                }
            }
            Definition::InstructionResult {
                instruction,
                index: 0,
            } => {
                match function
                    .instruction(instruction)
                    .expect("verified instruction")
                    .operation
                {
                    Operation::BorrowBegin {
                        place,
                        kind: LoanKind::Shared,
                    } => pending.push((source, EntityId::Place(place))),
                    Operation::ContainerElementPlace {
                        owner: EntityId::Loan(parent),
                        ..
                    } => pending.push((source, EntityId::Loan(parent))),
                    Operation::RootPlace { owner } if owner == source => grounded = true,
                    _ => return false,
                }
            }
            _ => return false,
        }
    }
    grounded
}
