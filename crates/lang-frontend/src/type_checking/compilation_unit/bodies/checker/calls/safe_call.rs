//! N03：安全方法调用 `r?.method(args...)` 的候选筛选与结果定型（Guide 09 安全调用）。
//!
//! receiver 为 `T?` 或 `T`；只允许 `Borrow` receiver 且返回 owned 值的方法，
//! 拒绝 `inout`/`own` receiver 与借用返回结果；结果类型按 `M?` 包装（已可空时不叠加）。

use crate::{
    ast::ExpressionId,
    diagnostic::codes,
    name_resolution::{Namespace, SourceUnitId, UnitReferenceTarget},
    parser::{CallArgument, Expression},
    source::Span,
    type_checking::{
        BuiltinType, CallableResultSource, CompilationUnitTypeError, ParameterMode,
        TypeCheckingError, UnitExpressionId, UnitTypeId, UnitTypeKind,
    },
};

use super::{BodyChecker, CallCandidate, ExpressionCheck};

pub(super) enum SafeMemberCandidates {
    Candidates(Vec<CallCandidate>),
    Rejected(ExpressionCheck),
    Intrinsic(ExpressionCheck),
}

impl BodyChecker<'_> {
    #[allow(clippy::too_many_arguments)]
    pub(super) fn safe_member_call_candidates(
        &mut self,
        source: SourceUnitId,
        call_expression: ExpressionId,
        call_span: Span,
        receiver: ExpressionId,
        name_span: Span,
        call_arguments_empty: bool,
        return_type: UnitTypeId,
    ) -> Result<SafeMemberCandidates, CompilationUnitTypeError> {
        if self.is_resolved_package_receiver(source, receiver)? {
            return Ok(SafeMemberCandidates::Candidates(Vec::new()));
        }
        let receiver_node = self
            .file(source)
            .ast()
            .expressions()
            .get(receiver)
            .map_err(TypeCheckingError::from)?;
        let receiver_span = match receiver_node.payload() {
            Expression::Member { name_span, .. } => *name_span,
            _ => receiver_node.span(),
        };
        if matches!(
            self.reference(source, receiver_span, Namespace::Type),
            Some(UnitReferenceTarget::Declaration(_))
        ) {
            return Ok(SafeMemberCandidates::Candidates(Vec::new()));
        }
        let receiver_result = self.check_expression(source, receiver, None, None, return_type)?;
        if self.is_error(receiver_result.ty) {
            return Ok(SafeMemberCandidates::Rejected(receiver_result));
        }
        let inner_type = match self.signatures.types().get(receiver_result.ty) {
            Some(UnitTypeKind::Nullable(inner)) => *inner,
            _ => receiver_result.ty,
        };
        if self.is_builtin(inner_type, BuiltinType::Nothing) {
            return Ok(SafeMemberCandidates::Candidates(Vec::new()));
        }
        if call_arguments_empty
            && let Some(result_type) = self.check_safe_string_is_empty(
                source,
                call_expression,
                receiver,
                receiver_result.ty,
                name_span,
            )?
        {
            return Ok(SafeMemberCandidates::Intrinsic(ExpressionCheck {
                ty: result_type,
                falls_through: receiver_result.falls_through,
            }));
        }
        let all =
            self.member_call_candidates_for_receiver_type(source, inner_type, None, name_span)?;
        if all.is_empty() {
            return Ok(SafeMemberCandidates::Candidates(Vec::new()));
        }
        let borrow_only: Vec<_> = all
            .into_iter()
            .filter(|candidate| {
                candidate
                    .receiver
                    .is_some_and(|(mode, _)| mode == ParameterMode::Borrow)
            })
            .collect();
        if borrow_only.is_empty() {
            self.emit(
                codes::CALL_ARGUMENT_MODE,
                "safe call cannot invoke a method that requires an inout or own receiver",
                call_span,
            )?;
            return Ok(SafeMemberCandidates::Rejected(ExpressionCheck {
                ty: self.error_type(),
                falls_through: receiver_result.falls_through,
            }));
        }
        let owned_only: Vec<_> = borrow_only
            .into_iter()
            .filter(|candidate| candidate.result_source == CallableResultSource::Owned)
            .collect();
        if owned_only.is_empty() {
            self.emit(
                codes::UNSUPPORTED_BORROW_FLOW,
                "safe call cannot invoke a method returning a borrowed value; check the receiver for null first",
                call_span,
            )?;
            return Ok(SafeMemberCandidates::Rejected(ExpressionCheck {
                ty: self.error_type(),
                falls_through: receiver_result.falls_through,
            }));
        }
        Ok(SafeMemberCandidates::Candidates(owned_only))
    }

    pub(super) fn is_nullable_safe_call(
        &self,
        source: SourceUnitId,
        callee: ExpressionId,
    ) -> Result<bool, CompilationUnitTypeError> {
        let payload = self
            .file(source)
            .ast()
            .expressions()
            .get(callee)
            .map_err(TypeCheckingError::from)?
            .payload();
        let Expression::Member {
            receiver,
            safe: true,
            ..
        } = payload
        else {
            return Ok(false);
        };
        Ok(self
            .parts
            .expression_types
            .get(&UnitExpressionId::new(source, *receiver))
            .is_some_and(|ty| {
                matches!(
                    self.signatures.types().get(*ty),
                    Some(UnitTypeKind::Nullable(_))
                )
            }))
    }

    pub(super) fn finish_call_result(
        &mut self,
        source: SourceUnitId,
        callee: ExpressionId,
        arguments: &[CallArgument],
        return_type: UnitTypeId,
    ) -> Result<ExpressionCheck, CompilationUnitTypeError> {
        let payload = self
            .file(source)
            .ast()
            .expressions()
            .get(callee)
            .map_err(TypeCheckingError::from)?
            .payload()
            .clone();
        if let Expression::Member {
            receiver,
            safe: true,
            ..
        } = payload
        {
            let result_type = match self.signatures.types().get(return_type) {
                Some(UnitTypeKind::Nullable(_)) => return_type,
                _ => self
                    .signatures
                    .types_mut()
                    .intern(UnitTypeKind::Nullable(return_type)),
            };
            let receiver_nullable = self
                .parts
                .expression_types
                .get(&UnitExpressionId::new(source, receiver))
                .is_some_and(|ty| {
                    matches!(
                        self.signatures.types().get(*ty),
                        Some(UnitTypeKind::Nullable(_))
                    )
                });
            let falls_through = if receiver_nullable {
                self.operand_falls_through(source, receiver)
            } else {
                self.call_operands_fall_through(source, callee, arguments)?
                    && !self.is_builtin(return_type, BuiltinType::Nothing)
            };
            return Ok(ExpressionCheck {
                ty: result_type,
                falls_through,
            });
        }
        Ok(ExpressionCheck {
            ty: return_type,
            falls_through: self.call_operands_fall_through(source, callee, arguments)?
                && !self.is_builtin(return_type, BuiltinType::Nothing),
        })
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn collect_member_candidates(
        &mut self,
        source: SourceUnitId,
        call_expression: ExpressionId,
        call_span: Span,
        callee: ExpressionId,
        receiver: ExpressionId,
        name_span: Span,
        safe: bool,
        type_arguments_empty: bool,
        arguments: &[CallArgument],
        return_type: UnitTypeId,
    ) -> Result<SafeMemberCandidates, CompilationUnitTypeError> {
        if !safe {
            return Ok(SafeMemberCandidates::Candidates(
                self.member_call_candidates(source, receiver, name_span, return_type)?,
            ));
        }
        let outcome = self.safe_member_call_candidates(
            source,
            call_expression,
            call_span,
            receiver,
            name_span,
            type_arguments_empty && arguments.is_empty(),
            return_type,
        )?;
        if matches!(outcome, SafeMemberCandidates::Rejected(_)) {
            self.check_recovery_call_arguments(source, callee, arguments, return_type)?;
        }
        Ok(outcome)
    }

    pub(super) fn with_safe_call_flow_isolation(
        &mut self,
        source: SourceUnitId,
        callee: ExpressionId,
        f: impl FnOnce(&mut Self) -> Result<ExpressionCheck, CompilationUnitTypeError>,
    ) -> Result<ExpressionCheck, CompilationUnitTypeError> {
        let saved = self
            .is_nullable_safe_call(source, callee)?
            .then(|| (self.flow_facts.clone(), self.flow_versions.clone()));
        let result = f(self);
        if let Some((facts, versions)) = saved {
            self.flow_facts = facts;
            self.flow_versions = versions;
        }
        result
    }
}
