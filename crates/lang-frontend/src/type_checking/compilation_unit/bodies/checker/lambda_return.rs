//! SPEC-0916：无 expected type 的无参 lambda 的结果类型 `R`。
//!
//! body 内每个退出该 lambda 的 `return value`（裸 `return` 为 `Unit`）与可落空的尾值，按源码
//! 顺序作与 if 分支相同的封闭 join（Guide 06）；没有任何正常结果时 `R` 为 `Nothing`。
//! 无公共类型报 L0089：primary 为后出现的结果，label 指向首个结果。

use crate::{
    ast::{ExpressionId, StatementId},
    diagnostic::codes,
    name_resolution::SourceUnitId,
    source::Span,
    type_checking::{TypeCheckingError, UnitTypeId},
};

use super::{BodyChecker, BuiltinType, CompilationUnitTypeError, ExpressionCheck};

impl BodyChecker<'_> {
    /// 在收集中的 lambda 里登记 `return value` 的值类型；具名函数与有 expected 的 lambda 不登记。
    pub(super) fn note_lambda_return(
        &mut self,
        source: SourceUnitId,
        value: ExpressionId,
        ty: UnitTypeId,
        return_type: UnitTypeId,
    ) -> Result<(), CompilationUnitTypeError> {
        if !self.is_deferred(return_type) || self.lambda_return_values.is_none() {
            return Ok(());
        }
        let span = self
            .file(source)
            .ast()
            .expressions()
            .get(value)
            .map_err(TypeCheckingError::from)?
            .span();
        if let Some(returns) = self.lambda_return_values.as_mut() {
            returns.push((ty, span));
        }
        Ok(())
    }

    /// 裸 `return` 以 `Unit` 结果登记。
    pub(super) fn note_bare_lambda_return(&mut self, keyword_span: Span, return_type: UnitTypeId) {
        if self.is_deferred(return_type) && self.lambda_return_values.is_some() {
            let unit = self.builtin(BuiltinType::Unit);
            if let Some(returns) = self.lambda_return_values.as_mut() {
                returns.push((unit, keyword_span));
            }
        }
    }

    /// 把收集到的 return 值类型与 body 结果（不落空时已是 `Nothing`）合成 lambda 的 `R`。
    pub(super) fn join_lambda_results(
        &mut self,
        source: SourceUnitId,
        body: StatementId,
        checked: ExpressionCheck,
        returns: &[(UnitTypeId, Span)],
    ) -> Result<ExpressionCheck, CompilationUnitTypeError> {
        if returns.is_empty() || self.is_error(checked.ty) {
            return Ok(checked);
        }
        let body_span = self
            .file(source)
            .ast()
            .statements()
            .get(body)
            .map_err(TypeCheckingError::from)?
            .span();
        let (first_ty, first_span) = returns[0];
        let mut joined = first_ty;
        // 尾值在源码上位于所有 return 之后；不落空的 body 结果是 Nothing，join 时取另一侧。
        let tail = [(checked.ty, body_span)];
        for &(ty, span) in returns[1..].iter().chain(&tail) {
            match self.join_control_types(joined, ty) {
                Some(next) => joined = next,
                None => {
                    self.emit_maybe_label(
                        codes::NO_COMMON_BRANCH_TYPE,
                        "lambda results do not have a common type",
                        span,
                        Some(first_span),
                        format!(
                            "first result has type {}",
                            self.type_names([first_ty, ty])[0]
                        ),
                    )?;
                    return Ok(ExpressionCheck {
                        ty: self.error_type(),
                        falls_through: checked.falls_through,
                    });
                }
            }
        }
        Ok(ExpressionCheck {
            ty: joined,
            falls_through: checked.falls_through,
        })
    }
}
