//! Two independent terminal close propagations, in declaration order.
use super::*;

impl Builder<'_, '_> {
    pub(super) fn finish_second_close_error(
        &mut self,
        carrier: PartialResourceCarrier,
        point: UnitDropPoint,
        span: Span,
    ) -> Result<bool, LoweringError> {
        let Some(proof) = self.inputs.partial_resource.filter(|p| {
            p.additional
                .is_some_and(|(_, edge)| edge.propagation.is_some())
        }) else {
            return Ok(false);
        };
        let invalid = || error(LoweringErrorKind::InvalidModel, span);
        let (_, second) = proof.additional.ok_or_else(invalid)?;
        let (id, at) = second.propagation.ok_or_else(invalid)?;
        if point != UnitDropPoint::ControlTransfer(id) {
            return Ok(false);
        }
        if at != span
            || proof.additional_control.is_none()
            || carrier.first_drop.is_some()
            || carrier.ordinary.is_some() != proof.second_close_error_drop.is_some()
            || self.partial_resource_consumed
            || carrier.point != proof.edge.point
            || !second.consumes_receiver
            || second.root == proof.edge.root
            || second.inline_carrier.is_none()
        {
            return Err(invalid());
        }
        let ordinary = match (
            proof.second_close_error_drop,
            self.collect_drops(point).as_slice(),
        ) {
            (None, []) => None,
            (Some(expected), [(_, UnitDropTarget::Named(symbol), origin)])
                if expected.point() == point
                    && expected.target() == UnitDropTarget::Named(*symbol)
                    && expected.value_origin() == *origin
                    && carrier.ordinary == Some((*symbol, *origin)) =>
            {
                let slot = *self.bindings.get(symbol).ok_or_else(invalid)?;
                if slot == carrier.slot {
                    return Err(invalid());
                }
                Some((slot, *origin))
            }
            _ => return Err(invalid()),
        };
        // Only on this Err successor: B was just consumed, A is the exact
        // nullable value joined at the first control. Keep A for the Ok path.
        self.push(
            ROp::Drop {
                owner: carrier.slot,
            },
            Vec::new(),
            span,
        )?;
        if let Some((slot, origin)) = ordinary {
            let block = self.current(span)?;
            let start = self.body.blocks[block.0].statements.len();
            self.drops_after_result_bindings(point)?;
            if self.current(span)? != block
                || !self.body.blocks[block.0].statements[start..]
                    .iter()
                    .filter_map(|stmt| match stmt.op {
                        ROp::Drop { owner } => Some((owner, stmt.span)),
                        _ => None,
                    })
                    .eq([(slot, origin)])
            {
                return Err(invalid());
            }
        }
        Ok(true)
    }
}
