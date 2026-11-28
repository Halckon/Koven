//! Original nested Range source transport, sealed after lexical retirement and owner take.
use crate::{
    name_resolution::UnitSymbolId,
    ownership_checking::{BorrowSourceLoan, UnitDropPoint},
    type_checking::UnitExpressionId,
};

/// Validated provenance and cleanup cut for exactly two nested shared List providers.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NestedRangeBinding {
    root: UnitSymbolId,
    source_chain: [BorrowSourceLoan<UnitExpressionId>; 3],
    end: UnitDropPoint,
    consumed_operand: UnitExpressionId,
}

impl NestedRangeBinding {
    pub(in crate::ownership_checking::compilation_unit) fn new(
        binding: UnitSymbolId,
        root: UnitSymbolId,
        source_chain: [BorrowSourceLoan<UnitExpressionId>; 3],
        end: UnitDropPoint,
        consumed_operand: UnitExpressionId,
    ) -> Option<Self> {
        let [carrier, second, first] = source_chain;
        let source = binding.source_unit();
        let UnitDropPoint::AfterStatement(end_statement) = end else {
            return None;
        };
        (root != binding
            && root.source_unit() == source
            && end_statement.source_unit() == source
            && consumed_operand.source_unit() == source
            && [carrier, second, first].iter().all(|link| {
                link.call().source_unit() == source && link.argument().source_unit() == source
            })
            && carrier.argument() == second.call()
            && second.argument() == first.call()
            && carrier.call() != first.call()
            && carrier.call() != second.call()
            && first.call() != second.call()
            && first.argument() != consumed_operand)
            .then_some(Self {
                root,
                source_chain,
                end,
                consumed_operand,
            })
    }

    /// Original owned List binding.
    pub const fn root(&self) -> UnitSymbolId {
        self.root
    }
    /// Carrier → second → first in retirement order; each link has its exact original operand.
    pub const fn source_chain(&self) -> [BorrowSourceLoan<UnitExpressionId>; 3] {
        self.source_chain
    }
    /// Actual lexical Range binding end (not the earlier synchronous call return).
    pub const fn end(&self) -> UnitDropPoint {
        self.end
    }
    /// Actual subsequent owning use of the same original List.
    pub const fn consumed_operand(&self) -> UnitExpressionId {
        self.consumed_operand
    }
}
