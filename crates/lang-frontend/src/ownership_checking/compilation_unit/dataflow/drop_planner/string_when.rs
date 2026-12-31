//! String / nullable String when: comparison completion is not expression completion.
use super::*;
use crate::{
    name_resolution::SymbolKind,
    parser::{LiteralKind, WhenCondition, WhenEntry},
};

#[derive(Clone, Copy)]
enum StringWhenCandidate {
    Literal(ExpressionId),
    Borrowed(ExpressionId),
    /// 字段候选只在比较期间借用，所有者的最后一次使用在比较之后（SPEC-1569）。
    Field(ExpressionId),
    /// 临时对象的字段：`(候选, 临时父对象)`，父对象在比较完成时析构。
    TemporaryField(ExpressionId, ExpressionId),
    Null(ExpressionId),
    /// `in c` / `!in c` 的右侧容器：只被借用，自身的清理由成员判定登记。
    Membership(ExpressionId),
    Diverging(ExpressionId),
}

/// Source-order (entry, alternative, normalized candidate) inventory.
type StringWhenCandidates = Vec<(usize, usize, StringWhenCandidate)>;

impl DropPlanner<'_, '_> {
    fn ungroup_string_when(
        &self,
        mut id: ExpressionId,
    ) -> Result<ExpressionId, OwnershipCheckingError> {
        while let Expression::Group { expression } =
            self.checker.parsed.ast().expressions().get(id)?.payload()
        {
            id = *expression;
        }
        Ok(id)
    }

    fn string_when_candidates(
        &self,
        control: UnitExpressionId,
        subject: ExpressionId,
        entries: &[WhenEntry],
        nullable: bool,
    ) -> Result<Option<StringWhenCandidates>, OwnershipCheckingError> {
        let subject = self.ungroup_string_when(subject)?;
        let node = self.checker.parsed.ast().expressions().get(subject)?;
        let eligible = match node.payload() {
            // 字段只被借用，判定期间由所有者保管（SPEC-1393）。
            Expression::Name | Expression::Member { .. }
                if self.checker.string_binary_field_target(subject)?.is_some() =>
            {
                true
            }
            Expression::Name => {
                !self.checker.is_constant_use(subject)
                    && self
                        .checker
                        .reference_symbol(node.span())
                        .is_some_and(|symbol| {
                            matches!(
                                self.checker.symbol_kind(symbol),
                                Some(
                                    crate::name_resolution::SymbolKind::Variable
                                        | crate::name_resolution::SymbolKind::ValueParameter
                                        | crate::name_resolution::SymbolKind::LambdaParameter
                                        | crate::name_resolution::SymbolKind::ForBinding
                                        | crate::name_resolution::SymbolKind::DestructuringBinding
                                )
                            )
                        })
            }
            Expression::Member { .. } | Expression::Index { .. } => false,
            _ => self.is_move_only_temporary(subject),
        };
        if !eligible {
            return Ok(None);
        }
        let mut candidates = Vec::new();
        for (entry_index, entry) in entries.iter().enumerate() {
            for (alternative, condition) in entry.conditions.iter().enumerate() {
                let expression = match condition {
                    WhenCondition::Expression(expression) => expression,
                    WhenCondition::Contains { expression, .. } => {
                        let receiver = self.checker.unit_expression(*expression);
                        let candidate = if self.checker.typed.when_membership_receiver(
                            control,
                            entry_index,
                            alternative,
                        ) == Some(receiver)
                        {
                            StringWhenCandidate::Membership(*expression)
                        } else if self.checker.typed.expression_falls_through(receiver)
                            == Some(false)
                        {
                            StringWhenCandidate::Diverging(*expression)
                        } else {
                            return Ok(None);
                        };
                        candidates.push((entry_index, alternative, candidate));
                        continue;
                    }
                    WhenCondition::TypeTest { .. } => return Ok(None),
                };
                let candidate = self.ungroup_string_when(*expression)?;
                let node = self.checker.parsed.ast().expressions().get(candidate)?;
                // 可空文本候选与 `s == o` 相同：null 与非空主体不等，借用与清理不变（SPEC-1571）。
                let text = self.is_string_expression(candidate)
                    || self.is_nullable_string_expression(candidate);
                let candidate = match node.payload() {
                    Expression::Literal(LiteralKind::Null) if nullable => {
                        StringWhenCandidate::Null(candidate)
                    }
                    Expression::Name
                        if !self.checker.is_constant_use(candidate)
                            && text
                            && let Some(symbol) = self.checker.reference_symbol(node.span())
                            && matches!(
                                self.checker.symbol_kind(symbol),
                                Some(
                                    SymbolKind::Variable
                                        | SymbolKind::ValueParameter
                                        | SymbolKind::LambdaParameter
                                        | SymbolKind::ForBinding
                                        | SymbolKind::DestructuringBinding
                                )
                            )
                            && self
                                .checker
                                .typed
                                .non_null_use(self.checker.unit_expression(candidate))
                                .is_none() =>
                    {
                        StringWhenCandidate::Borrowed(candidate)
                    }
                    Expression::Name | Expression::Member { .. }
                        if text
                            && let Some(target) =
                                self.checker.string_binary_field_target(candidate)? =>
                    {
                        match target {
                            crate::ownership_checking::UnitLoanTarget::Temporary(parent) => {
                                StringWhenCandidate::TemporaryField(candidate, parent.expression())
                            }
                            _ => StringWhenCandidate::Field(candidate),
                        }
                    }
                    Expression::String { .. }
                    | Expression::Call { .. }
                    | Expression::If { .. }
                    | Expression::When { .. }
                    | Expression::Binary {
                        operator:
                            crate::parser::BinaryOperator::Add | crate::parser::BinaryOperator::Elvis,
                        ..
                    } if text
                        && self.is_move_only_temporary(candidate)
                        && self
                            .checker
                            .typed
                            .expression_falls_through(self.checker.unit_expression(candidate))
                            != Some(false) =>
                    {
                        StringWhenCandidate::Literal(candidate)
                    }
                    _ if self
                        .checker
                        .typed
                        .expression_falls_through(self.checker.unit_expression(candidate))
                        == Some(false) =>
                    {
                        StringWhenCandidate::Diverging(candidate)
                    }
                    _ => return Ok(None),
                };
                candidates.push((entry_index, alternative, candidate));
            }
        }
        Ok(Some(candidates))
    }

