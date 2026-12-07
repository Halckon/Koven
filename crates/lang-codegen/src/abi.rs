//! Backend-independent physical boundary policy for existing KovenNative SSA calls.

use crate::ssa::model::{
    EntityId, EntityType, Function, LoanId, SsaTypeId, TerminatorKind, ValueId,
};

/// The semantic entity and its single physical slot. A loan-address slot does not
/// confer, replace, or infer any ownership/borrow authority.
#[derive(Clone, Copy)]
pub(crate) enum ParamAbi {
    Value { entity: ValueId, ty: SsaTypeId },
    LoanAddress { entity: LoanId },
    ScopedOwner { entity: ValueId, ty: SsaTypeId },
}

#[derive(Clone, Copy)]
pub(crate) enum ResultAbi {
    Void,
    Value(SsaTypeId),
    BorrowAddress {
        source_parameter: usize,
    },
    RangeCarrier {
        ty: SsaTypeId,
        source_parameter: usize,
    },
}

pub(crate) struct FnAbiPlan {
    pub(crate) parameters: Vec<ParamAbi>,
    pub(crate) result: ResultAbi,
}

pub(crate) enum FnAbiError {
    MissingEntry,
    MissingValueType,
    PlaceParameter,
    MultipleResults,
}

impl FnAbiPlan {
    /// Preserve the current KovenNative convention for already verified SSA.
    /// Retain the verifier-owned source ordinal separately from its physical pointer.
    pub(crate) fn koven_native(
        module: &crate::ssa::model::Module,
        function: &Function,
    ) -> Result<Self, FnAbiError> {
        let entry = function.blocks.first().ok_or(FnAbiError::MissingEntry)?;
        let parameters = entry
            .parameters
            .iter()
            .map(|&id| match id {
                EntityId::Value(entity) => match function.entity(id).map(|data| data.ty) {
                    Some(EntityType::Value(ty))
                        if matches!(
                            module.type_kind(ty),
                            Some(crate::ssa::model::SsaTypeKind::ScopedOwningCallable)
                        ) =>
                    {
                        Ok(ParamAbi::ScopedOwner { entity, ty })
                    }
                    Some(EntityType::Value(ty)) => Ok(ParamAbi::Value { entity, ty }),
                    _ => Err(FnAbiError::MissingValueType),
                },
                EntityId::Loan(entity) => Ok(ParamAbi::LoanAddress { entity }),
                EntityId::Place(_) => Err(FnAbiError::PlaceParameter),
            })
            .collect::<Result<_, _>>()?;
        let result = if let Some(source_parameter) = function.borrow_return {
            ResultAbi::BorrowAddress { source_parameter }
        } else if let Some(source_parameter) = function.carrier_return {
            let [ty] = function.return_types.as_slice() else {
                return Err(FnAbiError::MultipleResults);
            };
            ResultAbi::RangeCarrier {
                ty: *ty,
                source_parameter,
            }
        } else {
            match function.return_types.as_slice() {
                [] => ResultAbi::Void,
                [ty] => ResultAbi::Value(*ty),
                _ => return Err(FnAbiError::MultipleResults),
            }
        };
        Ok(Self { parameters, result })
    }

