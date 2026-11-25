//! Arm-local concrete callable construction on a sealed, terminal loop path.
use super::*;
use crate::ssa::refine::RefineGuardedCapture;
use lang_frontend::ownership_checking::{UnitGuardedCaptureLayout, UnitIterationCleanupAction};

fn is_wrapper_drop(evidence: &UnitGuardedCaptureLayout, target: UnitDropTarget) -> bool {
    target == UnitDropTarget::Named(evidence.owner())
        || target
            == UnitDropTarget::Captured {
                closure: evidence.wrapper(),
                source: lang_frontend::ownership_checking::UnitClosureCaptureSource::Symbol(
                    evidence.selected(),
                ),
            }
}

impl Builder<'_, '_> {
    pub(super) fn guarded_flat_drop(&self, point: UnitDropPoint, target: UnitDropTarget) -> bool {
        self.loops
            .last()
            .and_then(|frame| self.inputs.guarded_captures?.get(&frame.statement))
            .is_some_and(|guarded| {
                point == UnitDropPoint::ControlTransfer(guarded.evidence.points()[2])
                    && is_wrapper_drop(&guarded.evidence, target)
            })
    }

    pub(super) fn guarded_capture_loop_body(
        &mut self,
        guarded: &RefineGuardedCapture,
        body: StatementId,
    ) -> Result<Lowered, LoweringError> {
        let evidence = &guarded.evidence;
        let span = self.statement_span(body)?;
        let missing = || error(LoweringErrorKind::MissingFact, span);
        let (provider, element) = evidence.provider();
        let [split, call, jump] = evidence.points();
        let [left, right] = evidence.children();
        let frame = self
            .loops
            .last()
            .filter(|frame| frame.statement == provider)
            .and_then(|frame| frame.seq_for)
            .ok_or_else(missing)?;
        if self.borrowed.get(&element) != Some(&frame.elem_loan)
            || [split, call, jump, left, right, evidence.wrapper()]
                .iter()
                .any(|id| id.source_unit() != self.inputs.source_unit)
        {
            return Err(missing());
        }
        let (
            Expression::If {
                condition,
                then_branch,
                else_branch: Some(else_branch),
                ..
            },
            split_span,
        ) = self.node(split.expression())?
        else {
            return Err(missing());
        };
        let (Expression::Call { arguments, .. }, call_span) = self.node(call.expression())? else {
            return Err(missing());
        };
        let (Expression::Break { .. }, jump_span) = self.node(jump.expression())? else {
            return Err(missing());
        };
        if !arguments.is_empty() {
            return Err(missing());
        }
        let wrapper_span = self.node(evidence.wrapper().expression())?.1;
        let point = UnitDropPoint::ControlTransfer(jump);
        let actions = self
            .inputs
            .owned
            .iteration_cleanup_at(point)
            .ok_or_else(missing)?;
        let mut retired = [false; 2];
        let mut seen_element = false;
        let mut seen_source = false;
        for action in actions {
            match action {
                UnitIterationCleanupAction::Drop(fact)
                    if is_wrapper_drop(evidence, fact.target()) =>
                {
                    let slot =
                        usize::from(fact.target() == UnitDropTarget::Named(evidence.owner()));
                    if seen_element || retired[slot] || (slot == 1 && !retired[0]) {
                        return Err(missing());
                    }
                    retired[slot] = true;
                    let idx = self
                        .inputs
                        .owned
                        .drops()
                        .iter()
                        .position(|drop| drop == fact)
                        .ok_or_else(missing)?;
                    if !self.consumed_drops.insert(idx) {
                        return Err(missing());
                    }
                }
                UnitIterationCleanupAction::EndElement(statement)
                    if *statement == provider && !seen_element && !seen_source =>
                {
                    seen_element = true;
                }
                UnitIterationCleanupAction::EndSource(statement)
                    if *statement == provider && seen_element && !seen_source =>
                {
                    seen_source = true;
                }
                UnitIterationCleanupAction::EndCaptureLoan { .. }
                | UnitIterationCleanupAction::EndElement(_)
                | UnitIterationCleanupAction::EndSource(_) => return Err(missing()),
                _ => {}
            }
        }
        if !retired.into_iter().all(|seen| seen) || !seen_source {
            return Err(missing());
        }
        // Elide only the dead, capture-free placeholder. Its original flat
        // named drop follows the declaration and has no native destructor.
        {
            use lang_frontend::parser::{Item, Statement};
            let ast = self.inputs.parsed.ast();
            let body_node = ast.statements().get(body).map_err(|_| missing())?;
            let (Statement::Block { elements } | Statement::ControlBody { elements }) =
                body_node.payload()
            else {
                return Err(missing());
            };
            let [first, ..] = elements.as_slice() else {
                return Err(missing());
            };
            let declaration = ast.statements().get(*first).map_err(|_| missing())?;
            let Statement::LocalVariable { declaration } = declaration.payload() else {
                return Err(missing());
            };
            let Item::Variable { initializer, .. } = ast
                .items()
                .get(*declaration)
                .map_err(|_| missing())?
                .payload()
            else {
                return Err(missing());
            };
            if !self
                .inputs
                .callables
                .get(&self.unit(*initializer))
                .is_some_and(|p| p.captures.is_empty())
            {
                return Err(missing());
            }
            let facts = self.collect_drops(UnitDropPoint::AfterStatement(
                lang_frontend::type_checking::UnitStatementId::new(self.inputs.source_unit, *first),
            ));
            let [(idx, UnitDropTarget::Named(symbol), _)] = facts.as_slice() else {
                return Err(missing());
            };
            if *symbol != evidence.selected() || !self.consumed_drops.insert(*idx) {
                return Err(missing());
            }
        }
        let first = self.body.block();
        let second = self.body.block();
        let join = self.body.block();
        self.body.blocks[first.0].origin = Some(self.statement_span(then_branch)?);
        self.body.blocks[second.0].origin = Some(self.statement_span(else_branch)?);
        self.condition_for_control(condition, first, second, split_span)?;
        for (block, child, wrapper) in [
            (first, left, &guarded.wrappers[0]),
            (second, right, &guarded.wrappers[1]),
        ] {
            let mark = self.enter(block);
            let child_span = self.node(child.expression())?.1;
            let child_slot = self.form_callable(child.expression(), child_span)?;
            self.temporaries.remove(&child);
            let owner = self.value(
                ROp::ClosureConstruct {
                    closure: wrapper.callable,
                    thunk: wrapper.thunk,
                    captures: vec![child_slot],
                },
                EntityType::Value(wrapper.callable),
                wrapper_span,
            )?;
            self.push(
                ROp::CallableInvoke {
                    callable: owner,
                    arguments: Vec::new(),
                },
                Vec::new(),
                call_span,
            )?;
            // Dropping the wrapper recursively releases its concrete child. The capture
            // arm thereby ends its actual child loan, the thin arm has none.
            self.push(ROp::Drop { owner }, Vec::new(), call_span)?;
            self.leave(mark, span)?;
            self.goto(join, call_span)?;
        }
        let mark = self.enter(join);
        self.leave_unclaimed(mark, span)?;
        self.loop_jump(jump.expression(), true, jump_span)
    }
}
