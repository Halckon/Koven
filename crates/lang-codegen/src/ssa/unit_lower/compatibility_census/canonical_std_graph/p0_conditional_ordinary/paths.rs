//! Physical ordinary CFG checks on the already-verified selected actors.
use super::*;
use crate::ssa::model::{
    BlockId, Definition, Edge as SsaEdge, EntityType, InstructionId, LoanKind, PlaceAccess,
    ScalarConstant, SsaTypeId, SsaTypeKind, TerminatorKind, ValueId,
};
use std::collections::{BTreeMap, BTreeSet};

fn instruction<'a>(
    f: &'a Function,
    test: impl Fn(&Instruction) -> bool,
    label: &str,
) -> &'a Instruction {
    one(f.instructions.iter().filter(|row| test(row)), label)
}
fn value(row: &Instruction) -> ValueId {
    let [EntityId::Value(value)] = row.results.as_slice() else {
        panic!("one actual value: {row:?}")
    };
    *value
}
fn producer_opt(f: &Function, id: EntityId) -> Option<&Instruction> {
    let Definition::InstructionResult { instruction, index } = f.entity(id)?.definition else {
        return None;
    };
    let row = f.instruction(instruction)?;
    (row.results.get(index) == Some(&id)).then_some(row)
}
fn producer(f: &Function, id: EntityId) -> &Instruction {
    producer_opt(f, id).unwrap_or_else(|| panic!("actual instruction producer: {id:?}"))
}
fn edge_list(term: &TerminatorKind) -> Vec<&SsaEdge> {
    match term {
        TerminatorKind::Branch(edge) => vec![edge],
        TerminatorKind::Conditional {
            when_true,
            when_false,
            ..
        } => vec![when_true, when_false],
        TerminatorKind::NullableBranch {
            when_null,
            when_non_null,
            ..
        }
        | TerminatorKind::NullableLoanBranch {
            when_null,
            when_non_null,
            ..
        } => vec![when_null, when_non_null],
        _ => vec![],
    }
}
fn reaches(
    f: &Function,
    start: BlockId,
    target: BlockId,
    round: BlockId,
    blocked: Option<BlockId>,
) -> bool {
    let mut pending = vec![start];
    let mut seen = BTreeSet::new();
    while let Some(id) = pending.pop() {
        if Some(id) == blocked {
            continue;
        }
        if id == target {
            return true;
        }
        if (id == round && id != start) || !seen.insert(id) {
            continue;
        }
        pending.extend(
            edge_list(&f.block(id).unwrap().terminator.as_ref().unwrap().kind)
                .into_iter()
                .map(|e| e.target),
        );
    }
    false
}
fn precedes(f: &Function, a: &Instruction, b: &Instruction, round: BlockId) -> bool {
    if a.block == b.block {
        let roster = &f.block(a.block).unwrap().instructions;
        return roster.iter().position(|id| *id == a.id).unwrap()
            < roster.iter().position(|id| *id == b.id).unwrap();
    }
    reaches(f, a.block, b.block, round, None)
}
// Follow actual block arguments and explicitly allowed extraction operations.
// Every incoming must derive from one of these exact anchors, never a sibling.
fn anchored(f: &Function, current: ValueId, seeds: &[ValueId], extract: bool) -> bool {
    fn walk(
        f: &Function,
        id: ValueId,
        seeds: &[ValueId],
        extract: bool,
        visiting: &mut BTreeSet<ValueId>,
    ) -> bool {
        if seeds.contains(&id) {
            return true;
        }
        if !visiting.insert(id) {
            return false;
        }
        let entity = f.entity(EntityId::Value(id)).unwrap();
        let result = match entity.definition {
            Definition::BlockParameter { block, index } => {
                let incoming = f
                    .blocks
                    .iter()
                    .flat_map(|b| edge_list(&b.terminator.as_ref().unwrap().kind))
                    .filter(|e| e.target == block)
                    .collect::<Vec<_>>();
                !incoming.is_empty()&&incoming.iter().all(|e|matches!(e.arguments.get(index),Some(EntityId::Value(parent)) if walk(f,*parent,seeds,extract,visiting)))
            }
            Definition::InstructionResult { instruction, .. } if extract => {
                match f.instruction(instruction).unwrap().operation {
                    Operation::AggregateProject { aggregate, .. }
                    | Operation::AggregateExplode { aggregate } => {
                        walk(f, aggregate, seeds, extract, visiting)
                    }
                    _ => false,
                }
            }
            _ => false,
        };
        visiting.remove(&id);
        result
    }
    walk(f, current, seeds, extract, &mut BTreeSet::new())
}
fn nullable_matches(m: &Module, nullable: SsaTypeId, inner: SsaTypeId) -> bool {
    matches!(m.type_kind(nullable),Some(SsaTypeKind::NullableHandle{inner:actual}|SsaTypeKind::InlineNullable{inner:actual,..}) if *actual==inner)
}
#[derive(Clone, Copy, PartialEq, Eq)]
enum Proof {
    Owner,
    Null,
    Held,
}
fn transfer(f: &Function, edge: &SsaEdge, proofs: &mut BTreeMap<ValueId, Proof>) {
    let dst = f.block(edge.target).unwrap();
    assert_eq!(edge.arguments.len(), dst.parameters.len());
    let old = proofs.clone();
    for (a, p) in edge.arguments.iter().zip(&dst.parameters) {
        if let EntityId::Value(p) = *p {
            proofs.remove(&p);
            if let EntityId::Value(a) = *a {
                if let Some(state) = old.get(&a) {
                    proofs.insert(p, *state);
                }
            }
        }
    }
}
#[derive(Debug)]
struct Arm {
    drop: Option<InstructionId>,
    child: usize,
    held: usize,
    null: usize,
}
#[allow(
    clippy::too_many_arguments,
    reason = "exact branch anchors from the frozen P004 source"
)]
fn lexical_arm(
    m: &Module,
    f: &Function,
    edge: &SsaEdge,
    owner: ValueId,
    owner_ty: SsaTypeId,
    root: Span,
    child: Span,
    taken: bool,
    conditional: bool,
) -> Arm {
    let mut proofs = BTreeMap::from([(owner, Proof::Owner)]);
    transfer(f, edge, &mut proofs);
    let mut block = edge.target;
    let mut seen = BTreeSet::new();
    let mut result = Arm {
        drop: None,
        child: 0,
        held: 0,
        null: 0,
    };
    loop {
        assert!(seen.insert(block), "finite original terminal branch");
        let b = f.block(block).unwrap();
        for id in &b.instructions {
            let row = f.instruction(*id).unwrap();
            match row.operation {
                Operation::Drop { owner } => match proofs.remove(&owner) {
                    Some(Proof::Owner) => {
                        assert!(taken && result.child == 0);
                        assert_eq!(row.origin, Origin::Source(child));
                        result.child += 1;
                    }
                    Some(Proof::Null | Proof::Held) => {
                        assert!(conditional && result.drop.replace(row.id).is_none());
                        assert_eq!(row.origin, Origin::Source(root));
                    }
                    _ => panic!("foreign or duplicate owner drop: {row:?}"),
                },
                Operation::NullableWrap { nullable, owner } => {
                    assert!(
                        conditional
                            && !taken
                            && result.held == 0
                            && nullable_matches(m, nullable, owner_ty)
                    );
                    assert!(proofs.remove(&owner) == Some(Proof::Owner));
                    proofs.insert(value(row), Proof::Held);
                    result.held += 1;
                }
                Operation::NullableNull { nullable } => {
                    assert!(
                        conditional
                            && taken
                            && result.child == 1
                            && result.null == 0
                            && nullable_matches(m, nullable, owner_ty)
                    );
                    proofs.insert(value(row), Proof::Null);
                    result.null += 1;
                }
                _ => panic!("unexpected physical terminal arm operation {row:?}"),
            }
        }
        match &b.terminator.as_ref().unwrap().kind {
            TerminatorKind::Branch(next) => {
                transfer(f, next, &mut proofs);
                block = next.target;
            }
            TerminatorKind::Return { values } => {
                assert!(values.is_empty());
                return result;
            }
            other => panic!("unexpected terminal branch {other:?}"),
        }
    }
}
#[allow(
    clippy::too_many_arguments,
    reason = "exact named source anchors for the frozen lexical path"
)]
pub(super) fn lexical(
    m: &Module,
    f: &Function,
    formation: Span,
    root: Span,
    child: Span,
    condition: Span,
    deinit: Span,
    dynamic: bool,
    conditional: bool,
) {
    let allocation = instruction(
        f,
        |row| {
            row.origin == Origin::Source(formation)
                && matches!(row.operation, Operation::HeapAllocate { .. })
        },
        "one actual Item formation",
    );
    let Operation::HeapAllocate {
        owner: owner_ty,
        payload,
    } = allocation.operation
    else {
        unreachable!()
    };
    let construction = producer(f, EntityId::Value(payload));
    assert_eq!(construction.origin, Origin::Source(formation));
    assert!(
        matches!(&construction.operation,Operation::AggregateConstruct{fields,..} if fields.is_empty())
    );
    let owner = value(allocation);
    let deinit_id = m.deinit(owner_ty).expect("actual registered Item deinit");
    let destructor = m.function(deinit_id).unwrap();
    assert_eq!(destructor.origin, Origin::Source(deinit));
    assert!(
        matches!(destructor.receiver(),Some(EntityType::Loan{kind:LoanKind::Shared,target}) if target==owner_ty)
    );
    let entry = f.block(f.entry_block().unwrap()).unwrap();
    let conditions = f
        .blocks
        .iter()
        .filter_map(|b| match &b.terminator.as_ref().unwrap().kind {
            TerminatorKind::Conditional {
                condition,
                when_true,
                when_false,
            } => Some((b, *condition, when_true, when_false)),
            _ => None,
        })
        .collect::<Vec<_>>();
    if conditions.is_empty() {
        assert!(
            !dynamic && !conditional,
            "only the authored literal true control may eliminate branching"
        );
        let drop = instruction(
            f,
            |row| matches!(row.operation, Operation::Drop { .. }),
            "one actual child retirement",
        );
        assert_eq!(drop.origin, Origin::Source(child));
        let Operation::Drop { owner: dropped } = drop.operation else {
            unreachable!()
        };
        assert!(anchored(f, dropped, &[owner], false));
        assert!(precedes(f, allocation, drop, entry.id));
        return;
    }
    let [(branch, test, yes, no)] = conditions.as_slice() else {
        panic!("one original lexical conditional")
    };
    let read = producer(f, EntityId::Value(*test));
    assert_eq!(read.origin, Origin::Source(condition));
    assert!(precedes(f, allocation, read, entry.id));
    assert_eq!(read.block, branch.id);
    if dynamic {
        let [EntityId::Loan(loan)] = entry.parameters.as_slice() else {
            panic!("sole incoming Shared Boolean")
        };
        assert!(
            matches!(f.entity(EntityId::Loan(*loan)).unwrap().ty,EntityType::Loan{kind:LoanKind::Shared,target} if m.type_kind(target)==Some(&SsaTypeKind::Boolean))
        );
        assert_eq!(
            read.operation,
            Operation::Read {
                source: PlaceAccess::Loan(*loan)
            }
        );
    } else {
        assert!(entry.parameters.is_empty());
        assert_eq!(
            read.operation,
            Operation::Constant(ScalarConstant::Boolean(true))
        );
    }
    let yes = lexical_arm(m, f, yes, owner, owner_ty, root, child, true, conditional);
    assert_eq!(yes.child, 1);
    if conditional {
        let no = lexical_arm(m, f, no, owner, owner_ty, root, child, false, true);
        assert_eq!(
            (yes.null, yes.held, no.child, no.null, no.held),
            (1, 0, 0, 0, 1)
        );
        assert!(yes.drop.is_some());
        assert_eq!(
            yes.drop, no.drop,
            "same merged conditional destructor, null on moved path and held on retain path"
        );
    } else {
        assert!(!dynamic && yes.drop.is_none() && yes.null == 0 && yes.held == 0);
    }
}

mod poll_paths;
pub(super) use poll_paths::{PollSpans, poll};
