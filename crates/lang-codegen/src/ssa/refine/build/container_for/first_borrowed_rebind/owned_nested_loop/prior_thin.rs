//! Exact prior thin pointer transfer around a sequential owned carrier.
use super::*;
use lang_frontend::ownership_checking::{
    UnitIterationCleanupAction as Action, UnitIterationSourceAccess,
};

pub(in crate::ssa) struct PriorThinSite {
    pub(super) provider: UnitStatementId,
    pub(super) body: StatementId,
    scope: UnitStatementId,
    terminal: UnitStatementId,
    g: UnitSymbolId,
    f: UnitSymbolId,
    set_f: UnitExpressionId,
    initial_g: SsaTypeId,
    initial_f: SsaTypeId,
    fresh_f: SsaTypeId,
    formed: crate::ssa::model::FunctionId,
    reset_g: crate::ssa::model::FunctionId,
    first: Retirement,
    exit_g: Retirement,
    exit_f: Retirement,
}

pub(in crate::ssa::refine) fn checked(inputs: &RefineInputs<'_>) -> Option<PriorThinSite> {
    if inputs.function_item.is_none()
        || inputs.receiver.is_some()
        || inputs.static_self.is_some()
        || !inputs.substitutions.is_empty()
        || inputs.borrow_return.is_some()
        || inputs.carrier_return.is_some()
        || inputs.modes.as_slice() != [ParameterMode::Borrow]
        || inputs.callables.len() != 4
        || inputs.typed.types().builtin(BuiltinType::Unit) != Some(inputs.return_type)
    {
        return None;
    }
    let [parameter] = inputs.parameters.as_slice() else {
        return None;
    };
    let RefineBody::Block(scope) = inputs.body else {
        return None;
    };
    let ast = inputs.parsed.ast();
    let stmt = |id| ast.statements().get(id).ok().map(|n| n.payload());
    let expr = |id| ast.expressions().get(id).ok();
    let uid = |id| UnitExpressionId::new(inputs.source_unit, id);
    let sid = |id| UnitStatementId::new(inputs.source_unit, id);
    let reference = |id| {
        let n = expr(id)?;
        let span = n.span();
        let symbol = *inputs.references.get(&(span.start(), span.end()))?;
        (matches!(n.payload(), Expression::Name) && symbol.source_unit() == inputs.source_unit)
            .then_some(symbol)
    };
    let declaration_matches = |symbol: UnitSymbolId, span| {
        symbol.source_unit() == inputs.source_unit
            && inputs
                .names
                .names()
                .source_units()
                .get(symbol.source_unit().index())
                .and_then(|unit| unit.resolution().symbols().get(symbol.symbol().index()))
                .is_some_and(|d| d.span() == span)
    };
    let local = |id, expected| {
        let Statement::LocalVariable { declaration } = stmt(id)? else {
            return None;
        };
        let Item::Variable {
            kind,
            name: NameMarker::Present(name),
            initializer,
            ..
        } = ast.items().get(*declaration).ok()?.payload()
        else {
            return None;
        };
        (*kind == expected).then_some((*name, *initializer))
    };
    let lambda = |id| {
        let Expression::Lambda {
            parameters,
            body,
            move_span: Some(_),
            ..
        } = expr(id)?.payload()
        else {
            return None;
        };
        let Statement::LambdaBody { elements } = stmt(*body)? else {
            return None;
        };
        parameters.is_empty().then_some(elements)
    };
    let thin = |id| {
        let plan = inputs.callables.get(&uid(id))?;
        (lambda(id)?.is_empty() && plan.captures.is_empty()).then_some(plan)
    };
    let call = |id, symbol| {
        let Expression::Call {
            callee, arguments, ..
        } = expr(id)?.payload()
        else {
            return None;
        };
        let fact = inputs.typed.call(uid(id))?;
        (arguments.is_empty()
            && reference(*callee)? == symbol
            && fact.target() == UnitCallTarget::FunctionValue
            && fact.receiver().is_none()
            && fact.borrow_return().is_none()
            && !fact.aborts()
            && fact.arguments().is_empty()
            && inputs.owned.call_may_dispatch(uid(id)) == Some(true)
            && inputs.typed.types().builtin(BuiltinType::Unit)
                == inputs.typed.expression_type(uid(id)))
        .then_some(())
    };
    let expression_statement = |id| match stmt(id)? {
        Statement::Expression { expression } => Some(*expression),
        _ => None,
    };
    let assignment = |id| {
        let Expression::Assignment {
            target,
            value,
            operator: AssignmentOperator::Assign,
            ..
        } = expr(id)?.payload()
        else {
            return None;
        };
        let typed = inputs.typed.assignment(uid(id))?;
        let symbol = reference(*target)?;
        (typed.target() == uid(*target)
            && typed.value() == uid(*value)
            && typed.falls_through()
            && inputs.typed.symbol_type(symbol) == Some(typed.target_type()))
        .then_some((symbol, *value))
    };
    let Statement::Block { elements } = stmt(scope)? else {
        return None;
    };
    let [g_init, f_init, provider, terminal] = elements.as_slice() else {
        return None;
    };
    let (g_span, g_init) = local(*g_init, VariableKind::Var)?;
    let (f_span, f_init) = local(*f_init, VariableKind::Var)?;
    let initial_g = thin(g_init)?;
    let initial_f = thin(f_init)?;
    let Statement::For { source, body, .. } = stmt(*provider)? else {
        return None;
    };
    let provider = sid(*provider);
    let receipt = inputs.ordinary_iteration(provider)?;
    let descriptor = receipt.descriptor();
    if reference(*source)? != *parameter
        || descriptor.source() != uid(*source)
        || descriptor.provider() != IterationProvider::Sequential(SequentialContainerKind::List)
        || descriptor.binding()
            != &lang_frontend::type_checking::UnitSequentialIterationBinding::Discard
        || inputs.typed.types().builtin(BuiltinType::Int) != Some(descriptor.element_type())
        || !matches!(receipt.source(), Some(UnitLoanTarget::Place(place)) if place.is_root() && place.root() == *parameter)
        || receipt.source_access() != UnitIterationSourceAccess::Shared
        || !receipt.bindings().is_empty()
    {
        return None;
    }
    let Statement::Block { elements } = stmt(*body)? else {
        return None;
    };
    let [set, reset] = elements.as_slice() else {
        return None;
    };
    let Statement::Block { elements } = stmt(*set)? else {
        return None;
    };
    let [set] = elements.as_slice() else {
        return None;
    };
    let set_f = expression_statement(*set)?;
    let (f, formed) = assignment(set_f)?;
    let (g, reset_g) = assignment(expression_statement(*reset)?)?;
    let reset = thin(reset_g)?;
    if f == g
        || !declaration_matches(f, f_span)
        || !declaration_matches(g, g_span)
        || initial_g.callable != reset.callable
        || initial_g.thunk == reset.thunk
    {
        return None;
    }
    let plan = inputs.callables.get(&uid(formed))?;
    let [field] = plan.captures.as_slice() else {
        return None;
    };
    if field.symbol != g
        || field.ty != initial_g.callable
        || field.mode != ClosureCaptureMode::Owned
        || field.effect != ClosureCaptureEffect::Move
        || plan.callable == initial_f.callable
    {
        return None;
    }
    let [invoke] = lambda(formed)?.as_slice() else {
        return None;
    };
    call(expression_statement(*invoke)?, g)?;
    let (_, terminal_call) = local(*terminal, VariableKind::Val)?;
    call(terminal_call, f)?;

    let facts = inputs.owned.drops();
    let row = |point, symbol, origin| {
        let found;
        let [index] = (if let Some(index) = inputs.drop_index {
            index.emission_rows(point, facts)
        } else {
            found = facts
                .iter()
                .enumerate()
                .filter_map(|(index, fact)| (fact.point() == point).then_some(index))
                .collect::<Vec<_>>();
            found.as_slice()
        }) else {
            return None;
        };
        let fact = facts.get(*index)?;
        (fact.point() == point
            && fact.target() == UnitDropTarget::Named(symbol)
            && fact.value_origin() == origin
            && !fact.is_conditional_temporary())
        .then_some(Retirement {
            point,
            row: *index,
            symbol,
            origin,
        })
    };
    let first = row(UnitDropPoint::AfterExpression(uid(formed)), f, f_span)?;
    let exit_g = row(UnitDropPoint::LoopExit(provider), g, g_span)?;
    let exit_f = row(UnitDropPoint::CallReturn(uid(terminal_call)), f, f_span)?;
    let [left, right] = receipt.exits() else {
        return None;
    };
    let (fall, end) = if left.kind() == UnitIterationExitKind::Fallthrough {
        (left, right)
    } else {
        (right, left)
    };
    if fall.kind() != UnitIterationExitKind::Fallthrough
        || fall.point() != UnitDropPoint::AfterStatement(sid(*body))
        || fall.actions() != [Action::EndElement(provider)]
        || end.kind() != UnitIterationExitKind::Exhaustion
        || end.point() != exit_g.point
        || end.actions()
            != [
                Action::FinishProvider(provider),
                Action::EndSource(provider),
                Action::Drop(facts[exit_g.row]),
            ]
    {
        return None;
    }
    Some(PriorThinSite {
        provider,
        body: *body,
        scope: sid(scope),
        terminal: sid(*terminal),
        g,
        f,
        set_f: uid(set_f),
        initial_g: initial_g.callable,
        initial_f: initial_f.callable,
        fresh_f: plan.callable,
        formed: plan.thunk,
        reset_g: reset.thunk,
        first,
        exit_g,
        exit_f,
    })
}

