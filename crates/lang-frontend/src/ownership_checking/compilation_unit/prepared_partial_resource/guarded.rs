//! Closed two-level complementary custody; the ordinary column fields keep
//! their original meaning (the inner split and real lexical return).
use super::*;

/// Qualified, jointly observed outer guard and three original owner formations.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PreparedGuardedComplementaryResource {
    pub(in crate::ownership_checking::compilation_unit) outer_marker: UnitOwnershipDeferredFact,
    pub(in crate::ownership_checking::compilation_unit) conditions: [UnitExpressionId; 2],
    pub(in crate::ownership_checking::compilation_unit) selectors: [UnitSymbolId; 2],
    pub(in crate::ownership_checking::compilation_unit) formations: [UnitExpressionId; 3],
    pub(in crate::ownership_checking::compilation_unit) roots: [UnitSymbolId; 3],
    pub(in crate::ownership_checking::compilation_unit) origins: [Span; 3],
    pub(in crate::ownership_checking::compilation_unit) output: UnitExpressionId,
}

impl PreparedGuardedComplementaryResource {
    /// Enclosing actual ordinary Boolean split (true executes the inner split).
    pub fn outer(&self) -> UnitExpressionId {
        self.outer_marker.expression()
    }
    /// Actual outer and inner condition expressions, in that order.
    pub fn conditions(&self) -> [UnitExpressionId; 2] {
        self.conditions
    }
    /// Independent original Boolean parameters used by the two conditions.
    pub fn selectors(&self) -> [UnitSymbolId; 2] {
        self.selectors
    }
    /// Three authentic construction expressions in declaration order.
    pub fn formations(&self) -> [UnitExpressionId; 3] {
        self.formations
    }
    /// First conditional root, ordinary sentinel, second conditional root.
    pub fn roots(&self) -> [UnitSymbolId; 3] {
        self.roots
    }
    /// Actual original binding origins, in declaration order.
    pub fn origins(&self) -> [Span; 3] {
        self.origins
    }
    /// Actual common literal output after the two joins and before return.
    pub fn output(&self) -> UnitExpressionId {
        self.output
    }

    pub(super) fn validates(
        &self,
        proof: &PreparedPartialResource,
        typed: &CompilationUnitTypes,
    ) -> bool {
        let Some(column) = proof.additional else {
            return false;
        };
        let [ordinary] = proof.ordinary.as_slice() else {
            return false;
        };
        let source = proof.control.source_unit();
        let expressions = [
            proof.control,
            self.outer(),
            self.conditions[0],
            self.conditions[1],
            self.formations[0],
            self.formations[1],
            self.formations[2],
            proof.call,
            proof.argument,
            column.call,
            column.argument,
            self.output,
            proof.returned,
        ];
        let boolean = typed.types().builtin(BuiltinType::Boolean);
        let UnitCallableTarget::Declaration(first_target) = proof.callee else {
            return false;
        };
        let UnitCallableTarget::Declaration(second_target) = column.callee else {
            return false;
        };
        self.outer_marker.reason() == OwnershipDeferredReason::ResourceLifetime
            && expressions
                .iter()
                .enumerate()
                .all(|(i, id)| id.source_unit() == source && !expressions[..i].contains(id))
            && self.selectors[0] != self.selectors[1]
            && self.selectors.iter().all(|symbol| {
                symbol.source_unit() == source
                    && typed.symbol_type(*symbol) == boolean
                    && !self.roots.contains(symbol)
            })
            && self
                .conditions
                .iter()
                .all(|id| typed.expression_type(*id) == boolean)
            && self.roots[0] == proof.root
            && self.roots[2] == column.root
            && self.roots.iter().enumerate().all(|(i, root)| {
                root.source_unit() == source
                    && !self.roots[..i].contains(root)
                    && typed.symbol_type(*root) == Some(proof.resource)
            })
            && self.origins[0] == proof.original
            && self.origins[2] == column.original
            && self.origins.windows(2).all(|pair| {
                pair[0].source_id() == pair[1].source_id() && pair[0].end() <= pair[1].start()
            })
            && self.formations.iter().all(|id| {
                typed
                    .construction(*id)
                    .is_some_and(|row| row.result_type() == proof.resource)
            })
            && ordinary.target() == UnitDropTarget::Named(self.roots[1])
            && ordinary.value_origin() == self.origins[1]
            && ordinary.point() == UnitDropPoint::ControlTransfer(proof.returned)
            && !ordinary.is_conditional_temporary()
            && proof.absent_arm == 0
            && proof.preceding == 2
            && column.opposite
            && column.rank == 0
            && column.resource == proof.resource
            && first_target != second_target
            && column.split.is_none()
            && column.propagation.is_none()
            && column.error_drop.is_none()
            && proof.reinit.is_none()
            && proof.early.is_none()
            && proof.propagation.is_none()
            && proof.propagation_drops.is_empty()
            && proof.late_peer_closes.is_none()
            && proof.third_acquisition.is_none()
            && proof.acquisitions.is_none()
            && proof.inter_acquisition_drop.is_none()
            && proof.suffix_errors.is_none()
            && typed.call(self.output).is_some_and(|call| {
                call.prints_line()
                    && !call.aborts()
                    && call.receiver().is_none()
                    && Some(call.return_type()) == typed.types().builtin(BuiltinType::Unit)
            })
    }
}
