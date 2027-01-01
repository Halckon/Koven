//! compilation-unit lambda 的 function pointer/concrete closure、thunk 与调用 lowering。
pub(in crate::ssa) mod previous_choice_preflight;

use lang_frontend::ownership_checking::UnitLoweringFacts;
pub(in crate::ssa) mod alternative_owned;
mod capture_layout;
mod declaration;
pub(in crate::ssa) mod direct_borrowed;
pub(in crate::ssa) mod mixed_owned_wrapper;
pub(super) use declaration::refine_map_thunk;
pub(super) mod guarded_layout;
pub(super) mod local_nullable;
mod moved_callable;
mod nested;
pub(super) mod nested_planned;
pub(super) mod receiver_capture;
mod refine_callables;
#[cfg(test)]
mod scoped_nested_callable;
pub(in crate::ssa) mod stored;
pub(super) use refine_callables::refine_callables;
pub(in crate::ssa) mod rotating_outer;

use std::collections::BTreeMap;

use lang_frontend::{
    ast::{ExpressionId, StatementId},
    name_resolution::{
        Namespace, SourceUnitId, SymbolKind, UnitSymbolId, ValidatedCompilationUnitNames,
    },
    ownership_checking::{ClosureCaptureEffect, ClosureCaptureMode, UnitClosureCaptureSource},
    parser::Expression,
    source::Span,
    type_checking::{
        BuiltinType, Copyability, ParameterMode, UnitExpressionId, UnitTypeId, UnitTypeKind,
    },
};

use super::{
    FunctionPlan, LoweredValue, UnitExpressionLowerer, builtin_type, lowering_error, require_value,
    resolve_concrete_type, span_contains, span_key, strictly_contains,
    type_lower::UnitTypeLowering,
};
use crate::ssa::{
    LoweringError, LoweringErrorKind,
    model::{
        ClosureCaptureMode as SsaCaptureMode, ClosureCaptureType, EntityType, FunctionId, LoanKind,
        Module, Operation, Origin, SsaTypeId,
    },
};

pub(super) type CallableLayouts = BTreeMap<
    (
        crate::ssa::lowering_support::callable_instances::SourceToken,
        UnitExpressionId,
    ),
    CallableLayout,
>;

pub(in crate::ssa) type CallablePlanKey = (FunctionId, UnitExpressionId);

#[derive(Clone, Copy)]
pub(in crate::ssa) struct CapturePlan {
    symbol: UnitSymbolId,
    unit_ty: UnitTypeId,
    ty: SsaTypeId,
    storage: SsaTypeId,
    callable_view: Option<SsaTypeId>,
    concrete_view_source: Option<SsaTypeId>,
    mode: ClosureCaptureMode,
    borrow_kind: Option<lang_frontend::ownership_checking::LoanKind>,
    effect: ClosureCaptureEffect,
    span: Span,
}

pub(in crate::ssa) struct CallableLayout {
    enclosing: Option<UnitExpressionId>,
    identity: String,
    parameters: Vec<EntityType>,
    returns: Vec<SsaTypeId>,
    source_unit: SourceUnitId,
    pub(super) callable: SsaTypeId,
    environment: Option<SsaTypeId>,
    body: StatementId,
    span: Span,
    parameter_symbols: Vec<UnitSymbolId>,
    parameter_modes: Vec<ParameterMode>,
    return_type: UnitTypeId,
    result_expression: Option<ExpressionId>,
    captures: Vec<CapturePlan>,
    substitutions: BTreeMap<UnitSymbolId, UnitTypeId>,
    static_self: Option<UnitTypeId>,
}

#[derive(Clone)]
pub(in crate::ssa) struct CallablePlan {
    pub(in crate::ssa) scope: FunctionId,
    enclosing: Option<UnitExpressionId>,
    pub(in crate::ssa) source_token: crate::ssa::lowering_support::callable_instances::SourceToken,
    pub(in crate::ssa) source_unit: SourceUnitId,
    pub(in crate::ssa) expression: UnitExpressionId,
    pub(in crate::ssa) callable: SsaTypeId,
    pub(in crate::ssa) environment: Option<SsaTypeId>,
    pub(in crate::ssa) thunk: FunctionId,
    pub(in crate::ssa) body: StatementId,
    pub(in crate::ssa) span: Span,
    pub(in crate::ssa) parameter_symbols: Vec<UnitSymbolId>,
    pub(in crate::ssa) parameter_modes: Vec<ParameterMode>,
    pub(in crate::ssa) return_type: UnitTypeId,
    pub(in crate::ssa) result_expression: Option<ExpressionId>,
    pub(in crate::ssa) captures: Vec<CapturePlan>,
    pub(in crate::ssa) substitutions: BTreeMap<UnitSymbolId, UnitTypeId>,
    pub(in crate::ssa) static_self: Option<UnitTypeId>,
}

