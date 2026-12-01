//! Block checks coverage, using the parent module fixtures.
use super::*;

pub(super) fn continuing_exhaustion(
    scan: &crate::ssa::model::Function,
    jump: lang_frontend::source::Span,
    (provider, element): (crate::ssa::model::LoanId, crate::ssa::model::LoanId),
    physical: impl Fn(crate::ssa::model::EntityId) -> crate::ssa::model::EntityId,
) -> crate::ssa::model::Edge {
    use crate::ssa::model::*;
    use std::collections::{BTreeMap, BTreeSet};
    let provider = physical(EntityId::Loan(provider));
    let length = scan
        .instructions
        .iter()
        .find_map(|inst| {
            let Operation::RangeLength { view } = inst.operation else {
                return None;
            };
            (physical(view) == provider).then_some(inst.results[0])
        })
        .expect("range length of the actual provider");
    let (header, cursor, exhausted) = scan
        .blocks
        .iter()
        .find_map(|block| {
            let TerminatorKind::Conditional {
                condition,
                when_false,
                ..
            } = &block.terminator.as_ref()?.kind
            else {
                return None;
            };
            block.instructions.iter().find_map(|id| {
                let inst = scan.instruction(*id)?;
                let Operation::Compare {
                    operator: ComparisonOperator::LessThan,
                    left,
                    right,
                } = inst.operation
                else {
                    return None;
                };
                (physical(EntityId::Value(right)) == length
                    && inst.results == [EntityId::Value(*condition)])
                .then_some((block.id, EntityId::Value(left), when_false.clone()))
            })
        })
        .expect("exact cursor guard of the checked child provider");
    let control = scan
        .blocks
        .iter()
        .find_map(|block| {
            let term = block.terminator.as_ref()?;
            let TerminatorKind::Conditional {
                when_true,
                when_false,
                ..
            } = &term.kind
            else {
                return None;
            };
            let span = term.origin.span();
            (block.id != header
                && span.source_id() == jump.source_id()
                && span.start() < jump.start()
                && span.end() > jump.end())
            .then_some([when_true, when_false])
        })
        .expect("real if(stop) controlling continue");
    let walk = |mut edge: Edge, expect_jump| {
        let mut seen = BTreeSet::new();
        let mut aliases = BTreeMap::new();
        let mut ended = Vec::new();
        let mut advances = Vec::new();
        let mut jumped = false;
        loop {
            let block = scan.block(edge.target).unwrap();
            assert!(seen.insert(block.id));
            let forwarded = edge
                .arguments
                .iter()
                .map(|id| aliases.get(id).copied().unwrap_or(*id))
                .collect::<Vec<_>>();
            if block.id == header {
                let slot = block
                    .parameters
                    .iter()
                    .position(|id| *id == cursor)
                    .expect("actual cursor header phi");
                let [next] = advances.as_slice() else {
                    panic!("one cursor advance");
                };
                assert_eq!(forwarded[slot], *next);
                for (&parameter, &argument) in block.parameters.iter().zip(&edge.arguments) {
                    // The cursor is a real recurrence with multiple origins,
                    // unlike the invariant provider carried by loan parameters.
                    if matches!(parameter, EntityId::Loan(_)) && physical(parameter) == provider {
                        assert_eq!(physical(argument), provider);
                    }
                }
                break;
            }
            aliases.extend(block.parameters.iter().copied().zip(forwarded));
            for inst in block
                .instructions
                .iter()
                .map(|id| scan.instruction(*id).unwrap())
            {
                match inst.operation {
                    Operation::BorrowEnd { loan } => ended.push(physical(EntityId::Loan(loan))),
                    Operation::Binary {
                        operator: BinaryOperator::Add,
                        ..
                    } => {
                        let [next] = inst.results.as_slice() else {
                            panic!("actual advance value");
                        };
                        advances.push(*next);
                    }
                    Operation::DirectCall { .. }
                    | Operation::RangeCall { .. }
                    | Operation::RangeEnd { .. }
                    | Operation::Drop { .. } => {
                        panic!(
                            "no extra dispatch, formation or backing retirement on either backedge"
                        );
                    }
                    _ => {}
                }
            }
            let term = block.terminator.as_ref().unwrap();
            let TerminatorKind::Branch(next) = &term.kind else {
                panic!("edge must re-enter original header");
            };
            if term.origin.span() == jump {
                assert!(!jumped);
                jumped = true;
            }
            edge = next.clone();
        }
        assert_eq!(jumped, expect_jump);
        assert_eq!(
            ended,
            [EntityId::Loan(element)],
            "only this iteration's actual element ends"
        );
    };
    walk(control[0].clone(), true);
    walk(control[1].clone(), false);
    let first = scan.block(exhausted.target).unwrap();
    let provider_ends = first
        .instructions
        .iter()
        .filter(|id| {
            matches!(
                scan.instruction(**id).unwrap().operation,
                Operation::BorrowEnd { loan } if physical(EntityId::Loan(loan)) == provider
            )
        })
        .count();
    assert_eq!(provider_ends, 1, "only exhaustion ends actual provider");
    exhausted
}

// Follow actual predecessor edges even before the selected break block. For
// invariant carriers, the loop recurrence contributes no new physical root;
// every genuine entry path must agree on the single originating entity.
pub(super) fn actual_block_inputs(
    caller: &crate::ssa::model::Function,
) -> std::collections::BTreeMap<crate::ssa::model::EntityId, Vec<crate::ssa::model::EntityId>> {
    use crate::ssa::model::*;
    let mut inputs = std::collections::BTreeMap::<EntityId, Vec<EntityId>>::new();
    for predecessor in &caller.blocks {
        let term = &predecessor.terminator.as_ref().unwrap().kind;
        let edges: &[&Edge] = match term {
            TerminatorKind::Branch(edge) => &[edge],
            TerminatorKind::Conditional {
                when_true,
                when_false,
                ..
            } => &[when_true, when_false],
            TerminatorKind::Return { .. } => &[],
            other => panic!("unexpected fixture CFG predecessor: {other:?}"),
        };
        for edge in edges {
            let destination = caller.block(edge.target).unwrap();
            assert_eq!(destination.parameters.len(), edge.arguments.len());
            for (&parameter, &argument) in destination.parameters.iter().zip(&edge.arguments) {
                inputs.entry(parameter).or_default().push(argument);
            }
        }
    }
    inputs
}

pub(super) fn original_transport(
    entity: crate::ssa::model::EntityId,
    inputs: &std::collections::BTreeMap<
        crate::ssa::model::EntityId,
        Vec<crate::ssa::model::EntityId>,
    >,
) -> crate::ssa::model::EntityId {
    let mut pending = vec![entity];
    let mut seen = std::collections::BTreeSet::new();
    let mut originals = std::collections::BTreeSet::new();
    while let Some(id) = pending.pop() {
        if seen.insert(id) {
            if let Some(incoming) = inputs.get(&id) {
                pending.extend(incoming.iter().copied());
            } else {
                originals.insert(id);
            }
        }
    }
    assert_eq!(
        originals.len(),
        1,
        "physical {entity:?} must have exactly one origin: {originals:?}; real aliases {seen:?}"
    );
    originals.into_iter().next().unwrap()
}
