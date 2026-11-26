//! An owned capture travels in the selected concrete environment until its sole drop.
use super::*;
use lang_frontend::ownership_checking::UnitOwnedConditionalAliasCleanup;

impl Builder<'_, '_> {
    pub(in crate::ssa::refine::build) fn lower_owned_alias(
        &mut self,
        scope: UnitStatementId,
        statements: &[StatementId],
        receipt: &UnitOwnedConditionalAliasCleanup,
        span: Span,
    ) -> Result<Lowered, LoweringError> {
        let missing = || error(LoweringErrorKind::MissingFact, span);
        let [first, middle, call_statement] = *statements else {
            return Err(missing());
        };
        let (split, call) = receipt.points();
        let (initial, chosen) = receipt.bindings();
        if receipt.scope() != scope
            || receipt.statements()
                != [first, middle, call_statement]
                    .map(|id| UnitStatementId::new(self.inputs.source_unit, id))
            || (initial == chosen) != receipt.idle_provider().is_some()
            || !self.loops.is_empty()
            || !self.active_views.is_empty()
            || !self.pending_views.is_empty()
            || !self.pending_call_loans.is_empty()
            || self.unit(self.alias_initializer_with_kind(first, VariableKind::Var, span)?) != split
            || self.unit(self.alias_initializer(call_statement, span)?) != call
        {
            return Err(missing());
        }
        let idle = if let Some(provider) = receipt.idle_provider() {
            let (source, body) =
                crate::ssa::refine::conditional_alias::owned_idle_provider(self.inputs, provider)
                    .ok_or_else(missing)?;
            if provider.statement() != middle
                || !self
                    .collect_drops(UnitDropPoint::AfterStatement(provider))
                    .is_empty()
                || !self
                    .collect_drops(UnitDropPoint::AfterStatement(UnitStatementId::new(
                        self.inputs.source_unit,
                        body,
                    )))
                    .is_empty()
                || !self
                    .collect_drops(UnitDropPoint::LoopExit(provider))
                    .is_empty()
            {
                return Err(missing());
            }
            Some((provider.statement(), source, body))
        } else {
            let (Expression::Name, alias_span) =
                self.node(self.alias_initializer(middle, span)?)?
            else {
                return Err(missing());
            };
            if self.reference(alias_span)? != initial {
                return Err(missing());
            }
            None
        };
        let (
            Expression::Call {
                callee, arguments, ..
            },
            call_span,
        ) = self.node(call.expression())?
        else {
            return Err(missing());
        };
        let (Expression::Name, callee_span) = self.node(self.ungrouped_expr(callee)?)? else {
            return Err(missing());
        };
        let descriptor = self.inputs.typed.call(call).ok_or_else(missing)?;
        if self.reference(callee_span)? != chosen
            || !arguments.is_empty()
            || !descriptor.arguments().is_empty()
            || descriptor.receiver().is_some()
            || descriptor.target() != UnitCallTarget::FunctionValue
            || descriptor.aborts()
            || descriptor.borrow_return().is_some()
            || !self.is_unit(self.expression_type(call.expression())?)
        {
            return Err(missing());
        }
        let (split_node, split_span) = self.node(split.expression())?;
        let (condition, bodies) = alias_if(&split_node).ok_or_else(missing)?;
        let (skipped, terminal) = receipt.drops();
        let point = UnitDropPoint::CallReturn(call);
        let terminal_rows = self.collect_drops(point);
        let ordinal = self
            .inputs
            .exact_drop_ordinal(&terminal)
            .ok_or_else(missing)?;
        if terminal.point() != point
            || terminal.target() != UnitDropTarget::Named(chosen)
            || !matches!(terminal_rows.as_slice(),[(row,_,_)] if *row==ordinal)
        {
            return Err(missing());
        }
        let captures = receipt.captures();
        let same_source = captures[0].2 == captures[1].2;
        if captures[0].0 == captures[1].0
            || same_source == skipped.is_some()
            || (idle.is_some() && !same_source)
            || (same_source && captures[0].3 != captures[1].3)
        {
            return Err(missing());
        }

        let branches = [self.body.block(), self.body.block()];
        let join = self.body.block();
        self.condition_for_control(condition, branches[0], branches[1], split_span)?;
        for (index, (formation, field, source, origin)) in captures.into_iter().enumerate() {
            let mark = self.enter(branches[index]);
            let branch = index;
            let enter = UnitDropPoint::BranchEntry {
                control: split,
                branch,
            };
            let exit = UnitDropPoint::BranchExit {
                control: split,
                branch,
            };
            let rows = self.collect_drops(exit);
            let opposite = captures[1 - index];
            if self.unit(self.single_control_tail(bodies[index], span)?) != formation
                || !self.collect_drops(enter).is_empty()
                || field != 0
                || !self.bindings.contains_key(&source)
            {
                return Err(missing());
            }
            if let Some(skipped) = skipped {
                let next = skipped[index];
                let ordinal = self.inputs.exact_drop_ordinal(&next).ok_or_else(missing)?;
                if next.point() != exit
                    || next.target() != UnitDropTarget::Named(opposite.2)
                    || next.value_origin() != opposite.3
                    || skipped[1 - index].value_origin() != origin
                    || !matches!(rows.as_slice(),[(row,_,_)] if *row==ordinal)
                {
                    return Err(missing());
                }
            } else if !rows.is_empty() {
                return Err(missing());
            }
            let layout = self.inputs.callables.get(&formation).ok_or_else(missing)?;
            if !matches!(layout.captures.as_slice(),[capture]
                if capture.symbol==source && capture.mode==ClosureCaptureMode::Owned
                    && capture.effect==ClosureCaptureEffect::Move)
            {
                return Err(missing());
            }
            self.sync_dead();
            if self.dead.contains(&source) {
                return Err(missing());
            }
            let owner =
                self.form_callable(formation.expression(), self.node(formation.expression())?.1)?;
            if !self.dead.contains(&source) {
                return Err(missing());
            }
            self.emit_drops(&rows)?;
            self.finish_drops(&rows);
            if let Some((statement, source, body)) = idle {
                let span = self.statement_span(statement)?;
                if self.sequential_for(statement, source, body, span, None)? != Lowered::Unit {
                    return Err(missing());
                }
            }

            self.push(
                ROp::CallableInvoke {
                    callable: owner,
                    arguments: Vec::new(),
                },
                Vec::new(),
                call_span,
            )?;
            // This drop recursively releases the field; the moved root is no longer a local owner.
            self.push(ROp::Drop { owner }, Vec::new(), call_span)?;
            self.temporaries.remove(&formation);
            self.leave(mark, span)?;
            self.goto(join, span)?;
        }
        let mark = self.enter(join);
        self.leave_unclaimed(mark, span)?;
        self.finish_drops(&terminal_rows);
        Ok(Lowered::Unit)
    }
}
