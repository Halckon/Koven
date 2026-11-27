//! Exact caller for the exact three exclusive holder paths.
use super::*;
use lang_frontend::{
    parser::{Item, Statement},
    type_checking::UnitExpressionId,
};

impl Builder<'_, '_> {
    /// A sealed exact caller has only this one active provider. Query the
    /// same actual ordered exit on its indexed plan, never a Unit-wide scan.
    /// Outer None preserves the ordinary query; inner None means no exit here.
    pub(super) fn mixed_break_cleanup(
        &self,
        point: UnitDropPoint,
    ) -> Result<Option<Option<&[Action]>>, LoweringError> {
        let (Some(pair), [frame]) = (self.inputs.mixed_owned_break, self.loops.as_slice()) else {
            return Ok(None);
        };
        let provider = pair.proof.provider().0;
        if frame.statement != provider {
            return Ok(None);
        }
        let missing = || error(LoweringErrorKind::MissingFact, self.inputs.span);
        let plan = self
            .inputs
            .ordinary_iteration(provider)
            .ok_or_else(missing)?;
        let mut exits = plan.exits().iter().filter(|exit| exit.point() == point);
        let actions = exits.next().map(|exit| exit.actions());
        if exits.next().is_some() {
            return Err(missing());
        }
        Ok(Some(actions))
    }

    pub(super) fn try_lower_mixed_break(
        &mut self,
        descriptor: &lang_frontend::type_checking::UnitSequentialIterationDescriptor,
        loop_body: StatementId,
        exhausted: crate::ssa::refine::body::BlockRef,
        span: Span,
    ) -> Result<bool, LoweringError> {
        let provider = descriptor.statement();
        let Some(pair) = self
            .inputs
            .mixed_owned_break
            .filter(|pair| pair.proof.provider().0 == provider)
        else {
            return Ok(false);
        };
        let missing = || error(LoweringErrorKind::MissingFact, span);
        let UnitSequentialIterationBinding::Name(binding) = descriptor.binding() else {
            return Err(missing());
        };
        let seq = self
            .loops
            .last()
            .and_then(|frame| frame.seq_for)
            .ok_or_else(missing)?;
        if seq.range_source.is_some()
            || self.borrowed.get(binding) != Some(&seq.elem_loan)
            || self.reference(self.node(descriptor.source().expression())?.1)?
                != pair.proof.provider().3
        {
            return Err(missing());
        }
        self.lower_mixed_break(pair, provider, loop_body, *binding, exhausted, span)?;
        Ok(true)
    }