impl Builder<'_, '_> {
    pub(super) fn lower_prior_thin_carrier(
        &mut self,
        site: PriorThinSite,
        span: Span,
    ) -> Result<(), LoweringError> {
        let miss = || error(LoweringErrorKind::MissingFact, span);
        let frame = self
            .loops
            .last()
            .filter(|frame| frame.statement == site.provider)
            .ok_or_else(miss)?;
        let seq = frame.seq_for.ok_or_else(miss)?;
        let first_body = self.current(span)?;
        let thin = *self.bindings.get(&site.f).ok_or_else(miss)?;
        let g = *self.bindings.get(&site.g).ok_or_else(miss)?;
        if g == thin
            || self.body.slots[g.0] != EntityType::Value(site.initial_g)
            || self.body.slots[thin.0] != EntityType::Value(site.initial_f)
        {
            return Err(miss());
        }
        let mut bounds = self.body.blocks.iter().filter_map(|b| {
            let (
                RTerm::Branch {
                    condition,
                    when_true,
                    when_false,
                },
                _,
            ) = b.terminator.as_ref()?
            else {
                return None;
            };
            let test = b.statements.iter().find(|op| op.results == [*condition])?;
            match test.op {
                ROp::Compare {
                    operator: ComparisonOperator::LessThan,
                    left,
                    right,
                } if *when_true == first_body
                    && *when_false != first_body
                    && left == seq.cursor =>
                {
                    Some((right, *when_false))
                }
                _ => None,
            }
        });
        let (length, zero) = bounds.next().ok_or_else(miss)?;
        if bounds.next().is_some() || !self.body.blocks.iter().flat_map(|b| &b.statements).any(|op|
            op.results == [length] && matches!(op.op, ROp::ContainerLength { owner } if owner == seq.source_loan))
        { return Err(miss()); }
        self.nested_borrowed_rebind.first =
            Some((site.set_f, site.f, site.initial_f, site.fresh_f));
        let result = self.emit_prior_thin_body(&site, seq, thin, g, span);
        self.nested_borrowed_rebind.first = None;
        let fresh = result?;
        if fresh == thin || !self.consumed_drops.contains(&site.first.row) {
            return Err(miss());
        }
        let [steady, repeat, exhausted, join] = [(); 4].map(|_| self.body.block());
        self.enter_owned_carrier_steady(
            seq,
            length,
            [steady, repeat, exhausted],
            &[fresh, g, seq.source_loan],
            span,
        )?;
        let target = inner_provider_elem_type(self, seq.elem_loan, span)?;
        let element = self.value(
            ROp::ContainerElementPlace {
                owner: seq.source_loan,
                index: seq.cursor,
            },
            EntityType::Place(target),
            span,
        )?;
        let loan = self.value(
            ROp::BorrowBegin {
                place: element,
                kind: LoanKind::Shared,
            },
            self.body.slots[seq.elem_loan.0],
            span,
        )?;
        self.loops
            .last_mut()
            .and_then(|frame| frame.seq_for.as_mut())
            .ok_or_else(miss)?
            .elem_loan = loan;
        self.nested_borrowed_rebind.continuation = Some((site.first, fresh));
        if self.emit_prior_thin_body(
            &site,
            SeqForFrame {
                elem_loan: loan,
                ..seq
            },
            fresh,
            g,
            span,
        )? != fresh
            || self.nested_borrowed_rebind.continuation.is_some()
        {
            return Err(miss());
        }
        self.advance_sequential_cursor(seq, span)?;
        self.goto(steady, span)?;

        self.finish_owned_carrier_exhaustion(
            join,
            site.provider,
            seq.source_loan,
            [(zero, thin), (exhausted, fresh)],
            site.f,
            site.terminal.statement(),
            site.exit_f,
            Some(site.exit_g),
            false,
            span,
        )?;
        self.nested_borrowed_rebind.terminal = Some((site.scope, site.terminal));
        let mark = self.enter(join);
        self.leave_unclaimed(mark, span)
    }

