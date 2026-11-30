//! Capture-qualified Checker calls and original action escrow.
use super::*;

impl Checker<'_> {
    pub(in crate::ownership_checking::compilation_unit::dataflow) fn hold_nested_shared_obstruction(
        &mut self,
    ) -> Option<crate::diagnostic::Diagnostic> {
        let selected = self.nested_shared.as_ref()?;
        let [diagnostic] = self.diagnostics.as_slice() else {
            return None;
        };
        if self.typed.has_valid_type_facts()
            && self.checker_deferred.is_empty()
            && diagnostic.code().to_string() == "L0164"
            && selected.borrow().obstruction == Some(diagnostic.primary_span())
        {
            self.diagnostics.pop()
        } else {
            None
        }
    }
}

pub(in crate::ownership_checking::compilation_unit::dataflow) fn arm(
    checker: &mut Checker<'_>,
    request: Option<&Request>,
) {
    let Some(request) = request else { return };
    let watch = request.borrow();
    if watch.child.source_unit() != checker.source_unit
        || !checker
            .names
            .index()
            .declarations()
            .get(watch.owner.index())
            .is_some_and(|row| {
                row.id() == watch.owner
                    && row.source_unit() == checker.source_unit
                    && row.root() == watch.item.item()
            })
    {
        return;
    }
    let arena = checker.parsed.ast().expressions();
    let marker = arena.get(watch.marker_read.expression()).ok();
    let provider = checker.typed.sequential_iteration(watch.provider);
    let source = provider.and_then(|plan| arena.get(plan.source().expression()).ok());
    if !marker.is_some_and(|node| {
        matches!(node.payload(), crate::parser::Expression::Name)
            && checker.reference_symbol(node.span()) == Some(watch.marker)
    }) || !source.is_some_and(|node| {
        matches!(node.payload(), crate::parser::Expression::Name)
            && checker.reference_symbol(node.span()) == Some(watch.flags)
    }) {
        return;
    }
    checker.nested_shared = Some(request.clone());
}

pub(in crate::ownership_checking::compilation_unit) fn finish_unit(
    request: Option<&Request>,
    diagnostics: &[crate::diagnostic::Diagnostic],
    typed: &crate::type_checking::CompilationUnitTypes,
    no_deferred: bool,
) {
    let Some(request) = request else { return };
    let mut watch = request.borrow_mut();
    let pending = watch.reader_pending.take();
    let only_original = matches!(diagnostics, [only]
        if only.code().to_string() == "L0164" && Some(only.primary_span()) == watch.obstruction);
    watch.reader_result = if no_deferred && typed.has_valid_type_facts() && only_original {
        pending.filter(|packet| {
            packet.as_ref().map_or(true, |reader| {
                reader.owner == watch.owner
                    && std::sync::Arc::ptr_eq(&reader.typed_brand, typed.analysis_owner())
                    && (!watch.isolated_root || reader.owns_isolated_actions())
            })
        })
    } else {
        None
    };
}

