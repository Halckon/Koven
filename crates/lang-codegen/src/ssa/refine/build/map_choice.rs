//! A selected synchronous Map callback is not a joined callable value.
//! Each edge lends its own closure; only the Boolean rejoins the common prefix.
use super::*;
use crate::ssa::lowering_support::callable_instances::CallableKey;
use lang_frontend::ownership_checking::{
    ClosureCaptureEffect, ClosureCaptureMode, LoanKind, UnitLoanTarget, UnitMapCallbackChoice,
};

use lang_frontend::type_checking::MapWithValueDescriptor;

impl Builder<'_, '_> {
    pub(super) fn selected_map_callback(
        &mut self,
        descriptor: &MapWithValueDescriptor<UnitExpressionId, UnitTypeId>,
        receipt: &UnitMapCallbackChoice,
        source: Slot,
        key: Slot,
        result_ty: SsaTypeId,
        span: Span,
    ) -> Result<Slot, LoweringError> {
        let missing = || error(LoweringErrorKind::MissingFact, span);
        let inputs = self.inputs;
        let call = descriptor.expression();
        let (site, split, action) = receipt.points();
        let loan = receipt.loan();
        let flat = receipt.flat_drop();
        let arms = receipt.arms();
        let point = UnitDropPoint::CallReturn(call);
        let rows = self.collect_drops(point);
        if site != call
            || action != descriptor.action()
            || split.source_unit() != call.source_unit()
            || self.unit(self.ungrouped_expr(action.expression())?) != split
            || loan.call() != call
            || loan.kind() != LoanKind::Shared
            || loan.argument() != action
            || loan.target() != &UnitLoanTarget::Temporary(action)
            || arms[0].0 == arms[1].0
            || arms[0].1 == arms[1].1
            || inputs
                .source_plan
                .runtime_callback(inputs.source_token, call)
                .is_some()
            || flat.point() != point
            || flat.target() != UnitDropTarget::Temporary(action)
            || rows.is_empty()
            || inputs.exact_drop_ordinal(flat) != Some(rows[0].0)
            || rows[1..]
                .iter()
                .any(|(_, target, _)| *target != UnitDropTarget::Temporary(descriptor.key()))
            || !self.move_only(self.expression_type(action.expression())?)
            || self.temporaries.contains_key(&action)
        {
            return Err(missing());
        }
        let (
            Expression::If {
                condition,
                then_branch,
                else_branch: Some(other),
                ..
            },
            split_span,
        ) = self.node(split.expression())?
        else {
            return Err(missing());
        };
        let branches = [self.body.block(), self.body.block()];
        let join = self.body.block();
        let result = self.body.slot(EntityType::Value(result_ty));
        self.condition_for_control(condition, branches[0], branches[1], split_span)?;
        for (branch, ((formation, root), block)) in arms.into_iter().zip(branches).enumerate() {
            let mark = self.enter(block);
            let actual = self.single_control_tail([then_branch, other][branch], span)?;
            let instance = inputs.callables.get(&formation).ok_or_else(missing)?;
            let token = inputs
                .source_plan
                .borrowed_argument(inputs.source_token, formation)
                .ok_or_else(missing)?;
            if self.unit(actual) != formation
                || !matches!(self.node(actual)?.0, Expression::Lambda { .. })
                || !matches!(inputs.source_plan.callable(token), Some(CallableKey::Lambda { owner,expression }) if *owner==inputs.source_token && *expression==formation)
                || !matches!(instance.captures.as_slice(),[capture] if capture.symbol==root && capture.mode==ClosureCaptureMode::Shared && capture.effect==ClosureCaptureEffect::Borrow && capture.borrow_kind==Some(LoanKind::Shared) && capture.captured_view.is_none())
                || self.temporaries.contains_key(&formation)
                || !self
                    .collect_drops(UnitDropPoint::BranchEntry {
                        control: split,
                        branch,
                    })
                    .is_empty()
                || !self
                    .collect_drops(UnitDropPoint::BranchExit {
                        control: split,
                        branch,
                    })
                    .is_empty()
            {
                return Err(missing());
            }
            // MapWithValue accepts the concrete callable loan, not the erased parameter
            // view used by ordinary direct calls. A miss must still retire the wrapper.
            let Some((lent, created, None)) =
                self.runtime_initializer_loan(actual, self.span(actual))?
            else {
                return Err(missing());
            };
            if created.as_slice() != [lent] {
                return Err(missing());
            }
            self.push(
                ROp::MapWithValue {
                    source,
                    key,
                    action: lent,
                },
                vec![result],
                span,
            )?;
            self.end_short_call_loan(lent, span)?;
            let environment = self.temporaries.remove(&formation).ok_or_else(missing)?;
            self.temporaries.insert(action, environment);
            self.emit_drops(&rows[..1])?;
            self.temporaries.remove(&action);
            self.leave(mark, span)?;
            self.goto(join, span)?;
        }
        let mark = self.enter(join);
        self.leave_unclaimed(mark, span)?;
        self.finish_drops(&rows[..1]);
        Ok(result)
    }
}
