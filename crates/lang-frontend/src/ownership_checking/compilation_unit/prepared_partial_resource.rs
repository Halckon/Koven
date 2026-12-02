//! Internal prepared resource proof. Not exposed through lowering facts until consumed.
use super::{
    CompilationUnitTypes, DeclarationId, Span, UnitDropFact, UnitDropPoint, UnitDropTarget,
    UnitExpressionId, UnitItemId, UnitOwnershipDeferredFact, UnitSymbolId, UnitTypeId,
};
use crate::{
    ownership_checking::OwnershipDeferredReason,
    type_checking::{NominalKind, ParameterMode, UnitCallTarget, UnitTypeKind},
};

/// The replacement generation inside one exact nested conditional.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct PreparedResourceReinit {
    pub(super) marker: UnitOwnershipDeferredFact,
    pub(super) replacement_arm: usize,
    pub(super) assignment: UnitExpressionId,
    pub(super) formation: UnitExpressionId,
    pub(super) replacement: Span,
}

/// A second verified owner and transfer in the prepared resource contract.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PreparedResourceColumn {
    pub(crate) root: UnitSymbolId,
    pub(crate) original: Span,
    pub(crate) resource: UnitTypeId,
    pub(crate) call: UnitExpressionId,
    pub(crate) argument: UnitExpressionId,
    pub(crate) callee: DeclarationId,
    pub(crate) rank: usize,
    pub(crate) split: Option<(UnitOwnershipDeferredFact, usize)>,
}

impl PreparedResourceColumn {
    /// Owner binding whose lifetime is tracked.
    pub fn root(&self) -> UnitSymbolId {
        self.root
    }
    /// Type of the tracked resource.
    pub fn resource(&self) -> UnitTypeId {
        self.resource
    }
    /// Actual call that takes ownership on the consuming arm.
    pub fn call(&self) -> UnitExpressionId {
        self.call
    }
    /// Resolved consuming declaration.
    pub fn callee(&self) -> DeclarationId {
        self.callee
    }
    /// Separate actual split and polarity, or use the enclosing primary split.
    pub fn separate_split(&self) -> Option<(UnitExpressionId, usize)> {
        self.split.map(|(marker, arm)| (marker.expression(), arm))
    }
    /// Position in the original lexical cleanup order.
    pub fn rank(&self) -> usize {
        self.rank
    }
}

/// Receipt for a conditionally retained owner at a verified normal exit.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PreparedPartialResource {
    pub(super) callable: UnitItemId,
    pub(super) control: UnitExpressionId,
    pub(super) marker: UnitOwnershipDeferredFact,
    pub(super) reinit: Option<PreparedResourceReinit>,
    pub(super) returned: UnitExpressionId,
    pub(super) early: Option<(UnitExpressionId, UnitDropFact)>,
    pub(super) absent_arm: usize,
    pub(super) additional: Option<PreparedResourceColumn>,
    pub(super) root: UnitSymbolId,
    pub(super) original: Span,
    pub(super) resource: UnitTypeId,
    pub(super) call: UnitExpressionId,
    pub(super) argument: UnitExpressionId,
    pub(super) callee: DeclarationId,
    pub(super) preceding: usize,
    pub(super) ordinary: Vec<UnitDropFact>,
}

impl PreparedPartialResource {
    /// Branch control where the owner paths join.
    pub fn control(&self) -> UnitExpressionId {
        self.control
    }
    /// Exact normal return consuming the prepared cleanup.
    pub fn returned(&self) -> UnitExpressionId {
        self.returned
    }
    /// Index of the arm where the original owner is absent.
    pub fn absent_arm(&self) -> usize {
        self.absent_arm
    }
    /// Owner binding whose lifetime is tracked.
    pub fn root(&self) -> UnitSymbolId {
        self.root
    }
    /// Type of the tracked resource.
    pub fn resource(&self) -> UnitTypeId {
        self.resource
    }
    /// Actual call that takes ownership on the consuming arm.
    pub fn call(&self) -> UnitExpressionId {
        self.call
    }
    /// Resolved consuming declaration.
    pub fn callee(&self) -> DeclarationId {
        self.callee
    }
    /// Bounded nested generation: control, branch polarity, assignment, formation.
    pub fn nested_reinit(
        &self,
    ) -> Option<(UnitExpressionId, usize, UnitExpressionId, UnitExpressionId)> {
        let row = self.reinit.as_ref()?;
        Some((
            row.marker.expression(),
            row.replacement_arm,
            row.assignment,
            row.formation,
        ))
    }
    /// Exact post-join dispatch and unrelated-owner row on its early normal return.
    pub fn early_exit(&self) -> Option<(UnitExpressionId, UnitDropFact)> {
        self.early
    }
    pub(super) fn exit_rows(&self) -> impl Iterator<Item = &UnitDropFact> {
        self.ordinary
            .iter()
            .chain(self.early.iter().map(|(_, row)| row))
    }
    /// Second independently authenticated resource, when present.
    pub fn additional_column(&self) -> Option<PreparedResourceColumn> {
        self.additional
    }
    /// First ordinary drop row in the checked exit order.
    pub fn ordinary(&self) -> UnitDropFact {
        self.ordinary[0]
    }

