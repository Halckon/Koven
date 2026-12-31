//! ADR-0036：根槽的初始化状态、唯一环境持有与归还。
use super::*;
use crate::ssa::{
    capture_slot::{self, CaptureSlot},
    model::Instruction,
};

/// `loan` 的每个来源都是根槽：本函数打开的槽，或 thunk 从环境取回的槽。
pub(super) fn is_slot_origin(function: &Function, origin: LoanId) -> bool {
    matches!(
        capture_slot::defining(function, origin),
        Some(CaptureSlot::Open { .. } | CaptureSlot::Project { .. })
    )
}

fn is_open_origin(function: &Function, origin: LoanId) -> bool {
    matches!(
        capture_slot::defining(function, origin),
        Some(CaptureSlot::Open { .. })
    )
}

/// 全部来源都是本函数打开的根槽。
pub(super) fn is_open_slot(
    function: &Function,
    reborrows: &ReborrowDependencies,
    loan: LoanId,
) -> bool {
    reborrows.flows.origins.get(&loan).is_some_and(|origins| {
        !origins.is_empty()
            && origins
                .iter()
                .all(|&origin| is_open_origin(function, origin))
    })
}

fn reject(instruction: &Instruction, errors: &mut Vec<VerifyError>, kind: VerifyErrorKind) {
    errors.push(error(
        kind,
        VerifyLocation::Instruction(instruction.id),
        &instruction.origin,
    ));
}

/// 闭包存活期间，它持有的独占借用只属于环境：读取、再借、写入、交付与重复捕获都拒绝；根借用也不能绕过
/// 归还操作直接结束，否则槽中的值无人析构。
pub(super) fn check_operands(
    function: &Function,
    instruction: &Instruction,
    closure_loans: &closure::ClosureLoans,
    reborrows: &ReborrowDependencies,
    state: &BlockState,
    errors: &mut Vec<VerifyError>,
) {
    for entity in instruction.operation.entities() {
        if let EntityId::Loan(loan) = entity
            && let Some(value) = closure_loans.exclusive_holder(function, loan, state)
        {
            reject(
                instruction,
                errors,
                VerifyErrorKind::OwnerLoanConflict { value },
            );
        }
    }
    if let Operation::BorrowEnd { loan } = instruction.operation
        && reborrows.flows.origins.get(&loan).is_some_and(|origins| {
            origins
                .iter()
                .any(|&origin| is_open_origin(function, origin))
        })
    {
        reject(
            instruction,
            errors,
            VerifyErrorKind::OperationContract {
                reason: "a capture slot ends only through capture_slot.close",
            },
        );
    }
}

pub(super) fn apply(
    (module, function, instruction): (&Module, &Function, &Instruction),
    slot: CaptureSlot,
    (aliases, closure_loans, reborrows): (
        &AliasRoots,
        &closure::ClosureLoans,
        &ReborrowDependencies,
    ),
    state: &mut BlockState,
    errors: &mut Vec<VerifyError>,
) {
    let location = VerifyLocation::Instruction(instruction.id);
    let origin = &instruction.origin;
    // 同一操作再次执行时，上一次得到的借用必须已经归还，否则两条借用指向同一存储。
    let active_again = |field: Option<usize>, state: &BlockState| {
        state.loans.iter().copied().find(|loan| {
            reborrows.flows.origins.get(loan).is_some_and(|origins| {
                origins.iter().any(|&origin| match field {
                    None => instruction.results.contains(&EntityId::Loan(origin)),
                    Some(field) => matches!(
                        capture_slot::defining(function, origin),
                        Some(CaptureSlot::Project { field: other, .. }) if other == field
                    ),
                })
            })
        })
    };
    match slot {
        CaptureSlot::Open { value } => {
            if let Some(loan) = active_again(None, state) {
                reject(
                    instruction,
                    errors,
                    VerifyErrorKind::LoanDependencyActive {
                        parent: loan,
                        dependent: loan,
                    },
                );
            }
            consume_value(
                module,
                function,
                value,
                aliases,
                state,
                &BTreeSet::new(),
                &BTreeSet::new(),
                location,
                origin,
                errors,
            );
        }
        CaptureSlot::Close { slot } => {
            if !is_open_slot(function, reborrows, slot) {
                reject(
                    instruction,
                    errors,
                    VerifyErrorKind::OperationContract {
                        reason: "capture_slot.close requires a slot opened in this function",
                    },
                );
                return;
            }
            reborrow::end_loan(
                function,
                slot,
                aliases,
                closure_loans,
                reborrows,
                state,
                location,
                origin,
                errors,
            );
        }
        CaptureSlot::Project { environment, field } => {
            if !state.loans.contains(&environment) {
                reject(
                    instruction,
                    errors,
                    VerifyErrorKind::LoanInactive { loan: environment },
                );
            } else if let Some(dependent) = active_again(Some(field), state) {
                reject(
                    instruction,
                    errors,
                    VerifyErrorKind::LoanDependencyActive {
                        parent: environment,
                        dependent,
                    },
                );
            }
        }
    }
}

/// Copyable 值没有析构，其根槽在绑定不再存活的边上随帧自然失效；仍有派生借用时不失效。
pub(super) fn release_copyable_slots(
    module: &Module,
    function: &Function,
    reborrows: &ReborrowDependencies,
    state: &mut BlockState,
) {
    let released = state
        .loans
        .iter()
        .copied()
        .filter(|&loan| {
            !type_is_move_only(
                module,
                function
                    .entity(EntityId::Loan(loan))
                    .expect("loan must exist")
                    .ty
                    .semantic_type(),
            ) && is_open_slot(function, reborrows, loan)
                && reborrows
                    .active_descendant_among(loan, state.loans.iter().copied())
                    .is_none()
        })
        .collect::<Vec<_>>();
    for loan in released {
        state.loans.remove(&loan);
    }
}
