//! subjectful `when` 的 `in c` / `!in c` 条件：整数 Range、Map 与顺序容器（SPEC-0981）。
//! 该条件不贡献覆盖，也不建立流事实。
use super::{selector::WhenConditionCheck, *};
use crate::type_checking::UnitWhenSelector;

impl BodyChecker<'_> {
    /// subject 先于全部条件独立定型；`c` 不从 subject 取得 expected type。
    pub(super) fn check_when_membership(
        &mut self,
        (source, return_type): (SourceUnitId, UnitTypeId),
        subject: Option<(ExpressionId, UnitTypeId)>,
        selector: Option<UnitWhenSelector>,
        (operator_span, negated, receiver): (Span, bool, ExpressionId),
    ) -> Result<WhenConditionCheck, CompilationUnitTypeError> {
        let result = self.check_expression(source, receiver, None, None, return_type)?;
        let valid = if let Some(subject) = subject {
            self.when_membership_valid(
                source,
                subject,
                selector,
                (operator_span, negated),
                (receiver, result),
            )?
        } else {
            self.emit(
                codes::INVALID_WHEN_CONDITION,
                "subjectless when cannot use an omitted-subject contains condition",
                operator_span,
            )?;
            false
        };
        Ok(WhenConditionCheck {
            coverage: Vec::new(),
            facts: BTreeMap::new(),
            valid,
            non_null: false,
            operand: Some((receiver, result)),
        })
    }

    fn when_membership_valid(
        &mut self,
        source: SourceUnitId,
        subject: (ExpressionId, UnitTypeId),
        selector: Option<UnitWhenSelector>,
        (operator_span, negated): (Span, bool),
        receiver: (ExpressionId, ExpressionCheck),
    ) -> Result<bool, CompilationUnitTypeError> {
        let (receiver_id, rhs) = receiver;
        if !rhs.falls_through || self.is_error(rhs.ty) || self.is_deferred(rhs.ty) {
            return Ok(true);
        }
        if self.range_subject_mismatch(subject.1, rhs.ty) {
            let label = self.expression_span(source, subject.0)?;
            self.emit_maybe_label(
                codes::INVALID_WHEN_CONDITION,
                "when subject and integer Range endpoints must have the same type",
                operator_span,
                Some(label),
                "when subject appears here",
            )?;
            return Ok(false);
        }
        if matches!(
            self.builtin_kind(rhs.ty),
            Some(BuiltinType::IntRange | BuiltinType::LongRange)
        ) {
            return Ok(true);
        }
        if self.map_parts(rhs.ty).is_some() {
            return self.check_map_when_membership(source, selector, subject, receiver, negated);
        }
        if let Some(valid) =
            self.check_sequential_when_membership(source, selector, subject, receiver, negated)?
        {
            return Ok(valid);
        }
        // 右侧不是可 `in` 的类型：与二元形态一样留给最终准入 L0165，不在这里新增用户诊断。
        let deferred = self.deferred_type(crate::type_checking::DeferredReason::WhenTyping);
        self.parts
            .expression_types
            .insert(UnitExpressionId::new(source, receiver_id), deferred);
        Ok(false)
    }

    /// Range 的端点类型必须等于主体类型；`Int?` / `Long?` 主体按其非空值比较。
    fn range_subject_mismatch(&self, subject: UnitTypeId, range: UnitTypeId) -> bool {
        let endpoint = match self.builtin_kind(range) {
            Some(BuiltinType::IntRange) => BuiltinType::Int,
            Some(BuiltinType::LongRange) => BuiltinType::Long,
            _ => return false,
        };
        if self.is_error(subject) || self.is_deferred(subject) {
            return false;
        }
        let subject = match self.signatures.types().get(subject) {
            Some(UnitTypeKind::Nullable(inner)) => *inner,
            _ => subject,
        };
        !self.is_builtin(subject, BuiltinType::Nothing) && !self.is_builtin(subject, endpoint)
    }
}