    fn emit_prior_thin_body(
        &mut self,
        site: &PriorThinSite,
        seq: SeqForFrame,
        old_f: Slot,
        g: Slot,
        span: Span,
    ) -> Result<Slot, LoweringError> {
        let miss = || error(LoweringErrorKind::MissingFact, span);
        let block = self.current(span)?;
        let start = self.body.blocks[block.0].statements.len();
        if self.statement(site.body)? != Lowered::Unit
            || self.current(span)? != block
            || self.dead.contains(&site.g)
            || self.dead.contains(&site.f)
            || self.bindings.get(&site.g) != Some(&g)
        {
            return Err(miss());
        }
        let f = *self.bindings.get(&site.f).ok_or_else(miss)?;
        if self.body.slots[f.0] != EntityType::Value(site.fresh_f) {
            return Err(miss());
        }
        let ops = &self.body.blocks[block.0].statements[start..];
        let single = |check: &dyn Fn(&crate::ssa::refine::body::RStmt) -> bool| {
            let mut found = ops.iter().enumerate().filter(|(_, op)| check(op));
            let one = found.next()?;
            found.next().is_none().then_some(one)
        };
        let (formation, formed) = single(&|op| {
            matches!(&op.op, ROp::ClosureConstruct { closure, thunk, captures }
            if *closure == site.fresh_f && *thunk == site.formed && captures.as_slice() == [g])
        })
        .ok_or_else(miss)?;
        let [formed] = formed.results.as_slice() else {
            return Err(miss());
        };
        let (retire, _) = single(&|op| matches!(op.op, ROp::Drop { owner } if owner == old_f))
            .ok_or_else(miss)?;
        let (install, _) = single(&|op| {
            op.results == [f] && matches!(op.op, ROp::Alias { source } if source == *formed)
        })
        .ok_or_else(miss)?;
        let (reset, reset_op) = single(
            &|op| matches!(op.op, ROp::FunctionAddress { target } if target == site.reset_g),
        )
        .ok_or_else(miss)?;
        let [reset_value] = reset_op.results.as_slice() else {
            return Err(miss());
        };
        let (advance_g, _) = single(&|op| {
            op.results == [g] && matches!(op.op, ROp::Alias { source } if source == *reset_value)
        })
        .ok_or_else(miss)?;
        let (end, _) =
            single(&|op| matches!(op.op, ROp::BorrowEnd { loan } if loan == seq.elem_loan))
                .ok_or_else(miss)?;
        if !(formation < retire
            && retire < install
            && install < reset
            && reset < advance_g
            && advance_g < end)
            || ops
                .iter()
                .any(|op| matches!(op.op, ROp::Drop { owner } if owner == g))
        {
            return Err(miss());
        }
        Ok(f)
    }
}

#[cfg(test)]
mod tests;
