//! Bounded safety gates for capture environments crossing loop edges.
use super::{Checker, Flows, OwnershipCheckingError, State};
use crate::{
    ast::StatementId,
    name_resolution::SymbolKind,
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
        if let Some(lambda) = self.repeated_self_capture(statement, body, entry, flows)? {
            self.checker_deferred.push(UnitOwnershipDeferredFact::new(
                self.unit_expression(lambda),
                OwnershipDeferredReason::RecursiveClosureCapture,
            ));
        }
        let mut unsupported = None;
        for (state, repeating) in [
            (flows.next.as_ref(), true),
            (flows.continues.as_ref(), true),
            (flows.breaks.as_ref(), false),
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
            self.emit_borrow_binding_diagnostic(
                crate::diagnostic::codes::UNSUPPORTED_BORROW_FLOW,
                "shared closure capture across a loop requires conditional owner transport",
                origin,
            )?;
        }
        Ok(())
    }
    /// A single assignment on an actual backedge wraps the previous instance.
    /// A preceding local shared lambda may add a child, but cannot replace the
    /// carried binding. A named List parameter has no fixed iteration count.
    fn repeated_self_capture(
        &self,
        statement: StatementId,
        body: StatementId,
        entry: &State,
        flows: &Flows,
    ) -> Result<Option<crate::ast::ExpressionId>, OwnershipCheckingError> {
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
        let Statement::Expression { expression } = ast.statements().get(assignment)?.payload()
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
        let Some(holder) = self.place(*target)? else {
            return Ok(None);
        };
        let lambda = self.unit_expression(*value);
        let root = holder.root();
        if !holder.is_root()
            || !entry
                .closures
                .get(&root)
                .is_some_and(|origins| !origins.is_empty())
            || !flows
                .next
                .as_ref()
                .and_then(|backedge| backedge.closures.get(&root))
                .is_some_and(|origins| origins.contains(&lambda))
        {
            return Ok(None);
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
                || capture.mode() != ClosureCaptureMode::Shared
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
        Ok((carried && nested == child.is_some()).then_some(*value))
    }
}