impl Checker<'_> {
    pub(in crate::ownership_checking::compilation_unit::dataflow) fn escrow_marker_reader(
        &self,
        drops: &[crate::ownership_checking::UnitDropFact],
        observations: &[crate::ownership_checking::UnitLoanActionObservation],
        no_deferred: bool,
    ) {
        use crate::{parser::Expression, type_checking::UnitCallTarget};
        let Some(request) = &self.nested_shared else {
            return;
        };
        let mut watch = request.borrow_mut();

        if watch.isolated_root && watch.reader_pending.is_some() {
            // Only the original independent stream can provide this receipt.
            return;
        }

        let result = (|| {
            if watch.selected_suffix != Some(Ok(())) || !no_deferred {
                return Err("selected scoped predecessor or clean Planner missing");
            }
            let Expression::Lambda { body, .. } = self
                .parsed
                .ast()
                .expressions()
                .get(watch.child.expression())
                .map_err(|_| "actual g lambda absent")?
                .payload()
            else {
                return Err("actual g is not lambda");
            };
            let body = UnitStatementId::new(self.source_unit, *body);
            let field = watch
                .checked_child
                .take()
                .ok_or("consumed real g capture missing")?;
            if field.lambda() != watch.child
                || field.source() != UnitClosureCaptureSource::Symbol(watch.root)
                || field.mode() != ClosureCaptureMode::Shared
                || field.effect() != ClosureCaptureEffect::Borrow
                || field.borrow_kind() != Some(LoanKind::Shared)
            {
                return Err("real g capture not qualified original Shared root");
            }
            let (call, loan) =
                super::super::super::rotation_candidate::declaration::checked_borrow_reader(
                    self,
                    watch.owner,
                    body,
                    watch.root,
                    field.ty(),
                )
                .ok_or("real g checked Borrow reader acquisition absent")?;
            let UnitCallTarget::Declaration(reader) = call.target() else {
                return Err("real reader not declaration");
            };
            if !self.entered_calls.contains(&loan.call())
                || self.call_dispatch.get(&loan.call()) != Some(&true)
            {
                return Err("real reader never entered and completed dispatch");
            }
            let mut observations = observations
                .iter()
                .filter(|row| row.source() == self.source_unit);
            let row = observations
                .next()
                .filter(|_| observations.next().is_none())
                .ok_or("unique original source loan observation absent")?;
            let (begin, end) =
                super::super::super::conditional_break::reader_end::checked_action_pair(row, &loan)
                    .ok_or("exact original reader Begin/CallReturn end absent")?;
            let rows = [
                row.action(&begin)
                    .cloned()
                    .ok_or("original begin handle is stale")?,
                row.action(&end)
                    .cloned()
                    .ok_or("original end handle is stale")?,
            ];
            let held = watch
                .completed_indirect
                .take()
                .ok_or("real indirect call never reached normal closure release")??;
            let moved = watch
                .checked_move
                .take()
                .ok_or("real checked owned field move absent")?;
            let dispatch = self
                .typed
                .call(held.call)
                .ok_or("real typed indirect call absent")?;
            if moved.lambda() != watch.wrapper
                || moved.source() != UnitClosureCaptureSource::Symbol(watch.g)
                || moved.mode() != ClosureCaptureMode::Owned
                || moved.effect() != ClosureCaptureEffect::Move
                || self.exact_marker_wrapper_call(watch.wrapper) != Some(held.call)
                || moved.reference_span() != held.capture_origin
                || held.formation != field.lambda()
                || !matches!(dispatch.target(), UnitCallTarget::FunctionValue)
                || !dispatch.arguments().is_empty()
                || !super::super::super::rotation_candidate::declaration::normal_call(
                    self, held.call, dispatch,
                )
                || self.call_dispatch.get(&held.call) != Some(&true)
            {
                return Err("ordinary indirect dispatch does not match actual field-1 custody");
            }

            {
                let loop_id = watch.provider;
                let terminal = UnitDropPoint::CallReturn(watch.terminal);
                let holder = watch.f;
                if let Some(physical) = &mut watch.physical {
                    let mut zero_holder = drops.iter().filter(|row| {
                        row.point() == terminal
                            && row.target() == UnitDropTarget::Named(holder)
                            && !row.is_conditional_temporary()
                    });
                    physical.zero_holder = zero_holder
                        .next()
                        .filter(|_| zero_holder.next().is_none())
                        .copied();
                    physical.template = self.iterations.get(&loop_id).cloned();
                }
            }
            let marker = watch
                .checked_marker
                .take()
                .ok_or("actual checked marker field absent")?;
            Ok(ReaderEscrow {
                owner: watch.owner,
                typed_brand: self.typed.analysis_owner().clone(),
                call: loan.call(),
                reader,
                loan,
                begin,
                end,
                rows,

                isolated_actions: None,

                terminal_drop: watch
                    .physical
                    .as_ref()
                    .and_then(|physical| physical.zero_holder),
                indirect: IndirectField { held, moved },
                marker,
                child: field,
            })
        })();
        watch.reader_pending = Some(result);
    }
}

