//! Certified early Range return: iteration prefix, ordered descriptor/source ends, backing drop.
use super::*;

impl Builder<'_, '_> {
    pub(in crate::ssa::refine::build) fn named_range_return_cleanup(
        &mut self,
        point: UnitDropPoint,
        span: Span,
    ) -> Result<bool, LoweringError> {
        let UnitDropPoint::ControlTransfer(jump) = point else {
            return Ok(false);
        };
        let invalid = || error(LoweringErrorKind::MissingFact, span);
        let pair = self
            .inputs
            .sealed_derived_named_range_return(jump)
            .map(|row| row.retirement());
        let missing_frame = || {
            if pair.is_some() {
                Err(invalid())
            } else {
                Ok(false)
            }
        };
        let [frame] = self.loops.as_slice() else {
            return missing_frame();
        };
        let Some(seq) = frame.seq_for else {
            return missing_frame();
        };
        let statement = frame.statement;
        let singleton = self.inputs.sealed_named_range_return(jump);
        let binding = match (singleton, pair) {
            (Some(binding), None) => binding,
            (None, Some((_, [child, _], _, _))) => child,
            (None, None) => return Ok(false),
            (Some(_), Some(_)) => return Err(invalid()),
        };
        let plan = self
            .inputs
            .ordinary_iteration(statement)
            .ok_or_else(invalid)?;
        let is_actual_descriptor = self
            .borrowed
            .get(&binding)
            .is_some_and(|loan| *loan != seq.source_loan && *loan != seq.elem_loan)
            && self.range_views.contains_key(&binding)
            && self
                .result_source_loans
                .get(&binding)
                .is_some_and(|sources| {
                    if pair.is_some() {
                        sources.is_empty()
                    } else {
                        !sources.is_empty()
                    }
                });
        if !is_actual_descriptor
            || !matches!(plan.source(), Some(lang_frontend::ownership_checking::UnitLoanTarget::Place(place))
                if place.is_root() && place.root() == binding)
            || plan.descriptor().provider()
                != lang_frontend::type_checking::IterationProvider::RangeView
        {
            return Err(invalid());
        }
        if let Some((loop_statement, [child, parent], owner, element)) = pair {
            if loop_statement != statement
                || !matches!(plan.bindings(), [row] if row.symbol() == element)
            {
                return Err(invalid());
            }
            let facts = self.inputs.owned.borrow_results().ends();
            let rows = self
                .inputs
                .drop_index
                .ok_or_else(invalid)?
                .binding_end_rows(point, facts);
            let [child_end, parent_end] = rows else {
                return Err(invalid());
            };
            if facts
                .get(*child_end)
                .is_none_or(|row| row.point() != point || row.binding() != child)
                || facts
                    .get(*parent_end)
                    .is_none_or(|row| row.point() != point || row.binding() != parent)
            {
                return Err(invalid());
            }

            let chain = |symbol| {
                Some((
                    *self.borrowed.get(&symbol)?,
                    *self.range_views.get(&symbol)?,
                    self.result_source_loans.get(&symbol)?,
                ))
            };
            let (child_loan, child_range, child_sources) = chain(child).ok_or_else(invalid)?;
            let (parent_loan, parent_range, parent_sources) = chain(parent).ok_or_else(invalid)?;
            // The typed child call borrows the parent's View metadata. The
            // carrier emitter ends that temporary at formation, and the new
            // child protection traces through the parent to the same List.
            // Unlike that metadata operand, the parent's List loan survives.
            let [list_source] = parent_sources.as_slice() else {
                return Err(invalid());
            };
            let owner_slot = *self.bindings.get(&owner).ok_or_else(invalid)?;
            let list_type = self.body.slots[owner_slot.0].semantic_type();
            if child_range == parent_range
                || child_loan == parent_loan
                || parent_loan == seq.source_loan
                || parent_loan == seq.elem_loan
                || !child_sources.is_empty()
                || [child_loan, parent_loan, seq.source_loan, seq.elem_loan].contains(list_source)
                || [child_loan, parent_loan, *list_source]
                    .iter()
                    .any(|slot| self.body.slots[slot.0].semantic_type() != list_type)
                || !matches!(self.inputs.owned.iteration_cleanup_at(point), Some(
                    [_, _, _, _, Action::Drop(drop)]
                ) if drop.target() == UnitDropTarget::Named(owner) && drop.point() == point)
            {
                return Err(invalid());
            }
        }
        let mut actions = self
            .inputs
            .owned
            .iteration_cleanup_at(point)
            .ok_or_else(invalid)?
            .to_vec();
        let actual = plan
            .exits()
            .iter()
            .find(|exit| {
                exit.point() == point
                    && exit.kind()
                        == lang_frontend::ownership_checking::UnitIterationExitKind::Return(jump)
            })
            .ok_or_else(invalid)?;
        if actions != actual.actions()
            || !matches!(actions.as_slice(), [
            Action::EndBinding { statement: owner, .. },
            Action::EndElement(element),
            Action::FinishProvider(provider),
            Action::EndSource(source),
            Action::Drop(_),
        ] if *owner == statement && *element == statement && *provider == statement && *source == statement)
        {
            return Err(invalid());
        }

        // The provider's child loans must be gone before RangeEnd. The very
        // same owner drop in the iteration and Unit tables follows RangeEnd.
        let root_drop = actions.split_off(4);
        self.emit_iteration_cleanup_actions(point, actions)?;
        self.end_result_bindings(point)?;
        self.end_all_views(span)?;
        self.emit_iteration_cleanup_actions(point, root_drop)?;
        Ok(true)
    }
}