    fn lower_mixed_break(
        &mut self,
        pair: &crate::ssa::unit_lower::closure::mixed_owned_wrapper::BreakPair,
        provider: UnitStatementId,
        loop_body: StatementId,
        flag: lang_frontend::name_resolution::UnitSymbolId,
        exhausted: crate::ssa::refine::body::BlockRef,
        span: Span,
    ) -> Result<(), LoweringError> {
        let missing = || error(LoweringErrorKind::MissingFact, span);
        let proof = &pair.proof;
        let (sealed_provider, sealed_body, sealed_flag, _) = proof.provider();
        if !pair.matches(self.inputs)
            || provider != sealed_provider
            || sealed_body != UnitStatementId::new(self.inputs.source_unit, loop_body)
            || flag != sealed_flag
        {
            return Err(missing());
        }
        let [literal, factory] = proof.producers();
        let [sealed_list, captured_child, sealed_next] = proof.bindings();
        let variants = &pair.plans;
        let ast = self.inputs.parsed.ast();
        let Statement::Block { elements } = ast
            .statements()
            .get(loop_body)
            .map_err(|_| missing())?
            .payload()
        else {
            return Err(missing());
        };
        let [local_list, choice, wrapper_statement, assign, jump] = elements.as_slice() else {
            return Err(missing());
        };
        let Statement::LocalVariable { declaration } = ast
            .statements()
            .get(*choice)
            .map_err(|_| missing())?
            .payload()
        else {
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
        let (Expression::If { condition, .. }, selection_span) = self.node(*initializer)? else {
            return Err(missing());
        };
        if self.reference(self.node(condition)?.1)? != flag
            || self.statement(*local_list)? != Lowered::Unit
        {
            return Err(missing());
        }
        let Statement::Expression { expression } = ast
            .statements()
            .get(*assign)
            .map_err(|_| missing())?
            .payload()
        else {
            return Err(missing());
        };
        let (
            Expression::Assignment {
                target, value: rhs, ..
            },
            _,
        ) = self.node(*expression)?
        else {
            return Err(missing());
        };
        let f = self.reference(self.node(target)?.1)?;
        let next = self.reference(self.node(rhs)?.1)?;
        let (sealed_initial, sealed_f, sealed_assign, sealed_jump) = proof.holder();
        if f != sealed_f || next != sealed_next || sealed_assign != self.unit(*expression) {
            return Err(missing());
        }
        let thin = *self.bindings.get(&f).ok_or_else(missing)?;
        let EntityType::Value(thin_ty) = self.body.slots[thin.0] else {
            return Err(missing());
        };
        if !matches!(
            self.types.ssa_types.get(thin_ty.index()),
            Some(crate::ssa::model::SsaTypeKind::FunctionPointer { .. })
        ) {
            return Err(missing());
        }
        let frame = *self.loops.last().ok_or_else(missing)?;
        let seq = frame.seq_for.ok_or_else(missing)?;
        let Statement::LocalVariable { declaration } = ast
            .statements()
            .get(*wrapper_statement)
            .map_err(|_| missing())?
            .payload()
        else {
            return Err(missing());
        };
        let Item::Variable {
            initializer: wrapper,
            name: lang_frontend::parser::NameMarker::Present(next_name),
            ..
        } = ast
            .items()
            .get(*declaration)
            .map_err(|_| missing())?
            .payload()
        else {
            return Err(missing());
        };
        if self.declared_symbol(*next_name)? != next
            || variants
                .iter()
                .any(|plan| plan.expression != self.unit(*wrapper))
        {
            return Err(missing());
        }
        let crate::ssa::refine::RefineBody::Block(root) = self.inputs.body else {
            return Err(missing());
        };
        let Statement::Block { elements } =
            ast.statements().get(root).map_err(|_| missing())?.payload()
        else {
            return Err(missing());
        };
        let [initial_statement, _, terminal] = elements.as_slice() else {
            return Err(missing());
        };
        let Statement::LocalVariable {
            declaration: initial_item,
        } = ast
            .statements()
            .get(*initial_statement)
            .map_err(|_| missing())?
            .payload()
        else {
            return Err(missing());
        };
        let Item::Variable {
            initializer: initial_expr,
            ..
        } = ast
            .items()
            .get(*initial_item)
            .map_err(|_| missing())?
            .payload()
        else {
            return Err(missing());
        };
        if self.unit(*initial_expr) != sealed_initial {
            return Err(missing());
        }
        let Statement::Expression {
            expression: jump_expr,
        } = ast
            .statements()
            .get(*jump)
            .map_err(|_| missing())?
            .payload()
        else {
            return Err(missing());
        };
        if self.unit(*jump_expr) != sealed_jump {
            return Err(missing());
        }
        let Statement::LocalVariable { declaration } = ast
            .statements()
            .get(*terminal)
            .map_err(|_| missing())?
            .payload()
        else {
            return Err(missing());
        };
        let Item::Variable {
            initializer: invoke,
            ..
        } = ast
            .items()
            .get(*declaration)
            .map_err(|_| missing())?
            .payload()
        else {
            return Err(missing());
        };
        let (
            Expression::Call {
                callee, arguments, ..
            },
            _,
        ) = self.node(*invoke)?
        else {
            return Err(missing());
        };
        if proof.terminal().1 != self.unit(*invoke)
            || !arguments.is_empty()
            || self.reference(self.node(callee)?.1)? != f
        {
            return Err(missing());
        }
        let terminal_point = UnitDropPoint::CallReturn(self.unit(*invoke));
        let terminal_rows = self.collect_drops(terminal_point);
        let [(terminal_row, UnitDropTarget::Named(holder), terminal_origin)] =
            terminal_rows.as_slice()
        else {
            return Err(missing());
        };
        let [true_old, false_list, false_old, terminal_fact] = proof.drops();
        if *holder != f || self.inputs.exact_drop_ordinal(&terminal_fact) != Some(*terminal_row) {
            return Err(missing());
        }
        let jump = *jump;
        let terminal = *terminal;
        let assign = *assign;
        let assignment = self.unit(*expression);
        let join = self.body.block();
        let Statement::LocalVariable { declaration } = ast
            .statements()
            .get(*local_list)
            .map_err(|_| missing())?
            .payload()
        else {
            return Err(missing());
        };
        let Item::Variable {
            name: lang_frontend::parser::NameMarker::Present(name),
            ..
        } = ast
            .items()
            .get(*declaration)
            .map_err(|_| missing())?
            .payload()
        else {
            return Err(missing());
        };
        if self.declared_symbol(*name)? != sealed_list {
            return Err(missing());
        }
        let split = UnitExpressionId::new(self.inputs.source_unit, *initializer);
        if proof.selection() != (split, self.unit(condition)) {
            return Err(missing());
        }
        let destinations = [self.body.block(), self.body.block()];
        self.condition_for_control(condition, destinations[0], destinations[1], selection_span)?;
        let temporaries = self.temporaries.clone();
        let bindings = self.bindings.clone();
        let borrowed = self.borrowed.clone();
        let taken = [self.body.block(), self.body.block()];
        let mut roles = [thin; 2];
        for (role, ((block, source), plan)) in destinations
            .into_iter()
            .zip([literal, factory])
            .zip(variants)
            .enumerate()
        {
            self.temporaries = temporaries.clone();
            self.bindings = bindings.clone();
            self.borrowed = borrowed.clone();
            self.loops.last_mut().ok_or_else(missing)?.exit = taken[role];
            let mark = self.enter(block);
            self.sync_dead();
            let entry = UnitDropPoint::BranchEntry {
                control: split,
                branch: role,
            };
            if !self.collect_drops(entry).is_empty() {
                return Err(missing());
            }
            self.drops(entry)?;
            let Lowered::Value(child) = self.expression(source.expression())? else {
                return Err(missing());
            };
            if self.body.slots[child.0]
                != EntityType::Value(pair.field_type(role, captured_child).ok_or_else(missing)?)
            {
                return Err(missing());
            }
            let exit = UnitDropPoint::BranchExit {
                control: split,
                branch: role,
            };
            let rows = self.collect_drops(exit);
            let expected = if role == 0 {
                vec![true_old]
            } else {
                vec![false_list, false_old]
            };
            if !rows.iter().map(|(index, _, _)| Some(*index)).eq(expected
                .iter()
                .map(|fact| self.inputs.exact_drop_ordinal(fact)))
            {
                return Err(missing());
            }
            self.drops(exit)?;
            let wrapper = self.value(
                ROp::ClosureConstruct {
                    closure: plan.callable,
                    thunk: plan.thunk,
                    captures: vec![child],
                },
                EntityType::Value(plan.callable),
                self.node(plan.expression.expression())?.1,
            )?;
            self.deliver(source.expression());
            if !self.body.blocks[block.0].statements.iter().any(|op| {
                op.results == [wrapper]
                    && matches!(&op.op, ROp::ClosureConstruct { closure, thunk, captures }
                    if *closure == plan.callable && *thunk == plan.thunk && captures == &[child])
            }) {
                return Err(missing());
            }
            if self.bindings.insert(next, wrapper).is_some() || !self.dead.contains(&f) {
                return Err(missing());
            }
            self.nested_borrowed_rebind.mixed_break_first(Some((
                assignment,
                f,
                thin_ty,
                plan.callable,
            )));
            let result = self.statement(assign);
            self.nested_borrowed_rebind.mixed_break_first(None);
            if result? != Lowered::Unit || !self.dead.contains(&next) || self.dead.contains(&f) {
                return Err(missing());
            }
            roles[role] = *self.bindings.get(&f).ok_or_else(missing)?;
            if !self.body.blocks[block.0].statements.iter().any(|op| {
                op.results == [roles[role]]
                    && matches!(op.op, ROp::Alias { source } if source == wrapper)
            }) {
                return Err(missing());
            }
            let before = self.body.blocks[block.0].statements.len();
            if self.statement(jump)? != Lowered::Diverged
                || self.block.is_some()
                || !matches!(&self.body.blocks[block.0].terminator,
                    Some((RTerm::Goto(edge), _)) if *edge == taken[role])
            {
                return Err(missing());
            }
            let [end_flag, end_source] = &self.body.blocks[block.0].statements[before..] else {
                return Err(missing());
            };
            if !matches!(end_flag.op, ROp::BorrowEnd { loan } if loan == seq.elem_loan)
                || !matches!(end_source.op, ROp::BorrowEnd { loan } if loan == seq.source_loan)
            {
                return Err(missing());
            }
            self.leave_unclaimed(mark, span)?;
        }
        self.loops.pop().ok_or_else(missing)?;
        for (role, (edge, holder)) in [exhausted, taken[0], taken[1]]
            .into_iter()
            .zip([thin, roles[0], roles[1]])
            .enumerate()
        {
            self.bindings = bindings.clone();
            self.bindings.insert(f, holder);
            self.borrowed = borrowed.clone();
            self.borrowed.remove(&flag);
            self.temporaries = temporaries.clone();
            let mark = self.enter(edge);
            self.leave_unclaimed(mark, span)?;
            if role == 0 {
                self.loops.push(frame);
                let start = self.body.blocks[edge.0].statements.len();
                self.drops(UnitDropPoint::LoopExit(provider))?;
                self.loops.pop();
                let [end] = &self.body.blocks[edge.0].statements[start..] else {
                    return Err(missing());
                };
                if !matches!(end.op, ROp::BorrowEnd { loan } if loan == seq.source_loan) {
                    return Err(missing());
                }
            } else {
                self.nested_borrowed_rebind.mixed_break_terminal_role(
                    terminal_point,
                    *terminal_row,
                    f,
                    *terminal_origin,
                    holder,
                );
            }
            let before = self.body.blocks[edge.0].statements.len();
            if self.statement(terminal)? != Lowered::Unit || self.block != Some(edge) {
                return Err(missing());
            }
            let operations = self.before_terminal_unit_binding(
                terminal,
                &self.body.blocks[edge.0].statements[before..],
                span,
            )?;
            let [invoke, retire] = operations else {
                return Err(missing());
            };
            if !matches!(&invoke.op, ROp::CallableInvoke { callable, arguments }
                if *callable == holder && arguments.is_empty())
                || !matches!(retire.op, ROp::Drop { owner } if owner == holder)
            {
                return Err(missing());
            }
            self.goto(join, span)?;
        }
        self.nested_borrowed_rebind.mixed_break_skip_terminal(
            UnitStatementId::new(self.inputs.source_unit, root),
            UnitStatementId::new(self.inputs.source_unit, terminal),
        );
        let mark = self.enter(join);
        self.leave_unclaimed(mark, span)?;
        Ok(())
    }
}
