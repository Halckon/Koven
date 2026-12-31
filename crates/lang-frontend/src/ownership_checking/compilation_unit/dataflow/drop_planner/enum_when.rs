//! MoveOnly 枚举主体的整体判等候选（SPEC-1573）：主体借用到最后一次比较，不能提前析构。
use super::*;
use crate::{
    parser::{WhenCondition, WhenEntry},
    type_checking::UnitConstructionTarget,
};

/// 具名主体，以及最后一个条件的位置 `(entry, alternative)`。
#[derive(Clone, Copy)]
pub(super) struct ComparedEnumSubject {
    symbol: UnitSymbolId,
    last: (usize, usize),
}

impl DropPlanner<'_, '_> {
    /// `when (s) { o -> … }`：`s` 是具名 MoveOnly 枚举，且有条件须比较整个值。`is C` 与无载荷
    /// case 只读判别值，进入 `when` 时已经读出，沿用原来的析构点；可空主体只有 `null` 与 case
    /// 条件，也不比较整个值。
    pub(super) fn compared_enum_subject(
        &self,
        control: UnitExpressionId,
        subject: ExpressionId,
        entries: &[WhenEntry],
    ) -> Result<Option<ComparedEnumSubject>, OwnershipCheckingError> {
        let typed = self.checker.typed;
        let nullable = typed
            .expression_type(self.checker.unit_expression(subject))
            .is_some_and(|ty| matches!(typed.types().get(ty), Some(UnitTypeKind::Nullable(_))));
        if nullable
            || !self.enum_when_temporary(subject)
            || !self.checker.is_move_only_value(subject)
        {
            return Ok(None);
        }
        let node = self
            .checker
            .parsed
            .ast()
            .expressions()
            .get(self.ungrouped(subject)?)?;
        let Some(symbol) = matches!(node.payload(), Expression::Name)
            .then(|| self.checker.reference_symbol(node.span()))
            .flatten()
        else {
            return Ok(None);
        };
        let reached = typed.when_closed_after(control).unwrap_or(entries.len());
        let mut last = None;
        let mut compared = false;
        for (entry_index, entry) in entries.iter().take(reached).enumerate() {
            let selectors = typed
                .when_final_selector_count(control, entry_index)
                .unwrap_or(entry.conditions.len());
            for (alternative, condition) in entry.conditions.iter().take(selectors).enumerate() {
                last = Some((entry_index, alternative));
                let WhenCondition::Expression(candidate) = condition else {
                    continue;
                };
                let candidate = self.checker.unit_expression(self.ungrouped(*candidate)?);
                compared |= typed.construction(candidate).is_none_or(|case| {
                    !matches!(case.target(), UnitConstructionTarget::EnumCase(_))
                        || !case.arguments().is_empty()
                });
            }
        }
        Ok(last
            .filter(|_| compared)
            .map(|last| ComparedEnumSubject { symbol, last }))
    }

    fn ungrouped(&self, mut id: ExpressionId) -> Result<ExpressionId, OwnershipCheckingError> {
        while let Expression::Group { expression } =
            self.checker.parsed.ast().expressions().get(id)?.payload()
        {
            id = *expression;
        }
        Ok(id)
    }

    /// 比较期间阻止主体提前析构；由 [`Self::release_compared_enum`] 归还。
    pub(super) fn hold_compared_enum(
        control: ExpressionId,
        subject: ComparedEnumSubject,
        state: &mut ValueState,
    ) {
        state.pending_borrows.push((control, subject.symbol));
    }

    /// 选中分支后不再比较主体；分支不再使用它时，在该条件的边上析构。
    pub(super) fn match_compared_enum(
        &mut self,
        control: ExpressionId,
        subject: ComparedEnumSubject,
        (entry, alternative): (usize, usize),
        state: &mut ValueState,
    ) {
        let live = self.liveness.when_entry_live_in[&(control.index(), entry)].clone();
        self.release_compared_enum(
            PlannerDropPoint::WhenAlternativeMatch {
                control,
                entry,
                alternative,
            },
            subject,
            &live,
            state,
        );
    }

    /// 最后一个条件落空后同样归还；其后只剩 `else` 或整个 `when` 之后的使用。
    pub(super) fn miss_compared_enum(
        &mut self,
        control: ExpressionId,
        subject: ComparedEnumSubject,
        (entry, alternative): (usize, usize),
        entries: &[WhenEntry],
        state: &mut ValueState,
    ) {
        if subject.last != (entry, alternative) {
            return;
        }
        let live = entries
            .iter()
            .position(|entry| entry.else_span.is_some())
            .and_then(|index| {
                self.liveness
                    .when_entry_live_in
                    .get(&(control.index(), index))
            })
            .unwrap_or(&self.liveness.expression_after[control.index()])
            .clone();
        self.release_compared_enum(
            PlannerDropPoint::WhenAlternativeNoMatch {
                control,
                entry,
                alternative,
            },
            subject,
            &live,
            state,
        );
    }

    fn release_compared_enum(
        &mut self,
        point: PlannerDropPoint,
        subject: ComparedEnumSubject,
        live: &std::collections::BTreeSet<UnitSymbolId>,
        state: &mut ValueState,
    ) {
        let (PlannerDropPoint::WhenAlternativeMatch { control, .. }
        | PlannerDropPoint::WhenAlternativeNoMatch { control, .. }) = point
        else {
            return;
        };
        state
            .pending_borrows
            .retain(|(pending, _)| *pending != control);
        if !live.contains(&subject.symbol) {
            self.drop_named_asap(point, subject.symbol, state);
        }
    }
}
