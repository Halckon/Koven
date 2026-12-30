use std::collections::BTreeMap;

use crate::{
    ast::ExpressionId,
    diagnostic::{Diagnostic, Severity},
    name_resolution::{Namespace, ReferenceTarget},
    parser::{Expression, LiteralKind, WhenCondition, WhenEntry},
    source::Span,
};

use super::{
    flow::{FlowKey, intersect_facts},
    pending_boolean::PendingBooleanEdges,
    *,
};

use crate::type_checking::flow_effects::result_edges::{
    bypassed_result_writes, restore_bypassed_writes, splits_boolean_writes,
};
use crate::type_checking::{
    NullableWhenAlternativeDescriptor, NullableWhenDescriptor, NullableWhenEntryDescriptor,
    NullableWhenSubjectCategory, WhenDomain, WhenDomainAtom,
};
use WhenDomainAtom as CoverageAtom;

struct WhenConditionCheck {
    coverage: Vec<CoverageAtom>,
    facts: BTreeMap<FlowKey, TypeId>,
    valid: bool,
    non_null: bool,
    falls_through: bool,
}

impl Checker<'_> {
    #[allow(clippy::too_many_arguments)]
    pub(super) fn check_when(
        &mut self,
        id: ExpressionId,
        keyword_span: Span,
        subject: Option<ExpressionId>,
        entries: Vec<WhenEntry>,
        expected: Option<TypeId>,
        expected_span: Option<Span>,
    ) -> Result<ExprCheck, TypeCheckingError> {
        let mut boolean_subject = None;
        let mut ordinary_boolean_subject = None;
        let (subject_type, subject_completes, mut reaches_remaining) =
            if let Some(subject) = subject {
                let result = self.check_expression(subject, None, None)?;
                if self.is_builtin(result.ty, BuiltinType::Boolean) {
                    let edges = self.pending_boolean_edges(subject, result.falls_through)?;
                    if edges.yes != edges.no {
                        boolean_subject = Some(edges);
                    }
                    let outcomes = self.ordinary_boolean_outcomes(subject);
                    if outcomes != (true, true) {
                        ordinary_boolean_subject = Some(outcomes);
                    }
                }
                (
                    Some(result.ty),
                    result.falls_through,
                    self.pending_expression_exit(subject, result.falls_through),
                )
            } else {
                (None, true, true)
            };
        let subject_key = subject.and_then(|subject| self.stable_flow_key(subject));
        let domain = subject_type.and_then(|ty| self.closed_domain(ty));
        let nullable_inner = subject_type.and_then(|ty| match self.kind(ty) {
            TypeKind::Nullable(inner) => Some(*inner),
            _ => None,
        });
        let diagnostic_start = self.diagnostics.len();
        let baseline = self.flow_facts.clone();
        let baseline_versions = self.flow_versions.clone();
        let subject_version =
            subject_key.map(|key| self.flow_versions.get(&key).copied().unwrap_or_default());
        let mut remaining_versions = baseline_versions.clone();
        let mut remaining_facts = self.flow_facts.clone();
        let mut remaining_pending = self.iteration_recovery.bindings.clone();
        let mut pending_exits = PendingBooleanEdges::default();
        let mut remaining_domain = if let Some((yes, no)) = ordinary_boolean_subject {
            let mut atoms = Vec::new();
            if no {
                atoms.push(CoverageAtom::Boolean(false));
            }
            if yes {
                atoms.push(CoverageAtom::Boolean(true));
            }
            WhenDomain::Finite(atoms)
        } else {
            domain
                .clone()
                .map(WhenDomain::Finite)
                .unwrap_or(WhenDomain::Nullable)
        };
        let mut plans = Vec::new();
        let mut covered = BTreeMap::<CoverageAtom, Span>::new();
        let mut first_else = None;
        let mut has_else = false;
        let mut branches = Vec::new();
        let mut exits = Vec::new();
        let mut selector_stops_miss = false;

        for (entry_index, entry) in entries.iter().enumerate() {
            self.flow_facts = remaining_facts.clone();
            self.flow_versions = remaining_versions.clone();
            self.iteration_recovery.bindings = remaining_pending.clone();
            let input_domain = remaining_domain.clone();
            let mut body_domain = WhenDomain::Empty;
            let mut alternative_plans = Vec::new();
            let mut entry_facts = None;
            let mut entry_versions = None;
            let mut entry_pending = BTreeSet::new();
            let mut reaches_body = false;
            let mut body_has_entry = false;
            let mut entry_source_valid = subject_key.is_some_and(|key| {
                Some(self.flow_versions.get(&key).copied().unwrap_or_default()) == subject_version
            });
            if let Some(else_span) = entry.else_span {
                has_else = true;
                body_domain = input_domain.clone();
                body_has_entry = !body_domain.is_empty();
                remaining_domain = WhenDomain::Empty;
                entry_facts = Some(self.flow_facts.clone());
                entry_versions = Some(self.flow_versions.clone());
                reaches_body = reaches_remaining;
                if reaches_body {
                    entry_pending.extend(&self.iteration_recovery.bindings);
                }
                reaches_remaining = false;
                if let Some(first) = first_else {
                    self.emit_with_label(
                        self.duplicate_when_else_code,
                        "when has more than one else entry",
                        else_span,
                        first,
                        "first else entry appears here",
                    )?;
                } else {
                    first_else = Some(else_span);
                }
                if entry_index + 1 != entries.len() {
                    self.emit_with_label(
                        self.non_final_when_else_code,
                        "else must be the final when entry",
                        else_span,
                        entries[entry_index + 1].span,
                        "a later entry appears here",
                    )?;
                }
            } else {
                for condition in &entry.conditions {
                    let condition_span = self.when_condition_span(condition)?;
                    let before = if subject.is_none()
                        && !remaining_domain.is_empty()
                        && let WhenCondition::Expression(operand) = condition
                        && splits_boolean_writes(self.ast(), *operand)?
                    {
                        Some((
                            *operand,
                            self.flow_facts.clone(),
                            self.flow_versions.clone(),
                        ))
                    } else {
                        None
                    };
                    let ordinary_condition = subject_completes && !remaining_domain.is_empty();
                    let checked =
                        self.check_loop_paths(ordinary_condition, reaches_remaining, |checker| {
                            checker.check_when_condition(
                                subject_type,
                                subject_key,
                                domain.as_deref(),
                                condition,
                            )
                        })?;
                    let literal_case = match (condition, checked.coverage.as_slice()) {
                        (WhenCondition::Expression(_), [CoverageAtom::Boolean(value)]) => {
                            Some(*value)
                        }
                        _ => None,
                    };
                    if literal_case.is_none() {
                        // An evaluated alternative can write bindings before either match edge.
                        boolean_subject = None;
                    }
                    let source_valid = subject_key.is_some_and(|key| {
                        Some(self.flow_versions.get(&key).copied().unwrap_or_default())
                            == subject_version
                    });
                    let (mut matched, mut missed) = if checked.falls_through {
                        split_domain(
                            &remaining_domain,
                            &checked.coverage,
                            checked.non_null,
                            checked.valid,
                        )
                    } else {
                        selector_stops_miss |= !remaining_domain.is_empty();
                        (WhenDomain::Empty, WhenDomain::Empty)
                    };
                    if subject.is_none()
                        && checked.valid
                        && let WhenCondition::Expression(operand) = condition
                    {
                        let (yes, no) = self.syntactic_boolean_outcomes.possible_results(*operand);
                        if !yes {
                            matched = WhenDomain::Empty;
                        }
                        if !no {
                            missed = WhenDomain::Empty;
                        }
                    }
                    // Alternatives are judged against the entry input, while condition effects
                    // persist along evaluation. Never restore pre-condition source proofs.
                    let split = if checked.valid
                        && let Some((operand, facts, versions)) = before
                        && self.flow_versions != versions
                    {
                        let edges = bypassed_result_writes(
                            self.syntactic_boolean_outcomes,
                            operand,
                            |target| self.stable_flow_key(target),
                        )?;
                        Some((facts, versions, edges))
                    } else {
                        None
                    };
                    let condition_facts = if subject.is_none()
                        && checked.valid
                        && checked.falls_through
                        && let WhenCondition::Expression(operand) = condition
                    {
                        Some(self.condition_facts(*operand)?)
                    } else {
                        None
                    };
                    let mut matched_facts = self.flow_facts.clone();
                    if !matched.is_empty() {
                        let mut matched_versions = self.flow_versions.clone();
                        if let Some((true_facts, _)) = &condition_facts {
                            matched_facts =
                                super::flow::extend_facts(&self.types, &matched_facts, true_facts);
                        }
                        if let Some((facts, versions, [yes, _])) = &split {
                            restore_bypassed_writes(
                                &mut matched_facts,
                                &mut matched_versions,
                                facts,
                                versions,
                                yes,
                            );
                        }
                        entry_source_valid &= source_valid;
                        if let (Some(key), Some(inner)) = (subject_key, nullable_inner)
                            && source_valid
                            && matched.is_non_null()
                        {
                            matched_facts.insert(key, inner);
                        }
                        for (key, ty) in &checked.facts {
                            if source_valid {
                                matched_facts.insert(*key, *ty);
                            }
                        }
                        entry_facts = Some(match entry_facts {
                            None => matched_facts,
                            Some(previous) => intersect_facts(&previous, &matched_facts),
                        });
                        entry_versions = Some(match entry_versions {
                            None => matched_versions,
                            Some(previous) => {
                                crate::type_checking::flow_effects::merge_flow_versions(
                                    &previous,
                                    &matched_versions,
                                )
                            }
                        });
                        body_domain = union_domain(body_domain, matched.clone());
                    }
                    body_has_entry |= !matched.is_empty()
                        || (!checked.valid
                            && checked.falls_through
                            && !remaining_domain.is_empty());
                    alternative_plans.push(NullableWhenAlternativeDescriptor {
                        span: condition_span,
                        match_domain: matched.clone(),
                        fallthrough_domain: missed.clone(),
                    });
                    if reaches_remaining {
                        let operand = match condition {
                            WhenCondition::Expression(expression)
                            | WhenCondition::Contains { expression, .. } => Some(*expression),
                            _ => None,
                        };
                        let completes = match operand {
                            Some(expression) => {
                                self.pending_expression_exit(expression, checked.falls_through)
                            }
                            None => true,
                        };
                        let edges = if let (Some(subject), Some(value)) =
                            (&mut boolean_subject, literal_case)
                        {
                            let matched = if value {
                                subject.yes.take()
                            } else {
                                subject.no.take()
                            };
                            let missed = if subject.yes.is_some() || subject.no.is_some() {
                                Some(subject.bindings().collect())
                            } else {
                                None
                            };
                            PendingBooleanEdges {
                                yes: matched,
                                no: missed,
                            }
                        } else if let WhenCondition::Expression(expression) = condition
                            && subject.is_none()
                        {
                            self.pending_boolean_edges(*expression, completes)?
                        } else if completes {
                            PendingBooleanEdges::unknown(&self.iteration_recovery.bindings)
                        } else {
                            PendingBooleanEdges::default()
                        };
                        // A deferred condition has no coverage evidence; it can still match.
                        if let Some(edge) = edges.yes
                            && (!checked.valid || !matched.is_empty())
                        {
                            reaches_body = true;
                            entry_pending.extend(edge);
                        }
                        reaches_remaining = edges.no.is_some() && !missed.is_empty();
                        self.iteration_recovery.bindings = edges.no.unwrap_or_default();
                    }
                    remaining_domain = missed;
                    if !remaining_domain.is_empty() {
                        if let Some((_, false_facts)) = &condition_facts {
                            self.flow_facts = super::flow::extend_facts(
                                &self.types,
                                &self.flow_facts,
                                false_facts,
                            );
                        }
                        if let Some((facts, versions, [_, no])) = split {
                            restore_bypassed_writes(
                                &mut self.flow_facts,
                                &mut self.flow_versions,
                                &facts,
                                &versions,
                                &no,
                            );
                        }
                    }
                    if checked.valid && !checked.coverage.is_empty() {
                        let mut first_previous = None;
                        let mut added = false;
                        for atom in checked.coverage {
                            if let Some(previous) = covered.get(&atom).copied() {
                                first_previous.get_or_insert(previous);
                            } else {
                                covered.insert(atom, condition_span);
                                added = true;
                            }
                        }
                        if !added {
                            self.emit_with_label(
                                self.duplicate_when_coverage_code,
                                "when condition does not add new finite-domain coverage",
                                condition_span,
                                first_previous.expect("non-empty duplicate coverage"),
                                "the same domain was covered here",
                            )?;
                        }
                    }
                }
            }
            if let (Some(key), Some(inner)) = (subject_key, nullable_inner)
                && Some(self.flow_versions.get(&key).copied().unwrap_or_default())
                    == subject_version
                && remaining_domain.is_non_null()
            {
                self.flow_facts.insert(key, inner);
            }
            remaining_facts = self.flow_facts.clone();
            remaining_versions = self.flow_versions.clone();
            remaining_pending = self.iteration_recovery.bindings.clone();
            self.iteration_recovery.bindings = entry_pending;
            self.flow_facts = entry_facts.unwrap_or_else(|| remaining_facts.clone());
            if let Some(versions) = entry_versions {
                self.flow_versions = versions;
            }
            let body_type = if body_domain.is_non_null() {
                nullable_inner
            } else {
                None
            };
            if let (Some(key), Some(inner)) = (subject_key, body_type)
                && entry_source_valid
                && !self.flow_facts.contains_key(&key)
            {
                self.flow_facts.insert(key, inner);
            }
            // Coverage is relative to the remaining domain, not the original nullable root.
            // A single surviving enum case carries its payload type even after a negated test.
            if entry_source_valid && let WhenDomain::Finite(atoms) = &body_domain {
                let facts = self.facts_for_single_case(subject_type, subject_key, atoms)?;
                self.flow_facts.extend(facts);
            }
            let stable_symbol = match subject_key {
                Some(FlowKey::Symbol(symbol)) if entry_source_valid => Some(symbol),
                _ => None,
            };
            plans.push(NullableWhenEntryDescriptor {
                span: entry.span,
                input_domain,
                remaining_domain: remaining_domain.clone(),
                alternatives: alternative_plans,
                body_domain,
                body_type,
                stable_symbol,
            });
            let branch_expected = if self.expression_use(id) == ExpressionUse::Value {
                self.control_branch_expected(entry.body, expected)?
            } else {
                expected
            };
            let ordinary = subject_completes && body_has_entry;
            let result = self.check_loop_paths(ordinary, reaches_body, |checker| {
                checker.check_value_body(entry.body, branch_expected, expected_span)
            })?;
            if reaches_body && self.pending_statement_exit(entry.body, result.falls_through)? {
                pending_exits.merge(self.pending_branch_edges(entry.body)?);
            } else if !reaches_body {
                // Static body checking can complete even when no selector can reach it.
                self.iteration_recovery
                    .abrupt_statements
                    .insert(entry.body.index());
            }
            if ordinary && result.falls_through {
                exits.push((self.flow_facts.clone(), self.flow_versions.clone()));
            }
            branches.push(result);
        }

        let exhaustive = has_else
            || domain
                .as_ref()
                .is_some_and(|domain| domain.iter().all(|atom| covered.contains_key(atom)));
        let value_use = self.expression_use(id) == ExpressionUse::Value;
        if value_use && !exhaustive {
            self.emit_non_exhaustive_when(keyword_span, domain.as_deref(), &covered)?;
        }
        if !exhaustive && subject_completes && !remaining_domain.is_empty() {
            exits.push((remaining_facts, remaining_versions));
        }
        let falls_through = !exits.is_empty();
        if reaches_remaining {
            pending_exits.merge(PendingBooleanEdges::unknown(&remaining_pending));
        }
        self.finish_pending_boolean(id, pending_exits);
        (self.flow_facts, self.flow_versions) = exits
            .into_iter()
            .reduce(
                |(left_facts, left_versions), (right_facts, right_versions)| {
                    (
                        intersect_facts(&left_facts, &right_facts),
                        crate::type_checking::flow_effects::merge_flow_versions(
                            &left_versions,
                            &right_versions,
                        ),
                    )
                },
            )
            .unwrap_or((baseline, baseline_versions));

        let ty = if !value_use {
            self.builtin(BuiltinType::Unit)
        } else if branches
            .iter()
            .all(|branch| self.is_builtin(branch.ty, BuiltinType::Nothing))
        {
            self.builtin(BuiltinType::Nothing)
        } else if let Some(expected) = expected.filter(|ty| !self.is_deferred(*ty)) {
            expected
        } else {
            self.join_when_branches(&entries, &branches)?
        };
        let ty = if value_use
            && exhaustive
            && subject_completes
            && selector_stops_miss
            && !falls_through
            && !self.is_error(ty)
            && !self.is_deferred(ty)
        {
            self.builtin(BuiltinType::Nothing)
        } else {
            ty
        };
        if subject_completes
            && nullable_inner.is_some()
            && self.diagnostics.len() == diagnostic_start
            && let (Some(subject), Some(subject_type)) = (subject, subject_type)
        {
            let category = self.nullable_when_category(subject)?;
            let native_eligible = matches!(
                category,
                NullableWhenSubjectCategory::OwnedRoot | NullableWhenSubjectCategory::Temporary
            ) && nullable_inner.is_some_and(|inner| match self.kind(inner) {
                TypeKind::Intrinsic {
                    constructor: IntrinsicTypeConstructor::Box | IntrinsicTypeConstructor::Rc,
                    ..
                } => true,
                TypeKind::Nominal { nominal, .. } => self
                    .nominals
                    .iter()
                    .any(|item| item.id() == *nominal && item.kind() == NominalKind::Class),
                _ => false,
            });
            self.nullable_whens.retain(|plan| plan.expression() != id);
            self.nullable_whens.push(NullableWhenDescriptor {
                expression: id,
                subject,
                span: keyword_span,
                subject_type,
                category,
                stable_symbol: match subject_key {
                    Some(FlowKey::Symbol(symbol)) => Some(symbol),
                    _ => None,
                },
                native_eligible,
                entries: plans,
            });
            self.nullable_whens
                .sort_by_key(|plan| plan.expression().index());
        }
        Ok(ExprCheck { ty, falls_through })
    }

    fn check_when_condition(
        &mut self,
        subject: Option<TypeId>,
        subject_key: Option<FlowKey>,
        domain: Option<&[CoverageAtom]>,
        condition: &WhenCondition,
    ) -> Result<WhenConditionCheck, TypeCheckingError> {
        match condition {
            WhenCondition::Expression(expression) => {
                let mut ungrouped = *expression;
                while let Expression::Group { expression: inner } =
                    self.ast().expressions().get(ungrouped)?.payload()
                {
                    ungrouped = *inner;
                }
                let is_null = matches!(
                    self.ast().expressions().get(ungrouped)?.payload(),
                    Expression::Literal(LiteralKind::Null)
                );
                let expected =
                    subject.filter(|ty| is_null && matches!(self.kind(*ty), TypeKind::Nullable(_)));
                let result = self.check_expression(*expression, expected, None)?;
                let valid = if let Some(subject) = subject {
                    self.assignable(result.ty, subject) || self.assignable(subject, result.ty)
                } else {
                    self.is_builtin(result.ty, BuiltinType::Boolean)
                };
                if !valid && !self.is_error(result.ty) && !self.is_deferred(result.ty) {
                    self.emit(
                        self.invalid_when_condition_code,
                        "when condition does not match its subject form or type",
                        self.ast().expressions().get(*expression)?.span(),
                    )?;
                }
                let valid = valid && !self.is_error(result.ty) && !self.is_deferred(result.ty);
                let coverage = if subject.is_some() && valid {
                    self.coverage_for_expression(*expression)?
                        .into_iter()
                        .collect()
                } else {
                    Vec::new()
                };
                let facts = self.facts_for_single_case(subject, subject_key, &coverage)?;
                Ok(WhenConditionCheck {
                    non_null: valid
                        && !is_null
                        && !matches!(self.kind(result.ty), TypeKind::Nullable(_)),
                    coverage,
                    facts,
                    valid,
                    falls_through: result.falls_through,
                })
            }
            WhenCondition::TypeTest {
                operator_span,
                negated,
                type_ref,
            } => {
                let target = self.resolve_type_test_ref(*type_ref)?;
                let Some(subject) = subject else {
                    self.emit_with_label(
                        self.invalid_when_condition_code,
                        "subjectless when cannot use an omitted-subject type test",
                        *operator_span,
                        self.ast().type_refs().get(*type_ref)?.span(),
                        "type-test target appears here",
                    )?;
                    return Ok(WhenConditionCheck {
                        coverage: Vec::new(),
                        facts: BTreeMap::new(),
                        valid: false,
                        non_null: false,
                        falls_through: true,
                    });
                };
                let valid = self.is_error(target)
                    || self.is_error(subject)
                    || self.valid_type_test_relation(subject, target);
                if !valid {
                    self.emit_with_label(
                        self.invalid_type_test_code,
                        "type test target is not runtime-testable from the when subject",
                        *operator_span,
                        self.ast().type_refs().get(*type_ref)?.span(),
                        "invalid type-test target",
                    )?;
                }
                let valid = valid && !self.is_error(target) && !self.is_deferred(target);
                let mut coverage = match self.kind(target) {
                    TypeKind::EnumCase { case, .. } if valid => vec![CoverageAtom::Case(*case)],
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
                    non_null: valid
                        && !negated
                        && !matches!(self.kind(target), TypeKind::Nullable(_)),
                    falls_through: true,
                })
            }
            WhenCondition::Contains {
                operator_span,
                expression,
                ..
            } => {
                let result = self.check_expression(*expression, None, None)?;
                let valid = subject.is_some();
                if !valid {
                    self.emit(
                        self.invalid_when_condition_code,
                        "subjectless when cannot use an omitted-subject contains condition",
                        *operator_span,
                    )?;
                }
                Ok(WhenConditionCheck {
                    coverage: Vec::new(),
                    facts: BTreeMap::new(),
                    valid,
                    non_null: false,
                    falls_through: result.falls_through,
                })
            }
        }
    }

    fn closed_domain(&self, ty: TypeId) -> Option<Vec<CoverageAtom>> {
        match self.kind(ty) {
            TypeKind::Builtin(BuiltinType::Boolean) => Some(vec![
                CoverageAtom::Boolean(false),
                CoverageAtom::Boolean(true),
            ]),
            TypeKind::Nominal { nominal, .. } => self
                .nominals
                .iter()
                .find(|descriptor| {
                    descriptor.id() == *nominal && descriptor.kind() == NominalKind::EnumClass
                })
                .map(|_| {
                    self.enum_cases
                        .iter()
                        .filter(|case| case.root() == *nominal)
                        .map(|case| CoverageAtom::Case(case.id()))
                        .collect()
                }),
            TypeKind::EnumCase { root, .. } => self.closed_domain(*root),
            TypeKind::Nullable(inner) => self.closed_domain(*inner).map(|mut domain| {
                domain.push(CoverageAtom::Null);
                domain
            }),
            _ => None,
        }
    }

    fn coverage_for_expression(
        &self,
        id: ExpressionId,
    ) -> Result<Option<CoverageAtom>, TypeCheckingError> {
        let node = self.ast().expressions().get(id)?;
        match node.payload() {
            Expression::Literal(LiteralKind::Boolean(value)) => {
                Ok(Some(CoverageAtom::Boolean(*value)))
            }
            Expression::Literal(LiteralKind::Null) => Ok(Some(CoverageAtom::Null)),
            Expression::Group { expression } => self.coverage_for_expression(*expression),
            Expression::Name => {
                let case = match self.reference(node.span(), Namespace::Value) {
                    Some(ReferenceTarget::Symbol(symbol)) => {
                        self.enum_case_by_value_symbol.get(symbol)
                    }
                    _ => None,
                };
                Ok(case.and_then(|case| {
                    self.enum_case(*case)
                        .is_some_and(|descriptor| descriptor.payloads().is_empty())
                        .then_some(CoverageAtom::Case(*case))
                }))
            }
            Expression::Member { name_span, .. } => {
                let case = match self.reference(*name_span, Namespace::Value) {
                    Some(ReferenceTarget::Symbol(symbol)) => {
                        self.enum_case_by_value_symbol.get(symbol)
                    }
                    _ => None,
                };
                Ok(case.and_then(|case| {
                    self.enum_case(*case)
                        .is_some_and(|descriptor| descriptor.payloads().is_empty())
                        .then_some(CoverageAtom::Case(*case))
                }))
            }
            _ => Ok(None),
        }
    }

    fn facts_for_single_case(
        &mut self,
        subject: Option<TypeId>,
        key: Option<FlowKey>,
        coverage: &[CoverageAtom],
    ) -> Result<BTreeMap<FlowKey, TypeId>, TypeCheckingError> {
        let (Some(subject), Some(key), [CoverageAtom::Case(case)]) = (subject, key, coverage)
        else {
            return Ok(BTreeMap::new());
        };
        let root = match self.kind(subject) {
            TypeKind::Nullable(inner) => *inner,
            TypeKind::EnumCase { root, .. } => *root,
            TypeKind::Nominal { .. } => subject,
            _ => return Ok(BTreeMap::new()),
        };
        let ty = self.types.intern(TypeKind::EnumCase { case: *case, root });
        Ok(BTreeMap::from([(key, ty)]))
    }

    fn when_condition_span(&self, condition: &WhenCondition) -> Result<Span, TypeCheckingError> {
        match condition {
            WhenCondition::Expression(expression) => {
                Ok(self.ast().expressions().get(*expression)?.span())
            }
            WhenCondition::TypeTest { operator_span, .. }
            | WhenCondition::Contains { operator_span, .. } => Ok(*operator_span),
        }
    }

    fn emit_non_exhaustive_when(
        &mut self,
        keyword_span: Span,
        domain: Option<&[CoverageAtom]>,
        covered: &BTreeMap<CoverageAtom, Span>,
    ) -> Result<(), TypeCheckingError> {
        let mut diagnostic = Diagnostic::new(
            self.sources,
            Severity::Error,
            self.non_exhaustive_when_code,
            "value-context when is not exhaustive",
            keyword_span,
        )?;
        if let Some(domain) = domain {
            let mut literals = Vec::new();
            for atom in domain.iter().filter(|atom| !covered.contains_key(atom)) {
                match atom {
                    CoverageAtom::Case(case) => {
                        let descriptor = self
                            .enum_case(*case)
                            .ok_or(TypeCheckingError::InvalidExternalBinding)?;
                        diagnostic.add_label(
                            self.sources,
                            self.symbol_spans[descriptor.value_symbol().index()],
                            "missing enum case",
                        )?;
                    }
                    CoverageAtom::Boolean(value) => literals.push(value.to_string()),
                    CoverageAtom::Null => literals.push("null".to_owned()),
                }
            }
            if !literals.is_empty() {
                diagnostic.add_note(format!("missing values: {}", literals.join(", ")))?;
            }
        } else {
            diagnostic.add_help("add a final else entry")?;
        }
        self.diagnostics.push(diagnostic);
        Ok(())
    }

    fn join_when_branches(
        &mut self,
        entries: &[WhenEntry],
        branches: &[StatementCheck],
    ) -> Result<TypeId, TypeCheckingError> {
        let mut joined: Option<(TypeId, usize)> = None;
        let mut failed = false;
        for (index, (entry, branch)) in entries.iter().zip(branches).enumerate() {
            if self.is_error(branch.ty) || failed {
                continue;
            }
            let Some((current, origin)) = joined else {
                joined = Some((branch.ty, index));
                continue;
            };
            if let Some(ty) = self.join_control_types(current, branch.ty) {
                let origin = if self.is_builtin(current, BuiltinType::Nothing) && ty != current {
                    index
                } else {
                    origin
                };
                joined = Some((ty, origin));
            } else {
                self.emit_with_label(
                    self.when_branch_type_code,
                    "when branches do not have a legal common type",
                    self.ast().statements().get(entry.body)?.span(),
                    self.ast().statements().get(entries[origin].body)?.span(),
                    format!(
                        "previous branches have common type {}",
                        self.type_name(current)
                    ),
                )?;
                failed = true;
            }
        }
        Ok(if failed {
            self.error_type()
        } else {
            joined.map_or_else(|| self.builtin(BuiltinType::Unit), |(ty, _)| ty)
        })
    }
}