/// The lambdas lowered inside `scope`, as the refinement layer sees them (ADR-0034).
pub(in crate::ssa) fn declare(
    module: &mut Module,
    plans: &[FunctionPlan],
    layouts: CallableLayouts,
) -> Result<BTreeMap<CallablePlanKey, CallablePlan>, LoweringError> {
    let owners = plans
        .iter()
        .map(|plan| (plan.instance.source_token(), plan.id))
        .collect::<BTreeMap<_, _>>();
    let mut staged = BTreeMap::new();
    for ((source, expression), layout) in layouts {
        let scope = *owners
            .get(&source)
            .ok_or_else(|| lowering_error(LoweringErrorKind::MissingFact, layout.span))?;
        let thunk = declaration::thunk(
            module,
            &layout.identity,
            layout.callable,
            layout.returns,
            layout.parameters,
            layout.span,
        )?;
        staged.insert(
            (source, expression),
            (
                layout.enclosing,
                CallablePlan {
                    scope,
                    enclosing: layout.enclosing,
                    source_token: source,
                    source_unit: layout.source_unit,
                    expression,
                    callable: layout.callable,
                    environment: layout.environment,
                    thunk,
                    body: layout.body,
                    span: layout.span,
                    parameter_symbols: layout.parameter_symbols,
                    parameter_modes: layout.parameter_modes,
                    return_type: layout.return_type,
                    result_expression: layout.result_expression,
                    captures: layout.captures,
                    substitutions: layout.substitutions,
                    static_self: layout.static_self,
                },
            ),
        );
    }
    nested::bind_enclosing_thunks(staged)
}

impl UnitExpressionLowerer<'_> {
    pub(super) fn lower_callable_literal(
        &mut self,
        expression: ExpressionId,
        span: Span,
    ) -> Result<LoweredValue, LoweringError> {
        let plan = self
            .callable_plans
            .get(&(
                self.function.id,
                UnitExpressionId::new(self.source_unit, expression),
            ))
            .cloned()
            .ok_or_else(|| lowering_error(LoweringErrorKind::UnsupportedNode, span))?;
        // Captured closures are lowered by `ssa::refine` (SPEC-0370 / SPEC-0393).
        if let Some(capture) = plan.captures.first() {
            let err_span = if self.closure_binding_context {
                capture.span
            } else {
                span
            };
            return Err(lowering_error(LoweringErrorKind::UnsupportedNode, err_span));
        }
        let (_, results) = self
            .function
            .append_instruction(
                self.block,
                Operation::FunctionAddress { target: plan.thunk },
                vec![EntityType::Value(plan.callable)],
                Origin::Source(span),
            )
            .map_err(|_| lowering_error(LoweringErrorKind::InvalidModel, span))?;
        Ok(LoweredValue::Value(require_value(results[0], span)?))
    }

    pub(super) fn closure_origin(
        &self,
        expression: ExpressionId,
    ) -> Result<Option<UnitExpressionId>, LoweringError> {
        let node = self
            .parsed
            .ast()
            .expressions()
            .get(expression)
            .map_err(|_| LoweringError {
                kind: LoweringErrorKind::MissingFact,
                span: None,
            })?;
        match node.payload() {
            Expression::Lambda { .. } => {
                Ok(Some(UnitExpressionId::new(self.source_unit, expression)))
            }
            Expression::Group { expression } => self.closure_origin(*expression),
            _ => Ok(None),
        }
    }
}

pub(in crate::ssa) mod layout;

impl CallablePlan {
    pub(super) fn staged_identity_capture_matches(
        &self,
        source: crate::ssa::unit_plan::ordinary_identity_candidate::AuthoredIdentity,
        unit_ty: UnitTypeId,
        physical: SsaTypeId,
    ) -> bool {
        let [capture] = self.captures.as_slice() else {
            return false;
        };
        capture.symbol == source.source.captured
            && capture.unit_ty == unit_ty
            && capture.ty == physical
            && capture.storage == physical
            && capture.callable_view.is_none()
            && capture.concrete_view_source.is_none()
            && capture.mode == ClosureCaptureMode::Owned
            && capture.borrow_kind.is_none()
            && capture.effect == ClosureCaptureEffect::Move
            && capture.span == source.capture_reference_span
    }
}
