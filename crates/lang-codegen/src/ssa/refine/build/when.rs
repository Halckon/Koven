//! `when`: alternatives tested in source order; the first match enters its body. A scalar
//! subject is evaluated once and compared by value or by integer Range membership; a
//! Copyable enum subject is tested by case.
mod boolean;
mod joins;
mod membership;
mod nullable;
mod string;
use std::collections::BTreeSet;

use lang_frontend::{
    ast::ExpressionId,
    name_resolution::UnitSymbolId,
    ownership_checking::{UnitDropPoint, UnitDropTarget},
    parser::{Expression, WhenCondition, WhenEntry},
    source::Span,
    type_checking::{BuiltinType, UnitExpressionId, UnitTypeId, UnitTypeKind},
};

use super::{Builder, Lowered, View};
use crate::ssa::{
    lowering_support::{LoweringError, LoweringErrorKind, error},
    model::{ComparisonOperator, EntityType, LoanKind, SsaTypeId},
    refine::body::{BlockRef, RAbort, ROp, RTerm, Slot},
};

#[derive(Clone, Debug)]
pub(super) struct PredecessorBranch {
    pub(super) block: BlockRef,
    pub(super) views: Vec<View>,
    pub(super) dead: BTreeSet<UnitSymbolId>,
    pub(super) this_dead: bool,
}

#[derive(Clone, Copy)]
enum WhenSubject {
    Value(Slot),
    Tag(Slot),
    BorrowedTag {
        loan: Slot,
        symbol: UnitSymbolId,
    },
    CopyableNullable {
        owner: Slot,
        inner: SsaTypeId,
        symbol: Option<UnitSymbolId>,
        payload_on_miss: Option<Slot>,
    },
    Nullable {
        control: UnitExpressionId,
        owner: Slot,
        proof: Option<Slot>,
    },
}

