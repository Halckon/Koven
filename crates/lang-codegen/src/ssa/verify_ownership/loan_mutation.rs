//! Mutation through a verified exclusive place; the owner remains in storage.
use super::*;

pub(super) fn apply(
    module: &Module,
    function: &Function,
    instruction: &crate::ssa::model::Instruction,
    aliases: &AliasRoots,
    reborrows: &ReborrowDependencies,
    state: &mut BlockState,
    errors: &mut Vec<VerifyError>,
) {
    let (loan, key, value) = match instruction.operation {
        Operation::LoanMutate { loan, value }
        | Operation::LoanReplace { loan, value }
        | Operation::ContainerAppendInout {
            loan,
            element: value,
        } => (loan, None, value),
        Operation::MapPutInout { loan, key, value } => (loan, Some(key), value),
        _ => unreachable!("matched exclusive loan mutation"),
    };
    let location = VerifyLocation::Instruction(instruction.id);
    let origin = &instruction.origin;
    let parameter_requirement =
        element_swap::loan_parameter_requirement(function, reborrows, loan, &instruction.operation);
    if let Some(reason) = parameter_requirement
        && !inout::is_parameter_loan(function, reborrows, loan)
    {
        errors.push(error(
            VerifyErrorKind::OperationContract { reason },
            location.clone(),
            origin,
        ));
    }
    if !state.loans.contains(&loan) {
        errors.push(error(
            VerifyErrorKind::LoanInactive { loan },
            location.clone(),
            origin,
        ));
    } else if let Some(dependent) = reborrows.active_descendant(loan, aliases, state) {
        errors.push(error(
            VerifyErrorKind::LoanDependencyActive {
                parent: loan,
                dependent,
            },
            location.clone(),
            origin,
        ));
    }
    for operand in key.into_iter().chain([value]) {
        consume_value(
            module,
            function,
            operand,
            aliases,
            state,
            &BTreeSet::new(),
            &BTreeSet::new(),
            location.clone(),
            origin,
            errors,
        );
    }
}
