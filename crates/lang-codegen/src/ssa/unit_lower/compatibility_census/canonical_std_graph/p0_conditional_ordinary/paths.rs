//! Physical ordinary CFG checks on the already-verified selected actors.
use super::*;
use crate::ssa::model::{
    BlockId, ComparisonOperator, Definition, Edge as SsaEdge, EntityType, FunctionId,
    InstructionId, LoanId, LoanKind, PlaceAccess, ScalarConstant, SsaTypeId, SsaTypeKind,
    TerminatorKind, ValueId,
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

pub(super) struct PollSpans {
    pub accept: Span,
    pub accept_target: Span,
    pub append: Span,
    pub success: Span,
    pub error: Span,
    pub timeout: Span,
    pub abort: Span,
    pub abort_target: Span,
    pub or_left: Span,
    pub root: Span,
}
fn loan_source(f: &Function, loan: LoanId) -> (ValueId, Option<usize>, Vec<LoanId>) {
    let mut chain = vec![loan];
    let mut current = loan;
    loop {
        let row = producer(f, EntityId::Loan(current));
        match row.operation {
            Operation::SharedReborrow { source }
            | Operation::SharedFieldLoan { base: source, .. }
            | Operation::SharedHeapFieldLoan { base: source, .. }
            | Operation::SharedTaggedPayloadLoan { base: source, .. } => {
                assert!(!chain.contains(&source));
                chain.push(source);
                current = source;
            }
            Operation::BorrowBegin {
                place,
                kind: LoanKind::Shared,
            } => {
                let mut place = place;
                loop {
                    let op = &producer(f, EntityId::Place(place)).operation;
                    match *op {
                        Operation::FieldPlace { base, .. } => place = base,
                        Operation::TaggedPayloadPlace { owner, variant } => {
                            return (owner, Some(variant), chain);
                        }
                        Operation::RootPlace { owner } => return (owner, None, chain),
                        _ => panic!("unexpected actual Shared projection base: {op:?}"),
                    }
                }
            }
            _ => panic!("unexpected actual Shared loan producer: {row:?}"),
        }
    }
}
pub(super) fn poll(
    m: &Module,
    f: &Function,
    s: PollSpans,
    timeout_fn: FunctionId,
    conditional: bool,
) {
    let birth = instruction(
        f,
        |row| {
            row.origin == Origin::Source(s.accept)
                && matches!(row.operation, Operation::DirectCall { .. })
        },
        "actual selected accept Result producer",
    );
    let Operation::DirectCall { callee, .. } = birth.operation else {
        unreachable!()
    };
    assert!(inside(
        m.function(callee).unwrap().origin.span(),
        s.accept_target
    ));
    let owner = value(birth);
    let EntityType::Value(owner_ty) = f.entity(EntityId::Value(owner)).unwrap().ty else {
        panic!("Result owner")
    };
    let round = birth.block;
    let success = instruction(
        f,
        |row| {
            row.origin == Origin::Source(s.success)
                && matches!(row.operation, Operation::TaggedTake { .. })
        },
        "actual success payload take",
    );
    let Operation::TaggedTake {
        owner: take_owner,
        variant: success_variant,
    } = success.operation
    else {
        unreachable!()
    };
    assert!(anchored(f, take_owner, &[owner], false));
    let append = instruction(
        f,
        |row| {
            row.origin == Origin::Source(s.append)
                && matches!(row.operation, Operation::ContainerAppendInout { .. })
        },
        "actual owned stream delivery to peers",
    );
    let Operation::ContainerAppendInout { element, .. } = append.operation else {
        unreachable!()
    };
    assert!(anchored(f, element, &[value(success)], true));
    assert!(precedes(f, success, append, round));
    let (success_branch, yes, no) = one(
        f.blocks.iter().filter_map(|b| {
            let TerminatorKind::Conditional {
                condition,
                when_true,
                when_false,
            } = &b.terminator.as_ref()?.kind
            else {
                return None;
            };
            let condition = producer_opt(f, EntityId::Value(*condition))?;
            let Operation::Compare {
                operator: ComparisonOperator::Equal,
                left,
                right,
            } = condition.operation
            else {
                return None;
            };
            let l = producer_opt(f, EntityId::Value(left))?;
            let r = producer_opt(f, EntityId::Value(right))?;
            let tag = match (&l.operation, &r.operation) {
                (
                    Operation::TaggedDiscriminant { owner },
                    Operation::Constant(ScalarConstant::Integer(v)),
                )
                | (
                    Operation::Constant(ScalarConstant::Integer(v)),
                    Operation::TaggedDiscriminant { owner },
                ) if *v == success_variant as i128 => *owner,
                _ => return None,
            };
            anchored(f, tag, &[owner], false).then_some((b.id, when_true, when_false))
        }),
        "actual Ok discriminant edge from this round Result",
    );
    assert!(
        reaches(f, yes.target, success.block, round, None)
            && !reaches(f, no.target, success.block, round, None)
    );
    let timeout = instruction(
        f,
        |row| {
            row.origin == Origin::Source(s.timeout)
                && matches!(row.operation,Operation::DirectCall{callee,..} if callee==timeout_fn)
        },
        "actual original timeout call",
    );
    let Operation::DirectCall {
        receiver: None,
        arguments,
        ..
    } = &timeout.operation
    else {
        panic!("actual timeout ABI")
    };
    let [EntityId::Loan(loan)] = arguments.as_slice() else {
        panic!("actual borrowed timeout argument")
    };
    assert!(matches!(
        f.entity(EntityId::Loan(*loan)).unwrap().ty,
        EntityType::Loan {
            kind: LoanKind::Shared,
            ..
        }
    ));
    let (borrowed, variant, chain) = loan_source(f, *loan);
    let ends = chain
        .iter()
        .map(|id| {
            instruction(
                f,
                |row| row.operation == Operation::BorrowEnd { loan: *id },
                "actual ended timeout loan",
            )
        })
        .collect::<Vec<_>>();
    assert!(precedes(f, timeout, ends[0], round));
    for pair in ends.windows(2) {
        assert!(precedes(f, pair[0], pair[1], round));
    }
    let abort = instruction(
        f,
        |row| {
            row.origin == Origin::Source(s.abort)
                && matches!(row.operation, Operation::DirectCall { .. })
        },
        "actual authored diverging exitProcess call",
    );
    let Operation::DirectCall { callee, .. } = abort.operation else {
        unreachable!()
    };
    let exit = m.function(callee).unwrap();
    assert!(inside(exit.origin.span(), s.abort_target) && exit.never_returns);
    assert!(matches!(
        f.block(abort.block)
            .unwrap()
            .terminator
            .as_ref()
            .unwrap()
            .kind,
        TerminatorKind::Unreachable | TerminatorKind::Abort
    ));
    let (bypass, evaluate) = one(
        f.blocks.iter().filter_map(|b| {
            let TerminatorKind::Conditional {
                condition,
                when_true,
                when_false,
            } = &b.terminator.as_ref()?.kind
            else {
                return None;
            };
            let row = producer_opt(f, EntityId::Value(*condition))?;
            (row.origin == Origin::Source(s.or_left)
                && matches!(
                    row.operation,
                    Operation::Compare {
                        operator: ComparisonOperator::Equal,
                        ..
                    }
                ))
            .then_some((when_true, when_false))
        }),
        "actual OR left true bypass and false evaluation",
    );
    assert!(reaches(f, bypass.target, abort.block, round, None));
    assert!(!reaches(f, bypass.target, timeout.block, round, None));
    assert!(reaches(f, evaluate.target, timeout.block, round, None));
    if conditional {
        assert!(
            variant.is_some_and(|v| v != success_variant) && anchored(f, borrowed, &[owner], false),
            "retained Err Shared projection still owns this Result"
        );
        let wrap = instruction(
            f,
            |row| matches!(row.operation,Operation::NullableWrap{owner:actual,..} if anchored(f,actual,&[owner],false)),
            "exact held Result into conditional slot",
        );
        let Operation::NullableWrap { nullable, .. } = wrap.operation else {
            unreachable!()
        };
        assert!(nullable_matches(m, nullable, owner_ty));
        let null = instruction(
            f,
            |row| matches!(row.operation,Operation::NullableNull{nullable:t} if t==nullable),
            "exact moved Result null slot",
        );
        assert!(
            reaches(f, yes.target, null.block, round, None)
                && reaches(f, no.target, wrap.block, round, None)
        );
        assert!(
            !reaches(f, yes.target, wrap.block, round, None)
                && !reaches(f, no.target, null.block, round, None)
        );
        let last_end = *ends.last().unwrap();
        assert!(precedes(f, last_end, wrap, round));
        if last_end.block != timeout.block {
            assert!(
                !reaches(f, timeout.block, wrap.block, round, Some(last_end.block)),
                "a continuing evaluated path cannot retain the root before closing the actual loan"
            );
        }
        let drop = instruction(
            f,
            |row| matches!(row.operation,Operation::Drop{owner:actual} if anchored(f,actual,&[value(wrap),value(null)],false)),
            "one actual conditional root drop",
        );
        assert_eq!(drop.origin, Origin::Source(s.root));
        let Operation::Drop { owner: actual } = drop.operation else {
            unreachable!()
        };
        assert!(
            !anchored(f, actual, &[value(wrap)], false)
                && !anchored(f, actual, &[value(null)], false),
            "both real conditional incoming slot identities are required"
        );
        assert!(precedes(f, wrap, drop, round) && precedes(f, null, drop, round));
        for from in [wrap.block, null.block] {
            assert!(reaches(f, from, round, round, None));
            assert!(
                !reaches(f, from, round, round, Some(drop.block)),
                "never return to birth before conditional retirement"
            );
        }
    } else {
        let reason = instruction(
            f,
            |row| {
                row.origin == Origin::Source(s.error)
                    && matches!(row.operation, Operation::TaggedTake { .. })
            },
            "alternative Err owns named reason",
        );
        let Operation::TaggedTake {
            owner: actual,
            variant,
        } = reason.operation
        else {
            unreachable!()
        };
        assert!(variant != success_variant && anchored(f, actual, &[owner], false));
        assert!(anchored(f, borrowed, &[value(reason)], true));
        assert!(reaches(f, no.target, reason.block, round, None));
    }
    assert!(reaches(f, success_branch, append.block, round, None));
}