    pub(super) fn try_string_when(
        &mut self,
        id: ExpressionId,
        subject: ExpressionId,
        entries: &[WhenEntry],
        state: &mut ValueState,
    ) -> Result<Option<bool>, OwnershipCheckingError> {
        let nullable = self.is_nullable_string_expression(subject);
        let subject = self.ungroup_string_when(subject)?;
        let Some(candidates) = self.string_when_candidates(
            self.checker.unit_expression(id),
            subject,
            entries,
            nullable,
        )?
        else {
            // Keep the ordinary nullable path for unsupported selectors. This
            // decision precedes any changes to the pending owner or drop facts.
            if nullable {
                return Ok(None);
            }
            self.resource_deferred.push(UnitOwnershipDeferredFact::new(
                self.checker.unit_expression(id),
                OwnershipDeferredReason::StringWhenComparisonLifetime,
            ));
            return Ok(Some(false));
        };
        let (continues, subject_drop) = self.string_binary_operand(subject, state)?;
        if !continues {
            return Ok(Some(false));
        }
        // Snapshot source-required obligations before this when adds its own protection.
        // Read-only candidates cannot mutate the subject or these outer protections.
        let required = self.required_string_when_drops(
            id,
            subject,
            subject_drop,
            &candidates,
            entries,
            state,
        )?;
        let start = self.facts.len();
        if let Some(StringOperandDrop::Temporary(expression, origin)) = subject_drop {
            self.register_pending_temporary(id, expression, origin, false, state)?;
        }
        if let Some(StringOperandDrop::Named(symbol)) = subject_drop {
            state.pending_borrows.push((id, symbol));
        }
        if candidates.is_empty() {
            let live = entries
                .first()
                .and_then(|_| self.liveness.when_entry_live_in.get(&(id.index(), 0)))
                .cloned()
                .unwrap_or_else(|| self.liveness.expression_after[id.index()].clone());
            self.end_string_when_subject(
                id,
                subject_drop,
                PlannerDropPoint::AfterExpression(subject),
                &live,
                state,
            );
        }
        let usage = self.control_result_usage(id);
        let mut remaining = Some(state.clone());
        let mut exits = Vec::new();
        let mut exit_branches = Vec::new();
        let last = candidates
            .last()
            .map(|&(entry, alternative, _)| (entry, alternative));
        for (entry_index, entry) in entries.iter().enumerate() {
            let mut matched = Vec::new();
            if entry.else_span.is_some() {
                matched.extend(remaining.take());
            }
            for &(candidate_entry, alternative, candidate) in &candidates {
                if candidate_entry != entry_index {
                    continue;
                }
                let Some(mut input) = remaining.take() else {
                    break;
                };
                match candidate {
                    StringWhenCandidate::Literal(owner)
                    | StringWhenCandidate::TemporaryField(_, owner) => {
                        let continues = match candidate {
                            StringWhenCandidate::TemporaryField(field, _) => {
                                self.string_binary_operand(field, &mut input)?.0
                            }
                            _ => self.expression(owner, DropExpressionUse::Read, &mut input)?,
                        };
                        if !continues {
                            break;
                        }
                        let origin = self.checker.parsed.ast().expressions().get(owner)?.span();
                        self.push_fact(PlannerDropFact::new(
                            PlannerDropPoint::WhenComparisonCompleted {
                                control: id,
                                entry: entry_index,
                                alternative,
                            },
                            PlannerDropTarget::Temporary(owner),
                            origin,
                        ));
                    }
                    StringWhenCandidate::Null(candidate)
                    | StringWhenCandidate::Borrowed(candidate) => {
                        if !self.expression(candidate, DropExpressionUse::Read, &mut input)? {
                            break;
                        }
                    }
                    StringWhenCandidate::Field(candidate) => {
                        let (continues, owner) =
                            self.string_binary_operand(candidate, &mut input)?;
                        if !continues {
                            break;
                        }
                        if let Some(StringOperandDrop::Named(symbol)) = owner
                            && !self.liveness.expression_after[candidate.index()].contains(&symbol)
                        {
                            self.drop_named_asap(
                                PlannerDropPoint::AfterExpression(candidate),
                                symbol,
                                &mut input,
                            );
                        }
                    }
                    StringWhenCandidate::Membership(receiver) => {
                        if !self.when_membership_query(
                            id,
                            entry_index,
                            alternative,
                            receiver,
                            &mut input,
                        )? {
                            break;
                        }
                    }
                    StringWhenCandidate::Diverging(candidate) => {
                        let _ = self.expression(candidate, DropExpressionUse::Read, &mut input)?;
                        break;
                    }
                }
                let mut selected = input.clone();
                let live = self.liveness.when_entry_live_in[&(id.index(), entry_index)].clone();
                self.end_string_when_subject(
                    id,
                    subject_drop,
                    PlannerDropPoint::WhenAlternativeMatch {
                        control: id,
                        entry: entry_index,
                        alternative,
                    },
                    &live,
                    &mut selected,
                );
                matched.push(selected);
                if last == Some((entry_index, alternative)) {
                    let live = entries
                        .iter()
                        .enumerate()
                        .find(|(_, entry)| entry.else_span.is_some())
                        .and_then(|(index, _)| {
                            self.liveness.when_entry_live_in.get(&(id.index(), index))
                        })
                        .cloned()
                        .unwrap_or_else(|| self.liveness.expression_after[id.index()].clone());
                    self.end_string_when_subject(
                        id,
                        subject_drop,
                        PlannerDropPoint::WhenAlternativeNoMatch {
                            control: id,
                            entry: entry_index,
                            alternative,
                        },
                        &live,
                        &mut input,
                    );
                }
                remaining = Some(input);
            }
            if matched.is_empty() {
                continue;
            }
            let mut branch = self.merge_resource_states(id, matched);
            self.drop_branch_entry(id, entry_index, &[], &mut branch);
            self.enter_root_branch_arm(id, entry_index);
            let evaluated = self.control_body(entry.body, usage, &mut branch);
            self.leave_root_branch_arm(id, entry_index);
            if evaluated? {
                self.drop_branch_exit(id, entry_index, &mut branch);
                exits.push(branch);
                exit_branches.push(entry_index);
            }
        }
        if let Some(mut implicit) = remaining {
            self.drop_branch_entry(id, entries.len(), &[], &mut implicit);
            self.drop_branch_exit(id, entries.len(), &mut implicit);
            exits.push(implicit);
            exit_branches.push(entries.len());
        }
        // No admitted candidate can diverge. Check every
        // source-required named/temporary obligation, including forbidden extra targets.
        let actual: Vec<_> = self.facts[start..]
            .iter()
            .copied()
            .filter(|fact| match fact.point() {
                PlannerDropPoint::WhenComparisonCompleted {
                    control,
                    entry,
                    alternative,
                } => {
                    // 成员判定只清理自己的容器，不属于主体与 String 候选的清单。
                    control == id
                        && !candidates.iter().any(|&(row, column, candidate)| {
                            (row, column) == (entry, alternative)
                                && matches!(candidate, StringWhenCandidate::Membership(_))
                        })
                }
                PlannerDropPoint::WhenAlternativeMatch { control, .. }
                | PlannerDropPoint::WhenAlternativeNoMatch { control, .. } => control == id,
                PlannerDropPoint::AfterExpression(expression) => {
                    candidates.is_empty()
                        && expression == subject
                        && match subject_drop {
                            Some(StringOperandDrop::Named(symbol)) => {
                                fact.target() == PlannerDropTarget::Named(symbol)
                            }
                            Some(StringOperandDrop::Temporary(expression, _)) => {
                                fact.target() == PlannerDropTarget::Temporary(expression)
                            }
                            None => false,
                        }
                }
                _ => false,
            })
            .collect();
        if !same_cleanup_inventory(&required, &actual) {
            return Err(OwnershipCheckingError::InvalidUnitArgumentPlace {
                source_unit: self.checker.source_unit.index(),
                expression: id.index(),
            });
        }
        let continues = !exits.is_empty();
        self.settle_replaced_exits(id, &exit_branches, &mut exits);
        self.settle_conditional_branches(id, &exit_branches, &mut exits);
        *state = self.merge_resource_states(id, exits);
        Ok(Some(continues))
    }

