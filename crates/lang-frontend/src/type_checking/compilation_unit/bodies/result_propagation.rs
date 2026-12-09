//! Facts for a validated postfix Result propagation expression.
use super::CompilationUnitTypes;
use crate::{
    name_resolution::UnitSymbolId,
    type_checking::{UnitExpressionId, UnitTypeId},
};

/// Validated carriers and payload identities for one postfix `?` site.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct UnitResultPropagationDescriptor {
    pub(crate) operand: UnitExpressionId,
    pub(crate) operand_carrier: UnitTypeId,
    pub(crate) return_carrier: UnitTypeId,
    pub(crate) success_type: UnitTypeId,
    pub(crate) success_case: UnitSymbolId,
    pub(crate) success_field: UnitSymbolId,
    pub(crate) error_type: UnitTypeId,
    pub(crate) error_case: UnitSymbolId,
    pub(crate) error_field: UnitSymbolId,
}

impl UnitResultPropagationDescriptor {
    /// Source-qualified identity of the single operand evaluation.
    #[must_use]
    pub const fn operand(self) -> UnitExpressionId {
        self.operand
    }

    /// Trusted Result type of the operand.
    #[must_use]
    pub const fn operand_carrier(self) -> UnitTypeId {
        self.operand_carrier
    }

    /// Trusted Result return type of the nearest callable.
    #[must_use]
    pub const fn return_carrier(self) -> UnitTypeId {
        self.return_carrier
    }

    /// Type yielded on the Ok edge.
    #[must_use]
    pub const fn success_type(self) -> UnitTypeId {
        self.success_type
    }

    /// Type symbol of the standard Ok case used in the tag check.
    #[must_use]
    pub const fn success_case(self) -> UnitSymbolId {
        self.success_case
    }

    /// Declaration identity of the sole success field on that case.
    #[must_use]
    pub const fn success_field(self) -> UnitSymbolId {
        self.success_field
    }

    /// Exact error payload type shared by both carriers.
    #[must_use]
    pub const fn error_type(self) -> UnitTypeId {
        self.error_type
    }

    /// Type symbol of the standard Err case in both carriers.
    #[must_use]
    pub const fn error_case(self) -> UnitSymbolId {
        self.error_case
    }

    /// Declaration identity of the sole error field on that case.
    #[must_use]
    pub const fn error_field(self) -> UnitSymbolId {
        self.error_field
    }
}

impl CompilationUnitTypes {
    /// Return the checked propagation fact for this source site.
    #[must_use]
    pub fn result_propagation(
        &self,
        expression: UnitExpressionId,
    ) -> Option<UnitResultPropagationDescriptor> {
        self.result_propagations.get(&expression).copied()
    }
}
