//! Internal prepared resource proof. Not exposed through lowering facts until consumed.
use super::{
    CompilationUnitTypes, DeclarationId, Span, UnitDropFact, UnitDropPoint, UnitDropTarget,
    UnitExpressionId, UnitItemId, UnitOwnershipDeferredFact, UnitSymbolId, UnitTypeId,
};
use crate::{
    ownership_checking::OwnershipDeferredReason,
    type_checking::{
        BuiltinType, Copyability, NominalKind, ParameterMode, UnitCallReceiverOrigin,
        UnitCallTarget, UnitCallableTarget, UnitTypeKind,
    },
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
    pub(super) propagation: Option<UnitExpressionId>,
    pub(super) propagation_drop: Option<UnitDropFact>,
    pub(super) early: Option<(UnitExpressionId, UnitDropFact)>,
    pub(super) absent_arm: usize,
    pub(super) additional: Option<PreparedResourceColumn>,
    pub(super) root: UnitSymbolId,
    pub(super) original: Span,
    pub(super) resource: UnitTypeId,
    pub(super) call: UnitExpressionId,
    pub(super) argument: UnitExpressionId,
    pub(super) callee: UnitCallableTarget,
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
    pub fn callee(&self) -> UnitCallableTarget {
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
            .chain(self.propagation_drop.iter())
    }
    /// Second independently authenticated resource, when present.
    pub fn additional_column(&self) -> Option<PreparedResourceColumn> {
        self.additional
    }
    /// First ordinary drop row in the checked exit order, when present.
    pub fn ordinary(&self) -> Option<UnitDropFact> {
        self.ordinary.first().copied()
    }

    /// Exact postfix Result expression causing the consuming arm's early Err edge.
    pub fn propagation(&self) -> Option<UnitExpressionId> {
        self.propagation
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
        let ordinary = match (self.ordinary.as_slice(), self.propagation) {
            ([ordinary], _) => {
                let UnitDropTarget::Named(other) = ordinary.target() else {
                    return false;
                };
                if other.source_unit() != source || other == self.root {
                    return false;
                }
                Some(ordinary)
            }
            ([], Some(_)) => None,
            _ => return false,
        };
        if !match (self.propagation, self.propagation_drop, ordinary) {
            (Some(id), Some(err), Some(normal)) => {
                err.point() == UnitDropPoint::ControlTransfer(id)
                    && !err.is_conditional_temporary()
                    && err.target() == normal.target()
                    && err.value_origin() == normal.value_origin()
            }
            (Some(_), None, None) | (None, None, _) => true,
            _ => false,
        } {
            return false;
        }
        let other = ordinary.map(|row| row.target());
        let Some(descriptor) = typed.call(self.call) else {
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
            && self.absent_arm < 2
            && match self.additional {
                None => self.preceding == usize::from(ordinary.is_some()),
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
                        && Some(UnitDropTarget::Named(column.root)) != other && column.root != self.root && column.root.source_unit() == source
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
            && class.is_some_and(|nominal| {
                nominal.kind() == NominalKind::Class
                    || (nominal.kind() == NominalKind::ValueClass
                        && nominal.type_parameters().is_empty()
                        && ordinary.is_none()
                        && self.reinit.is_none()
                        && self.additional.is_none()
                        && self.early.is_none()
                        && matches!(self.callee, UnitCallableTarget::Symbol(_))
                        && self
                            .propagation
                            .and_then(|id| typed.result_propagation(id))
                            .is_some_and(|row| {
                                Some(row.error_type()) == typed.types().builtin(BuiltinType::Int)
                                    || ordinary_move_only_result_error(typed, row.error_type())
                            }))
            })
            && !descriptor.aborts()
            && match self.callee {
                UnitCallableTarget::Declaration(declaration) => {
                    self.propagation.is_none()
                        && descriptor.target() == UnitCallTarget::Declaration(declaration)
                        && descriptor.receiver().is_none()
                        && matches!(descriptor.arguments(), [parameter]
                            if parameter.mode() == ParameterMode::Value
                                && parameter.parameter_type() == self.resource)
                }
                UnitCallableTarget::Symbol(member) => {
                    self.additional.is_none()
                        && self.early.is_none()
                        && self.reinit.is_none()
                        && descriptor.target() == UnitCallTarget::Symbol(member)
                        && match self.propagation {
                            None => {
                                descriptor.arguments().is_empty()
                                    && Some(descriptor.return_type())
                                        == typed.types().builtin(BuiltinType::Unit)
                            }
                            Some(id) => {
                                id.source_unit() == source
                                    && ![self.call, self.returned, key].contains(&id)
                                    && typed.result_propagation(id).is_some_and(|propagation| {
                                        propagation.operand() == self.call
                                            && propagation.operand_carrier()
                                                == propagation.return_carrier()
                                            && propagation.operand_carrier()
                                                == descriptor.return_type()
                                            && Some(propagation.success_type())
                                                == typed.types().builtin(BuiltinType::Unit)
                                            && (valid_result_receiver_error(
                                                typed,
                                                propagation.error_type(),
                                            ) || (ordinary.is_none()
                                                && ordinary_move_only_result_error(
                                                    typed,
                                                    propagation.error_type(),
                                                )))
                                            && valid_result_receiver_argument(typed, descriptor)
                                    })
                            }
                        }
                        && descriptor.receiver().is_some_and(|receiver| {
                            receiver.origin() == UnitCallReceiverOrigin::Expression(self.argument)
                                && receiver.mode() == ParameterMode::Value
                                && receiver.ty() == self.resource
                                && !receiver.is_qualified_super()
                        })
                }
            }
            && ordinary.is_none_or(|ordinary| {
                ordinary.point() == UnitDropPoint::ControlTransfer(self.returned)
                    && !ordinary.is_conditional_temporary()
                    && ordinary.value_origin().source_id() == self.original.source_id()
            })
            && self.early.is_none_or(|(dispatch, drop)| {
                let Some(ordinary) = ordinary else {
                    return false;
                };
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

// The error edge returns the identical carrier; this admission does not
// extract the error, form a new Result, or widen the move-only payload lane.
pub(super) fn valid_result_receiver_error(typed: &CompilationUnitTypes, error: UnitTypeId) -> bool {
    if Some(error) == typed.types().builtin(BuiltinType::Int) {
        return true;
    }
    let Some(UnitTypeKind::Nominal {
        declaration,
        arguments,
    }) = typed.types().get(error)
    else {
        return false;
    };
    arguments.is_empty()
        && typed
            .signatures()
            .declaration(*declaration)
            .and_then(|signature| signature.nominal())
            .is_some_and(|nominal| {
                nominal.kind() == NominalKind::EnumClass && nominal.type_parameters().is_empty()
            })
        && typed.copyability(error) == Copyability::Copyable
}

// The same trusted Result carrier transfers an ordinary heap error owner.
// Lexical resources remain out of this contract.
pub(super) fn ordinary_move_only_result_error(
    typed: &CompilationUnitTypes,
    error: UnitTypeId,
) -> bool {
    let Some(UnitTypeKind::Nominal {
        declaration,
        arguments,
    }) = typed.types().get(error)
    else {
        return false;
    };
    arguments.is_empty()
        && typed
            .signatures()
            .declaration(*declaration)
            .and_then(|signature| signature.nominal())
            .is_some_and(|nominal| {
                nominal.kind() == NominalKind::Class && nominal.type_parameters().is_empty()
            })
        && typed.copyability(error) == Copyability::MoveOnly
        && typed.is_resource_type(error) == Some(false)
}

pub(super) fn valid_result_receiver_argument(
    typed: &CompilationUnitTypes,
    descriptor: &crate::type_checking::UnitCallDescriptor,
) -> bool {
    match descriptor.arguments() {
        [] => true,
        [argument] => {
            argument.argument_index() == 0
                && argument.parameter_index() == 0
                // Ordinary scalar value parameters are checked in Borrow mode.
                // Boolean is copyable; neither mode lends a resource owner here.
                && matches!(argument.mode(), ParameterMode::Borrow | ParameterMode::Value)
                && !argument.crosses_thread()
                && Some(argument.parameter_type()) == typed.types().builtin(BuiltinType::Boolean)
        }
        _ => false,
    }
}