impl Checker<'_> {
    fn exact_marker_wrapper_call(&self, wrapper: UnitExpressionId) -> Option<UnitExpressionId> {
        use crate::parser::{Expression, Item, Statement, VariableKind};
        let ast = self.parsed.ast();
        let Expression::Lambda {
            body,
            move_span: Some(_),
            parameters,
            ..
        } = ast.expressions().get(wrapper.expression()).ok()?.payload()
        else {
            return None;
        };
        let Statement::LambdaBody { elements } = ast.statements().get(*body).ok()?.payload() else {
            return None;
        };
        let [_, call_statement] = elements.as_slice() else {
            return None;
        };
        let Statement::LocalVariable { declaration } =
            ast.statements().get(*call_statement).ok()?.payload()
        else {
            return None;
        };
        let Item::Variable {
            initializer,
            kind: VariableKind::Val,
            ..
        } = ast.items().get(*declaration).ok()?.payload()
        else {
            return None;
        };
        (parameters.is_empty() && wrapper.source_unit() == self.source_unit)
            .then(|| self.unit_expression(*initializer))
    }

    pub(in crate::ownership_checking::compilation_unit::dataflow) fn observe_marker_indirect_hold(
        &self,
        call: UnitExpressionId,
        operand: ExpressionId,
        state: &super::super::super::State,
    ) -> Result<(), OwnershipCheckingError> {
        use super::super::super::{ActiveLoanOwner, ActiveLoanTarget};
        let Some(request) = &self.nested_shared else {
            return Ok(());
        };
        let mut watch = request.borrow_mut();
        if watch.indirect_call != call {
            return Ok(());
        }
        let result = (|| {
            if watch.pending_indirect.is_some()
                || watch.completed_indirect.is_some()
                || self.active_same_backing_item != Some(watch.item)
                || self.expression_root_symbol(operand).ok().flatten() != Some(watch.g)
                || state.moved.contains_key(&watch.g)
                || !state
                    .pending_closure_calls
                    .get(&call)
                    .is_some_and(|origins| origins.len() == 1 && origins.contains(&watch.child))
                || state.pending_closure_calls.get(&call) != state.closures.get(&watch.g)
            {
                return Err("actual callee hold lacks exact installed captured child");
            }
            let restriction = state
                .immutable_captures
                .get(&watch.g)
                .filter(|row| {
                    row.owned_environment
                        && !row.write_allowed
                        && row.exclusive_assignment.is_none()
                })
                .ok_or("g is not the owned immutable enclosing environment field")?;
            let mut loans = state
                .loans
                .iter()
                .filter(|loan| loan.owner == ActiveLoanOwner::Call(call));
            let explicit_callee_loan = match loans.next() {
                None => false,
                Some(loan)
                    if loans.next().is_none()
                        && !loan.reserved
                        && loan.kind == LoanKind::Shared
                        && matches!(&loan.target, ActiveLoanTarget::Place(place)
                        if place.is_root() && place.root() == watch.g) =>
                {
                    true
                }
                _ => return Err("unexpected actual implicit callee loan"),
            };
            Ok(IndirectHold {
                call,
                formation: watch.child,
                capture_origin: restriction.origin,
                explicit_callee_loan,
            })
        })();
        watch.pending_indirect = Some(result);
        Ok(())
    }

    pub(in crate::ownership_checking::compilation_unit::dataflow) fn observe_marker_indirect_finish(
        &self,
        call: UnitExpressionId,
        before: bool,
        state: &super::super::super::State,
    ) {
        use super::super::super::ActiveLoanOwner;
        let Some(request) = &self.nested_shared else {
            return;
        };
        let mut watch = request.borrow_mut();
        if watch.indirect_call != call {
            return;
        }
        if before {
            let matches = state
                .pending_closure_calls
                .get(&call)
                .is_some_and(|origins| origins.len() == 1 && origins.contains(&watch.child));
            if !matches {
                watch.pending_indirect = Some(Err(
                    "normal return does not own the same pending callee hold",
                ));
            }
        } else {
            let result = if watch.completed_indirect.is_some()
                || state.pending_closure_calls.contains_key(&call)
                || state
                    .loans
                    .iter()
                    .any(|loan| loan.owner == ActiveLoanOwner::Call(call))
            {
                Err("normal return did not release exact callee hold/loan")
            } else {
                watch
                    .pending_indirect
                    .take()
                    .unwrap_or(Err("actual indirect hold absent"))
            };
            watch.completed_indirect = Some(result);
        }
    }
}
