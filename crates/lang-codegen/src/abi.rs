//! Backend-independent physical boundary policy for existing KovenNative SSA calls.

use crate::ssa::model::{EntityId, EntityType, Function, LoanId, SsaTypeId, ValueId};

/// The semantic entity and its single physical slot. A loan-address slot does not
/// confer, replace, or infer any ownership/borrow authority.
#[derive(Clone, Copy)]
pub(crate) enum ParamAbi {
    Value { entity: ValueId, ty: SsaTypeId },
    LoanAddress { entity: LoanId },
}

#[derive(Clone, Copy)]
pub(crate) enum ResultAbi {
    Void,
    Value(SsaTypeId),
    BorrowAddress,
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
    /// Borrow-return origin belongs to the SSA contract, not the physical plan.
    pub(crate) fn koven_native(function: &Function) -> Result<Self, FnAbiError> {
        let entry = function.blocks.first().ok_or(FnAbiError::MissingEntry)?;
        let parameters = entry
            .parameters
            .iter()
            .map(|&id| match id {
                EntityId::Value(entity) => match function.entity(id).map(|data| data.ty) {
                    Some(EntityType::Value(ty)) => Ok(ParamAbi::Value { entity, ty }),
                    _ => Err(FnAbiError::MissingValueType),
                },
                EntityId::Loan(entity) => Ok(ParamAbi::LoanAddress { entity }),
                EntityId::Place(_) => Err(FnAbiError::PlaceParameter),
            })
            .collect::<Result<_, _>>()?;
        let result = if function.borrow_return.is_some() {
            ResultAbi::BorrowAddress
        } else {
            match function.return_types.as_slice() {
                [] => ResultAbi::Void,
                [ty] => ResultAbi::Value(*ty),
                _ => return Err(FnAbiError::MultipleResults),
            }
        };
        Ok(Self { parameters, result })
    }
}
