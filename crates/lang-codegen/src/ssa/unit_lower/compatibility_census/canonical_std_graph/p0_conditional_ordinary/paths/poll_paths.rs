use super::*;
use crate::ssa::model::{ComparisonOperator, FunctionId, LoanId};

pub(in super::super) struct PollSpans {
    pub ok_arm: Span,
    pub accept: Span,
    pub accept_target: Span,
    pub append: Span,
    pub success: Span,
    pub error: Span,
    pub timeout: Span,
    pub abort: Span,
    pub abort_target: Span,
    pub or_left: Span,
    pub size: Span,
    pub zero: Span,
    pub negated_timeout: Span,
    pub root: Span,
    pub reason: Option<Span>,
}
// Rooted parameter loans are carried through the loop. Every transported or
// reborrowed input must descend from the same actual entry formal; a cycle
// without a concrete anchor is not a proof.
fn same_formal_loan(f: &Function, actual: LoanId, formal: LoanId) -> bool {
    let mut pending = vec![actual];
    let mut visited = BTreeSet::new();
    let mut found = false;
    while let Some(loan) = pending.pop() {
        if !visited.insert(loan) {
            continue;
        }
        if loan == formal {
            found = true;
            continue;
        }
        match f.entity(EntityId::Loan(loan)).unwrap().definition {
            Definition::BlockParameter { block, index } => {
                let edges = f
                    .blocks
                    .iter()
                    .flat_map(|b| edge_list(&b.terminator.as_ref().unwrap().kind))
                    .filter(|edge| edge.target == block)
                    .collect::<Vec<_>>();
                if edges.is_empty() {
                    return false;
                }
                for edge in edges {
                    let Some(EntityId::Loan(parent)) = edge.arguments.get(index) else {
                        return false;
                    };
                    pending.push(*parent);
                }
            }
            Definition::InstructionResult { instruction, .. } => {
                match f.instruction(instruction).unwrap().operation {
                    Operation::SharedReborrow { source }
                    | Operation::ExclusiveRootReborrow { source } => pending.push(source),
                    _ => return false,
                }
            }
        }
    }
    found
}

