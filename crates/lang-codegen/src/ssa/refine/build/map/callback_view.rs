//! SPEC-1571：`m.withValue(k, f)` 的回调是函数形参或闭包捕获的函数值时，只有擦除后的视图。
//! `map.with_value` 需要具体闭包，因此先判断键是否存在，再借出槽位调用视图；结果只在两条路径汇合。
use lang_frontend::{ast::ExpressionId, parser::Expression, source::Span};

use crate::ssa::{
    lowering_support::{LoweringError, LoweringErrorKind, error},
    model::{EntityType, LoanKind, SsaTypeId, SsaTypeKind},
    refine::{
        body::{ROp, RTerm, Slot},
        build::Builder,
    },
};

/// 没有具体闭包可用的回调。
pub(super) enum CallbackView {
    /// 函数视图；`opened` 表示由本次调用打开，须在调用后归还。
    View { loan: Slot, opened: bool },
    /// 改写外层变量的 lambda 传给本函数的专用版本：直接调用其本体，捕获的借用由调用方传入。
    Worker(ROp),
}

impl Builder<'_, '_> {
    /// 回调只能经函数视图调用时返回该视图；具体闭包返回 `None`。
    pub(super) fn callback_view(
        &mut self,
        action: ExpressionId,
        loan: Slot,
    ) -> Result<Option<CallbackView>, LoweringError> {
        let EntityType::Loan { target, .. } = self.body.slots[loan.0] else {
            return Ok(None);
        };
        if matches!(
            self.types.ssa_types.get(target.index()),
            Some(SsaTypeKind::CallableView { .. })
        ) {
            return Ok(Some(CallbackView::View {
                loan,
                opened: false,
            }));
        }
        // 捕获的函数值由外层拥有，同样只能打开视图。
        let root = self.ungrouped_expr(action)?;
        let (Expression::Name, span) = self.node(root)? else {
            return Ok(None);
        };
        let Ok(symbol) = self.reference(span) else {
            return Ok(None);
        };
        let Some(view) = self.captured_callable_view(symbol) else {
            return Ok(None);
        };
        let loan = self.value(
            ROp::CallableViewOf { source: loan },
            EntityType::Loan {
                kind: LoanKind::Shared,
                target: view,
            },
            span,
        )?;
        Ok(Some(CallbackView::View { loan, opened: true }))
    }

    /// 本函数的专用版本以 `f` 作回调时的直接调用；槽位借用由 [`Self::map_callback_view`] 补上。
    pub(super) fn worker_callback(
        &mut self,
        call: ExpressionId,
        action: ExpressionId,
    ) -> Result<Option<CallbackView>, LoweringError> {
        let call = self.unit(call);
        let root = self.ungrouped_expr(action)?;
        let (_, span) = self.node(root)?;
        let symbol = self.reference(span).ok();
        let Some(worker) = self
            .direct_capture_worker
            .as_mut()
            .filter(|worker| Some(worker.formal) == symbol)
        else {
            return Ok(None);
        };
        if !worker.invokes.contains(&call) {
            return Err(error(LoweringErrorKind::MissingFact, span));
        }
        worker.emitted.insert(call);
        Ok(Some(CallbackView::Worker(ROp::DirectCall {
            callee: worker.thunk,
            receiver: None,
            arguments: worker.capture_slots.clone(),
        })))
    }

    /// 键存在时把槽位借给视图并返回 `true`，否则返回 `false`。
    pub(super) fn map_callback_view(
        &mut self,
        source: Slot,
        key: Slot,
        view: CallbackView,
        result_ty: SsaTypeId,
        span: Span,
    ) -> Result<Slot, LoweringError> {
        let EntityType::Loan { target: map, .. } = self.body.slots[source.0] else {
            return Err(error(LoweringErrorKind::InvalidModel, span));
        };
        let Some(&SsaTypeKind::MapContainer { value, .. }) = self.types.ssa_types.get(map.index())
        else {
            return Err(error(LoweringErrorKind::InvalidModel, span));
        };
        let result = self.value(
            ROp::MapContains { owner: source, key },
            EntityType::Value(result_ty),
            span,
        )?;
        let found = self.body.block();
        let done = self.body.block();
        self.terminate(
            RTerm::Branch {
                condition: result,
                when_true: found,
                when_false: done,
            },
            span,
        )?;
        let mark = self.enter(found);
        let slot = self.value(
            ROp::MapRequireValue { source, key },
            EntityType::Loan {
                kind: LoanKind::Shared,
                target: value,
            },
            span,
        )?;
        let mut opened = None;
        let invoke = match view {
            CallbackView::View {
                loan: view,
                opened: scoped,
            } => {
                opened = scoped.then_some(view);
                ROp::CallableInvokeView {
                    view,
                    arguments: vec![slot],
                }
            }
            CallbackView::Worker(mut call) => {
                if let ROp::DirectCall { arguments, .. } = &mut call {
                    arguments.push(slot);
                }
                call
            }
        };
        self.push(invoke, Vec::new(), span)?;
        self.push(ROp::BorrowEnd { loan: slot }, Vec::new(), span)?;
        self.leave_unclaimed(mark, span)?;
        self.goto(done, span)?;
        let mark = self.enter(done);
        self.leave_unclaimed(mark, span)?;
        if let Some(loan) = opened {
            self.push(ROp::BorrowEnd { loan }, Vec::new(), span)?;
        }
        Ok(result)
    }
}