    fn required_string_when_drops(
        &self,
        control: ExpressionId,
        subject_expression: ExpressionId,
        subject: Option<StringOperandDrop>,
        candidates: &[(usize, usize, StringWhenCandidate)],
        entries: &[WhenEntry],
        state: &ValueState,
    ) -> Result<Vec<PlannerDropFact>, OwnershipCheckingError> {
        let mut required = Vec::new();
        let mut diverged = false;
        for &(entry, alternative, candidate) in candidates {
            if matches!(candidate, StringWhenCandidate::Diverging(_)) {
                diverged = true;
                break;
            }
            if let StringWhenCandidate::Literal(candidate)
            | StringWhenCandidate::TemporaryField(_, candidate) = candidate
            {
                required.push(PlannerDropFact::new(
                    PlannerDropPoint::WhenComparisonCompleted {
                        control,
                        entry,
                        alternative,
                    },
                    PlannerDropTarget::Temporary(candidate),
                    self.checker
                        .parsed
                        .ast()
                        .expressions()
                        .get(candidate)?
                        .span(),
                ));
            }
            let live = &self.liveness.when_entry_live_in[&(control.index(), entry)];
            if let Some(fact) = self.required_string_when_subject(
                PlannerDropPoint::WhenAlternativeMatch {
                    control,
                    entry,
                    alternative,
                },
                subject,
                live,
                state,
            ) {
                required.push(fact);
            }
        }
        if !diverged {
            let live = entries
                .iter()
                .enumerate()
                .find(|(_, entry)| entry.else_span.is_some())
                .and_then(|(entry, _)| {
                    self.liveness
                        .when_entry_live_in
                        .get(&(control.index(), entry))
                })
                .unwrap_or(&self.liveness.expression_after[control.index()]);
            let point = candidates.last().map_or(
                PlannerDropPoint::AfterExpression(subject_expression),
                |&(entry, alternative, _)| PlannerDropPoint::WhenAlternativeNoMatch {
                    control,
                    entry,
                    alternative,
                },
            );
            if let Some(fact) = self.required_string_when_subject(point, subject, live, state) {
                required.push(fact);
            }
        }
        Ok(required)
    }