// Stop at the first requested boundary, never follow a new loop generation.
// Only a physically emitted Boolean constant or the exact separately proved
// same-owner Ok payload recheck can prune a conditional edge.
#[derive(Clone, Copy)]
struct ProvedOkRecheck {
    block: BlockId,
    active: BlockId,
    impossible: BlockId,
}
fn successors(f: &Function, block: BlockId, recheck: Option<ProvedOkRecheck>) -> Vec<BlockId> {
    let term = &f.block(block).unwrap().terminator.as_ref().unwrap().kind;
    if let Some(proof) = recheck
        && proof.block == block
    {
        // Only a caller already on the authored Ok true edge may use this
        // same-owner, source-authenticated positive recheck proof.
        assert!(
            matches!(term, TerminatorKind::Conditional { when_true, when_false, .. }
            if when_true.target == proof.active && when_false.target == proof.impossible)
        );
        return vec![proof.active];
    }
    if let TerminatorKind::Conditional {
        condition,
        when_true,
        when_false,
    } = term
        && let Some(row) = producer_opt(f, EntityId::Value(*condition))
        && let Operation::Constant(ScalarConstant::Boolean(value)) = row.operation
    {
        return vec![if value {
            when_true.target
        } else {
            when_false.target
        }];
    }
    edge_list(term)
        .into_iter()
        .map(|edge| edge.target)
        .collect()
}
fn paths_to(f: &Function, start: BlockId, target: BlockId, other_stops: &[BlockId]) -> bool {
    paths_to_with_recheck(f, start, target, other_stops, None)
}
fn paths_to_with_recheck(
    f: &Function,
    start: BlockId,
    target: BlockId,
    other_stops: &[BlockId],
    recheck: Option<ProvedOkRecheck>,
) -> bool {
    let mut pending = vec![(start, BTreeSet::new())];
    let mut reached = false;
    while let Some((id, mut seen)) = pending.pop() {
        if id == target {
            reached = true;
            continue;
        }
        if other_stops.contains(&id) || !seen.insert(id) {
            return false;
        }
        let next = successors(f, id, recheck);
        if next.is_empty() {
            return false;
        }
        pending.extend(next.into_iter().map(|id| (id, seen.clone())));
    }
    reached
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum PollExit {
    Round,
    Abort,
}
fn histories(
    f: &Function,
    start: BlockId,
    round: BlockId,
    abort: BlockId,
    recheck: Option<ProvedOkRecheck>,
) -> Vec<(PollExit, Vec<InstructionId>)> {
    let mut paths = vec![(start, BTreeSet::new(), Vec::new())];
    let mut outcomes = Vec::new();
    while let Some((id, mut seen, mut trace)) = paths.pop() {
        if id == round {
            outcomes.push((PollExit::Round, trace));
            continue;
        }
        assert!(
            seen.insert(id),
            "unexpected secondary cycle before next original poll round"
        );
        trace.extend(f.block(id).unwrap().instructions.iter().copied());
        if id == abort {
            outcomes.push((PollExit::Abort, trace));
            continue;
        }
        let next = successors(f, id, recheck);
        assert!(
            !next.is_empty(),
            "unexpected exit away from actual birth or exitProcess"
        );
        paths.extend(next.into_iter().map(|id| (id, seen.clone(), trace.clone())));
    }
    assert!(!outcomes.is_empty());
    outcomes
}
fn ordered(trace: &[InstructionId], stages: &[InstructionId]) -> bool {
    let mut last = None;
    for stage in stages {
        let matches = trace
            .iter()
            .enumerate()
            .filter_map(|(index, id)| (id == stage).then_some(index))
            .collect::<Vec<_>>();
        let [index] = matches.as_slice() else {
            return false;
        };
        if last.is_some_and(|last| last >= *index) {
            return false;
        }
        last = Some(*index);
    }
    true
}

#[derive(Clone, Copy)]
pub(in super::super) struct PollDecisions {
    pub(in super::super) or_branch: BlockId,
    pub(in super::super) timeout_branch: BlockId,
    or_condition: ValueId,
    timeout_condition: ValueId,
    timeout_negated: bool,
    timeout: BlockId,
    abort: BlockId,
    round: BlockId,
}
impl PollDecisions {
    pub(in super::super) fn matches_source_polarity(self, f: &Function) -> bool {
        let Some((bypass, evaluate)) = self.edges(f, self.or_branch, self.or_condition) else {
            return false;
        };
        let Some((yes, no)) = self.edges(f, self.timeout_branch, self.timeout_condition) else {
            return false;
        };
        // In branch form the source ! usually swaps the raw timeout result's
        // successors. Value form may instead materialize BooleanNot.
        let (abort, next) = if self.timeout_negated {
            (yes, no)
        } else {
            (no, yes)
        };
        paths_to(f, bypass, self.abort, &[self.timeout, self.round])
            && paths_to(f, evaluate, self.timeout, &[self.abort, self.round])
            && paths_to(
                f,
                self.timeout,
                self.timeout_branch,
                &[self.abort, self.round],
            )
            && paths_to(f, abort, self.abort, &[self.round])
            && paths_to(f, next, self.round, &[self.abort])
    }
    fn edges(self, f: &Function, block: BlockId, actual: ValueId) -> Option<(BlockId, BlockId)> {
        let TerminatorKind::Conditional {
            condition,
            when_true,
            when_false,
        } = &f.block(block)?.terminator.as_ref()?.kind
        else {
            return None;
        };
        (*condition == actual).then_some((when_true.target, when_false.target))
    }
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
pub(in super::super) fn poll(
    m: &Module,
    f: &Function,
    s: PollSpans,
    timeout_fn: FunctionId,
    conditional: bool,
) -> PollDecisions {
    let birth = instruction(
        f,
        |row| {
            row.origin == Origin::Source(s.accept)
                && matches!(row.operation, Operation::DirectCall { .. })
        },
        "actual selected accept Result producer",
    );
    let Operation::DirectCall {
        callee,
        receiver: Some(EntityId::Loan(listener)),
        ..
    } = birth.operation
    else {
        panic!("actual Shared listener accept receiver")
    };
    let entry = f.block(f.entry_block().unwrap()).unwrap();
    let [
        EntityId::Loan(listener_formal),
        EntityId::Loan(peers_formal),
    ] = entry.parameters.as_slice()
    else {
        panic!("actual authored poll formals")
    };
    let type_of = |loan| f.entity(EntityId::Loan(loan)).unwrap().ty;
    let EntityType::Loan {
        kind: LoanKind::Shared,
        target: listener_ty,
    } = type_of(*listener_formal)
    else {
        panic!("actual borrowed listener")
    };
    let EntityType::Loan {
        kind: LoanKind::Exclusive,
        target: peers_ty,
    } = type_of(*peers_formal)
    else {
        panic!("actual inout peers")
    };
    assert_ne!(listener_ty, peers_ty);
    assert_eq!(type_of(listener), type_of(*listener_formal));
    assert!(same_formal_loan(f, listener, *listener_formal));
    assert!(
        matches!(m.function(callee).unwrap().receiver(), Some(EntityType::Loan { kind: LoanKind::Shared, target }) if target==listener_ty)
    );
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
    assert!(
        matches!(m.type_kind(owner_ty), Some(SsaTypeKind::TaggedUnion { variants, .. }) if variants.len()==2)
    );
    assert_eq!(success_variant, 0, "actual canonical Result Ok variant");
    let append = instruction(
        f,
        |row| {
            row.origin == Origin::Source(s.append)
                && matches!(row.operation, Operation::ContainerAppendInout { .. })
        },
        "actual owned stream delivery to peers",
    );
    let Operation::ContainerAppendInout {
        loan: append_loan,
        element,
    } = append.operation
    else {
        unreachable!()
    };
    assert!(anchored(f, element, &[value(success)], true));
    assert_eq!(type_of(append_loan), type_of(*peers_formal));
    assert!(same_formal_loan(f, append_loan, *peers_formal));
    assert!(precedes(f, success, append, round));
    // Lowered `when` and TaggedTake's verifier-required exact positive
    // recheck are distinct physical branches on the same generation.
    let ok_edges = f
        .blocks
        .iter()
        .filter_map(|b| {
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
            anchored(f, tag, &[owner], false).then_some((b, condition, l, r, when_true, when_false))
        })
        .collect::<Vec<_>>();
    assert_eq!(
        ok_edges.len(),
        2,
        "one authored Ok edge plus one payload recheck: {ok_edges:?}"
    );
    let exact_edge = |span: Span| {
        let &(block, _, left, right, yes, no) = one(
            ok_edges
                .iter()
                .filter(|(_, predicate, _, _, _, _)| predicate.origin == Origin::Source(span)),
            "one exact source-authenticated Ok edge",
        );
        assert_eq!(left.origin, Origin::Source(span));
        assert_eq!(right.origin, Origin::Source(span));
        assert_eq!(
            block.terminator.as_ref().unwrap().origin,
            Origin::Source(span)
        );
        (block.id, yes, no)
    };
    assert_ne!(s.ok_arm, s.success);
    assert!(inside(s.ok_arm, s.success));
    let (success_branch, yes, no) = exact_edge(s.ok_arm);
    let (recheck, active, impossible) = exact_edge(s.success);
    assert_ne!(success_branch, recheck);
    assert_eq!(
        active.target, success.block,
        "exact positive recheck guards TaggedTake"
    );
    let missing = f.block(impossible.target).unwrap();
    let absent = missing.terminator.as_ref().unwrap();
    assert!(missing.instructions.is_empty());
    assert_eq!(absent.origin, Origin::Source(s.success));
    assert!(matches!(absent.kind, TerminatorKind::Abort));
    assert!(
        matches!(&absent.abort, Some(crate::ssa::model::AbortReason::Text(reason)) if reason == "internal error: when subject matched no branch")
    );
    assert!(paths_to(
        f,
        round,
        success_branch,
        &[recheck, success.block]
    ));
    assert!(paths_to(f, yes.target, recheck, &[round, success.block]));
    assert!(!reaches(f, no.target, recheck, round, None));
    assert!(
        reaches(f, yes.target, success.block, round, None)
            && !reaches(f, no.target, success.block, round, None)
    );
    let proved_ok = ProvedOkRecheck {
        block: recheck,
        active: active.target,
        impossible: impossible.target,
    };
    println!(
        "P003 actual authored Ok edge {success_branch:?} and exact same-round payload recheck {recheck:?}, take {:?}, impossible abort {:?}",
        active.target, impossible.target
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
    let (or_block, or_condition, compare, bypass, evaluate) = one(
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
            .then_some((b.id, *condition, row, when_true, when_false))
        }),
        "actual OR left true bypass and false evaluation",
    );
    // Authenticate the actual operands, not the comparison's operator/span alone.
    let Operation::Compare { left, right, .. } = compare.operation else {
        unreachable!()
    };
    let l = producer(f, EntityId::Value(left));
    let r = producer(f, EntityId::Value(right));
    let (length, constant) = match (&l.operation, &r.operation) {
        (Operation::ContainerLength { .. }, Operation::Constant(ScalarConstant::Integer(0))) => {
            (l, r)
        }
        (Operation::Constant(ScalarConstant::Integer(0)), Operation::ContainerLength { .. }) => {
            (r, l)
        }
        _ => panic!("actual peers.size == zero operands"),
    };
    assert_eq!(length.origin, Origin::Source(s.size));
    assert_eq!(constant.origin, Origin::Source(s.zero));
    let Operation::ContainerLength {
        owner: EntityId::Loan(size_loan),
    } = length.operation
    else {
        panic!("actual borrowed peers size")
    };
    assert!(
        matches!(type_of(size_loan),EntityType::Loan {kind:LoanKind::Shared,target} if target==peers_ty)
    );
    assert!(same_formal_loan(f, size_loan, *peers_formal));
    assert!(precedes(f, length, compare, round) && precedes(f, constant, compare, round));
    let timeout_result = value(timeout);
    assert!(
        matches!(f.entity(EntityId::Value(timeout_result)).unwrap().ty,EntityType::Value(ty) if m.type_kind(ty)==Some(&SsaTypeKind::Boolean))
    );
    let (timeout_branch, timeout_condition, timeout_negated) = one(
        f.blocks.iter().filter_map(|b| {
            let TerminatorKind::Conditional { condition, .. } = &b.terminator.as_ref()?.kind else {
                return None;
            };
            if anchored(f, *condition, &[timeout_result], false) {
                return Some((b.id, *condition, false));
            }
            let predicate = producer_opt(f, EntityId::Value(*condition))?;
            let Operation::BooleanNot { operand } = predicate.operation else {
                return None;
            };
            (predicate.origin == Origin::Source(s.negated_timeout)
                && anchored(f, operand, &[timeout_result], false))
            .then_some((b.id, *condition, true))
        }),
        "actual timeout result controls continuation vs exitProcess",
    );
    let decisions = PollDecisions {
        or_branch: or_block,
        timeout_branch,
        or_condition,
        timeout_condition,
        timeout_negated,
        timeout: timeout.block,
        abort: abort.block,
        round,
    };
    assert!(
        decisions.matches_source_polarity(f),
        "authored OR short circuit and !timeout polarity"
    );
    assert!(
        paths_to_with_recheck(
            f,
            yes.target,
            round,
            &[abort.block, timeout.block],
            Some(proved_ok)
        ),
        "Ok path only continues"
    );
    let success_histories = histories(f, yes.target, round, abort.block, Some(proved_ok));
    let evaluated_histories = histories(f, evaluate.target, round, abort.block, None);
    let bypass_histories = histories(f, bypass.target, round, abort.block, None);
    let stages = std::iter::once(timeout.id)
        .chain(ends.iter().map(|row| row.id))
        .collect::<Vec<_>>();
    assert!(
        evaluated_histories
            .iter()
            .all(|(_, trace)| ordered(trace, &stages)),
        "every evaluated path closes the exact timeout projection chain in order"
    );
    assert!(
        evaluated_histories
            .iter()
            .any(|(exit, _)| *exit == PollExit::Round)
    );
    assert!(
        evaluated_histories
            .iter()
            .any(|(exit, _)| *exit == PollExit::Abort)
    );
    assert!(
        bypass_histories
            .iter()
            .all(|(exit, trace)| *exit == PollExit::Abort && !trace.contains(&timeout.id))
    );
    if conditional {
        assert!(
            variant == Some(1) && anchored(f, borrowed, &[owner], false),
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
        assert!(
            s.reason.is_none(),
            "direct retained Result, not named reason control"
        );
        for (exit, trace) in success_histories {
            assert_eq!(exit, PollExit::Round);
            assert!(ordered(&trace, &[success.id, append.id, null.id, drop.id]));
            assert!(!trace.contains(&wrap.id));
        }
        for (exit, trace) in evaluated_histories {
            assert!(!trace.contains(&null.id));
            if exit == PollExit::Round {
                assert!(
                    ordered(&trace, &[last_end.id, wrap.id, drop.id]),
                    "current held Result retirement exactly once before next birth"
                );
            } else {
                assert!(
                    !trace.contains(&wrap.id) && !trace.contains(&drop.id),
                    "diverging exitProcess does not unwind held Result"
                );
            }
        }
        assert!(
            bypass_histories
                .iter()
                .all(|(_, trace)| !trace.contains(&wrap.id) && !trace.contains(&drop.id))
        );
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
        assert!(variant == 1 && anchored(f, actual, &[owner], false));
        assert!(anchored(f, borrowed, &[value(reason)], true));
        assert!(reaches(f, no.target, reason.block, round, None));
        let marker = s.reason.expect("actual named Err binding");
        let reason_drops=f.instructions.iter().filter(|row|
            matches!(row.operation,Operation::Drop {owner: actual} if anchored(f,actual,&[value(reason)],true))
        ).collect::<Vec<_>>();
        assert!(
            !reason_drops.is_empty(),
            "named reason has actual retirement on normal exit"
        );
        assert!(
            reason_drops
                .iter()
                .all(|row| row.origin == Origin::Source(marker))
        );
        for (exit, trace) in evaluated_histories {
            let drops = trace
                .iter()
                .filter(|id| reason_drops.iter().any(|row| row.id == **id))
                .copied()
                .collect::<Vec<_>>();
            // The adjacent named-owner route is not a held-Result claim;
            // its own last-use cleanup must be actual and unique on continuation.
            if exit == PollExit::Round {
                assert_eq!(drops.len(), 1);
            } else {
                assert!(
                    drops.len() <= 1,
                    "no duplicate cleanup even before process abort"
                );
            }
            for drop in drops {
                assert!(ordered(&trace, &[ends.last().unwrap().id, drop]));
            }
        }
        assert!(bypass_histories.iter().all(|(_, trace)| {
            trace
                .iter()
                .filter(|id| reason_drops.iter().any(|row| row.id == **id))
                .count()
                <= 1
        }));
        for (exit, trace) in success_histories {
            assert_eq!(exit, PollExit::Round);
            assert!(ordered(&trace, &[success.id, append.id]));
            assert!(
                !trace
                    .iter()
                    .any(|id| reason_drops.iter().any(|row| row.id == *id))
            );
        }
        println!(
            "P003 adjacent named Err payload: actual unique reason retirement on all continuing evaluated paths"
        );
    }
    assert!(reaches(f, success_branch, append.block, round, None));
    decisions
}
