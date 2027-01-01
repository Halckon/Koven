use crate::ssa::{
    model::*,
    verify::{VerifyError, VerifyErrorKind, VerifyLocation},
};

pub(in crate::ssa) fn parameter(function: &Function) -> Option<(LoanId, SsaTypeId)> {
    let index = function.borrow_return?;
    if let Some(receiver) = function.receiver
        && (index != 0
            || !matches!(
                receiver,
                EntityType::Loan {
                    kind: LoanKind::Shared,
                    ..
                }
            ))
    {
        return None;
    }
    if !function.blocks.first()?.parameters.iter().all(|entity| {
        matches!(
            function.entity(*entity).map(|data| data.ty),
            Some(
                EntityType::Value(_)
                    | EntityType::Loan {
                        kind: LoanKind::Shared,
                        ..
                    }
            )
        )
    }) && !exact_non_source_inout(function)
    {
        return None;
    }
    let [target] = function.return_types.as_slice() else {
        return None;
    };
    let entity = *function.blocks.first()?.parameters.get(index)?;
    let EntityId::Loan(loan) = entity else {
        return None;
    };
    matches!(
        function.entity(entity)?.ty,
        EntityType::Loan {
            kind: LoanKind::Shared,
            ..
        }
    )
    .then_some((loan, *target))
}

/// The only added physical parameter shape is an identity return from an
/// incoming Shared loan with a distinct unused Exclusive auxiliary.  Keep
/// ordinary Borrow/Value signatures unchanged; no writable-source permit.
fn exact_non_source_inout(function: &Function) -> bool {
    let ([block], [target]) = (function.blocks.as_slice(), function.return_types.as_slice()) else {
        return false;
    };
    let [EntityId::Loan(source), EntityId::Loan(aux)] = block.parameters.as_slice() else {
        return false;
    };
    source != aux
        && function.borrow_return == Some(0)
        && function.receiver.is_none()
        && function.carrier_return.is_none()
        && function.entry_block() == Some(block.id)
        && function.instructions.is_empty()
        && block.instructions.is_empty()
        && function
            .entity(EntityId::Loan(*source))
            .is_some_and(|data| {
                data.ty
                    == EntityType::Loan {
                        kind: LoanKind::Shared,
                        target: *target,
                    }
            })
        && function.entity(EntityId::Loan(*aux)).is_some_and(|data| {
            data.ty
                == EntityType::Loan {
                    kind: LoanKind::Exclusive,
                    target: *target,
                }
        })
        && matches!(block.terminator.as_ref().map(|term| &term.kind), Some(TerminatorKind::BorrowReturn{loan}) if loan == source)
}

fn result_parameter_type(module: &Module, function: &Function, target: SsaTypeId) -> bool {
    !exact_non_source_inout(function) || module.type_kind(target) == Some(&SsaTypeKind::StringOwner)
}

/// Module-aware result validation keeps the physical narrow lane tied to its
/// concrete StringOwner type rather than to arbitrary equal loan type IDs.
pub(in crate::ssa) fn return_contract_in_module(
    module: &Module,
    function: &Function,
    loan: LoanId,
    block: BlockId,
    origin: &Origin,
    errors: &mut Vec<VerifyError>,
) {
    return_contract(function, loan, block, origin, errors);
    if parameter(function)
        .is_some_and(|(_, target)| !result_parameter_type(module, function, target))
    {
        errors.push(VerifyError {
            kind: VerifyErrorKind::ReturnType { index: 0 },
            location: VerifyLocation::Terminator(block),
            origin: Some(origin.clone()),
        });
    }
}

pub(in crate::ssa) fn call_contract(
    module: &Module,
    function: &Function,
    callee: FunctionId,
    arguments: &[EntityId],
    source: LoanId,
    results: &[EntityType],
) -> bool {
    let Some(callee) = module.function(callee) else {
        return false;
    };
    let Some((_, target)) = parameter(callee) else {
        return false;
    };
    let Some(index) = callee.borrow_return else {
        return false;
    };
    let Some(entry) = callee.blocks.first() else {
        return false;
    };
    result_parameter_type(module, callee, target)
        && arguments.len() == entry.parameters.len()
        && arguments.get(index) == Some(&EntityId::Loan(source))
        && arguments.iter().zip(&entry.parameters).all(|(arg, param)| {
            !matches!(arg, EntityId::Place(_))
                && callee.entity(*param).is_some_and(|parameter| {
                    crate::ssa::verify_operation::is_first_class(
                        module,
                        parameter.ty.semantic_type(),
                    ) && function.entity(*arg).map(|data| data.ty) == Some(parameter.ty)
                })
        })
        && crate::ssa::verify_operation::is_first_class(module, target)
        && results
            == [EntityType::Loan {
                kind: LoanKind::Shared,
                target,
            }]
}

pub(in crate::ssa) fn return_contract(
    function: &Function,
    loan: LoanId,
    block: BlockId,
    origin: &Origin,
    errors: &mut Vec<VerifyError>,
) {
    let valid = parameter(function).is_some_and(|(_, target)| {
        function.entity(EntityId::Loan(loan)).map(|data| data.ty)
            == Some(EntityType::Loan {
                kind: LoanKind::Shared,
                target,
            })
    });
    if !valid {
        errors.push(VerifyError {
            kind: VerifyErrorKind::ReturnType { index: 0 },
            location: VerifyLocation::Terminator(block),
            origin: Some(origin.clone()),
        });
    }
}
