//! Closed two-level complementary custody; the ordinary column fields keep
//! their original meaning (the inner split and real lexical return).
use super::*;
use crate::{name_resolution::SourceUnitId, type_checking::UnitStatementId};

/// Dedicated third-sibling payload, sealed by the actual joint guarded planner.
/// Its sole consumer is the exact guarded four-user-source resource route.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PreparedGuardedThirdSibling {
    pub(in crate::ownership_checking::compilation_unit) root: UnitSymbolId,
    pub(in crate::ownership_checking::compilation_unit) formation: UnitExpressionId,
    pub(in crate::ownership_checking::compilation_unit) origin: Span,
    pub(in crate::ownership_checking::compilation_unit) call: UnitExpressionId,
    pub(in crate::ownership_checking::compilation_unit) argument: UnitExpressionId,
    pub(in crate::ownership_checking::compilation_unit) callee: UnitCallableTarget,
    pub(in crate::ownership_checking::compilation_unit) sibling: SourceUnitId,
    pub(in crate::ownership_checking::compilation_unit) arm: UnitStatementId,
    pub(in crate::ownership_checking::compilation_unit) rank: usize,
    pub(in crate::ownership_checking::compilation_unit) inner_arms: [UnitStatementId; 2],
    pub(in crate::ownership_checking::compilation_unit) output_argument: UnitExpressionId,
}

impl PreparedGuardedThirdSibling {
    /// Source-qualified third owner and its formation/marker.
    pub fn birth(&self) -> (UnitSymbolId, UnitExpressionId, Span) {
        (self.root, self.formation, self.origin)
    }
    /// Exact outer false-arm consuming call and its resolved sibling source.
    pub fn delivery(
        &self,
    ) -> (
        UnitStatementId,
        UnitExpressionId,
        UnitExpressionId,
        UnitCallableTarget,
        SourceUnitId,
    ) {
        (
            self.arm,
            self.call,
            self.argument,
            self.callee,
            self.sibling,
        )
    }
    /// Exact inner arms and output argument qualified by the original source.
    pub(in crate::ownership_checking) fn source_boundary(
        &self,
    ) -> ([UnitStatementId; 2], UnitExpressionId) {
        (self.inner_arms, self.output_argument)
    }
    /// Original lexical ordinal; for the third guarded column exactly three.
    pub fn rank(&self) -> usize {
        self.rank
    }
}

/// Qualified, jointly observed outer guard and three original owner formations.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PreparedGuardedComplementaryResource {
    pub(in crate::ownership_checking::compilation_unit) third: Option<PreparedGuardedThirdSibling>,
    pub(in crate::ownership_checking::compilation_unit) outer_marker: UnitOwnershipDeferredFact,
    pub(in crate::ownership_checking::compilation_unit) conditions: [UnitExpressionId; 2],
    pub(in crate::ownership_checking::compilation_unit) selectors: [UnitSymbolId; 2],
    pub(in crate::ownership_checking::compilation_unit) formations: [UnitExpressionId; 3],
    pub(in crate::ownership_checking::compilation_unit) roots: [UnitSymbolId; 3],
    pub(in crate::ownership_checking::compilation_unit) origins: [Span; 3],
    pub(in crate::ownership_checking::compilation_unit) output: UnitExpressionId,
    pub(in crate::ownership_checking::compilation_unit) false_arm: Option<UnitStatementId>,
    pub(in crate::ownership_checking::compilation_unit) false_local:
        Option<(UnitSymbolId, UnitExpressionId, Span, UnitExpressionId)>,
}

impl PreparedGuardedComplementaryResource {
    /// Optional sealed third sibling, for the dedicated four-source route.
    pub fn third_sibling(&self) -> Option<&PreparedGuardedThirdSibling> {
        self.third.as_ref()
    }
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

