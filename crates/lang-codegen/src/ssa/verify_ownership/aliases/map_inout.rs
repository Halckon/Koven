//! Ownership verification for `MapPutInout` and `MapRemoveInout`.
use super::super::*;
use crate::ssa::model::Origin;

#[allow(clippy::too_many_arguments)]
pub(super) fn verify_map_inout(
    module: &Module,
    function: &Function,
    operation: &Operation,
    aliases: &AliasRoots,
    reborrows: &ReborrowDependencies,
    state: &mut BlockState,
    location: VerifyLocation,
    origin: &Origin,
    errors: &mut Vec<VerifyError>,
) {
    match operation {
        Operation::MapPutInout { loan, key, value } => {
            check_map_inout_loan(
                function, *loan, aliases, reborrows, state, &location, origin, errors,
            );
            consume_value(
                module,
                function,
                *key,
                aliases,
                state,
                &BTreeSet::new(),
                &BTreeSet::new(),
                location.clone(),
                origin,
                errors,
            );
            consume_value(
                module,
                function,
                *value,
                aliases,
                state,
                &BTreeSet::new(),
                &BTreeSet::new(),
                location,
                origin,
                errors,
            );
        }
        Operation::MapRemoveInout { loan, key } => {
            check_map_inout_loan(
                function, *loan, aliases, reborrows, state, &location, origin, errors,
            );
            super::map::check_map_read_owner(
                module, function, *key, state, location, origin, errors,
            );
        }
        _ => {}
    }
}

#[allow(clippy::too_many_arguments)]
fn check_map_inout_loan(
    function: &Function,
    loan: LoanId,
    aliases: &AliasRoots,
    reborrows: &ReborrowDependencies,
    state: &BlockState,
    location: &VerifyLocation,
    origin: &Origin,
    errors: &mut Vec<VerifyError>,
) {
    if !inout::is_parameter_loan(function, reborrows, loan)
        && !element_swap::is_exclusive_field_loan(function, reborrows, loan)
        && !element_swap::is_owned_field_loan(function, reborrows, loan)
    {
        errors.push(error(
            VerifyErrorKind::OperationContract {
                reason: "map inout mutation requires an Inout parameter or exclusive heap field loan",
            },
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
}
