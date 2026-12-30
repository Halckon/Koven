//! Internal prepared resource proof. Not exposed through lowering facts until consumed.
use super::{
    CompilationUnitTypes, Span, UnitDropFact, UnitDropPoint, UnitDropTarget, UnitExpressionId,
    UnitItemId, UnitOwnershipDeferredFact, UnitSymbolId, UnitTypeId,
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
    pub(crate) callee: UnitCallableTarget,
    pub(crate) propagation: Option<UnitExpressionId>,
    pub(crate) error_drop: Option<UnitDropFact>,
    pub(crate) rank: usize,
    pub(crate) split: Option<(UnitOwnershipDeferredFact, usize)>,
    pub(crate) opposite: bool,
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
    pub fn callee(&self) -> UnitCallableTarget {
        self.callee
    }
    /// Second consuming receiver's exact Err edge, if fallible.
    pub fn propagation(&self) -> Option<UnitExpressionId> {
        self.propagation
    }
    /// Second generation released if the first transfer fails.
    pub fn origin(&self) -> Span {
        self.original
    }
    /// Separate actual split and polarity, or use the enclosing primary split.
    pub fn separate_split(&self) -> Option<(UnitExpressionId, usize)> {
        self.split.map(|(marker, arm)| (marker.expression(), arm))
    }
    /// Same source If; the column is consumed on the primary retaining arm.
    pub fn consumes_on_opposite_arm(&self) -> bool {
        self.opposite
    }
    /// Position in the original lexical cleanup order.
    pub fn rank(&self) -> usize {
        self.rank
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct LatePeerClose {
    pub(super) at: UnitExpressionId,
    pub(super) root: UnitSymbolId,
    pub(super) origin: Span,
    pub(super) call: UnitExpressionId,
    pub(super) argument: UnitExpressionId,
    pub(super) error: Option<UnitDropFact>,
}

/// Receipt for a conditionally retained owner at a verified normal exit.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PreparedPartialResource {
    pub(super) guarded: Option<PreparedGuardedComplementaryResource>,
    #[cfg(any(test, feature = "e2-two-source-test-support"))]
    pub(super) pending_factory: Option<factory::PendingFactoryAcquisition>,
    pub(super) callable: UnitItemId,
    pub(super) control: UnitExpressionId,
    pub(super) marker: UnitOwnershipDeferredFact,
    pub(super) reinit: Option<PreparedResourceReinit>,
    pub(super) returned: UnitExpressionId,
    pub(super) propagation: Option<UnitExpressionId>,
    pub(super) propagation_drops: Vec<UnitDropFact>,
    pub(super) late_peer_closes: Option<[LatePeerClose; 2]>,
    pub(super) third_acquisition: Option<[UnitDropFact; 2]>,
    pub(super) acquisitions: Option<(UnitExpressionId, UnitDropFact)>,
    pub(super) inter_acquisition_drop: Option<UnitDropFact>,
    pub(super) suffix_errors: Option<[UnitDropFact; 2]>,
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

#[cfg(any(test, feature = "e2-two-source-test-support"))]
pub(super) mod factory;
mod guarded;
pub use guarded::{PreparedGuardedComplementaryResource, PreparedGuardedThirdSibling};

impl PreparedPartialResource {
    /// Exact additional outer ordinary guard, only for the closed complementary pair.
    pub fn guarded_complementary(&self) -> Option<&PreparedGuardedComplementaryResource> {
        self.guarded.as_ref()
    }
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
            .chain(&self.propagation_drops)
            .chain(self.third_acquisition.iter().flatten())
            .chain(
                self.late_peer_closes
                    .iter()
                    .flatten()
                    .filter_map(|row| row.error.as_ref()),
            )
            .chain(self.acquisitions.iter().map(|(_, row)| row))
            .chain(self.inter_acquisition_drop.iter())
            .chain(self.suffix_errors.iter().flatten())
            .chain(self.second_close_error_drop())
    }
    /// The retained second acquisition closes before its ordinary peer.
    pub fn carrier_before_ordinary(&self) -> bool {
        self.acquisitions.is_some() && self.preceding == 0 && self.late_peer_closes.is_none()
    }

    /// Two exact post-join Err edges: acquisition and consuming close.
    pub fn suffix_errors(&self) -> Option<[UnitDropFact; 2]> {
        self.suffix_errors
    }
    /// Exact ordinary cleanup on the second close's Err successor.
    pub fn second_close_error_drop(&self) -> Option<&UnitDropFact> {
        self.additional.as_ref()?.error_drop.as_ref()
    }

    pub(in crate::ownership_checking) fn guarded_arguments(&self) -> Option<[UnitExpressionId; 2]> {
        Some([self.argument, self.additional?.argument])
    }
    /// Second independently authenticated resource, when present.
    pub fn additional_column(&self) -> Option<PreparedResourceColumn> {
        self.additional
    }
    /// One ordinary exit peer. Multi-peer exits use their ordered slice.
    pub fn ordinary(&self) -> Option<UnitDropFact> {
        let [peer] = self.ordinary.as_slice() else {
            return None;
        };
        // A paired close exposes its single validated ordinary peer; the
        // two-ordinary and late-peer routes use their own explicit contracts.
        (self.third_acquisition.is_none() || self.second_close_error_drop().is_some())
            .then_some(*peer)
    }

    /// Two or three unchanged lexical peers of the exact opposite-arm pair,
    /// in reverse cleanup order between the two conditional carriers.
    pub fn complementary_peer_drops(&self) -> Option<&[UnitDropFact]> {
        self.additional.filter(|column| column.opposite)?;
        matches!(self.ordinary.len(), 2..=3).then_some(self.ordinary.as_slice())
    }

    /// Exact postfix Result expression causing the consuming arm's early Err edge.
    pub fn propagation(&self) -> Option<UnitExpressionId> {
        self.propagation
    }

    /// Reverse lexical cleanup order for the two ordinary peers of a third
    /// acquisition; this bounded route always releases the nullable slot first.
    pub fn three_owner_normal_drops(&self) -> Option<[UnitDropFact; 2]> {
        self.third_acquisition?;
        self.ordinary.as_slice().try_into().ok()
    }

    /// Ordered ordinary cleanup rows on the consuming call's Err successor.
    pub fn propagation_drops(&self) -> &[UnitDropFact] {
        &self.propagation_drops
    }

    pub(super) fn markers(&self) -> impl Iterator<Item = UnitOwnershipDeferredFact> + '_ {
        std::iter::once(self.marker)
            .chain(self.guarded.iter().map(|row| row.outer_marker))
            .chain(self.reinit.iter().map(|inner| inner.marker))
            .chain(
                self.additional
                    .and_then(|column| column.split.map(|(marker, _)| marker)),
            )
    }

    fn validates_three(&self, key: UnitExpressionId, typed: &CompilationUnitTypes) -> bool {
        let (
            Some([third_b, third_a]),
            [normal_b, normal_a],
            Some((first, second_err)),
            Some(close),
            Some(observation),
        ) = (
            self.third_acquisition,
            self.ordinary.as_slice(),
            self.acquisitions,
            self.propagation,
            self.inter_acquisition_drop,
        )
        else {
            return false;
        };
        let (
            UnitDropPoint::ControlTransfer(second),
            UnitDropPoint::ControlTransfer(third),
            UnitDropTarget::Named(a),
            UnitDropTarget::Named(b),
        ) = (
            second_err.point(),
            third_a.point(),
            normal_a.target(),
            normal_b.target(),
        )
        else {
            return false;
        };
        let same_owner = |l: UnitDropFact, r: UnitDropFact| {
            !l.is_conditional_temporary()
                && !r.is_conditional_temporary()
                && l.target() == r.target()
                && l.value_origin() == r.value_origin()
        };
        let Some(carrier) = typed
            .result_propagation(close)
            .map(|row| row.return_carrier())
        else {
            return false;
        };
        let acquired = |id, ty: Option<UnitTypeId>| {
            ty.is_some_and(|ty| {
                typed.is_resource_type(ty) == Some(true)
                    && typed.result_propagation(id).is_some_and(|row| {
                        row.success_type() == ty && row.return_carrier() == carrier
                    })
            })
        };
        self.preceding == 0
            && self.absent_arm == 0
            && self.additional.is_none()
            && self.reinit.is_none()
            && self.early.is_none()
            && [a, b, self.root]
                .iter()
                .all(|id| id.source_unit() == key.source_unit())
            && a != b
            && a != self.root
            && b != self.root
            && normal_a.value_origin() != normal_b.value_origin()
            && [normal_a, normal_b].iter().all(|row| {
                row.point() == UnitDropPoint::ControlTransfer(self.returned)
                    && row.value_origin() != self.original
            })
            && [first, second, third].into_iter().all(|id| {
                id.source_unit() == key.source_unit()
                    && ![key, close, self.returned, self.call].contains(&id)
            })
            && first != second
            && second != third
            && first != third
            && third_a.point() == third_b.point()
            && third_a.point() != observation.point()
            && same_owner(third_b, *normal_b)
            && same_owner(third_a, *normal_a)
            && same_owner(second_err, *normal_a)
            && acquired(first, typed.symbol_type(a))
            && acquired(second, typed.symbol_type(b))
            && acquired(third, Some(self.resource))
    }

    pub(super) fn validates(&self, key: UnitExpressionId, typed: &CompilationUnitTypes) -> bool {
        self.validates_with_constructions(key, typed, |id| typed.construction(id))
    }

    // The exact same descriptor predicates, but the jointly guarded third
    // Watch already has the checked per-source Unit construction roster.
    // A missing/mismatched descriptor is still a refusal, never a type-only
    // substitute for a construction fact.
    pub(super) fn validates_with_constructions<'a>(
        &self,
        key: UnitExpressionId,
        typed: &CompilationUnitTypes,
        construction: impl Fn(
            UnitExpressionId,
        ) -> Option<&'a crate::type_checking::UnitConstructionDescriptor>,
    ) -> bool {
        if self
            .guarded
            .as_ref()
            .is_some_and(|row| !row.validates(self, typed, construction))
        {
            return false;
        }
        let source = key.source_unit();
        let three = self.third_acquisition.is_some();
        let paired = self
            .additional
            .is_some_and(|column| column.propagation.is_some());
        let late = self.late_peer_closes.is_some();
        if (paired
            && (late
                || !three
                || !self
                    .additional
                    .is_some_and(|column| self.validates_next_close(column, typed))))
            || (late && !self.validates_late_peers(key, typed))
            || (three && !paired && !late && !self.validates_three(key, typed))
        {
            return false;
        }
        let complementary_peers = self.complementary_peer_drops();
        if let Some(rows) = complementary_peers {
            let Some(column) = self.additional else {
                return false;
            };
            if three
                || paired
                || late
                || self.propagation.is_some()
                || self.acquisitions.is_some()
                || self.reinit.is_some()
                || self.early.is_some()
                || column.split.is_some()
                || column.rank != 0
                || self.preceding != 1 + rows.len()
                || !rows.iter().enumerate().all(|(index, row)| {
                    let UnitDropTarget::Named(peer) = row.target() else {
                        return false;
                    };
                    rows[..index].iter().all(|older| {
                        older.target() != row.target() && older.value_origin() != row.value_origin()
                    }) && peer.source_unit() == source
                        && peer != self.root
                        && peer != column.root
                        && row.point() == UnitDropPoint::ControlTransfer(self.returned)
                        && !row.is_conditional_temporary()
                        && row.value_origin().source_id() == self.original.source_id()
                        && row.value_origin() != self.original
                        && row.value_origin() != column.original
                        && typed
                            .symbol_type(peer)
                            .and_then(|ty| typed.is_resource_type(ty))
                            == Some(true)
                })
            {
                return false;
            }
        }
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
            ([_, _], Some(_)) if three => None,
            ([_, _] | [_, _, _], None) if complementary_peers.is_some() => None,
            _ => return false,
        };
        let expected_at_close = |id, err: &UnitDropFact, normal: &UnitDropFact| {
            err.point() == UnitDropPoint::ControlTransfer(id)
                && !err.is_conditional_temporary()
                && err.target() == normal.target()
                && err.value_origin() == normal.value_origin()
        };
        if !paired
            && !late
            && !match (
                self.propagation,
                self.propagation_drops.as_slice(),
                ordinary,
            ) {
                (Some(id), [err], Some(normal)) => expected_at_close(id, err, normal),
                (Some(id), [b, a], None) if three => {
                    expected_at_close(id, b, &self.ordinary[0])
                        && expected_at_close(id, a, &self.ordinary[1])
                }
                (Some(_), [], None) | (None, [], _) => !three,
                _ => false,
            }
        {
            return false;
        }
        if !three && let Some((first, drop)) = self.acquisitions {
            let (Some(normal), Some(close), UnitDropPoint::ControlTransfer(second)) =
                (ordinary, self.propagation, drop.point())
            else {
                return false;
            };
            let Some(close_row) = typed.result_propagation(close) else {
                return false;
            };
            let UnitDropTarget::Named(peer) = normal.target() else {
                return false;
            };
            let Some(peer_ty) = typed.symbol_type(peer) else {
                return false;
            };
            // preceding counts drops before the conditional carrier in reverse
            // lexical order. Match each successful acquisition to its actual
            // binding; the ordinary peer need not use the carrier's layout.
            let acquired = [peer_ty, self.resource];
            if self.additional.is_some()
                || self.preceding != 0
                || self.reinit.is_some()
                || self.early.is_some()
                || self.absent_arm != 0
                || first == second
                || drop.is_conditional_temporary()
                || normal.value_origin() == self.original
                || typed.is_resource_type(peer_ty) != Some(true)
                || ![first, second].into_iter().zip(acquired).all(|(id, ty)| {
                    id.source_unit() == source
                        && ![key, close, self.returned, self.call].contains(&id)
                        && typed.result_propagation(id).is_some_and(|row| {
                            row.success_type() == ty
                                && typed.expression_type(id) == Some(ty)
                                && row.return_carrier() == close_row.return_carrier()
                        })
                })
                || drop.target() != normal.target()
                || drop.value_origin() != normal.value_origin()
            {
                return false;
            }
        }
        if let Some(observation) = self.inter_acquisition_drop {
            let (Some((first, second_drop)), Some(close), UnitDropPoint::ControlTransfer(middle)) =
                (self.acquisitions, self.propagation, observation.point())
            else {
                return false;
            };
            if middle.source_unit() != source
                || [first, close, self.returned, key, self.call].contains(&middle)
                || observation.point() == second_drop.point()
                || observation.is_conditional_temporary()
                || observation.target() != second_drop.target()
                || observation.value_origin() != second_drop.value_origin()
                || !typed.result_propagation(middle).is_some_and(|row| {
                    typed
                        .result_propagation(close)
                        .is_some_and(|close_row| row.return_carrier() == close_row.return_carrier())
                        && typed.copyability(row.success_type())
                            == crate::type_checking::Copyability::Copyable
                        && typed.is_resource_type(row.success_type()) == Some(false)
                })
            {
                return false;
            }
        }
        if let Some([acquire, close]) = self.suffix_errors {
            let (
                Some(normal),
                Some(first),
                UnitDropPoint::ControlTransfer(a),
                UnitDropPoint::ControlTransfer(c),
            ) = (ordinary, self.propagation, acquire.point(), close.point())
            else {
                return false;
            };
            if self.preceding != 0
                || self.absent_arm != 0
                || self.acquisitions.is_none()
                || self.inter_acquisition_drop.is_none()
                || self.additional.is_some()
                || self.early.is_some()
                || self.reinit.is_some()
                || a == c
                || ![acquire, close].into_iter().zip([a, c]).all(|(row, id)| {
                    id.source_unit() == source
                        && ![key, first, self.returned, self.call].contains(&id)
                        && self
                            .acquisitions
                            .is_none_or(|(init, err)| id != init && row.point() != err.point())
                        && self
                            .inter_acquisition_drop
                            .is_none_or(|err| row.point() != err.point())
                        && !row.is_conditional_temporary()
                        && row.target() == normal.target()
                        && row.value_origin() == normal.value_origin()
                })
            {
                return false;
            }
            let (Some(a), Some(c), Some(first)) = (
                typed.result_propagation(a),
                typed.result_propagation(c),
                typed.result_propagation(first),
            ) else {
                return false;
            };
            if c.return_carrier() != first.return_carrier()
                || a.return_carrier() != c.return_carrier()
                || c.operand_carrier() != c.return_carrier()
                || typed.is_resource_type(a.success_type()) != Some(true)
                || Some(c.success_type()) != typed.types().builtin(BuiltinType::Unit)
            {
                return false;
            }
        }
        // The two-acquisition and three-owner variants above already verified
        // their exact peer roots and control-transfer rows. A flat peer alone
        // is not authority to admit this ValueClass or its ordinary Err ABI.
        let exact_peer_ledger = ordinary.is_none() || self.acquisitions.is_some();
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
                None => {
                    self.preceding == usize::from(ordinary.is_some() && self.acquisitions.is_none())
                }
                Some(column) if paired => !column.opposite,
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
                    self.preceding == complementary_peers.map_or(
                            if self.guarded.as_ref().is_some_and(|row| row.third_sibling().is_some()) {3} else {2},
                            |rows| 1 + rows.len())
                        && column.rank == 0 && self.early.is_none() && self.reinit.is_none()
                        && Some(UnitDropTarget::Named(column.root)) != other && column.root != self.root && column.root.source_unit() == source
                        && (!column.opposite || (column.split.is_none()
                            && self.propagation.is_none() && column.propagation.is_none()
                            && matches!(self.callee, UnitCallableTarget::Declaration(_))))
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
                            matches!(column.callee, UnitCallableTarget::Declaration(target) if row.target()==UnitCallTarget::Declaration(target))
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
                        && exact_peer_ledger
                        && self.reinit.is_none()
                        && (self.additional.is_none() || paired)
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
                    (self.additional.is_none() || paired)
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
                                            ) || (exact_peer_ledger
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

impl PreparedPartialResource {
    fn validates_next_close(
        &self,
        column: PreparedResourceColumn,
        typed: &CompilationUnitTypes,
    ) -> bool {
        let (
            Some((marker, 0)),
            Some(prop),
            Some(first),
            Some((acquire, drop)),
            UnitCallableTarget::Symbol(member),
        ) = (
            column.split,
            column.propagation,
            self.propagation,
            self.acquisitions,
            column.callee,
        )
        else {
            return false;
        };
        let (Some(desc), Some(row), Some(initial)) = (
            typed.call(column.call),
            typed.result_propagation(prop),
            typed.result_propagation(first),
        ) else {
            return false;
        };
        let source = self.control.source_unit();
        let ids = [marker.expression(), column.call, column.argument, prop];
        self.validates_paired_three(column, typed)
            && self.preceding == 1
            && column.rank == 0
            && self.early.is_none()
            && self.reinit.is_none()
            && self.absent_arm == 0
            && marker.reason() == OwnershipDeferredReason::ResourceLifetime
            && ids.iter().enumerate().all(|(i, &id)| {
                id.source_unit() == source
                    && !ids[..i].contains(&id)
                    && ![
                        self.control,
                        self.returned,
                        self.call,
                        self.argument,
                        first,
                        acquire,
                    ]
                    .contains(&id)
                    && UnitDropPoint::ControlTransfer(id) != drop.point()
            })
            && column.original != self.original
            && column.original.source_id() == self.original.source_id()
            && column.root.source_unit() == source
            && column.root != self.root
            && column.resource == self.resource
            && typed.symbol_type(column.root) == Some(self.resource)
            && typed.expression_type(column.argument) == Some(self.resource)
            && desc.target() == UnitCallTarget::Symbol(member)
            && !desc.aborts()
            && desc.arguments().is_empty()
            && typed
                .call(self.call)
                .is_some_and(|call| call.arguments().is_empty())
            && desc.receiver().is_some_and(|r| {
                r.origin() == UnitCallReceiverOrigin::Expression(column.argument)
                    && r.mode() == ParameterMode::Value
                    && !r.is_qualified_super()
                    && r.ty() == self.resource
            })
            && row.operand() == column.call
            && row.operand_carrier() == desc.return_type()
            && row.return_carrier() == initial.return_carrier()
            && row.operand_carrier() == row.return_carrier()
            && Some(row.success_type()) == typed.types().builtin(BuiltinType::Unit)
    }
}

mod paired_routes;