    /// The explicit false arm, if authored. No additional carrier column.
    pub fn false_arm(&self) -> Option<UnitStatementId> {
        self.false_arm
    }
    /// Source-qualified branch-local root, construction, marker and literal output.
    /// The lexical drop remains an ordinary checked drop at the false arm exit.
    pub fn false_local(&self) -> Option<(UnitSymbolId, UnitExpressionId, Span, UnitExpressionId)> {
        self.false_local
    }

    pub(super) fn validates<'a>(
        &self,
        proof: &PreparedPartialResource,
        typed: &CompilationUnitTypes,
        construction: impl Fn(
            UnitExpressionId,
        ) -> Option<&'a crate::type_checking::UnitConstructionDescriptor>,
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
        if let Some(third) = self.third {
            let UnitCallableTarget::Declaration(target) = third.callee else {
                return false;
            };
            let [yes, no] = third.inner_arms;
            if third.rank != 3
                || self.false_arm != Some(third.arm)
                || self.false_local.is_some()
                || third.root.source_unit() != source
                || self.roots.contains(&third.root)
                || self.selectors.contains(&third.root)
                || third.origin.source_id() != self.origins[0].source_id()
                || self.origins[2].end() > third.origin.start()
                || typed.symbol_type(third.root) != Some(proof.resource)
                || third.sibling == source
                || [first_target,second_target].contains(&target)
                || [yes,no,third.arm].iter().enumerate().any(|(i, id)| {
                    id.source_unit() != source || [yes,no,third.arm][..i].contains(id)
                })
                || [third.formation,third.call,third.argument,third.output_argument]
                    .iter().enumerate().any(|(i,id)| id.source_unit() != source
                        || expressions.contains(id)
                        || [third.formation,third.call,third.argument,third.output_argument][..i].contains(id))
                || construction(third.formation).is_none_or(|row| row.expression()!=third.formation || row.result_type()!=proof.resource)
                || typed.expression_type(third.argument) != Some(proof.resource)
                || typed.call(third.call).is_none_or(|row| {
                    row.expression()!=third.call || row.target()!=UnitCallTarget::Declaration(target)
                        || row.receiver().is_some() || row.aborts()
                        || Some(row.return_type()) != typed.types().builtin(BuiltinType::Unit)
                        || !matches!(row.arguments(), [arg] if arg.mode()==ParameterMode::Value && arg.parameter_type()==proof.resource
                            && arg.argument_index()==0 && arg.parameter_index()==0 && !arg.crosses_thread())
                })
            {
                return false;
            }
        }
        if self.false_arm.is_some_and(|id| id.source_unit() != source) {
            return false;
        }
        if let Some((root, formation, origin, output)) = self.false_local
            && (self.false_arm.is_none()
                || root.source_unit() != source
                || self.roots.contains(&root)
                || self.selectors.contains(&root)
                || typed.symbol_type(root) != Some(proof.resource)
                || origin.source_id() != self.origins[0].source_id()
                || formation == output
                || [formation, output]
                    .iter()
                    .any(|id| id.source_unit() != source || expressions.contains(id))
                || construction(formation).is_none_or(|row| {
                    row.expression() != formation || row.result_type() != proof.resource
                })
                || typed.call(output).is_none_or(|row| {
                    !row.prints_line()
                        || row.aborts()
                        || row.receiver().is_some()
                        || Some(row.return_type()) != typed.types().builtin(BuiltinType::Unit)
                }))
        {
            return false;
        }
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
                construction(*id).is_some_and(|row| {
                    row.expression() == *id && row.result_type() == proof.resource
                })
            })
            && ordinary.target() == UnitDropTarget::Named(self.roots[1])
            && ordinary.value_origin() == self.origins[1]
            && ordinary.point() == UnitDropPoint::ControlTransfer(proof.returned)
            && !ordinary.is_conditional_temporary()
            && proof.absent_arm == 0
            && proof.preceding == if self.third.is_some() { 3 } else { 2 }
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
