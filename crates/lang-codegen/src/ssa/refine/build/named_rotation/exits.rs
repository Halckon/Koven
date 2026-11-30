//! Exhaustion joins only after each still-live bundle is retired.
use super::*;

impl NamedBuilder<'_> {
    pub(super) fn rotation_exhausted_wrapper(
        &mut self,
        request: Request,
        plan: &UnitRotationBody,
        independent: StatementId,
        lane: (usize, ExitRole),
        variant: &crate::ssa::refine::RefineCallable,
        join: BlockRef,
    ) -> Result<(), LoweringError> {
        use lang_frontend::ownership_checking::{
            ClosureCaptureEffect, ClosureCaptureMode, UnitClosureCaptureSource,
            UnitIterationCleanupAction as Action,
        };
        let (ordinal, role) = lane;
        let (outer, field_facts) = plan.wrapper();
        let (_, span) = self.node(outer.expression())?;
        let missing = || error(LoweringErrorKind::MissingFact, span);
        let [first_provider, next] = plan.providers();
        let [_, exhausted] = first_provider.exits() else {
            return Err(missing());
        };
        let exit = UnitDropPoint::LoopExit(request.providers[0]);
        let [finish, end, backing_drop] = exhausted.actions() else {
            return Err(missing());
        };
        let [current, prior, backing] = request.bindings;
        let [first, second] = variant.captures.as_slice() else {
            return Err(missing());
        };
        if exhausted.kind() != Exit::Exhaustion
            || exhausted.point() != exit
            || finish != &Action::FinishProvider(request.providers[0])
            || end != &Action::EndSource(request.providers[0])
            || backing_drop != &Action::Drop(plan.zero_backing())
            || next.descriptor().statement() != request.providers[1]
            || next.descriptor().statement().statement() != independent
            || role.children.iter().flatten().count() != ordinal
            || (ordinal != 0 && role.children[0].is_none())
            || (role.children[1].is_some() && role.children[0] == role.children[1])
            || role.holders[0] == role.holders[1]
            || role.holders.contains(&role.backing)
            || !self.body.blocks[role.block.0].statements.is_empty()
        {
            return Err(missing());
        }
        for (position, ((field, fact), symbol)) in [first, second]
            .into_iter()
            .zip(field_facts)
            .zip([current, prior])
            .enumerate()
        {
            if field.symbol != symbol
                || fact.source() != UnitClosureCaptureSource::Symbol(symbol)
                || fact.lambda() != outer
                || field.mode != ClosureCaptureMode::Owned
                || field.effect != ClosureCaptureEffect::Move
                || field.captured_view.is_some()
                || self.body.slots[role.holders[position].0] != EntityType::Value(field.ty)
            {
                return Err(missing());
            }
        }

        self.enter(role.block);
        self.bindings.insert(current, role.holders[0]);
        self.bindings.insert(prior, role.holders[1]);
        self.bindings.insert(backing, role.backing);
        self.push(
            ROp::BorrowEnd {
                loan: role.source_loan,
            },
            vec![],
            span,
        )?;
        if ordinal == 0 {
            let retirement = plan.zero_backing();
            if retirement.point() != exit || retirement.target() != UnitDropTarget::Named(backing) {
                return Err(missing());
            }
            self.push(
                ROp::Drop {
                    owner: role.backing,
                },
                vec![],
                span,
            )?;
            self.bindings.remove(&backing);
        }
        let wrapper = self.form_declared_callable(outer.expression(), variant, span)?;
        let Some(actual) = self.body.blocks[role.block.0].statements.last() else {
            return Err(missing());
        };
        if actual.results != [wrapper]
            || !matches!(&actual.op,
            ROp::ClosureConstruct { closure, thunk, captures }
                if *closure == variant.callable && *thunk == variant.thunk && captures == &role.holders)
        {
            return Err(missing());
        }
        if self.temporaries.remove(&outer) != Some(wrapper) {
            return Err(missing());
        }
        self.body.blocks[role.block.0]
            .pinned
            .extend(role.children.into_iter().flatten());
        // Enter the independent, separately qualified guard through the
        // same actual borrowed provider interface; leave its exits open.
        let next_guard = self.rotation_guarded_first(next, independent)?;
        let [next_delivery, next_end] = next.exits() else {
            return Err(missing());
        };
        let next_id = request.providers[1];
        let next_body = UnitStatementId::new(self.inputs.source_unit, next_guard.source_body);
        if next_guard.protecting == role.source_loan
            || next_delivery.kind() != Exit::Fallthrough
            || next_delivery.point() != UnitDropPoint::AfterStatement(next_body)
            || next_delivery.actions() != [Action::EndElement(next_id)]
            || next_end.kind() != Exit::Exhaustion
            || next_end.point() != UnitDropPoint::LoopExit(next_id)
            || next_end.actions() != [Action::FinishProvider(next_id), Action::EndSource(next_id)]
        {
            return Err(missing());
        }
        let true_body = self.current(span)?;
        for block in [next_guard.header, true_body, next_guard.zero] {
            let pins = &mut self.body.blocks[block.0].pinned;
            pins.push(wrapper);
            pins.extend(role.children.into_iter().flatten());
            if ordinal != 0 {
                pins.push(role.backing);
            }
        }
        self.push(
            ROp::BorrowEnd {
                loan: next_guard.element,
            },
            vec![],
            span,
        )?;
        self.rotation_close_independent(next_guard)?;
        let (call, holder, rows) = plan.terminal();
        let call_scope = UnitDropPoint::CallReturn(call);
        let call_fact = self.inputs.typed.call(call).ok_or_else(missing)?;
        let (node, call_span) = self.node(call.expression())?;
        let Expression::Call {
            callee, arguments, ..
        } = node
        else {
            return Err(missing());
        };
        let (callee_node, callee_span) = self.node(callee)?;
        if call.source_unit() != self.inputs.source_unit
            || !arguments.is_empty()
            || !matches!(callee_node, Expression::Name)
            || self
                .inputs
                .references
                .get(&(callee_span.start(), callee_span.end()))
                != Some(&holder)
            || call_fact.target() != lang_frontend::type_checking::UnitCallTarget::FunctionValue
            || call_fact.aborts()
            || call_fact.receiver().is_some()
            || call_fact.borrow_return().is_some()
            || !self.is_unit(call_fact.return_type())
            || rows
                .iter()
                .any(|row| row.point() != call_scope || row.is_conditional_temporary())
            || rows[0].target()
                != (UnitDropTarget::Captured {
                    closure: outer,
                    source: field_facts[1].source(),
                })
            || rows[1].target()
                != (UnitDropTarget::Captured {
                    closure: outer,
                    source: field_facts[0].source(),
                })
            || rows[2].target() != UnitDropTarget::Named(holder)
        {
            return Err(missing());
        }
        self.bindings.insert(holder, wrapper);
        self.push(
            ROp::CallableInvoke {
                callable: wrapper,
                arguments: vec![],
            },
            vec![],
            call_span,
        )?;
        // One real wrapper drop discharges both captured rows (thin fields
        // and shared-owning children); never end those loans independently.
        self.push(ROp::Drop { owner: wrapper }, vec![], call_span)?;
        self.bindings.remove(&holder);
        if ordinal != 0 {
            self.push(
                ROp::Drop {
                    owner: role.backing,
                },
                vec![],
                call_span,
            )?;
            self.bindings.remove(&backing);
        }
        self.goto(join, call_span)?;
        Ok(())
    }
}
