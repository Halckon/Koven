//! Closure capture eligibility and nested-lambda fact boundaries.
use lang_frontend::{
    ownership_checking::{ClosureCaptureEffect, ClosureCaptureMode},
    source::Span,
    type_checking::{Copyability, ParameterMode},
};

use super::Checker;
use crate::ssa::{
    refine::{RefineBody, RefineCapture},
    unit_lower::strictly_contains,
};

impl Checker<'_, '_> {
    /// Shared captures borrow a known binding; owned captures copy a Copyable one or move
    /// an owned one.
    pub(super) fn capture_supported(&self, capture: &RefineCapture) -> bool {
        let symbol = capture.symbol;
        if self.inputs.is_receiver_capture(symbol) {
            // A receiver held through a loan is lent on as shared. An owned receiver is lent in
            // place; the frontend keeps its cleanup behind the closure's last use.
            return self.inputs.receiver.is_some_and(|receiver| {
                receiver.ty == capture.unit_ty && self.storage_type(receiver.ty)
            }) && capture.mode == ClosureCaptureMode::Shared
                && capture.effect == ClosureCaptureEffect::Borrow
                && capture.borrow_kind
                    == Some(lang_frontend::ownership_checking::LoanKind::Shared);
        }
        let Some(ty) = self.symbol_type(symbol) else {
            return false;
        };
        if !matches!(
            (capture.mode, capture.borrow_kind),
            (ClosureCaptureMode::Shared, Some(_)) | (ClosureCaptureMode::Owned, None)
        ) || !self.known.contains(&symbol)
        {
            return false;
        }
        if capture.borrow_kind == Some(lang_frontend::ownership_checking::LoanKind::Exclusive) {
            // ADR-0036：独占捕获只取自根槽、`inout` 形参或外层闭包的独占捕获。
            return capture.effect == ClosureCaptureEffect::Borrow
                && self.storage_type(ty)
                && self.parameter_mode(symbol) == Some(ParameterMode::Inout);
        }
        if self.relays_captured_view(capture) {
            return true;
        }
        if capture.checked_callable_layout {
            return matches!(
                (capture.mode, capture.effect),
                (ClosureCaptureMode::Owned, ClosureCaptureEffect::Move)
                    | (ClosureCaptureMode::Shared, ClosureCaptureEffect::Borrow)
            ) && self.callable_ssa_types.get(&symbol) == Some(&capture.ty);
        }
        if self.view_parameter(symbol) && self.inputs.parameters.contains(&symbol) {
            return capture.mode == ClosureCaptureMode::Shared
                && capture.effect == ClosureCaptureEffect::Borrow
                && self.inputs.views.get(&ty) == Some(&capture.ty);
        }
        if !self.storage_type(ty) {
            return false;
        }
        let mode = self.parameter_mode(symbol);
        match (capture.mode, capture.effect) {
            // `inout` 形参在闭包存活期间以共享借用再借出，期间的写入已由前端拒绝（SPEC-1569）。
            (ClosureCaptureMode::Shared, _) => true,
            (ClosureCaptureMode::Owned, ClosureCaptureEffect::Copy) => {
                self.copyability_of(ty) == Copyability::Copyable
                    && (mode != Some(ParameterMode::Inout) || self.inputs.lives_in_slot(symbol))
            }
            (ClosureCaptureMode::Owned, ClosureCaptureEffect::Move) => self.owned_proof(symbol),
            _ => false,
        }
    }

    /// 当前闭包已捕获的函数值，再由内层闭包只读捕获：环境中已有它的视图，或能取得视图的完整布局。
    fn relays_captured_view(&self, capture: &RefineCapture) -> bool {
        let RefineBody::Lambda(thunk) = &self.inputs.body else {
            return false;
        };
        // 函数形参本就是视图；局部函数值另有具体布局。
        let parameter_view = self.inputs.views.get(&capture.unit_ty) == Some(&capture.ty);
        let Some(view) = capture
            .captured_view
            .or(parameter_view.then_some(capture.ty))
        else {
            return false;
        };
        capture.mode == ClosureCaptureMode::Shared
            && capture.effect == ClosureCaptureEffect::Borrow
            && thunk.captures.iter().any(|outer| {
                outer.symbol == capture.symbol
                    && (outer.target == view
                        || (outer.callable_view == Some(view) && outer.target == capture.ty))
            })
    }

    /// Facts inside a nested lambda body belong to its thunk, not to this body.
    pub(in crate::ssa::refine::subset) fn inside_lambda(&self, origin: Span) -> bool {
        let current = match &self.inputs.body {
            RefineBody::Lambda(thunk) => Some(thunk.expression),
            _ => None,
        };
        let scope = self.inputs.scope_span();
        self.inputs.formed_lambdas().any(|lambda| {
            Some(lambda) != current
                && self
                    .inputs
                    .parsed
                    .ast()
                    .expressions()
                    .get(lambda.expression())
                    .is_ok_and(|node| {
                        let span = node.span();
                        scope.is_none_or(|outer| strictly_contains(outer, span))
                            && strictly_contains(span, origin)
                    })
        })
    }
}
