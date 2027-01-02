//! Ownership effects for operations that borrow or consume Strings.
use super::*;
use crate::ssa::model::Origin;

pub(super) fn apply(
    module: &Module,
    function: &Function,
    instruction: &crate::ssa::model::Instruction,
    aliases: &AliasRoots,
    state: &mut BlockState,
    errors: &mut Vec<VerifyError>,
) {
    let origin = &instruction.origin;
    let location = VerifyLocation::Instruction(instruction.id);
    match &instruction.operation {
        Operation::StringAppend { owner, fragment } => {
            require_string_view(
                module,
                function,
                *fragment,
                aliases,
                state,
                location.clone(),
                origin,
                errors,
            );
            consume_value(
                module,
                function,
                *owner,
                aliases,
                state,
                &BTreeSet::new(),
                &BTreeSet::new(),
                location,
                origin,
                errors,
            );
        }
        Operation::StringConcat { left, right }
        | Operation::StringEqual { left, right }
        | Operation::StringCompare { left, right, .. } => {
            require_string_view(
                module,
                function,
                *left,
                aliases,
                state,
                location.clone(),
                origin,
                errors,
            );
            require_string_view(
                module, function, *right, aliases, state, location, origin, errors,
            );
        }
        Operation::StringClone { source }
        | Operation::StringByteLength { source }
        | Operation::StdoutWrite { source }
        | Operation::StderrWrite { source }
        | Operation::StringByteAt { source, .. }
        | Operation::StringCopySlice { source, .. } => {
            require_string_view(
                module,
                function,
                EntityId::Loan(*source),
                aliases,
                state,
                location,
                origin,
                errors,
            );
        }
        // SPEC-0926：路径按 String view 读取，写入字节与 Utf8ErrorOffset 同为活跃 loan。
        Operation::File(call) => {
            for path in call.path().into_iter().chain(call.target_path()) {
                require_string_view(
                    module,
                    function,
                    EntityId::Loan(path),
                    aliases,
                    state,
                    location.clone(),
                    origin,
                    errors,
                );
            }
            // SPEC-1593：凭据 loan 与字节 loan 同样须活跃；`Close` 按值消费凭据。
            for loan in call.bytes().into_iter().chain(call.handle_loan()) {
                if !state.loans.contains(&loan) {
                    errors.push(error(
                        VerifyErrorKind::LoanInactive { loan },
                        location.clone(),
                        origin,
                    ));
                }
            }
            if let Some(handle) = call.consumed_handle() {
                consume_value(
                    module,
                    function,
                    handle,
                    aliases,
                    state,
                    &BTreeSet::new(),
                    &BTreeSet::new(),
                    location,
                    origin,
                    errors,
                );
            }
        }
        Operation::PrintString { value }
        | Operation::Utf8ErrorOffset { source: value }
        | Operation::StreamWriteBytes { source: value, .. }
        | Operation::StringCopyBytes { source: value } => {
            if !state.loans.contains(value) {
                errors.push(error(
                    VerifyErrorKind::LoanInactive { loan: *value },
                    location,
                    origin,
                ));
            }
        }
        Operation::StructuralEqual(loans) => {
            for loan in loans.iter().filter(|loan| !state.loans.contains(loan)) {
                errors.push(error(
                    VerifyErrorKind::LoanInactive { loan: *loan },
                    location.clone(),
                    origin,
                ));
            }
        }
        _ => unreachable!("dispatched only String ownership operations"),
    }
}

#[allow(clippy::too_many_arguments)]
fn require_string_view(
    module: &Module,
    function: &Function,
    operand: EntityId,
    aliases: &AliasRoots,
    state: &BlockState,
    location: VerifyLocation,
    origin: &Origin,
    errors: &mut Vec<VerifyError>,
) {
    match operand {
        EntityId::Value(value) => {
            let value_ok = require_value(
                module,
                function,
                value,
                state,
                location.clone(),
                origin,
                errors,
            );
            let exclusive_conflict =
                value_ok && has_exclusive_value_loan(function, value, aliases, state);
            if matches!(
                lang_codegen_kernel::string_ownership_operand::check_string_value_operand(
                    value_ok,
                    exclusive_conflict,
                ),
                lang_codegen_kernel::string_ownership_operand::StringViewVerdict::OwnerLoanConflict
            ) {
                errors.push(error(
                    VerifyErrorKind::OwnerLoanConflict { value },
                    location,
                    origin,
                ));
            }
        }
        EntityId::Loan(loan) => {
            if matches!(
                lang_codegen_kernel::string_ownership_operand::check_string_loan_operand(
                    state.loans.contains(&loan),
                ),
                lang_codegen_kernel::string_ownership_operand::StringViewVerdict::LoanInactive
            ) {
                errors.push(error(
                    VerifyErrorKind::LoanInactive { loan },
                    location,
                    origin,
                ));
            }
        }
        EntityId::Place(_) => unreachable!("operation contract rejects String place views"),
    }
}
