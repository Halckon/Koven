//! Read-only closure and call facts feeding local ownership dataflow.
use super::{
    Transferability, UnitCallArgumentOwnershipContract, UnitCallReceiverOwnershipContract,
    UnitClosureCaptureDescriptor, UnitClosureDescriptor,
};

pub(in crate::ownership_checking::compilation_unit) struct ClosureInputs<'a> {
    pub(super) captures: &'a [UnitClosureCaptureDescriptor],
    pub(super) closures: &'a [UnitClosureDescriptor],
    pub(super) transferabilities: &'a [Transferability],
}

pub(in crate::ownership_checking::compilation_unit) struct CallInputs<'a> {
    pub(super) arguments: &'a [UnitCallArgumentOwnershipContract],
    pub(super) receivers: &'a [UnitCallReceiverOwnershipContract],
}

impl<'a> CallInputs<'a> {
    pub(in crate::ownership_checking::compilation_unit) const fn new(
        arguments: &'a [UnitCallArgumentOwnershipContract],
        receivers: &'a [UnitCallReceiverOwnershipContract],
    ) -> Self {
        Self {
            arguments,
            receivers,
        }
    }
}

impl<'a> ClosureInputs<'a> {
    pub(in crate::ownership_checking::compilation_unit) const fn new(
        captures: &'a [UnitClosureCaptureDescriptor],
        closures: &'a [UnitClosureDescriptor],
        transferabilities: &'a [Transferability],
    ) -> Self {
        Self {
            captures,
            closures,
            transferabilities,
        }
    }
}