impl Builder<'_, '_> {
    /// Each alternative consumes its `WhenAlternativeMatch` drops on the matched edge;
    /// each body consumes its `BranchExit`, and a statement `when` without `else` consumes
    /// `BranchExit(entries.len())` on the fall-through edge.
    pub(super) fn when_expression(
        &mut self,
        expression: ExpressionId,
        subject: Option<ExpressionId>,
        entries: &[WhenEntry],
        span: Span,
    ) -> Result<Lowered, LoweringError> {
        // The validated subject has no normal exit, so no result or arm plan is needed.
        if let Some(subject) = subject
            && self
                .inputs
                .typed
                .expression_falls_through(self.unit(subject))
                == Some(false)
        {
            return match self.expression(subject)? {
                Lowered::Diverged => Ok(Lowered::Diverged),
                _ => Err(error(LoweringErrorKind::InvalidModel, span)),
            };
        }
        let control = self.unit(expression);
        let ty = self.expression_type(expression)?;
        let result = if self.is_unit(ty) || self.is_nothing(ty) {
            None
        } else {
            let ssa_ty = self.expression_ssa_type(expression, ty, span)?;
            Some(self.body.slot(EntityType::Value(ssa_ty)))
        };
        // A Copyable enum subject is tested by case; its domain is closed.
        let nullable_enum_root =
            subject.and_then(|subject| self.inputs.nullable_copyable_enum_inner(subject));
        let root = match subject {
            Some(subject) => self.when_enum_root(subject)?,
            None => None,
        };
        let string = subject.is_some_and(|subject| {
            self.expression_type(subject).is_ok_and(|ty| {
                matches!(
                    self.inputs.typed.types().get(ty),
                    Some(UnitTypeKind::Builtin(BuiltinType::String))
                ) || self.inputs.is_nullable_string(ty)
            })
        });
        let subject_expression = subject
            .map(|subject| {
                if string {
                    self.ungroup_when(subject)
                } else {
                    Ok(subject)
                }
            })
            .transpose()?;
        let mut subject = if self.inputs.nullable_when_descriptor(control).is_some() {
            match self.nullable_when_subject(control)? {
                Some(subject) => Some(subject),
                None => return Ok(Lowered::Diverged),
            }
        } else {
            match subject_expression {
                Some(subject) => match self.when_subject(subject, string, root)? {
                    Some(subject) => Some(subject),
                    None => return Ok(Lowered::Diverged),
                },
                None => None,
            }
        };
        // Selectors compare the original scalar, even if one of them rebinds
        // the local. Keep its symbol for the existing narrowing checks.
        let membership_selector = root.is_some_and(|ty| !self.move_only(ty))
            && entries.iter().enumerate().any(|(entry, row)| {
                row.conditions.iter().enumerate().any(|(alternative, _)| {
                    self.inputs.is_when_membership(control, entry, alternative)
                })
            });
        if !string
            && (root.is_none() || membership_selector)
            && let Some(expression) = subject_expression
            && let Some(
                WhenSubject::Value(slot) | WhenSubject::CopyableNullable { owner: slot, .. },
            ) = &mut subject
        {
            *slot = self.snapshot_binding_if_name(expression, *slot)?;
        }
        if let Some(WhenSubject::Value(subject)) = subject {
            if let Some((true_arm, false_arm)) = self.boolean_two_arms(entries) {
                return self.lower_boolean_two_arm_when(
                    control, ty, result, subject, true_arm, false_arm, span,
                );
            }
            if let Some(body) = self.boolean_single_arm(entries) {
                return self.lower_boolean_single_arm_when(control, ty, result, body, span);
            }
        }
        let mut continuing_temporaries = None;
        let string_borrow = match (subject, subject_expression) {
            (Some(WhenSubject::Value(_)), Some(name)) if string => {
                self.inputs.string_when_else_borrow(name, entries)
            }
            _ => None,
        };
        let mut string_view = None;
        let subjectless = subject.is_none();
        let outer_pending_views = subjectless.then(|| std::mem::take(&mut self.pending_views));
        let outer_case_mark = self.borrowed_cases.len();
        let nullable_drops = self.nullable_when_operand_drops(subject)?;
        let join = self.body.block();
        self.body.blocks[join.0].origin = Some(span);
        let outer_views = self.active_views.clone();
        let mut unmatched_views = outer_views.clone();
        let outer_pending_loans = self.pending_call_loans.clone();
        let outer_short_ranges = self.short_ranges.clone();
        let resource = self
            .inputs
            .when_resource
            .filter(|(proof, _)| proof.control() == control);
        let mut arms = [None; 2];
        let mut predecessors = Vec::new();
        let mut falls_through = true;
        let closed_after = self.inputs.typed.when_closed_after(control);
        let reachable_entries = closed_after.unwrap_or(entries.len());
        for (index, entry) in entries.iter().enumerate() {
            let exit_point = UnitDropPoint::BranchExit {
                control,
                branch: index,
            };
            if index >= reachable_entries || self.block.is_none() {
                self.unreachable_drop_scopes.push(entry.span);
                self.unreachable_drop_points.push(exit_point);
                for alternative in 0..entry.conditions.len() {
                    self.skip_when_alternative(control, index, alternative);
                }
                continue;
            }
            self.active_views.clone_from(&unmatched_views);
            self.pending_call_loans = outer_pending_loans.clone();
            self.short_ranges = outer_short_ranges.clone();
            let body = self.body.block();
            let mut matched_paths = Vec::new();
            let mut matched_temporaries = None;
            if entry.else_span.is_some() {
                falls_through = false;
                self.goto(body, entry.span)?;
                joins::intersect_temporaries(&mut matched_temporaries, &self.temporaries);
            }
            let selector_count = self
                .inputs
                .typed
                .when_final_selector_count(control, index)
                .unwrap_or(entry.conditions.len());
            let mut selected_case = None;
            for (alternative, condition) in entry.conditions.iter().enumerate() {
                if alternative >= selector_count || self.block.is_none() {
                    if let WhenCondition::Expression(expression)
                    | WhenCondition::Contains { expression, .. } = condition
                    {
                        self.unreachable_drop_scopes.push(self.span(*expression));
                    }
                    self.skip_when_alternative(control, index, alternative);
                    continue;
                }
                let matched = self.body.block();
                let next = self.body.block();
                let incoming_view = string_view;
                let views_before = self.active_views.clone();
                if let Some(borrow) = &string_borrow
                    && matches!(condition, WhenCondition::Expression(id) if *id == borrow.null)
                    && let Some(WhenSubject::Value(owner)) = subject
                {
                    let target = self.ssa_type(borrow.inner, entry.span)?;
                    let slot = self.body.slot(EntityType::Loan {
                        kind: LoanKind::Shared,
                        target,
                    });
                    self.body.blocks[next.0].view = Some(slot);
                    self.terminate(
                        RTerm::NullBranch {
                            owner,
                            when_null: matched,
                            when_non_null: next,
                        },
                        self.span(borrow.null),
                    )?;
                    // A borrowed String subject is its original loan, not the
                    // child view. Keep that exact backing generation for cleanup.
                    let borrowed_source = match self.body.slots.get(owner.0) {
                        Some(EntityType::Value(_)) => None,
                        Some(EntityType::Loan {
                            kind: LoanKind::Shared,
                            ..
                        }) if self.borrowed.get(&borrow.symbol) == Some(&owner) => Some(owner),
                        _ => return Err(error(LoweringErrorKind::InvalidModel, entry.span)),
                    };
                    string_view = Some((borrow.symbol, slot, borrowed_source));
                } else if self.inputs.is_when_membership(control, index, alternative) {
                    self.when_membership(
                        (control, index, alternative),
                        (subject_expression, subject),
                        condition,
                        (matched, next),
                        entry.span,
                    )?;
                } else {
                    if subjectless
                        && selector_count == 1
                        && let WhenCondition::Expression(cond) = condition
                    {
                        self.borrowed_if_guards
                            .extend(self.inputs.borrowed_if_cases(*cond));
                    }
                    self.when_condition(
                        &mut subject,
                        root.or(nullable_enum_root),
                        condition,
                        (matched, next),
                        if subjectless { span } else { entry.span },
                        string.then_some(UnitDropPoint::WhenComparisonCompleted {
                            control,
                            entry: index,
                            alternative,
                        }),
                    )?;
                }
                let mut edge_views = if subjectless {
                    std::mem::take(&mut self.pending_views)
                } else {
                    Vec::new()
                };
                let match_point = UnitDropPoint::WhenAlternativeMatch {
                    control,
                    entry: index,
                    alternative,
                };
                let miss_point = UnitDropPoint::WhenAlternativeNoMatch {
                    control,
                    entry: index,
                    alternative,
                };
                let selector_views = self.active_views.clone();
                let selector_temporaries = self.temporaries.clone();
                let matched_reached = self.body.blocks[matched.0].has_predecessor;
                if matched_reached {
                    if subjectless {
                        let (incoming, remaining): (Vec<_>, Vec<_>) = edge_views
                            .into_iter()
                            .partition(|view| view.target == matched);
                        edge_views = remaining;
                        self.pending_views.extend(incoming);
                        self.enter(matched);
                    } else {
                        let mark = self.enter(matched);
                        self.leave_unclaimed(mark, entry.span)?;
                        self.end_new_views(&views_before, entry.span)?;
                    }
                    // A later comparison can share a body with null. Retire the
                    // miss-only view before entering that body or dropping its owner.
                    if let Some((_, loan, _)) = incoming_view
                        && !string_borrow
                            .as_ref()
                            .is_some_and(|borrow| borrow.narrowed_arms.contains(&index))
                    {
                        self.push(ROp::BorrowEnd { loan }, Vec::new(), entry.span)?;
                    }
                    self.drops(match_point)?;
                    joins::intersect_temporaries(&mut matched_temporaries, &self.temporaries);
                    if selector_count == 1
                        && let Some(WhenSubject::BorrowedTag { loan, symbol }) = subject
                        && let Some(root) = root
                        && let Some(case) = self.inputs.positive_enum_case(condition, root, symbol)
                    {
                        let selected = self.select_borrowed_case(case, loan, entry.span)?;
                        selected_case = Some((case, selected));
                    }
                    if subjectless {
                        self.sync_dead();
                        matched_paths.push(PredecessorBranch {
                            block: self.current(entry.span)?,
                            views: self.active_views.clone(),
                            dead: self.dead.clone(),
                            this_dead: self.this_dead,
                        });
                        self.block = None;
                    } else {
                        self.goto(body, entry.span)?;
                    }
                } else {
                    self.unreachable_drop_points.push(match_point);
                }
                if !self.body.blocks[next.0].has_predecessor {
                    if !edge_views.is_empty() {
                        return Err(error(LoweringErrorKind::InvalidModel, entry.span));
                    }
                    self.unreachable_drop_points.push(miss_point);
                    if !matched_reached {
                        self.unreachable_drop_points
                            .push(UnitDropPoint::WhenComparisonCompleted {
                                control,
                                entry: index,
                                alternative,
                            });
                    }
                    continue;
                }
                self.active_views = selector_views;
                if subjectless {
                    let (incoming, remaining): (Vec<_>, Vec<_>) = edge_views
                        .into_iter()
                        .partition(|view| view.target == next);
                    edge_views = remaining;
                    self.pending_views.extend(incoming);
                    self.enter(next);
                    if !edge_views.is_empty() {
                        return Err(error(LoweringErrorKind::InvalidModel, entry.span));
                    }
                } else {
                    let mark = self.enter(next);
                    self.leave_unclaimed(mark, entry.span)?;
                    self.end_new_views(&views_before, entry.span)?;
                }
                self.temporaries = selector_temporaries;
                self.drops(miss_point)?;
            }
            let unmatched = self.block;
            if unmatched.is_none() {
                falls_through = false;
            }
            if subjectless {
                if unmatched.is_some() {
                    unmatched_views.clone_from(&self.active_views);
                }
                if !matched_paths.is_empty() {
                    self.coalesce_borrowed_proofs(&mut matched_paths, entry.span)?;
                    self.join_views(matched_paths, body, entry.span)?;
                }
            } else {
                self.active_views.clone_from(&outer_views);
            }
            if !self.body.blocks[body.0].has_predecessor {
                let span = self.statement_span(entry.body)?;
                self.unreachable_drop_scopes.push(span);
                self.unreachable_drop_points.push(exit_point);
                continue;
            }
            let unmatched_temporaries = std::mem::replace(
                &mut self.temporaries,
                matched_temporaries.unwrap_or_default(),
            );
            let mark = self.enter(body);
            let case_mark = self.borrowed_cases.len();
            if string_borrow
                .as_ref()
                .is_some_and(|borrow| borrow.narrowed_arms.contains(&index))
                && let Some((symbol, slot, borrowed_source)) = string_view
            {
                let view = self.guard_view(symbol, slot, body, borrowed_source);
                self.active_views.push(view);
            }
            if let Some((case, slot)) = selected_case {
                self.borrowed_cases.push((case, slot));
                let view = self.guard_view(case.symbol, slot, body, None);
                self.active_views.push(view);
            }
            if matches!(subject, Some(WhenSubject::Nullable { .. })) {
                self.enter_nullable_when_arm(subject, index, body, span)?;
                self.emit_drops(&nullable_drops)?;
                for (_, target, _) in &nullable_drops {
                    if let lang_frontend::ownership_checking::UnitDropTarget::Temporary(owner) =
                        target
                    {
                        self.temporaries.remove(owner);
                    }
                }
            }
            let saved_expected = self.expected_nullable;
            if let Some(res) = result
                && matches!(
                    self.inputs.typed.types().get(ty),
                    Some(UnitTypeKind::Nullable(_))
                )
                && let EntityType::Value(ssa_ty) = self.body.slots[res.0]
            {
                self.expected_nullable = Some(ssa_ty);
            }
            let value = self.branch_value(entry.body, ty)?;
            self.borrowed_cases.truncate(case_mark);
            self.expected_nullable = saved_expected;
            if subjectless && value.is_some() {
                self.leave_continuing_branch(&outer_views, span, true)?;
            } else {
                self.leave(mark, span)?;
            }
            if let Some(value) = value {
                if let Some(result) = result {
                    let (slot, source) =
                        value.ok_or_else(|| error(LoweringErrorKind::MissingFact, span))?;
                    let slot = self.adapt(slot, source, ty)?;
                    self.deliver(source);
                    self.push(ROp::Alias { source: slot }, vec![result], span)?;
                }
                self.drops(exit_point)?;
                self.sync_dead();
                if let Some(cur) = self.block {
                    joins::intersect_temporaries(&mut continuing_temporaries, &self.temporaries);
                    if resource.is_some() {
                        *arms
                            .get_mut(index)
                            .ok_or_else(|| error(LoweringErrorKind::InvalidModel, span))? =
                            Some((body, cur));
                    }
                    predecessors.push(PredecessorBranch {
                        block: cur,
                        views: self.active_views.clone(),
                        dead: self.dead.clone(),
                        this_dead: self.this_dead,
                    });
                }
            } else {
                self.unreachable_drop_points.push(exit_point);
            }
            self.block = unmatched;
            self.temporaries = unmatched_temporaries;
        }
        self.finish_drops(&nullable_drops);
        if falls_through
            && (closed_after.is_some()
                || root.is_some()
                    && (result.is_some()
                        || self.inputs.typed.expression_falls_through(control) == Some(false)))
        {
            // The finite subject domain leaves no value on the remaining miss edge.
            let fallthrough = self.collect_drops(UnitDropPoint::BranchExit {
                control,
                branch: entries.len(),
            });
            self.finish_drops(&fallthrough);
            self.terminate(RTerm::Abort(RAbort::UnmatchedWhen), span)?;
        } else if falls_through {
            if result.is_some() {
                return Err(error(LoweringErrorKind::MissingFact, span));
            }
            self.active_views = unmatched_views;
            if subjectless {
                self.leave_continuing_branch(&outer_views, span, true)?;
            }
            self.drops(UnitDropPoint::BranchExit {
                control,
                branch: entries.len(),
            })?;
            self.sync_dead();
            if let Some(cur) = self.block {
                joins::intersect_temporaries(&mut continuing_temporaries, &self.temporaries);
                predecessors.push(PredecessorBranch {
                    block: cur,
                    views: self.active_views.clone(),
                    dead: self.dead.clone(),
                    this_dead: self.this_dead,
                });
            }
        }
        if !falls_through {
            self.unreachable_drop_points
                .push(UnitDropPoint::BranchExit {
                    control,
                    branch: entries.len(),
                });
        }
        self.pending_call_loans = outer_pending_loans;
        self.short_ranges = outer_short_ranges;
        self.temporaries = continuing_temporaries.unwrap_or_default();
        if subjectless {
            self.coalesce_borrowed_proofs(&mut predecessors, span)?;
        }
        if resource.is_some()
            && (predecessors.len() != 2
                || entries.len() != 2
                || result.is_some()
                || closed_after != Some(2))
        {
            return Err(error(LoweringErrorKind::InvalidModel, span));
        }
        let reached = self.join_views(predecessors, join, span)?;
        if let Some((proof, nullable)) = resource {
            let Some(WhenSubject::Value(owner)) = subject else {
                return Err(error(LoweringErrorKind::InvalidModel, span));
            };
            let Some(
                [
                    WhenCondition::TypeTest {
                        type_ref,
                        negated: false,
                        ..
                    },
                ],
            ) = entries
                .get(proof.consumed_entry())
                .map(|entry| entry.conditions.as_slice())
            else {
                return Err(error(LoweringErrorKind::InvalidModel, span));
            };
            if root != Some(proof.resource()) {
                return Err(error(LoweringErrorKind::InvalidModel, span));
            }
            let variant = self.type_test_variant(proof.resource(), *type_ref, span)?;
            self.join_when_resource((proof, nullable), (owner, variant), arms, join, span)?;
        }
        if !self.pending_views.is_empty() {
            return Err(error(LoweringErrorKind::InvalidModel, span));
        }
        self.borrowed_cases.truncate(outer_case_mark);
        if let Some(outer) = outer_pending_views {
            self.pending_views = outer;
        }
        if !reached {
            return Ok(Lowered::Diverged);
        }
        Ok(result.map_or(Lowered::Unit, Lowered::Value))
    }