    pub(super) fn markers(&self) -> impl Iterator<Item = UnitOwnershipDeferredFact> + '_ {
        std::iter::once(self.marker)
            .chain(self.reinit.iter().map(|inner| inner.marker))
            .chain(
                self.additional
                    .and_then(|column| column.split.map(|(marker, _)| marker)),
            )
    }

    pub(super) fn validates(&self, key: UnitExpressionId, typed: &CompilationUnitTypes) -> bool {
        let source = key.source_unit();
        let [ordinary] = self.ordinary.as_slice() else {
            return false;
        };
        let UnitDropTarget::Named(other) = ordinary.target() else {
            return false;
        };
        let Some(descriptor) = typed.call(self.call) else {
            return false;
        };
        let [parameter] = descriptor.arguments() else {
            return false;
        };
        let Some(UnitTypeKind::Nominal {
            declaration,
            arguments,
        }) = typed.types().get(self.resource)
        else {
            return false;
        };
        let class = typed
            .signatures()
            .declaration(*declaration)
            .and_then(|item| item.nominal());
        self.control == key
            && self.callable.source_unit() == source
            && self.root.source_unit() == source
            && other.source_unit() == source
            && other != self.root
            && self.absent_arm < 2
            && match self.additional {
                None => self.preceding == 1,
                Some(column) => {
                    let nominal = match typed.types().get(column.resource) {
                        Some(UnitTypeKind::Nominal {
                            declaration,
                            arguments,
                        }) if arguments.is_empty() => typed
                            .signatures()
                            .declaration(*declaration)
                            .and_then(|row| row.nominal()),
                        _ => None,
                    };
                    self.preceding == 2 && column.rank == 0 && self.early.is_none() && self.reinit.is_none()
                        && column.root != other && column.root != self.root && column.root.source_unit() == source
                        && column.split.is_none_or(|(marker, arm)| {
                            let control = marker.expression();
                            arm < 2 && marker.reason() == OwnershipDeferredReason::ResourceLifetime
                                && control.source_unit() == source
                                && ![key, self.returned, self.call, column.call, self.argument, column.argument].contains(&control)
                        })
                        && column.call != self.call && column.argument != self.argument
                        && [column.call, column.argument].into_iter().all(|id| id.source_unit() == source)
                        && column.original.source_id() == self.original.source_id()
                        && column.original != self.original
                        && typed.symbol_type(column.root) == Some(column.resource)
                        && typed.expression_type(column.argument) == Some(column.resource)
                        && typed.is_resource_type(column.resource) == Some(true)
                        && nominal.is_some_and(|row| row.kind() == NominalKind::Class)
                        && typed.call(column.call).is_some_and(|row|
                            row.target() == UnitCallTarget::Declaration(column.callee)
                                && row.receiver().is_none() && !row.aborts()
                                && matches!(row.arguments(), [parameter] if parameter.mode() == ParameterMode::Value
                                    && parameter.parameter_type() == column.resource))
                }
            }
            && [self.returned, self.call, self.argument]
                .into_iter()
                .all(|id| id.source_unit() == source)
            && self.returned != key
            && self.call != key
            && self.argument != self.call
            && typed.symbol_type(self.root) == Some(self.resource)
            && typed.expression_type(self.argument) == Some(self.resource)
            && typed.is_resource_type(self.resource) == Some(true)
            && arguments.is_empty()
            && class.is_some_and(|nominal| nominal.kind() == NominalKind::Class)
            && descriptor.target() == UnitCallTarget::Declaration(self.callee)
            && descriptor.receiver().is_none()
            && !descriptor.aborts()
            && parameter.mode() == ParameterMode::Value
            && parameter.parameter_type() == self.resource
            && ordinary.point() == UnitDropPoint::ControlTransfer(self.returned)
            && !ordinary.is_conditional_temporary()
            && ordinary.value_origin().source_id() == self.original.source_id()
            && self.early.is_none_or(|(dispatch, drop)| {
                let UnitDropPoint::ControlTransfer(early) = drop.point() else {
                    return false;
                };
                self.reinit.as_ref().is_none_or(|inner| {
                    let nested = inner.marker.expression();
                    [nested, inner.assignment, inner.formation]
                        .into_iter()
                        .all(|id| id != dispatch && id != early)
                }) && dispatch.source_unit() == source
                    && early.source_unit() == source
                    && dispatch != key
                    && dispatch != self.returned
                    && early != self.returned
                    && early != dispatch
                    && early != key
                    && drop.target() == ordinary.target()
                    && drop.value_origin() == ordinary.value_origin()
                    && !drop.is_conditional_temporary()
            })
            && self.reinit.as_ref().is_none_or(|inner| {
                let control = inner.marker.expression();
                inner.replacement_arm < 2
                    && inner.marker.reason() == OwnershipDeferredReason::ResourceLifetime
                    && [control, inner.assignment, inner.formation]
                        .into_iter()
                        .all(|id| id.source_unit() == source)
                    && control != key
                    && control != self.returned
                    && control != self.call
                    && inner.assignment != inner.formation
                    && inner.replacement.source_id() == self.original.source_id()
                    && inner.replacement != self.original
                    && typed.assignment(inner.assignment).is_some_and(|row| {
                        row.falls_through()
                            && row.value() == inner.formation
                            && row.target_type() == self.resource
                    })
                    && typed
                        .construction(inner.formation)
                        .is_some_and(|row| row.result_type() == self.resource)
            })
            && self.marker.expression() == key
            && self.marker.reason() == OwnershipDeferredReason::ResourceLifetime
    }
}
