//! Emission at authenticated conditional-resource terminal exits.
use super::*;

impl Builder<'_, '_> {
    pub(in super::super) fn finish_partial_resource_carrier(
        &mut self,
        carrier: PartialResourceCarrier,
        point: UnitDropPoint,
        span: Span,
    ) -> Result<(), LoweringError> {
        let invalid = || error(LoweringErrorKind::InvalidModel, span);
        let proof = self.inputs.partial_resource;
        if proof.is_some_and(|proof| proof.guarded.is_some()) {
            return self.finish_guarded_partial(carrier, point, span);
        }
        if let Some(rows) = proof.and_then(|proof| proof.three_owner_normal_drops) {
            if carrier.point != point
                || carrier.ordinary.is_some()
                || carrier.first_drop.is_some()
                || self.inputs.when_resource.is_some()
            {
                return Err(invalid());
            }
            return self.finish_ordinary_peer_rows(&rows, (carrier.slot, None), point, span);
        }
        if let Some(rows) = proof.and_then(|proof| proof.complementary_peer_drops) {
            let Some(secondary) = carrier.first_drop else {
                return Err(invalid());
            };
            if carrier.point != point
                || carrier.ordinary.is_some()
                || self.inputs.when_resource.is_some()
                || secondary == carrier.slot
            {
                return Err(invalid());
            }
            // Reverse lexical order: newest conditional carrier, all exact
            // ordinary peers, oldest conditional carrier.
            return self.finish_ordinary_peer_rows(
                rows,
                (secondary, Some(carrier.slot)),
                point,
                span,
            );
        }
        if proof.is_some_and(|proof| proof.second_close_error_drop.is_some()) {
            let (Some(last), Some((symbol, origin))) = (carrier.first_drop, carrier.ordinary)
            else {
                return Err(invalid());
            };
            let ordinary = *self.bindings.get(&symbol).ok_or_else(invalid)?;
            if carrier.point != point
                || self.inputs.when_resource.is_some()
                || [carrier.slot, last].contains(&ordinary)
                || last == carrier.slot
                || !matches!(self.collect_drops(point).as_slice(),
                    [(_, UnitDropTarget::Named(owner), at)] if *owner == symbol && *at == origin)
            {
                return Err(invalid());
            }
            for owner in [last, carrier.slot] {
                self.push(ROp::Drop { owner }, Vec::new(), span)?;
            }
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
                    .eq([(ordinary, origin)])
            {
                return Err(invalid());
            }
            return Ok(());
        }
        let carrier_first = self
            .inputs
            .partial_resource
            .is_some_and(|proof| proof.carrier_first);
        if carrier_first
            && (carrier.first_drop.is_some()
                || carrier.ordinary.is_none()
                || self.inputs.when_resource.is_some())
        {
            return Err(invalid());
        }
        if carrier.point != point
            || self
                .inputs
                .partial_resource
                .is_some_and(|proof| proof.additional.is_some())
                != carrier.first_drop.is_some()
        {
            return Err(invalid());
        }
        let facts = self.collect_drops(point);
        match (self.inputs.when_resource, carrier.ordinary) {
            (Some((proof, _)), _) if proof.ordered_preceding().nth(1).is_some() => {
                self.finish_when_prior_drops(carrier, proof, &facts, span)?;
            }
            (_, Some((ordinary, ordinary_origin))) => {
                if !matches!(
                    facts.as_slice(),
                    [(_, UnitDropTarget::Named(owner), origin)]
                        if *owner == ordinary && *origin == ordinary_origin
                ) {
                    return Err(invalid());
                }
                if let Some(owner) = carrier.first_drop.or(carrier_first.then_some(carrier.slot)) {
                    self.push(ROp::Drop { owner }, Vec::new(), span)?;
                }
                let block = self.current(span)?;
                let start = self.body.blocks[block.0].statements.len();
                let Some(&ordinary_slot) = self.bindings.get(&ordinary) else {
                    return Err(invalid());
                };
                self.drops_after_result_bindings(point)?;
                let suffix = &self.body.blocks[block.0].statements[start..];
                if !suffix.iter().any(|stmt| {
                    matches!(stmt.op, ROp::Drop { owner } if owner == ordinary_slot)
                        && stmt.span == ordinary_origin
                }) {
                    return Err(invalid());
                }
            }
            (_, None) => {
                if !facts.is_empty() || carrier.first_drop.is_some() {
                    return Err(invalid());
                }
            }
        }
        if carrier_first {
            return Ok(());
        }
        self.push(
            ROp::Drop {
                owner: carrier.slot,
            },
            Vec::new(),
            span,
        )
    }

    // Reuse exact ordinary-row authentication and emission: two ordinary
    // peers for the existing single carrier; two or three only for the
    // complementary pair that supplies the final carrier.
    fn finish_ordinary_peer_rows(
        &mut self,
        rows: &[lang_frontend::ownership_checking::UnitDropFact],
        (before, after): (Slot, Option<Slot>),
        point: UnitDropPoint,
        span: Span,
    ) -> Result<(), LoweringError> {
        let invalid = || error(LoweringErrorKind::InvalidModel, span);
        if (rows.len() != 2 && !(rows.len() == 3 && after.is_some())) || after == Some(before) {
            return Err(invalid());
        }
        let facts = self.collect_drops(point);
        // The explicit admission above guarantees this bounded capacity.
        let mut physical = [(before, span); 3];
        if facts.len() != rows.len() {
            return Err(invalid());
        }
        for (index, (expected, (_, target, origin))) in rows.iter().zip(facts).enumerate() {
            let UnitDropTarget::Named(symbol) = target else {
                return Err(invalid());
            };
            let slot = *self.bindings.get(&symbol).ok_or_else(invalid)?;
            if expected.point() != point
                || expected.target() != target
                || expected.value_origin() != origin
                || slot == before
                || after == Some(slot)
                || physical[..index].iter().any(|(prior, _)| *prior == slot)
            {
                return Err(invalid());
            }
            physical[index] = (slot, origin);
        }
        self.push(ROp::Drop { owner: before }, Vec::new(), span)?;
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
                .eq(physical[..rows.len()].iter().copied())
        {
            return Err(invalid());
        }
        if let Some(owner) = after {
            self.push(ROp::Drop { owner }, Vec::new(), span)?;
        }
        Ok(())
    }
}
