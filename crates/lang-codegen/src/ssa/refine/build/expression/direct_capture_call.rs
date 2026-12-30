//! Transport only a last inline, direct-only callback and the loans of its captures.
use super::*;
use crate::ssa::{
    model::LoanKind,
    refine::{DirectCaptureWorker, build::inout::Writeback},
};
use lang_frontend::ownership_checking::{LoanKind as CheckedLoanKind, UnitDropTarget};

pub(super) struct OpenDirectCapture {
    pub(super) route: DirectCaptureWorker,
    pub(super) parameter: usize,
    pub(super) slots: Vec<Slot>,
    writebacks: Vec<Writeback>,
}

impl Builder<'_, '_> {
    pub(super) fn open_direct_capture_call(
        &mut self,
        route: DirectCaptureWorker,
        parameter: usize,
        span: Span,
    ) -> Result<OpenDirectCapture, LoweringError> {
        let missing = || error(LoweringErrorKind::MissingFact, span);
        let unsupported = || error(LoweringErrorKind::UnsupportedNode, span);
        if self.inputs.partial_resource.is_some()
            || self.inputs.loop_resource.is_some()
            || self.inputs.direct_capture_worker.is_some()
        {
            return Err(unsupported());
        }
        let proof = self
            .inputs
            .source_plan
            .direct_capture_custody(self.inputs.source_token, route.outer_call, route.formation)
            .filter(|proof| proof.parameter_index == parameter)
            .ok_or_else(missing)?;
        // The virtual closure has no physical owner, but its exact frontend
        // destruction point still controls the release of its scalar loans.
        let rows = self.collect_drops(UnitDropPoint::CallReturn(route.outer_call));
        let mut matching = rows
            .iter()
            .filter(|(_, target, _)| *target == UnitDropTarget::Temporary(route.formation));
        let (_, _, origin) = matching.next().ok_or_else(missing)?;
        if matching.next().is_some() || *origin != span {
            return Err(missing());
        }

        let permissions = proof
            .capture_order
            .iter()
            .map(|symbol| {
                let permission = proof.captures.get(symbol).copied().ok_or_else(missing)?;
                Ok((*symbol, permission))
            })
            .collect::<Result<Vec<_>, LoweringError>>()?;
        let mut slots = Vec::with_capacity(permissions.len());
        let mut writebacks = Vec::new();
        self.sync_dead();
        for (symbol, permission) in permissions {
            let ty = self.symbol_type(symbol).ok_or_else(missing)?;
            let target = self.ssa_type(ty, span)?;
            // 根槽、`inout` 形参与外层可写捕获：独占捕获从它再借出整个存储。
            if permission == CheckedLoanKind::Exclusive && self.inout_loan(symbol).is_some() {
                slots.push(self.lend_capture_slot(symbol, span)?);
                continue;
            }
            // 借用形参、`for` 绑定等已是借用：只读捕获从它再借出。
            if let Some(&source) = self.borrowed.get(&symbol) {
                if permission != CheckedLoanKind::Shared
                    || !matches!(self.body.slots[source.0],
                        EntityType::Loan { target: held, .. } if held == target)
                {
                    return Err(unsupported());
                }
                slots.push(self.value(
                    ROp::SharedReborrow { source },
                    EntityType::Loan {
                        kind: LoanKind::Shared,
                        target,
                    },
                    span,
                )?);
                continue;
            }
            if self.dead.contains(&symbol) {
                return Err(unsupported());
            }
            let move_only = self.move_only(ty);
            let owner = *self.bindings.get(&symbol).ok_or_else(missing)?;
            if self.body.slots.get(owner.0) != Some(&EntityType::Value(target)) {
                return Err(missing());
            }
            let kind = match permission {
                CheckedLoanKind::Shared => LoanKind::Shared,
                CheckedLoanKind::Exclusive => {
                    self.end_views_of(symbol, span)?;
                    // Distinct Copyable bindings may currently name one SSA value.
                    // Address each writable binding separately before lending it.
                    if !move_only {
                        self.push(ROp::Copy { source: owner }, vec![owner], span)?;
                    }
                    LoanKind::Exclusive
                }
            };
            let place = self.value(ROp::RootPlace { owner }, EntityType::Place(target), span)?;
            let slot = self.value(
                ROp::BorrowBegin { place, kind },
                EntityType::Loan { kind, target },
                span,
            )?;
            slots.push(slot);
            if kind == LoanKind::Exclusive {
                writebacks.push(Writeback::new(symbol, place, move_only, span));
            }
        }
        Ok(OpenDirectCapture {
            route,
            parameter,
            slots,
            writebacks,
        })
    }

    pub(super) fn finish_direct_capture_call(
        &mut self,
        capture: OpenDirectCapture,
        span: Span,
    ) -> Result<(), LoweringError> {
        let point = UnitDropPoint::CallReturn(capture.route.outer_call);
        self.end_result_bindings(point)?;
        let rows = self.collect_drops(point);
        let mut indices = rows.iter().enumerate().filter(|(_, (_, target, _))| {
            *target == UnitDropTarget::Temporary(capture.route.formation)
        });
        let (i, _) = indices
            .next()
            .ok_or_else(|| error(LoweringErrorKind::MissingFact, span))?;
        if indices.next().is_some() {
            return Err(error(LoweringErrorKind::InvalidModel, span));
        }
        // Preserve the published order of all actual drops on either side.
        self.emit_drops(&rows[..i])?;
        for loan in capture.slots.into_iter().rev() {
            self.push(ROp::BorrowEnd { loan }, Vec::new(), span)?;
        }
        for writeback in capture.writebacks {
            self.write_back(writeback)?;
        }
        self.emit_drops(&rows[i + 1..])?;
        self.finish_drops(&rows);
        Ok(())
    }
}