/// 对内部单次求值 subject 分裂域，不把未知条件的失败误作完整补集。
fn split_domain(
    input: &WhenDomain,
    coverage: &[CoverageAtom],
    non_null: bool,
    valid: bool,
) -> (WhenDomain, WhenDomain) {
    if !valid || input.is_empty() {
        return (WhenDomain::Empty, input.clone());
    }
    if !coverage.is_empty() {
        if let WhenDomain::Finite(atoms) = input {
            return (
                WhenDomain::Finite(
                    atoms
                        .iter()
                        .copied()
                        .filter(|atom| coverage.contains(atom))
                        .collect(),
                ),
                WhenDomain::Finite(
                    atoms
                        .iter()
                        .copied()
                        .filter(|atom| !coverage.contains(atom))
                        .collect(),
                ),
            );
        }
        if coverage == [CoverageAtom::Null] {
            return match input {
                WhenDomain::Null => (WhenDomain::Null, WhenDomain::Empty),
                WhenDomain::NonNull => (WhenDomain::Empty, WhenDomain::NonNull),
                _ => (WhenDomain::Null, WhenDomain::NonNull),
            };
        }
    }
    let matched = if non_null {
        match input {
            WhenDomain::Null => WhenDomain::Empty,
            WhenDomain::Finite(atoms) => WhenDomain::Finite(
                atoms
                    .iter()
                    .copied()
                    .filter(|atom| *atom != CoverageAtom::Null)
                    .collect(),
            ),
            _ => WhenDomain::NonNull,
        }
    } else {
        input.clone()
    };
    (matched, input.clone())
}

