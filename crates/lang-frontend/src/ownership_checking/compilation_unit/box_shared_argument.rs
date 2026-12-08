//! Exact checked Box argument proof; recovery observations are not lowering capabilities.
use crate::{
    name_resolution::DeclarationId,
    type_checking::{UnitExpressionId, UnitTypeId},
};

use super::{CompilationUnitOwnership, UnitOwnershipPlace};
use crate::type_checking::CompilationUnitTypes;

/// A checked shared borrow of a Box handle on an exact call's normal edge.
/// The payload itself is not a named storage place.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UnitBoxSharedArgumentFact {
    pub(super) call: UnitExpressionId,
    pub(super) argument: UnitExpressionId,
    pub(super) receiver: UnitExpressionId,
    pub(super) declaration: DeclarationId,
    pub(super) payload: UnitTypeId,
    pub(super) backing: UnitOwnershipPlace,
    pub(in crate::ownership_checking) ordinary: bool,
}

impl UnitBoxSharedArgumentFact {
    /// The exact call owning this shared argument loan.
    #[must_use]
    pub fn call(&self) -> UnitExpressionId {
        self.call
    }

    /// The actual payload expression passed by borrow.
    #[must_use]
    pub fn argument(&self) -> UnitExpressionId {
        self.argument
    }

    /// The payload projection’s Box receiver.
    #[must_use]
    pub fn receiver(&self) -> UnitExpressionId {
        self.receiver
    }

    /// The resolved ordinary callee declaration.
    #[must_use]
    pub fn declaration(&self) -> DeclarationId {
        self.declaration
    }

    /// The checked payload type.
    #[must_use]
    pub fn payload(&self) -> UnitTypeId {
        self.payload
    }

    /// The shared backing field place kept live by the call.
    #[must_use]
    pub fn backing(&self) -> &UnitOwnershipPlace {
        &self.backing
    }
}

impl CompilationUnitOwnership {
    pub(in crate::ownership_checking) fn published_box_shared_argument(
        &self,
        call: UnitExpressionId,
    ) -> Option<&UnitBoxSharedArgumentFact> {
        self.box_shared_arguments
            .get(&call)?
            .as_ref()
            .filter(|fact| fact.ordinary)
    }

    /// Read-only proof staging for an exact checked Box argument. This API
    /// intentionally does not implement `UnitLoweringFacts` or final admission.
    #[must_use]
    pub fn observed_box_shared_argument(
        &self,
        typed: &CompilationUnitTypes,
        call: UnitExpressionId,
    ) -> Option<&UnitBoxSharedArgumentFact> {
        if !self.matches_raw_types(typed) || !self.diagnostics.is_empty() {
            return None;
        }
        let (declaration, argument) = typed.deferred_box_shared_call(call)?;
        let (receiver, payload) = typed.deferred_box_payload_read(argument)?;
        let fact = self.box_shared_arguments.get(&call)?.as_ref()?;
        (fact.declaration() == declaration
            && fact.argument() == argument
            && fact.receiver() == receiver
            && fact.payload() == payload)
            .then_some(fact)
    }
}