    /// The verifier establishes the lineage of a returning loan, including
    /// derived loans. This binding selects the physical return without requiring
    /// the returned LoanId to be the formal LoanId.
    pub(crate) fn bind_return(&self, terminator: &TerminatorKind) -> Option<ReturnOperand> {
        let abi = match self.result {
            ResultAbi::Void => lang_codegen_kernel::abi_boundary_binding::ReturnAbiKind::Void,
            ResultAbi::Value(_) => lang_codegen_kernel::abi_boundary_binding::ReturnAbiKind::Value,
            ResultAbi::BorrowAddress { .. } => {
                lang_codegen_kernel::abi_boundary_binding::ReturnAbiKind::BorrowAddress
            }
            ResultAbi::RangeCarrier { .. } => {
                lang_codegen_kernel::abi_boundary_binding::ReturnAbiKind::RangeCarrier
            }
        };
        let term = match terminator {
            TerminatorKind::Return { values } if values.is_empty() => {
                lang_codegen_kernel::abi_boundary_binding::TerminatorReturnKind::ReturnEmpty
            }
            TerminatorKind::Return { values } if values.len() == 1 => {
                lang_codegen_kernel::abi_boundary_binding::TerminatorReturnKind::ReturnSingle
            }
            TerminatorKind::Return { .. } => {
                lang_codegen_kernel::abi_boundary_binding::TerminatorReturnKind::ReturnMultiple
            }
            TerminatorKind::RangeReturn { .. } => {
                lang_codegen_kernel::abi_boundary_binding::TerminatorReturnKind::RangeReturn
            }
            TerminatorKind::BorrowReturn { .. } => {
                lang_codegen_kernel::abi_boundary_binding::TerminatorReturnKind::BorrowReturn
            }
            _ => lang_codegen_kernel::abi_boundary_binding::TerminatorReturnKind::Other,
        };
        let bound = lang_codegen_kernel::abi_boundary_binding::bind_return_role(abi, term)?;
        match (bound, terminator) {
            (lang_codegen_kernel::abi_boundary_binding::BoundReturnKind::Void, _) => {
                Some(ReturnOperand::Void)
            }
            (
                lang_codegen_kernel::abi_boundary_binding::BoundReturnKind::Value,
                TerminatorKind::Return { values },
            ) => Some(ReturnOperand::Value(values[0])),
            (
                lang_codegen_kernel::abi_boundary_binding::BoundReturnKind::Value,
                TerminatorKind::RangeReturn { view, .. },
            ) => Some(ReturnOperand::Value(*view)),
            (
                lang_codegen_kernel::abi_boundary_binding::BoundReturnKind::BorrowAddress,
                TerminatorKind::BorrowReturn { loan },
            ) => Some(ReturnOperand::BorrowAddress(*loan)),
            _ => None,
        }
    }
}

pub(crate) enum ReturnOperand {
    Void,
    Value(ValueId),
    BorrowAddress(LoanId),
}

/// A binding to the caller's real operands. SSA verification remains authoritative
/// for their types, liveness and provenance; this plan checks only boundary shape
/// and preserves the verified source slot rather than rediscovering it from layout.
pub(crate) struct CallSitePlan<'a> {
    parameters: &'a [ParamAbi],
    arguments: &'a [EntityId],
    pub(crate) result: CallResult,
}

pub(crate) enum CallResult {
    Void,
    Value(ValueId),
    BorrowAddress(LoanId),
}

pub(crate) enum CallAbiError {
    Arity,
    ArgumentRole,
    ResultRole,
    MultipleResults,
    BorrowSource,
}

pub(crate) enum ArgumentAbi {
    Value(ValueId),
    LoanAddress(LoanId),
    ScopedOwner { entity: ValueId, ty: SsaTypeId },
}

impl<'a> CallSitePlan<'a> {
    pub(crate) fn direct(
        callee: &'a FnAbiPlan,
        arguments: &'a [EntityId],
        results: &[ValueId],
    ) -> Result<Self, CallAbiError> {
        let shape = match callee.result {
            ResultAbi::Void => lang_codegen_kernel::call_abi_arity::CalleeResultShape::Void,
            ResultAbi::Value(_) => lang_codegen_kernel::call_abi_arity::CalleeResultShape::Value,
            ResultAbi::BorrowAddress { .. } => {
                lang_codegen_kernel::call_abi_arity::CalleeResultShape::BorrowAddress
            }
            ResultAbi::RangeCarrier { .. } => {
                lang_codegen_kernel::call_abi_arity::CalleeResultShape::RangeCarrier
            }
        };
        let result = match lang_codegen_kernel::call_abi_arity::check_direct_result_binding(
            shape,
            results.len(),
        ) {
            lang_codegen_kernel::call_abi_arity::DirectResultBindingCheck::OkVoid => {
                CallResult::Void
            }
            lang_codegen_kernel::call_abi_arity::DirectResultBindingCheck::OkValue => {
                CallResult::Value(results[0])
            }
            lang_codegen_kernel::call_abi_arity::DirectResultBindingCheck::MultipleResults => {
                return Err(CallAbiError::MultipleResults);
            }
            lang_codegen_kernel::call_abi_arity::DirectResultBindingCheck::ResultRoleMismatch => {
                return Err(CallAbiError::ResultRole);
            }
        };
        Self::bind(callee, arguments, result)
    }