    fn skip_when_alternative(
        &mut self,
        control: UnitExpressionId,
        entry: usize,
        alternative: usize,
    ) {
        self.unreachable_drop_points.extend([
            UnitDropPoint::WhenComparisonCompleted {
                control,
                entry,
                alternative,
            },
            UnitDropPoint::WhenAlternativeMatch {
                control,
                entry,
                alternative,
            },
            UnitDropPoint::WhenAlternativeNoMatch {
                control,
                entry,
                alternative,
            },
        ]);
    }

    pub(super) fn reject_early_map_selector_drops(
        &self,
        receiver: ExpressionId,
        span: Span,
    ) -> Result<(), LoweringError> {
        let mut aliases = BTreeSet::new();
        let mut expression = receiver;
        loop {
            aliases.insert(self.unit(expression));
            let (payload, _) = self.node(expression)?;
            let Expression::Group { expression: inner } = payload else {
                break;
            };
            expression = inner;
        }
        for id in &aliases {
            let rows = self.collect_drops(UnitDropPoint::AfterExpression(*id));
            if rows.iter().any(|(_, target, _)| {
                matches!(target, UnitDropTarget::Temporary(target) if aliases.contains(target))
            }) {
                return Err(error(LoweringErrorKind::InvalidModel, span));
            }
        }
        Ok(())
    }