    /// Independent expectation from the owner snapshot, continuation liveness and
    /// existing outer protection guards. Never invokes the emitting drop path.
    fn required_string_when_subject(
        &self,
        point: PlannerDropPoint,
        subject: Option<StringOperandDrop>,
        live: &std::collections::BTreeSet<UnitSymbolId>,
        state: &ValueState,
    ) -> Option<PlannerDropFact> {
        match subject? {
            StringOperandDrop::Temporary(expression, origin) => Some(PlannerDropFact::new(
                point,
                PlannerDropTarget::Temporary(expression),
                origin,
            )),
            StringOperandDrop::Named(symbol) => {
                let owner = state.values.get(state.position(symbol)?)?;
                if live.contains(&symbol)
                    || !self.is_asap_owner(symbol, state)
                    || self.borrow_source_protected(symbol, state)
                    || state.capture_borrow_protects(symbol)
                    || state
                        .iterations
                        .iter()
                        .any(|frame| frame.source_root == Some(symbol))
                    || state
                        .pending_borrows
                        .iter()
                        .any(|(_, root)| *root == symbol)
                    || self.has_live_shared_capture(state, symbol)
                    || state.replacements.contains(&symbol)
                {
                    return None;
                }
                Some(PlannerDropFact::new(
                    point,
                    PlannerDropTarget::Named(symbol),
                    owner.origin,
                ))
            }
        }
    }

    fn end_string_when_subject(
        &mut self,
        control: ExpressionId,
        subject: Option<StringOperandDrop>,
        point: PlannerDropPoint,
        live: &std::collections::BTreeSet<UnitSymbolId>,
        state: &mut ValueState,
    ) {
        state
            .pending_borrows
            .retain(|(pending, _)| *pending != control);
        self.finish_pending_temporaries(control, point, state);
        if let Some(StringOperandDrop::Named(symbol)) = subject
            && !live.contains(&symbol)
        {
            self.drop_named_asap(point, symbol, state);
        }
    }
}

/// Equality as an inventory, including cardinality; ordering remains the producer's contract.
fn same_cleanup_inventory<T: PartialEq>(required: &[T], actual: &[T]) -> bool {
    actual.len() == required.len()
        && required
            .iter()
            .all(|fact| actual.iter().filter(|actual| *actual == fact).count() == 1)
}

#[cfg(test)]
mod tests;