fn union_domain(left: WhenDomain, right: WhenDomain) -> WhenDomain {
    if left.is_empty() {
        return right;
    }
    if right.is_empty() || left == right {
        return left;
    }
    if let (WhenDomain::Finite(left), WhenDomain::Finite(right)) = (&left, &right) {
        let mut atoms = left.clone();
        atoms.extend(right.iter().filter(|atom| !left.contains(atom)).copied());
        atoms.sort();
        return WhenDomain::Finite(atoms);
    }
    WhenDomain::Nullable
}

impl Checker<'_> {
    pub(super) fn nullable_when_category(
        &self,
        expression: ExpressionId,
    ) -> Result<NullableWhenSubjectCategory, TypeCheckingError> {
        use NullableWhenSubjectCategory as Category;
        if let Expression::Group { expression } =
            self.ast().expressions().get(expression)?.payload()
        {
            return self.nullable_when_category(*expression);
        }
        if self
            .element_places
            .iter()
            .any(|place| place.expression() == expression)
        {
            return Ok(Category::ContainerElement);
        }
        if self.aggregate_projections.iter().any(|place| {
            place.expression() == expression && place.kind() == AggregateProjectionKind::Field
        }) {
            return Ok(Category::OrdinaryField);
        }
        let source_key = self.stable_flow_key(expression).or_else(|| {
            let node = self.ast().expressions().get(expression).ok()?;
            if matches!(node.payload(), Expression::Name)
                && let Some(ReferenceTarget::Symbol(symbol)) =
                    self.reference(node.span(), Namespace::Value)
            {
                Some(FlowKey::Symbol(*symbol))
            } else {
                None
            }
        });
        if let Some(key) = source_key {
            return Ok(match key {
                FlowKey::Symbol(symbol) => match self.parameter_modes[symbol.index()] {
                    Some(ParameterMode::Borrow) => Category::BorrowRoot,
                    Some(ParameterMode::Inout) => Category::InoutRoot,
                    _ => Category::OwnedRoot,
                },
                FlowKey::This => match self.current_receiver_mode {
                    Some(ParameterMode::Inout) => Category::InoutRoot,
                    Some(ParameterMode::Value) => Category::OwnedRoot,
                    _ => Category::BorrowRoot,
                },
            });
        }
        Ok(Category::Temporary)
    }
}