    /// Ends the current block with a branch to `matched` / `next`.
    fn when_condition(
        &mut self,
        subject: &mut Option<WhenSubject>,
        root: Option<UnitTypeId>,
        condition: &WhenCondition,
        edges: (BlockRef, BlockRef),
        span: Span,
        completed: Option<UnitDropPoint>,
    ) -> Result<(), LoweringError> {
        let (matched, next) = edges;
        if let Some(WhenSubject::CopyableNullable {
            owner,
            inner,
            symbol,
            payload_on_miss,
        }) = subject.as_mut()
            && self.copyable_nullable_condition(
                *owner,
                *inner,
                *symbol,
                payload_on_miss,
                root,
                condition,
                edges,
                span,
            )?
        {
            return Ok(());
        }
        let (subject, condition) = match (*subject, condition) {
            (
                Some(WhenSubject::Nullable {
                    control,
                    owner,
                    proof,
                }),
                WhenCondition::Expression(condition),
            ) => {
                if !matches!(
                    self.node(*condition)?.0,
                    Expression::Literal(lang_frontend::parser::LiteralKind::Null)
                ) {
                    return Err(error(LoweringErrorKind::MissingFact, span));
                }
                let Some(proof) = proof else {
                    let boolean = self.boolean_type(span)?;
                    let condition = self.value(
                        ROp::NullableIsNull { owner },
                        EntityType::Value(boolean),
                        span,
                    )?;
                    return self.terminate(
                        RTerm::Branch {
                            condition,
                            when_true: matched,
                            when_false: next,
                        },
                        self.span(control.expression()),
                    );
                };
                self.body.blocks[next.0].view = Some(proof);
                self.body.blocks[next.0].carry_sibling = Some(matched);
                self.body.blocks[matched.0].carry_sibling = Some(next);
                return self.terminate(
                    RTerm::NullBranch {
                        owner,
                        when_null: matched,
                        when_non_null: next,
                    },
                    self.span(control.expression()),
                );
            }
            (None, WhenCondition::Expression(condition)) => {
                return self.condition_for_subjectless_when(*condition, matched, next);
            }
            (
                Some(WhenSubject::Value(subject)),
                WhenCondition::Contains {
                    negated,
                    expression,
                    ..
                },
            ) => {
                let (inside, outside) = if *negated {
                    (next, matched)
                } else {
                    (matched, next)
                };
                return self.range_condition(subject, *expression, inside, outside);
            }
            (
                Some(subject),
                WhenCondition::TypeTest {
                    negated, type_ref, ..
                },
            ) => {
                let root = root.ok_or_else(|| error(LoweringErrorKind::UnsupportedNode, span))?;
                let matches = match subject {
                    WhenSubject::Value(owner) => {
                        self.type_test(owner, root, *type_ref, *negated, span)?
                    }
                    WhenSubject::Nullable { .. } | WhenSubject::CopyableNullable { .. } => {
                        return Err(error(LoweringErrorKind::UnsupportedNode, span));
                    }
                    WhenSubject::Tag(tag) => {
                        let variant = self.type_test_variant(root, *type_ref, span)?;
                        self.variant_tag_test(tag, variant, *negated, span)?
                    }
                    WhenSubject::BorrowedTag { loan, .. } => {
                        let variant = self.type_test_variant(root, *type_ref, span)?;
                        let integer = self
                            .inputs
                            .typed
                            .types()
                            .builtin(BuiltinType::Int)
                            .ok_or_else(|| error(LoweringErrorKind::MissingFact, span))?;
                        // The verifier authenticates this comparison in the predecessor of the
                        // exact selected edge; do not reuse a tag from an earlier selector.
                        let tag = self.value(
                            ROp::TaggedDiscriminant { owner: loan },
                            EntityType::Value(self.ssa_type(integer, span)?),
                            span,
                        )?;
                        self.variant_tag_test(tag, variant, *negated, span)?
                    }
                };
                return self.terminate(
                    RTerm::Branch {
                        condition: matches,
                        when_true: matched,
                        when_false: next,
                    },
                    span,
                );
            }
            (Some(subject), WhenCondition::Expression(condition)) if root.is_some() => {
                let root = root.ok_or_else(|| error(LoweringErrorKind::UnsupportedNode, span))?;
                let matches = match subject {
                    WhenSubject::Value(owner) => {
                        self.case_value_test(owner, root, *condition, span)?
                    }
                    WhenSubject::Nullable { .. } | WhenSubject::CopyableNullable { .. } => {
                        return Err(error(LoweringErrorKind::UnsupportedNode, span));
                    }
                    WhenSubject::Tag(tag) => {
                        let variant = self.case_value_variant(root, *condition, span)?;
                        self.variant_tag_test(tag, variant, false, span)?
                    }
                    WhenSubject::BorrowedTag { loan, .. } => {
                        let variant = self.case_value_variant(root, *condition, span)?;
                        let integer = self
                            .inputs
                            .typed
                            .types()
                            .builtin(BuiltinType::Int)
                            .ok_or_else(|| error(LoweringErrorKind::MissingFact, span))?;
                        let tag = self.value(
                            ROp::TaggedDiscriminant { owner: loan },
                            EntityType::Value(self.ssa_type(integer, span)?),
                            span,
                        )?;
                        self.variant_tag_test(tag, variant, false, span)?
                    }
                };
                return self.terminate(
                    RTerm::Branch {
                        condition: matches,
                        when_true: matched,
                        when_false: next,
                    },
                    span,
                );
            }
            (Some(WhenSubject::Value(subject)), WhenCondition::Expression(condition)) => {
                (subject, *condition)
            }
            _ => return Err(error(LoweringErrorKind::UnsupportedNode, span)),
        };
        let condition = if completed.is_some() {
            self.ungroup_when(condition)?
        } else {
            condition
        };
        let condition_span = self.span(condition);
        let boolean = self.boolean_type(condition_span)?;
        // A null selector observes the existing owner or loan. It allocates no
        // String candidate and therefore has no comparison-completion drop.
        let null = completed.is_some()
            && matches!(
                self.node(condition)?.0,
                Expression::Literal(lang_frontend::parser::LiteralKind::Null)
            );
        let mut candidate_loan = None;
        let operation = if null {
            match self.body.slots[subject.0] {
                EntityType::Value(_) => ROp::NullableIsNull { owner: subject },
                EntityType::Loan { .. } => ROp::NullableLoanIsNull { source: subject },
                EntityType::Place(_) => return Err(error(LoweringErrorKind::MissingFact, span)),
            }
        } else {
            let candidate = if completed.is_some()
                && matches!(self.node(condition)?.0, Expression::Name)
            {
                let (loan, scoped) = self.string_when_name_candidate(condition, condition_span)?;
                candidate_loan = scoped;
                loan
            } else {
                let Some(value) = self.required(condition)? else {
                    return Ok(());
                };
                value
            };
            if completed.is_some() {
                ROp::StringEqual {
                    left: subject,
                    right: candidate,
                }
            } else if let Some(plan) = {
                let ty = self.expression_type(condition)?;
                crate::ssa::refine::value_equality::ValueEquality::nominal(self.inputs, ty, ty)
            } {
                return self.branch_value_equality(
                    &plan,
                    subject,
                    candidate,
                    (matched, next),
                    condition_span,
                );
            } else {
                ROp::Compare {
                    operator: ComparisonOperator::Equal,
                    left: subject,
                    right: candidate,
                }
            }
        };
        let equal = self.value(operation, EntityType::Value(boolean), condition_span)?;
        if let Some(loan) = candidate_loan {
            self.push(ROp::BorrowEnd { loan }, Vec::new(), condition_span)?;
        }
        if let Some(completed) = completed.filter(|_| !null) {
            self.drops(completed)?;
            if matches!(self.node(condition)?.0, Expression::Name) {
                self.drops(UnitDropPoint::AfterExpression(self.unit(condition)))?;
            }
        }
        self.terminate(
            RTerm::Branch {
                condition: equal,
                when_true: matched,
                when_false: next,
            },
            condition_span,
        )
    }