    pub(crate) fn borrow(
        callee: &'a FnAbiPlan,
        arguments: &'a [EntityId],
        source: LoanId,
        result: LoanId,
    ) -> Result<Self, CallAbiError> {
        let ResultAbi::BorrowAddress { source_parameter } = callee.result else {
            return Err(CallAbiError::ResultRole);
        };
        Self::from_source(
            callee,
            arguments,
            source_parameter,
            source,
            CallResult::BorrowAddress(result),
        )
    }

    pub(crate) fn range(
        callee: &'a FnAbiPlan,
        arguments: &'a [EntityId],
        source: LoanId,
        view: ValueId,
    ) -> Result<Self, CallAbiError> {
        let ResultAbi::RangeCarrier {
            source_parameter, ..
        } = callee.result
        else {
            return Err(CallAbiError::ResultRole);
        };
        Self::from_source(
            callee,
            arguments,
            source_parameter,
            source,
            CallResult::Value(view),
        )
    }

    fn from_source(
        callee: &'a FnAbiPlan,
        arguments: &'a [EntityId],
        source_parameter: usize,
        source: LoanId,
        result: CallResult,
    ) -> Result<Self, CallAbiError> {
        let param_is_loan = matches!(
            callee.parameters.get(source_parameter),
            Some(ParamAbi::LoanAddress { .. })
        );
        let arg_matches = arguments.get(source_parameter) == Some(&EntityId::Loan(source));
        if !lang_codegen_kernel::call_abi_arity::is_valid_borrow_source_slot(
            source_parameter,
            callee.parameters.len(),
            param_is_loan,
            arg_matches,
        ) {
            return Err(CallAbiError::BorrowSource);
        }
        Self::bind(callee, arguments, result)
    }

    fn bind(
        callee: &'a FnAbiPlan,
        arguments: &'a [EntityId],
        result: CallResult,
    ) -> Result<Self, CallAbiError> {
        if !lang_codegen_kernel::call_abi_arity::check_call_arity(
            callee.parameters.len(),
            arguments.len(),
        ) {
            return Err(CallAbiError::Arity);
        }
        Ok(Self {
            parameters: &callee.parameters,
            arguments,
            result,
        })
    }

    // Lowering checks the representation role in the same pass that reads each
    // operand. There is no descriptor clone or preliminary argument scan.
    pub(crate) fn operands(&self) -> impl Iterator<Item = Result<ArgumentAbi, CallAbiError>> + '_ {
        self.parameters
            .iter()
            .zip(self.arguments)
            .map(|(parameter, argument)| {
                let param_role = match parameter {
                    ParamAbi::Value { .. } => {
                        lang_codegen_kernel::abi_boundary_binding::ParamRoleKind::Value
                    }
                    ParamAbi::LoanAddress { .. } => {
                        lang_codegen_kernel::abi_boundary_binding::ParamRoleKind::LoanAddress
                    }
                    ParamAbi::ScopedOwner { .. } => {
                        lang_codegen_kernel::abi_boundary_binding::ParamRoleKind::ScopedOwner
                    }
                };
                let arg_role = match argument {
                    EntityId::Value(_) => {
                        lang_codegen_kernel::abi_boundary_binding::ArgEntityKind::Value
                    }
                    EntityId::Loan(_) => {
                        lang_codegen_kernel::abi_boundary_binding::ArgEntityKind::Loan
                    }
                    EntityId::Place(_) => {
                        lang_codegen_kernel::abi_boundary_binding::ArgEntityKind::Place
                    }
                };
                let bound = lang_codegen_kernel::abi_boundary_binding::bind_argument_role(
                    param_role, arg_role,
                )
                .ok_or(CallAbiError::ArgumentRole)?;
                match (bound, parameter, argument) {
                    (
                        lang_codegen_kernel::abi_boundary_binding::BoundArgKind::Value,
                        _,
                        EntityId::Value(value),
                    ) => Ok(ArgumentAbi::Value(*value)),
                    (
                        lang_codegen_kernel::abi_boundary_binding::BoundArgKind::LoanAddress,
                        _,
                        EntityId::Loan(loan),
                    ) => Ok(ArgumentAbi::LoanAddress(*loan)),
                    (
                        lang_codegen_kernel::abi_boundary_binding::BoundArgKind::ScopedOwner,
                        ParamAbi::ScopedOwner { ty, .. },
                        EntityId::Value(entity),
                    ) => Ok(ArgumentAbi::ScopedOwner {
                        entity: *entity,
                        ty: *ty,
                    }),
                    _ => Err(CallAbiError::ArgumentRole),
                }
            })
    }
}
