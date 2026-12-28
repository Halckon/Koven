//! Physical proof for the narrow static borrowed-field call across cursor
//! rebase (SPEC-1491). No frontend receipt or function name is an authority.
use super::*;

// Analyze each actual static target once per module, only if a rebase caller
// may need it. This runs before per-function verification, so never trust an
// unverified callee's structure or use unchecked indices.
pub(in crate::ssa) fn projection_returns(module: &Module) -> BTreeSet<FunctionId> {
    let mut candidates = BTreeSet::new();
    for function in &module.functions {
        if !function
            .instructions
            .iter()
            .any(|row| matches!(row.operation, Operation::SharedLoanRebase { .. }))
        {
            continue;
        }
        for row in &function.instructions {
            if let Operation::BorrowCall {
                callee,
                ref arguments,
                source,
            } = row.operation
                && arguments.as_slice() == [EntityId::Loan(source)]
            {
                candidates.insert(callee);
            }
        }
    }
    candidates
        .into_iter()
        .filter(|&id| {
            module
                .function(id)
                .is_some_and(|callee| callee.id == id && owned_field_returns(callee).is_some())
        })
        .collect()
}

pub(in crate::ssa::verify_ownership) fn projection_calls(
    function: &Function,
    returns: &BTreeSet<FunctionId>,
) -> BTreeSet<LoanId> {
    if returns.is_empty() {
        return BTreeSet::new();
    }
    function
        .instructions
        .iter()
        .filter_map(|row| {
            let Operation::BorrowCall {
                callee,
                ref arguments,
                source,
            } = row.operation
            else {
                return None;
            };
            let [EntityId::Loan(child)] = row.results.as_slice() else {
                return None;
            };
            (returns.contains(&callee) && arguments.as_slice() == [EntityId::Loan(source)])
                .then_some(*child)
        })
        .collect()
}

fn owned_field_returns(function: &Function) -> Option<()> {
    if function.receiver.is_some()
        || function.borrow_return != Some(0)
        || function.carrier_return.is_some()
        || function.never_returns
    {
        return None;
    }
    let entry = function.blocks.first()?;
    let [EntityId::Loan(root)] = entry.parameters.as_slice() else {
        return None;
    };
    let shared = |loan| {
        matches!(
            function.entity(EntityId::Loan(loan))?.ty,
            EntityType::Loan {
                kind: LoanKind::Shared,
                ..
            }
        )
        .then_some(())
    };
    shared(*root)?;
    let [target] = function.return_types.as_slice() else {
        return None;
    };
    let mut incoming: BTreeMap<LoanId, Vec<LoanId>> = BTreeMap::new();
    let mut returned = Vec::new();
    for block in &function.blocks {
        let term = block.terminator.as_ref()?;
        match term.kind {
            TerminatorKind::BorrowReturn { loan } => {
                if function.entity(EntityId::Loan(loan))?.ty
                    != (EntityType::Loan {
                        kind: LoanKind::Shared,
                        target: *target,
                    })
                {
                    return None;
                }
                returned.push(loan);
            }
            TerminatorKind::Return { .. } | TerminatorKind::RangeReturn { .. } => return None,
            _ => {}
        }
        for edge in edges(&term.kind) {
            let next = function.block(edge.target)?;
            if next.id != edge.target || next.id == entry.id {
                return None;
            }
            // The non-null edge creates its final parameter, not an explicit
            // edge argument. All other incoming columns must be present.
            let implicit = match &term.kind {
                TerminatorKind::NullableLoanBranch {
                    source,
                    when_non_null,
                    view,
                    ..
                } if std::ptr::eq(edge, when_non_null) => Some((*source, *view)),
                TerminatorKind::NullableBranch { when_non_null, .. }
                    if std::ptr::eq(edge, when_non_null) =>
                {
                    return None;
                }
                _ => None,
            };
            if next.parameters.len() != edge.arguments.len() + usize::from(implicit.is_some()) {
                return None;
            }
            for (&parameter, &argument) in next.parameters.iter().zip(&edge.arguments) {
                if let EntityId::Loan(parameter) = parameter {
                    let EntityId::Loan(argument) = argument else {
                        return None;
                    };
                    shared(parameter)?;
                    shared(argument)?;
                    incoming.entry(parameter).or_default().push(argument);
                }
            }
            if let Some((source, view)) = implicit {
                if next.parameters.last() != Some(&EntityId::Loan(view)) {
                    return None;
                }
                shared(source)?;
                shared(view)?;
                incoming.entry(view).or_default().push(source);
            }
        }
    }
    if returned.is_empty() {
        return None;
    }
    // Every actual return, and all incoming origins of each returned loan,
    // must reach the exact sole entry formal through at least one owned
    // field. Reject cycles and absent paths rather than treating them as
    // vacuous success. Two states/loan (field seen or not), memoized.
    let mut proved = BTreeSet::new();
    let mut visiting = BTreeSet::new();
    for loan in returned {
        let mut pending = vec![((loan, false), false)];
        while let Some(((loan, field_seen), expanded)) = pending.pop() {
            let state = (loan, field_seen);
            if proved.contains(&state) {
                continue;
            }
            if expanded {
                visiting.remove(&state);
                proved.insert(state);
                continue;
            }
            shared(loan)?;
            if loan == *root {
                if !field_seen {
                    return None;
                }
                proved.insert(state);
                continue;
            }
            if !visiting.insert(state) {
                return None;
            }
            pending.push((state, true));
            match function.entity(EntityId::Loan(loan))?.definition {
                Definition::BlockParameter { block, index } => {
                    if block == entry.id
                        || function.block(block)?.parameters.get(index)
                            != Some(&EntityId::Loan(loan))
                    {
                        return None;
                    }
                    for &parent in incoming.get(&loan)?.iter() {
                        pending.push(((parent, field_seen), false));
                    }
                }
                Definition::InstructionResult { instruction, index } => {
                    let row = function.instruction(instruction)?;
                    if row.id != instruction
                        || row.results.get(index) != Some(&EntityId::Loan(loan))
                    {
                        return None;
                    }
                    let (parent, field) = match row.operation {
                        Operation::SharedReborrow { source } => (source, false),
                        Operation::SharedFieldLoan { base, .. }
                        | Operation::SharedHeapFieldLoan { base, .. } => (base, true),
                        _ => return None,
                    };
                    pending.push(((parent, field_seen || field), false));
                }
            }
        }
    }
    Some(())
}