    fn ungroup_when(&self, mut expression: ExpressionId) -> Result<ExpressionId, LoweringError> {
        while let (Expression::Group { expression: inner }, _) = self.node(expression)? {
            expression = inner;
        }
        Ok(expression)
    }

    fn when_subject(
        &mut self,
        expression: ExpressionId,
        string: bool,
        root: Option<UnitTypeId>,
    ) -> Result<Option<WhenSubject>, LoweringError> {
        if let Some(inner) = self
            .inputs
            .nullable_scalar_inner(expression)
            .or_else(|| self.inputs.nullable_copyable_enum_inner(expression))
            .or_else(|| self.inputs.nullable_copyable_value_class_inner(expression))
        {
            return self.nullable_scalar_when_subject(expression, inner);
        }
        if string {
            let (payload, span) = self.node(expression)?;
            let id = self.unit(expression);
            if matches!(payload, Expression::Name)
                && self
                    .inputs
                    .constant_owned
                    .is_none_or(|owned| owned.materialization_at(id).is_none())
                && let Some(&symbol) = self.inputs.references.get(&(span.start(), span.end()))
                && let Some(loan) = self.borrowed.get(&symbol).copied()
            {
                // The shared parameter remains owned by the caller. StringEqual can
                // observe its loan directly; never materialize an owned String read.
                self.drops(UnitDropPoint::AfterExpression(id))?;
                return Ok(Some(WhenSubject::Value(loan)));
            }
        }
        if let Some(root_ty) = root
            && self.move_only(root_ty)
        {
            if let Some(symbol) = self.inputs.borrowed_enum_subject(expression, root_ty) {
                let loan = self.borrowed_enum_loan(root_ty, symbol, self.span(expression))?;
                let mut current = expression;
                let mut operands = vec![current];
                while let (Expression::Group { expression: inner }, _) = self.node(current)? {
                    current = inner;
                    operands.push(current);
                }
                for op in operands.into_iter().rev() {
                    self.drops(UnitDropPoint::AfterExpression(self.unit(op)))?;
                }
                return Ok(Some(WhenSubject::BorrowedTag { loan, symbol }));
            }
            let mut operands = Vec::new();
            let mut current = expression;
            while let (Expression::Group { expression: inner }, _) = self.node(current)? {
                operands.push(current);
                current = inner;
            }
            operands.push(current);
            let (payload, leaf_span) = self.node(current)?;
            if matches!(payload, Expression::Name)
                && let Ok(symbol) = self.reference(leaf_span)
            {
                let snapshot_tag = operands.iter().any(|&op| {
                    let point = UnitDropPoint::AfterExpression(self.unit(op));
                    self.inputs.owned.drops().iter().any(|fact| {
                        fact.point() == point
                            && fact.target()
                                == lang_frontend::ownership_checking::UnitDropTarget::Named(symbol)
                    })
                });
                if snapshot_tag {
                    let Some(owner) = (match self.expression_inner(current)? {
                        Lowered::Value(slot) => Some(slot),
                        Lowered::Diverged => None,
                        Lowered::Unit => {
                            return Err(error(LoweringErrorKind::MissingFact, leaf_span));
                        }
                    }) else {
                        return Ok(None);
                    };
                    self.ensure_named_case_when_owner(expression, owner)?;
                    let integer = self
                        .inputs
                        .typed
                        .types()
                        .builtin(BuiltinType::Int)
                        .ok_or_else(|| error(LoweringErrorKind::MissingFact, leaf_span))
                        .and_then(|ty| self.ssa_type(ty, leaf_span))?;
                    let tag = self.value(
                        ROp::TaggedDiscriminant { owner },
                        EntityType::Value(integer),
                        leaf_span,
                    )?;
                    for op in operands.into_iter().rev() {
                        self.register_temporary(op, owner)?;
                        self.drops(UnitDropPoint::AfterExpression(self.unit(op)))?;
                    }
                    return Ok(Some(WhenSubject::Tag(tag)));
                }
            }
        }
        Ok(self
            .required_when_value(expression)?
            .map(WhenSubject::Value))
    }

    pub(super) fn boolean_type(&self, span: Span) -> Result<SsaTypeId, LoweringError> {
        let boolean = self
            .inputs
            .typed
            .types()
            .builtin(BuiltinType::Boolean)
            .ok_or_else(|| error(LoweringErrorKind::MissingFact, span))?;
        self.ssa_type(boolean, span)
    }
}
