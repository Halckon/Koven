//! Bounded safety gates for capture environments crossing loop edges.
use super::{Checker, Flows, OwnershipCheckingError, State};
use crate::{
    ast::{ExpressionId, StatementId},
    name_resolution::{SymbolKind, UnitSymbolId},
    ownership_checking::{
        ClosureCaptureEffect, ClosureCaptureMode, OwnershipDeferredReason,
        UnitClosureCaptureSource, UnitOwnershipDeferredFact,
    },
    parser::{AssignmentOperator, Expression, Item, Statement, VariableKind},
    type_checking::{IterationProvider, SequentialContainerKind, UnitStatementId},
};

impl Checker<'_> {
    /// A new shared environment needs conditional owner transport before it can
    /// survive a loop edge. Keep already-established environments and body-local
    /// callbacks on their existing path; never publish an unsafe cleanup plan.
    pub(super) fn check_loop_capture_transport(
        &mut self,
        statement: StatementId,
        body: StatementId,
        entry: &State,
        flows: &Flows,
    ) -> Result<(), OwnershipCheckingError> {
        // Discharge only independently proven zero-iteration shapes. Normal
        // source/condition evaluation is retained, including container allocation.
        // Never infer an empty provider from its spelling or runtime size.
        let (mut operand, is_while) = match self.parsed.ast().statements().get(statement)?.payload()
        {
            Statement::While { condition, .. } => (Some(*condition), true),
            Statement::For { source, .. } => (Some(*source), false),
            _ => (None, false),
        };
        while let Some(id) = operand {
            match self.parsed.ast().expressions().get(id)?.payload() {
                Expression::Group { expression } => operand = Some(*expression),
                Expression::Literal(crate::parser::LiteralKind::Boolean(false)) if is_while => {
                    return Ok(());
                }
                _ => {
                    if !is_while && self.typed.container_construction(self.unit_expression(id)).is_some_and(|descriptor|
                        matches!(descriptor.kind(), crate::type_checking::ContainerConstructionKind::ListForm | crate::type_checking::ContainerConstructionKind::EmptyMutableList)
                            && descriptor.parameter_modes().is_empty()) {
                        return Ok(());
                    }
                    break;
                }
            }
        }
        let body_span = self.parsed.ast().statements().get(body)?.span();
        if self.capture_index.is_empty() {
            return Ok(());
        }
        if let Some(lambda) = self.repeated_capture(statement, body, entry, flows)? {
            self.checker_deferred.push(UnitOwnershipDeferredFact::new(
                self.unit_expression(lambda),
                OwnershipDeferredReason::RecursiveClosureCapture,
            ));
        }
        let mut unsupported = None;

        let mut exact_marker = None;

        for (state, repeating) in [
            (flows.next.as_ref(), true),
            (flows.continues.as_deref(), true),
            (flows.breaks.as_deref(), false),
        ] {
            let Some(state) = state else { continue };
            for (&holder, origins) in &state.closures {
                let live = self.statement_live_after[statement.index()].contains(&holder)
                    || (repeating && self.statement_live_after[body.index()].contains(&holder));
                if !live || self.symbol_span(holder)?.start() >= body_span.start() {
                    continue;
                }
                let prior =
                    entry.closure_tree(entry.closures.get(&holder).into_iter().flatten().copied());
                let current = state.closure_tree(origins.iter().copied());
                // Lambda IDs do not encode capture publication order. Keep the
                // same first matching descriptor as the original ordered walk.
                for &lambda in current.difference(&prior) {
                    for (ordinal, capture) in self.capture_index.for_lambda(lambda) {
                        if unsupported.is_some_and(|(earlier, _)| earlier <= ordinal) {
                            break;
                        }
                        if capture.borrow_kind()
                            != Some(crate::ownership_checking::LoanKind::Shared)
                            || self.typed.copyability(capture.ty())
                                != crate::type_checking::Copyability::MoveOnly
                        {
                            continue;
                        }
                        if let crate::ownership_checking::UnitClosureCaptureSource::Symbol(source) =
                            capture.source()
                            && !entry.non_owning.contains_key(&source)
                            && self.bindings.get(&source).is_none_or(|binding| {
                                binding.kind()
                                    == crate::ownership_checking::OwnershipBindingKind::Owned
                            })
                        {
                            unsupported = Some((ordinal, capture.reference_span()));

                            {
                                exact_marker = self.nested_shared.as_ref().and_then(|watch| {
                                    watch.borrow().qualify_obstruction(
                                        self,
                                        statement,
                                        body_span,
                                        holder,
                                        lambda,
                                        source,
                                        capture.reference_span(),
                                        entry,
                                        state,
                                        flows
                                            .next
                                            .as_ref()
                                            .is_some_and(|next| std::ptr::eq(next, state)),
                                    )
                                });
                            }
                            break;
                        }
                    }
                }
                if unsupported.is_some() {
                    break;
                }
            }
            if unsupported.is_some() {
                break;
            }
        }
        if let Some((_, origin)) = unsupported {
            if let Some(collector) = &mut self.test_state.selected_owned_loop {
                collector.obstructed(
                    UnitStatementId::new(self.source_unit, statement),
                    UnitStatementId::new(self.source_unit, body),
                    origin,
                );
            }
            self.emit_borrow_binding_diagnostic(
                crate::diagnostic::codes::UNSUPPORTED_BORROW_FLOW,
                "shared closure capture across a loop requires conditional owner transport",
                origin,
            )?;

            if let Some(watch) = &self.nested_shared {
                watch.borrow_mut().obstruction = exact_marker.filter(|span| *span == origin);
            }
            if let Some(retention) = &mut self.test_state.rotation
                && let Some(diagnostic) = self.diagnostics.last()
            {
                retention.observe_obstruction(
                    UnitStatementId::new(self.source_unit, statement),
                    UnitStatementId::new(self.source_unit, body),
                    diagnostic,
                );
            }
        }
        Ok(())
    }
    /// A named List parameter has no fixed count. Recognize only repeated
    /// replacements proved by the resolved captures and actual normal edge.
    fn repeated_capture(
        &self,
        statement: StatementId,
        body: StatementId,
        entry: &State,
        flows: &Flows,
    ) -> Result<Option<ExpressionId>, OwnershipCheckingError> {
        let ast = self.parsed.ast();
        let Statement::For { source, .. } = ast.statements().get(statement)?.payload() else {
            return Ok(None);
        };
        let provider = self
            .typed
            .diagnostic_sequential_iteration(UnitStatementId::new(self.source_unit, statement));
        if !provider.is_some_and(|provider| {
            matches!(
                provider.provider(),
                IterationProvider::Sequential(SequentialContainerKind::List)
            )
        }) || !matches!(ast.expressions().get(*source)?.payload(), Expression::Name)
        {
            return Ok(None);
        }
        let Some(source) = self.place(*source)? else {
            return Ok(None);
        };
        if !source.is_root() || self.symbol_kind(source.root()) != Some(SymbolKind::ValueParameter)
        {
            return Ok(None);
        }
        let Statement::Block { elements } = ast.statements().get(body)?.payload() else {
            return Ok(None);
        };
        let (prefix, assignment) = match elements.as_slice() {
            [assignment] => (None, *assignment),
            [prefix, assignment] => (Some(*prefix), *assignment),
            _ => return Ok(None),
        };
        let Some((root, replacement)) = self.move_closure_assignment(assignment)? else {
            return Ok(None);
        };
        let lambda = self.unit_expression(replacement);
        let Some(backedge) = flows.next.as_ref() else {
            return Ok(None);
        };
        let Some(initial) = entry
            .closures
            .get(&root)
            .filter(|origins| !origins.is_empty())
        else {
            return Ok(None);
        };
        if !backedge
            .closures
            .get(&root)
            .is_some_and(|origins| origins.contains(&lambda))
        {
            return Ok(None);
        }
        if let Some(prefix) = prefix
            && let Statement::Block { elements } = ast.statements().get(prefix)?.payload()
        {
            let [first] = elements.as_slice() else {
                return Ok(None);
            };
            let Some((intermediate, first)) = self.move_closure_assignment(*first)? else {
                return Ok(None);
            };
            let first = self.unit_expression(first);
            // The nested assignment wraps the incoming root; the next one
            // wraps that result and installs it on the same backedge root.
            return Ok((intermediate != root
                && self.only_moved_capture(first) == Some(root)
                && self.only_moved_capture(lambda) == Some(intermediate)
                && backedge
                    .closure_captures
                    .get(&first)
                    .is_some_and(|inputs| !inputs.is_disjoint(initial))
                && backedge
                    .closure_captures
                    .get(&lambda)
                    .is_some_and(|inputs| inputs.len() == 1 && inputs.contains(&first)))
            .then_some(replacement));
        }
        let child = if let Some(prefix) = prefix {
            let Statement::LocalVariable { declaration } = ast.statements().get(prefix)?.payload()
            else {
                return Ok(None);
            };
            let Item::Variable {
                kind: VariableKind::Val,
                name,
                initializer,
                ..
            } = ast.items().get(*declaration)?.payload()
            else {
                return Ok(None);
            };
            if !matches!(
                ast.expressions().get(*initializer)?.payload(),
                Expression::Lambda {
                    move_span: None,
                    ..
                }
            ) {
                return Ok(None);
            }
            let Some(child) = self.marker_symbol(*name).copied() else {
                return Ok(None);
            };
            let mut captures = self
                .capture_index
                .for_lambda(self.unit_expression(*initializer));
            let Some((_, capture)) = captures.next() else {
                return Ok(None);
            };
            if child == root
                || captures.next().is_some()
                || capture.borrow_kind() != Some(crate::ownership_checking::LoanKind::Shared)
                || capture.effect() != ClosureCaptureEffect::Borrow
                || !matches!(capture.source(), UnitClosureCaptureSource::Symbol(source) if source != root)
            {
                return Ok(None);
            }
            Some(child)
        } else {
            None
        };

        let (mut carried, mut nested) = (false, false);
        for (_, capture) in self.capture_index.for_lambda(lambda) {
            if capture.mode() != ClosureCaptureMode::Owned
                || capture.effect() != ClosureCaptureEffect::Move
            {
                return Ok(None);
            }
            match capture.source() {
                UnitClosureCaptureSource::Symbol(symbol) if symbol == root && !carried => {
                    carried = true;
                }
                UnitClosureCaptureSource::Symbol(symbol) if child == Some(symbol) && !nested => {
                    nested = true;
                }
                _ => return Ok(None),
            }
        }
        Ok((carried && nested == child.is_some()).then_some(replacement))
    }

    fn only_moved_capture(
        &self,
        lambda: crate::type_checking::UnitExpressionId,
    ) -> Option<UnitSymbolId> {
        let mut captures = self.capture_index.for_lambda(lambda);
        let (_, capture) = captures.next()?;
        let UnitClosureCaptureSource::Symbol(symbol) = capture.source() else {
            return None;
        };
        (captures.next().is_none()
            && capture.mode() == ClosureCaptureMode::Owned
            && capture.effect() == ClosureCaptureEffect::Move)
            .then_some(symbol)
    }

    fn move_closure_assignment(
        &self,
        statement: StatementId,
    ) -> Result<Option<(UnitSymbolId, ExpressionId)>, OwnershipCheckingError> {
        let ast = self.parsed.ast();
        let Statement::Expression { expression } = ast.statements().get(statement)?.payload()
        else {
            return Ok(None);
        };
        let Expression::Assignment {
            target,
            value,
            operator: AssignmentOperator::Assign,
            ..
        } = ast.expressions().get(*expression)?.payload()
        else {
            return Ok(None);
        };
        if !matches!(ast.expressions().get(*target)?.payload(), Expression::Name)
            || !matches!(
                ast.expressions().get(*value)?.payload(),
                Expression::Lambda {
                    move_span: Some(_),
                    ..
                }
            )
        {
            return Ok(None);
        }
        Ok(self
            .place(*target)?
            .filter(|place| place.is_root())
            .map(|place| (place.root(), *value)))
    }
}
