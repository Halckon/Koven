//! Exact two-close and late-own peer exit proof validation.
use super::*;

impl PreparedPartialResource {
    pub(super) fn validates_paired_three(
        &self,
        column: PreparedResourceColumn,
        typed: &CompilationUnitTypes,
    ) -> bool {
        let (
            Some([after_b, after_a]),
            [normal_a],
            [err_c, err_a],
            Some((first, second_err)),
            Some(second_close_err),
            Some(first_close),
            Some(second_close),
        ) = (
            self.third_acquisition,
            self.ordinary.as_slice(),
            self.propagation_drops.as_slice(),
            self.acquisitions,
            column.error_drop,
            self.propagation,
            column.propagation,
        )
        else {
            return false;
        };
        let (
            UnitDropPoint::ControlTransfer(second),
            UnitDropPoint::ControlTransfer(third),
            UnitDropTarget::Named(a),
        ) = (second_err.point(), after_a.point(), normal_a.target())
        else {
            return false;
        };
        let identity = |row: UnitDropFact, point, owner, origin| {
            row.point() == UnitDropPoint::ControlTransfer(point)
                && row.target() == UnitDropTarget::Named(owner)
                && row.value_origin() == origin
                && !row.is_conditional_temporary()
        };
        let Some(carrier) = typed
            .result_propagation(first_close)
            .map(|row| row.return_carrier())
        else {
            return false;
        };
        let a_origin = normal_a.value_origin();
        let acquired = |id: UnitExpressionId, target: UnitSymbolId| {
            id.source_unit() == self.control.source_unit()
                && ![first_close, second_close, self.returned, self.control].contains(&id)
                && typed.symbol_type(target).is_some_and(|ty| {
                    typed.is_resource_type(ty) == Some(true)
                        && typed.result_propagation(id).is_some_and(|row| {
                            row.success_type() == ty && row.return_carrier() == carrier
                        })
                })
        };
        self.inter_acquisition_drop
            .is_some_and(|row| row.point() != after_a.point())
            && a != self.root
            && a != column.root
            && a_origin != self.original
            && a_origin != column.original
            && first != second
            && first != third
            && second != third
            && identity(*normal_a, self.returned, a, a_origin)
            && identity(second_err, second, a, a_origin)
            && identity(after_a, third, a, a_origin)
            && identity(after_b, third, self.root, self.original)
            && identity(*err_a, first_close, a, a_origin)
            && identity(*err_c, first_close, column.root, column.original)
            && identity(second_close_err, second_close, a, a_origin)
            && acquired(first, a)
            && acquired(second, self.root)
            && acquired(third, column.root)
    }

    /// Err edges that release the surviving carrier after the flat peers.
    pub fn late_peer_errors(&self) -> Option<[(UnitExpressionId, Option<UnitDropFact>); 2]> {
        self.late_peer_closes
            .map(|rows| rows.map(|row| (row.at, row.error)))
    }

    pub(super) fn validates_late_peers(
        &self,
        key: UnitExpressionId,
        typed: &CompilationUnitTypes,
    ) -> bool {
        let (
            Some([c, b]),
            Some([third_b, third_a]),
            Some((first, second_err)),
            Some(observation),
            Some(primary),
            [primary_c, primary_b],
        ) = (
            self.late_peer_closes,
            self.third_acquisition,
            self.acquisitions,
            self.inter_acquisition_drop,
            self.propagation,
            self.propagation_drops.as_slice(),
        )
        else {
            return false;
        };
        let (UnitDropPoint::ControlTransfer(second), UnitDropPoint::ControlTransfer(third)) =
            (second_err.point(), third_a.point())
        else {
            return false;
        };
        let source = key.source_unit();
        let Some(primary_row) = typed.result_propagation(primary) else {
            return false;
        };
        let carrier = primary_row.return_carrier();
        let acquisition = |id, owner| {
            typed.symbol_type(owner).is_some_and(|ty| {
                typed.is_resource_type(ty) == Some(true)
                    && typed.result_propagation(id).is_some_and(|row| {
                        row.return_carrier() == carrier && row.success_type() == ty
                    })
            })
        };
        let at = |row: UnitDropFact, site, symbol, origin| {
            row.point() == UnitDropPoint::ControlTransfer(site)
                && row.target() == UnitDropTarget::Named(symbol)
                && row.value_origin() == origin
                && !row.is_conditional_temporary()
        };
        let sites = [
            first,
            second,
            third,
            primary,
            c.at,
            b.at,
            key,
            self.returned,
        ];
        self.ordinary.is_empty()
            && self.additional.is_none()
            && self.reinit.is_none()
            && self.early.is_none()
            && self.preceding == 0
            && self.absent_arm == 0
            && [self.root, b.root, c.root]
                .iter()
                .all(|owner| owner.source_unit() == source)
            && self.root != b.root
            && self.root != c.root
            && b.root != c.root
            && b.origin != c.origin
            && b.origin != self.original
            && c.origin != self.original
            && sites
                .iter()
                .enumerate()
                .all(|(i, id)| id.source_unit() == source && !sites[..i].contains(id))
            && acquisition(first, self.root)
            && acquisition(second, b.root)
            && acquisition(third, c.root)
            && at(second_err, second, self.root, self.original)
            && observation.target() == second_err.target()
            && observation.value_origin() == self.original
            && at(third_a, third, self.root, self.original)
            && at(third_b, third, b.root, b.origin)
            && at(*primary_c, primary, c.root, c.origin)
            && at(*primary_b, primary, b.root, b.origin)
            && c.error.is_some_and(|row| at(row, c.at, b.root, b.origin))
            && b.error.is_none()
            && c.argument != b.argument
            && c.call != b.call
            && [c, b].into_iter().all(|peer| {
                let ty = typed.symbol_type(peer.root);
                peer.call != self.call
                    && peer.argument != self.argument
                    && peer.call.source_unit() == source
                    && peer.argument.source_unit() == source
                    && typed.expression_type(peer.argument) == ty
                    && typed.result_propagation(peer.at).is_some_and(|row| {
                        row.operand() == peer.call
                            && row.operand_carrier() == carrier
                            && row.return_carrier() == carrier
                            && Some(row.success_type()) == typed.types().builtin(BuiltinType::Unit)
                    })
                    && typed.call(peer.call).is_some_and(|call| {
                        call.return_type() == carrier
                            && !call.aborts()
                            && matches!(call.target(), UnitCallTarget::Symbol(_))
                            && call.arguments().is_empty()
                            && call.receiver().is_some_and(|receiver| {
                                receiver.mode() == ParameterMode::Value
                                    && Some(receiver.ty()) == ty
                                    && !receiver.is_qualified_super()
                                    && receiver.origin()
                                        == UnitCallReceiverOrigin::Expression(peer.argument)
                            })
                    })
            })
    }
}
