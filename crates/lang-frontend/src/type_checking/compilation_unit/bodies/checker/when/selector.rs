//! Selector type checking and private writeback edges.

use super::*;
use crate::{parser::BinaryOperator, type_checking::integer_range::select_range_operation};

pub(super) struct WhenConditionCheck {
    pub(super) coverage: Vec<CoverageAtom>,
    pub(super) facts: BTreeMap<FlowKey, UnitTypeId>,
    pub(super) valid: bool,
    pub(super) non_null: bool,
    pub(super) operand: Option<(ExpressionId, ExpressionCheck)>,
}

impl BodyChecker<'_> {
    pub(super) fn pending_when_selector_edges(
        &self,
        source: SourceUnitId,
        subjectless: bool,
        checked: &WhenConditionCheck,
    ) -> Result<PendingBooleanEdges, CompilationUnitTypeError> {
        if let Some((operand, result)) = checked.operand {
            if !self.has_pending_expression_exit(source, operand, result)? {
                return Ok(PendingBooleanEdges::default());
            }
            if subjectless && checked.valid {
                return self.boolean_pending_edges(source, operand, &self.flow_versions);
            }
        }
        let keys: BTreeSet<_> = self.flow_versions.pending_keys().collect();
        Ok(PendingBooleanEdges {
            yes: Some(keys.clone()),
            no: Some(keys),
        })
    }

    pub(super) fn when_selector_pending(
        &self,
        source: SourceUnitId,
        condition: &WhenCondition,
        deferred: usize,
    ) -> bool {
        match condition {
            WhenCondition::Expression(expression) | WhenCondition::Contains { expression, .. } => {
                let key = UnitExpressionId::new(source, *expression);
                self.parts
                    .expression_types
                    .get(&key)
                    .is_some_and(|&ty| self.replacement_value_pending(key, ty, deferred))
            }
            WhenCondition::TypeTest { type_ref, .. } => {
                let key = UnitTypeRefId::new(source, *type_ref);
                self.parts
                    .type_ref_types
                    .get(&key)
                    .is_some_and(|&ty| self.contains_unresolved_call_type(ty))
            }
        }
    }

    /// 泛型 enum 的无载荷 case 值条件从主体类型取得类型实参（Guide 06）；其他 enum 的 case
    /// 不受主体影响，保留既有推断与关系诊断。
    fn generic_case_expected(
        &self,
        source: SourceUnitId,
        condition: ExpressionId,
        subject: UnitTypeId,
    ) -> Result<Option<UnitTypeId>, CompilationUnitTypeError> {
        let Some(CoverageAtom::Case(case)) = self.coverage_for_expression(source, condition)?
        else {
            return Ok(None);
        };
        let types = self.signatures.types();
        let mut root = subject;
        while let Some(UnitTypeKind::Nullable(inner) | UnitTypeKind::EnumCase { root: inner, .. }) =
            types.get(root)
        {
            root = *inner;
        }
        let Some(UnitTypeKind::Nominal {
            declaration,
            arguments,
        }) = types.get(root)
        else {
            return Ok(None);
        };
        let owns_case = self
            .signatures
            .declaration(*declaration)
            .and_then(|signature| signature.nominal())
            .is_some_and(|nominal| {
                nominal
                    .enum_cases()
                    .iter()
                    .any(|candidate| candidate.type_symbol() == case)
            });
        Ok((owns_case && !arguments.is_empty()).then_some(root))
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn check_when_condition(
        &mut self,
        source: SourceUnitId,
        subject_operand: Option<(ExpressionId, UnitTypeId)>,
        selector: Option<crate::type_checking::UnitWhenSelector>,
        subject_key: Option<FlowKey>,
        domain: Option<&[CoverageAtom]>,
        condition: &WhenCondition,
        return_type: UnitTypeId,
    ) -> Result<WhenConditionCheck, CompilationUnitTypeError> {
        let subject = subject_operand.map(|(_, ty)| ty);
        match condition {
            WhenCondition::Expression(expression) => {
                let is_null = self.is_null_comparison_literal(source, *expression)?;
                let expected = subject.filter(|ty| {
                    is_null
                        && matches!(
                            self.signatures.types().get(*ty),
                            Some(UnitTypeKind::Nullable(_))
                        )
                });
                // 普通条件等价于 `subject == condition`，单侧整数字面量因此随主体定型
                // （Guide 03）；主体自身也是字面量时两侧各按默认规则定型。
                let expected = match subject_operand {
                    Some((operand, subject))
                        if !is_null
                            && self.contextual_integer_types(source, operand)?.is_empty() =>
                    {
                        self.literal_operand_expected(source, *expression, subject)?
                    }
                    _ => expected,
                };
                let case_expected = match subject {
                    Some(subject) if expected.is_none() => {
                        self.generic_case_expected(source, *expression, subject)?
                    }
                    _ => None,
                };
                self.when_case_expected = case_expected.is_some();
                let result = self.check_expression(
                    source,
                    *expression,
                    expected.or(case_expected),
                    None,
                    return_type,
                );
                self.when_case_expected = false;
                let result = result?;
                let valid = if let Some(subject) = subject {
                    (self.assignable(result.ty, subject) || self.assignable(subject, result.ty))
                        && (is_null || !self.signatures.rejects_equality(subject, result.ty))
                } else {
                    self.is_builtin(result.ty, BuiltinType::Boolean)
                };
                if !valid && !self.is_error(result.ty) && !self.is_deferred(result.ty) {
                    let primary = self.expression_span(source, *expression)?;
                    let label = subject_operand
                        .map(|(operand, _)| self.expression_span(source, operand))
                        .transpose()?;
                    self.emit_maybe_label(
                        codes::INVALID_WHEN_CONDITION,
                        "when condition does not match its subject form or type",
                        primary,
                        label,
                        "when subject appears here",
                    )?;
                }
                let valid = valid && !self.is_error(result.ty) && !self.is_deferred(result.ty);
                let non_null = valid
                    && !is_null
                    && !matches!(
                        self.signatures.types().get(result.ty),
                        Some(UnitTypeKind::Nullable(_))
                    );
                let coverage = if subject.is_some() && valid {
                    self.coverage_for_expression(source, *expression)?
                        .into_iter()
                        .collect()
                } else {
                    Vec::new()
                };
                let facts = self.facts_for_single_case(subject, subject_key, &coverage)?;
                Ok(WhenConditionCheck {
                    coverage,
                    facts,
                    valid,
                    non_null,
                    operand: Some((*expression, result)),
                })
            }
            WhenCondition::TypeTest {
                operator_span,
                negated,
                type_ref,
            } => {
                let target = self.resolve_type_test_ref(source, *type_ref, subject)?;
                let Some(subject) = subject else {
                    let target_span = self
                        .file(source)
                        .ast()
                        .type_refs()
                        .get(*type_ref)
                        .map_err(TypeCheckingError::from)?
                        .span();
                    self.emit_maybe_label(
                        codes::INVALID_WHEN_CONDITION,
                        "subjectless when cannot use an omitted-subject type test",
                        *operator_span,
                        Some(target_span),
                        "type-test target appears here",
                    )?;
                    return Ok(WhenConditionCheck {
                        coverage: Vec::new(),
                        facts: BTreeMap::new(),
                        valid: false,
                        non_null: false,
                        operand: None,
                    });
                };
                let valid = self.is_error(target)
                    || self.is_error(subject)
                    || self.valid_type_test_relation(subject, target);
                if !valid {
                    let target_span = self
                        .file(source)
                        .ast()
                        .type_refs()
                        .get(*type_ref)
                        .map_err(TypeCheckingError::from)?
                        .span();
                    self.emit_maybe_label(
                        codes::INVALID_TYPE_TEST,
                        "type test target is not runtime-testable from the when subject",
                        *operator_span,
                        Some(target_span),
                        "invalid type-test target",
                    )?;
                }
                let valid = valid && !self.is_error(target) && !self.is_deferred(target);
                let non_null = valid
                    && !*negated
                    && !matches!(
                        self.signatures.types().get(target),
                        Some(UnitTypeKind::Nullable(_))
                    );
                let mut coverage = match self.signatures.types().get(target) {
                    Some(UnitTypeKind::EnumCase { case, .. }) if valid => {
                        vec![CoverageAtom::Case(*case)]
                    }
                    _ => Vec::new(),
                };
                if *negated
                    && let Some(domain) = domain
                    && !coverage.is_empty()
                {
                    coverage = domain
                        .iter()
                        .copied()
                        .filter(|atom| !coverage.contains(atom))
                        .collect();
                }
                let facts = self.facts_for_single_case(Some(subject), subject_key, &coverage)?;
                Ok(WhenConditionCheck {
                    coverage,
                    facts,
                    valid,
                    non_null,
                    operand: None,
                })
            }
            WhenCondition::Contains {
                operator_span,
                expression,
                negated,
            } => {
                let result = self.check_expression(source, *expression, None, None, return_type)?;
                let operator = if *negated {
                    BinaryOperator::NotIn
                } else {
                    BinaryOperator::In
                };
                // The nullable selector has the same endpoint type contract
                // on its present path. Leave unknown/non-Range cases untouched.
                let width_mismatch = subject.is_some()
                    && result.falls_through
                    && subject
                        .and_then(|ty| match self.signatures.types().get(ty) {
                            Some(UnitTypeKind::Nullable(inner)) => self.builtin_kind(*inner),
                            _ => self.builtin_kind(ty),
                        })
                        .filter(|kind| matches!(kind, BuiltinType::Int | BuiltinType::Long))
                        .is_some_and(|kind| {
                            matches!(
                                select_range_operation(
                                    operator,
                                    Some(kind),
                                    self.builtin_kind(result.ty),
                                ),
                                Some(None)
                            )
                        });
                let valid = if subject.is_none() {
                    self.emit(
                        codes::INVALID_WHEN_CONDITION,
                        "subjectless when cannot use an omitted-subject contains condition",
                        *operator_span,
                    )?;
                    false
                } else if width_mismatch {
                    let subject_span = subject_operand
                        .map(|(operand, _)| self.expression_span(source, operand))
                        .transpose()?;
                    self.emit_maybe_label(
                        codes::INVALID_WHEN_CONDITION,
                        "when subject and integer Range endpoints must have the same type",
                        *operator_span,
                        subject_span,
                        "when subject appears here",
                    )?;
                    false
                } else if let Some((subject, ty)) = subject_operand {
                    self.check_map_when_membership(
                        source,
                        selector,
                        (subject, ty),
                        (*expression, result),
                        *negated,
                    )?
                } else {
                    false
                };
                Ok(WhenConditionCheck {
                    coverage: Vec::new(),
                    facts: BTreeMap::new(),
                    valid,
                    non_null: false,
                    operand: Some((*expression, result)),
                })
            }
        }
    }
}
