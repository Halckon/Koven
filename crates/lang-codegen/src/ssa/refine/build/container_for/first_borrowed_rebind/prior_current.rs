//! Scope-bound physical roles for a rotating pair of owned closure values.
use super::*;
mod carrier;
mod rotating;
mod site;
#[cfg(test)]
mod tests;
pub(in crate::ssa::refine) use site::accepts;
impl Builder<'_, '_> {
    pub(in crate::ssa::refine::build::container_for) fn lower_prior_current(
        &mut self,
        provider: UnitStatementId,
        body: StatementId,
        at: Span,
    ) -> Result<bool, LoweringError> {
        let Some(site) = site::checked(self.inputs)
            .filter(|site| site.provider == provider && site.body == body)
        else {
            return Ok(false);
        };
        let missing = || error(LoweringErrorKind::MissingFact, at);
        macro_rules! require {
            ($condition:expr) => {
                if !$condition {
                    return Err(missing());
                }
            };
        }

        let site::Site {
            scope,
            f,
            g,
            ga,
            fa,
            rhs,
            first,
            terminals,
            terminal_rows,
            thin,
            captured,
            ..
        } = site;
        let carrier::Exits {
            frame,
            source_loan,
            roles,
            join,
        } = self.peel_prior_current(
            carrier::Rotation {
                transfer: carrier::Transfer::ViaLocal,
                provider,
                body,
                f,
                g,
                ga,
                fa,
                rhs,
                first,
                thin,
                captured,
            },
            at,
        )?;
        for (ordinal, (edge, roles)) in roles.into_iter().enumerate() {
            self.bindings.insert(g, roles[0]);
            self.bindings.insert(f, roles[1]);
            self.loops.push(frame);
            let mark = self.enter(edge);
            self.leave_unclaimed(mark, at)?;
            let begin = self.body.blocks[edge.0].statements.len();
            self.drops(UnitDropPoint::LoopExit(provider))?;
            self.loops.pop();
            let [end] = &self.body.blocks[edge.0].statements[begin..] else {
                return Err(missing());
            };
            require!(matches!(end.op, ROp::BorrowEnd { loan } if loan == source_loan));
            for (i, stmt) in terminals.into_iter().enumerate() {
                let role = roles[i];
                if ordinal != 0 {
                    self.nested_borrowed_rebind.continuation = Some((terminal_rows[i], role));
                }
                let before = self.body.blocks[edge.0].statements.len();
                require!(matches!(self.statement(stmt)?, Lowered::Unit));
                require!(self.block == Some(edge));
                require!(self.nested_borrowed_rebind.continuation.is_none());
                let operations = self.before_terminal_unit_binding(
                    stmt,
                    &self.body.blocks[edge.0].statements[before..],
                    at,
                )?;
                let [call, drop] = operations else {
                    return Err(missing());
                };
                require!(
                    matches!(&call.op, ROp::CallableInvoke { callable, arguments } if *callable == role && arguments.is_empty())
                );
                require!(matches!(drop.op, ROp::Drop { owner } if owner == role));
            }
            self.goto(join, at)?;
        }
        let sid = |id| UnitStatementId::new(self.inputs.source_unit, id);
        self.nested_borrowed_rebind.pair_terminal = Some((sid(scope), terminals.map(sid), 0));
        let mark = self.enter(join);
        self.leave_unclaimed(mark, at)?;
        Ok(true)
    }
}
