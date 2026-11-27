//! Exact nested sequential rebind: peel thin entry, carry one concrete environment and its child loan.
use super::*;
use crate::ssa::{
    model::SsaTypeId,
    refine::{RefineBody, RefineInputs, body::Slot},
};
use lang_frontend::{
    name_resolution::UnitSymbolId,
    ownership_checking::{ClosureCaptureEffect, ClosureCaptureMode, UnitIterationExitKind},
    parser::{AssignmentOperator, Item, NameMarker, Statement, VariableKind},
    type_checking::{
        IntrinsicTypeConstructor, ParameterMode, SequentialContainerKind, UnitCallTarget,
        UnitExpressionId, UnitItemId, UnitTypeKind,
    },
};

pub(in crate::ssa::refine) struct Site {
    function: UnitItemId,
    scope: UnitStatementId,
    first_retirement: Retirement,
    terminal_retirement: Retirement,
    thin: SsaTypeId,
    captured: SsaTypeId,
    outer: UnitStatementId,
    inner: UnitStatementId,
    donor: UnitSymbolId,
    symbol: UnitSymbolId,
    assignment: UnitExpressionId,
    target: ExpressionId,
    rhs: ExpressionId,
    initial: ExpressionId,
    lambda: ExpressionId,
    terminal: UnitStatementId,
}

pub(in crate::ssa::refine) fn site(inputs: &RefineInputs<'_>) -> Option<Site> {
    if inputs.callables.len() != 2
        || inputs.receiver.is_some()
        || !inputs.substitutions.is_empty()
        || inputs.static_self.is_some()
        || inputs.borrow_return.is_some()
        || inputs.carrier_return.is_some()
        || inputs.typed.types().builtin(BuiltinType::Unit) != Some(inputs.return_type)
    {
        return None;
    }
    let function = UnitItemId::new(inputs.source_unit, inputs.function_item?);
    let RefineBody::Block(root) = inputs.body else {
        return None;
    };
    let ast = inputs.parsed.ast();
    let stmt = |id| ast.statements().get(id).ok();
    let expr = |id| ast.expressions().get(id).ok();
    let uid = |id| UnitExpressionId::new(inputs.source_unit, id);
    let sid = |id| UnitStatementId::new(inputs.source_unit, id);
    let ref_symbol = |id| {
        let span = expr(id)?.span();
        inputs.references.get(&(span.start(), span.end())).copied()
    };
    let variable = |id| {
        let Statement::LocalVariable { declaration } = stmt(id)?.payload() else {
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
        Some((*kind, *name, *initializer))
    };
    let Statement::Block { elements } = stmt(root)?.payload() else {
        return None;
    };
    let [outer] = elements.as_slice() else {
        return None;
    };
    let Statement::For {
        source: xs,
        body: outer_body,
        ..
    } = stmt(*outer)?.payload()
    else {
        return None;
    };
    let Statement::Block { elements } = stmt(*outer_body)?.payload() else {
        return None;
    };
    let [declaration, inner, terminal] = elements.as_slice() else {
        return None;
    };
    let (VariableKind::Var, name, init) = variable(*declaration)? else {
        return None;
    };
    let Statement::For {
        source: flags,
        body: inner_body,
        ..
    } = stmt(*inner)?.payload()
    else {
        return None;
    };
    let (Statement::Block { elements } | Statement::ControlBody { elements }) =
        stmt(*inner_body)?.payload()
    else {
        return None;
    };
    let [assignment] = elements.as_slice() else {
        return None;
    };
    let Statement::Expression {
        expression: assignment,
    } = stmt(*assignment)?.payload()
    else {
        return None;
    };
    let Expression::Assignment {
        target, value: rhs, ..
    } = expr(*assignment)?.payload()
    else {
        return None;
    };
    let symbol = ref_symbol(*target)?;
    if symbol.source_unit() != inputs.source_unit
        || inputs
            .names
            .names()
            .source_units()
            .get(inputs.source_unit.index())?
            .resolution()
            .symbols()
            .get(symbol.symbol().index())?
            .span()
            != name
    {
        return None;
    }
    let terminal_statement = *terminal;
    let (VariableKind::Val, _, terminal) = variable(terminal_statement)? else {
        return None;
    };
    let Expression::Call {
        callee, arguments, ..
    } = expr(terminal)?.payload()
    else {
        return None;
    };
    let call = inputs.typed.call(uid(terminal))?;
    let data = inputs.typed.assignment(uid(*assignment))?;
    if data.expression() != uid(*assignment)
        || data.target() != uid(*target)
        || data.value() != uid(*rhs)
        || !data.falls_through()
        || data.operator() != AssignmentOperator::Assign
        || !arguments.is_empty()
        || ref_symbol(*callee) != Some(symbol)
        || call.target() != UnitCallTarget::FunctionValue
        || call.aborts()
        || inputs.typed.expression_type(uid(terminal))?
            != inputs.typed.types().builtin(BuiltinType::Unit)?
    {
        return None;
    }
    if inputs.parameters.as_slice() != [ref_symbol(*xs)?, ref_symbol(*flags)?]
        || inputs.modes.as_slice() != [ParameterMode::Borrow, ParameterMode::Borrow]
    {
        return None;
    }

    let (outer, inner) = (sid(*outer), sid(*inner));
    let outer_plan = inputs.ordinary_iteration(outer)?;
    let inner_plan = inputs.ordinary_iteration(inner)?;
    let UnitSequentialIterationBinding::Name(donor) = outer_plan.descriptor().binding() else {
        return None;
    };
    for (id, plan, source, binding) in [
        (outer, outer_plan, *xs, Some(*donor)),
        (inner, inner_plan, *flags, None),
    ] {
        let descriptor = plan.descriptor();
        let source_root = ref_symbol(source)?;
        if descriptor.provider() != IterationProvider::Sequential(SequentialContainerKind::List)
            || descriptor.source() != uid(source)
            || plan.source_access() != UnitIterationSourceAccess::Shared
            || !matches!(plan.source(), Some(UnitLoanTarget::Place(place)) if place.is_root() && place.root() == source_root)
        {
            return None;
        }
        let expected_binding = binding.map_or(
            UnitSequentialIterationBinding::Discard,
            UnitSequentialIterationBinding::Name,
        );
        if *descriptor.binding() != expected_binding {
            return None;
        }
        let mut end_element = binding
            .into_iter()
            .map(|symbol| Action::EndBinding {
                statement: id,
                symbol,
            })
            .collect::<Vec<_>>();
        end_element.push(Action::EndElement(id));
        let mut hit = [false; 2];
        for exit in plan.exits() {
            let column = match exit.kind() {
                UnitIterationExitKind::Fallthrough if exit.actions() == end_element => 0,
                UnitIterationExitKind::Exhaustion
                    if exit.actions() == [Action::FinishProvider(id), Action::EndSource(id)] =>
                {
                    1
                }
                _ => return None,
            };
            if std::mem::replace(&mut hit[column], true) {
                return None;
            }
        }
        if hit != [true, true] {
            return None;
        }
    }
    if !matches!(
        inputs
            .typed
            .types()
            .get(inputs.concrete(outer_plan.descriptor().element_type())?),
        Some(UnitTypeKind::Intrinsic {
            constructor: IntrinsicTypeConstructor::List,
            ..
        })
    ) || inputs.concrete(inner_plan.descriptor().element_type())?
        != inputs.typed.types().builtin(BuiltinType::Boolean)?
    {
        return None;
    }

    let strip =
        |id| crate::ssa::borrow_result_support::ungroup(inputs.parsed, id, inputs.span).ok();
    let initial = strip(init)?;
    let lambda = strip(*rhs)?;
    let thin = inputs.callables.get(&uid(initial))?;
    let replacement = inputs.callables.get(&uid(lambda))?;
    let [capture] = replacement.captures.as_slice() else {
        return None;
    };
    if !thin.captures.is_empty()
        || thin.callable == replacement.callable
        || capture.symbol != *donor
        || capture.mode != ClosureCaptureMode::Shared
        || capture.effect != ClosureCaptureEffect::Borrow
        || capture.checked_callable_layout
        || capture.captured_view.is_some()
    {
        return None;
    }
    // Read the existing Unit-owned rows by source-qualified point. The
    // common terminal row comes from the entry state, not a fake steady owner.
    // The separate roles are authorized only by this exact scope and shape.
    let drops = inputs.owned.drops();
    let index = inputs.drop_index?;
    let select = |point| {
        let [row] = index.emission_rows(point, drops) else {
            return None;
        };
        let fact = drops.get(*row)?;
        if fact.point() != point
            || fact.target() != UnitDropTarget::Named(symbol)
            || fact.is_conditional_temporary()
            || fact.value_origin() != name
        {
            return None;
        }
        Some(Retirement {
            point,
            row: *row,
            symbol,
            origin: fact.value_origin(),
        })
    };
    let first_retirement = select(UnitDropPoint::AfterExpression(uid(*rhs)))?;
    let terminal_retirement = select(UnitDropPoint::CallReturn(uid(terminal)))?;
    if first_retirement.row == terminal_retirement.row {
        return None;
    }
    Some(Site {
        function,
        scope: sid(*outer_body),
        first_retirement,
        terminal_retirement,
        thin: thin.callable,
        captured: replacement.callable,
        outer,
        inner,
        donor: *donor,
        symbol,
        assignment: uid(*assignment),
        target: *target,
        rhs: *rhs,
        initial,
        lambda,
        terminal: sid(terminal_statement),
    })
}

pub(in crate::ssa::refine) fn check(
    inputs: &RefineInputs<'_>,
    assignment: ExpressionId,
    target: ExpressionId,
    rhs: ExpressionId,
    symbol: UnitSymbolId,
    current: SsaTypeId,
    new: SsaTypeId,
) -> bool {
    site(inputs).is_some_and(|site| {
        (
            site.assignment,
            site.target,
            site.rhs,
            site.symbol,
            site.thin,
            site.captured,
        ) == (
            UnitExpressionId::new(inputs.source_unit, assignment),
            target,
            rhs,
            symbol,
            current,
            new,
        )
    })
}

#[derive(Clone, Copy)]
struct Retirement {
    point: UnitDropPoint,
    row: usize,
    symbol: UnitSymbolId,
    origin: Span,
}

#[derive(Default)]
pub(in crate::ssa::refine) struct State {
    site: Option<Site>,
    first: Option<(UnitExpressionId, UnitSymbolId, SsaTypeId, SsaTypeId)>,
    terminal: Option<(UnitStatementId, UnitStatementId)>,
    continuation: Option<(Retirement, Slot)>,
    pair_terminal: Option<(UnitStatementId, [UnitStatementId; 2], usize)>,
    pair_idle: Option<UnitStatementId>,
}

impl State {
    pub(in crate::ssa::refine) fn new(inputs: &RefineInputs<'_>) -> Self {
        Self {
            site: site(inputs),
            ..Self::default()
        }
    }

    pub(in crate::ssa::refine) fn complete(&self) -> bool {
        self.site.is_none()
            && self.first.is_none()
            && self.terminal.is_none()
            && self.continuation.is_none()
            && self.pair_terminal.is_none()
            && self.pair_idle.is_none()
    }

    pub(in crate::ssa::refine) fn take_terminal(
        &mut self,
        scope: UnitStatementId,
        statement: UnitStatementId,
    ) -> bool {
        if let Some((root, terminals, next)) = self.pair_terminal.as_mut()
            && *root == scope
        {
            if *next == 1 && self.pair_idle.is_some() {
                return self.pair_idle.take_if(|idle| *idle == statement).is_some();
            }
            if terminals.get(*next) != Some(&statement) {
                return false;
            }
            *next += 1;
            if *next == terminals.len() {
                self.pair_terminal = None;
            }
            return true;
        }
        self.terminal
            .take_if(|pending| *pending == (scope, statement))
            .is_some()
    }

    pub(super) fn mixed_break_first(
        &mut self,
        role: Option<(UnitExpressionId, UnitSymbolId, SsaTypeId, SsaTypeId)>,
    ) {
        self.first = role;
    }

    pub(super) fn mixed_break_terminal_role(
        &mut self,
        point: UnitDropPoint,
        row: usize,
        symbol: UnitSymbolId,
        origin: Span,
        value: Slot,
    ) {
        self.continuation = Some((
            Retirement {
                point,
                row,
                symbol,
                origin,
            },
            value,
        ));
    }

    pub(super) fn mixed_break_skip_terminal(
        &mut self,
        scope: UnitStatementId,
        statement: UnitStatementId,
    ) {
        self.terminal = Some((scope, statement));
    }

    pub(in crate::ssa::refine) fn first_matches(
        &self,
        assignment: UnitExpressionId,
        symbol: UnitSymbolId,
        current: SsaTypeId,
        new: SsaTypeId,
    ) -> bool {
        self.first == Some((assignment, symbol, current, new))
    }
}

impl Builder<'_, '_> {
    /// A second physical role of a source retirement already consumed by its
    /// first role. No global ordinal is reopened or copied out of this scope.
    pub(in crate::ssa::refine::build) fn emit_sealed_rebind_role(
        &mut self,
        point: UnitDropPoint,
    ) -> Result<bool, LoweringError> {
        let Some((fact, slot)) = self
            .nested_borrowed_rebind
            .continuation
            .take_if(|(fact, _)| fact.point == point)
        else {
            return Ok(false);
        };
        self.sync_dead();
        if !self.consumed_drops.contains(&fact.row)
            || self.dead.contains(&fact.symbol)
            || self.bindings.get(&fact.symbol) != Some(&slot)
        {
            return Err(error(LoweringErrorKind::MissingFact, fact.origin));
        }
        self.emit_drops(&[(fact.row, UnitDropTarget::Named(fact.symbol), fact.origin)])?;
        if !self.dead.contains(&fact.symbol) {
            return Err(error(LoweringErrorKind::MissingFact, fact.origin));
        }
        Ok(true)
    }
}

impl Builder<'_, '_> {
    pub(super) fn lower_nested_borrowed_rebind(
        &mut self,
        provider: UnitStatementId,
        source: Slot,
        element: Slot,
        body: StatementId,
        span: Span,
    ) -> Result<bool, LoweringError> {
        let Some(site) = self
            .nested_borrowed_rebind
            .site
            .take_if(|s| s.inner == provider)
        else {
            return Ok(false);
        };
        if self
            .inputs
            .function_item
            .map(|i| UnitItemId::new(self.inputs.source_unit, i))
            != Some(site.function)
        {
            return Err(error(LoweringErrorKind::MissingFact, span));
        }
        let [outer, inner] = self.loops.as_slice() else {
            return Err(error(LoweringErrorKind::MissingFact, span));
        };
        let (Some(outer_provider), Some(inner_provider)) = (outer.seq_for, inner.seq_for) else {
            return Err(error(LoweringErrorKind::MissingFact, span));
        };

        if outer.statement != site.outer
            || inner.statement != site.inner
            || inner_provider.source_loan != source
            || inner_provider.elem_loan != element
            || self.borrowed.get(&site.donor) != Some(&outer_provider.elem_loan)
        {
            return Err(error(LoweringErrorKind::MissingFact, span));
        }

        let Some(&thin) = self.bindings.get(&site.symbol) else {
            return Err(error(LoweringErrorKind::MissingFact, span));
        };

        let current = self
            .block
            .ok_or_else(|| error(LoweringErrorKind::MissingFact, span))?;
        let gate = self.body.blocks.iter().find_map(|block| {
            let Some((
                RTerm::Branch {
                    condition,
                    when_true,
                    when_false,
                },
                _,
            )) = block.terminator
            else {
                return None;
            };
            if when_true != current || when_false == current {
                return None;
            }
            let compare = block.statements.iter().find(|i| i.results == [condition])?;
            let ROp::Compare {
                operator: ComparisonOperator::LessThan,
                left,
                right,
            } = compare.op
            else {
                return None;
            };
            if left != inner_provider.cursor {
                return None;
            }
            Some((right, when_false))
        });
        let length_from_provider = gate.is_some_and(|(length, _)| {
            self.body
                .blocks
                .iter()
                .flat_map(|block| &block.statements)
                .any(|i| {
                    i.results == [length]
                        && matches!(i.op, ROp::ContainerLength { owner } if owner == source)
                })
        });
        if !length_from_provider
            || source == outer_provider.source_loan
            || source == outer_provider.elem_loan
        {
            return Err(error(LoweringErrorKind::MissingFact, span));
        }
        let (length, zero) = gate.ok_or_else(|| error(LoweringErrorKind::MissingFact, span))?;
        // Record zero's original dispatch before visiting the first iteration.
        let initializer = self
            .inputs
            .callables
            .get(&UnitExpressionId::new(
                self.inputs.source_unit,
                site.initial,
            ))
            .ok_or_else(|| error(LoweringErrorKind::MissingFact, span))?;
        let typed_thin = initializer.callable;
        let thin_thunk = initializer.thunk;
        let defining = |slot| {
            self.body
                .blocks
                .iter()
                .flat_map(|block| &block.statements)
                .find(|statement| statement.results == [slot])
        };
        let initializer_seen = defining(thin).is_some_and(|binding| {
            let ROp::Alias { source } = binding.op else {
                return false;
            };
            self.body.slots[thin.0] == EntityType::Value(typed_thin)
                && self.body.slots[source.0] == EntityType::Value(typed_thin)
                && defining(source).is_some_and(|i| {
                    matches!(i.op,
                    ROp::FunctionAddress { target } if target == thin_thunk)
                })
        });
        if !initializer_seen {
            return Err(error(LoweringErrorKind::MissingFact, span));
        }
        let old = site.first_retirement;
        if self.consumed_drops.contains(&old.row) {
            return Err(error(LoweringErrorKind::MissingFact, span));
        }
        let boundary = self.body.blocks[current.0].statements.len();

        self.nested_borrowed_rebind.first =
            Some((site.assignment, site.symbol, site.thin, site.captured));
        let reached = self.statement(body);
        self.nested_borrowed_rebind.first = None;

        if reached? != Lowered::Unit || self.block != Some(current) {
            return Err(error(LoweringErrorKind::MissingFact, span));
        }
        let Some(&fresh) = self.bindings.get(&site.symbol) else {
            return Err(error(LoweringErrorKind::MissingFact, span));
        };
        let suffix = &self.body.blocks[current.0].statements[boundary..];
        let new_plan = self
            .inputs
            .callables
            .get(&self.unit(site.lambda))
            .ok_or_else(|| error(LoweringErrorKind::MissingFact, span))?;
        let [reborrow, formed, retired, install, end] = suffix else {
            return Err(error(LoweringErrorKind::MissingFact, span));
        };
        let [constructed] = formed.results.as_slice() else {
            return Err(error(LoweringErrorKind::MissingFact, span));
        };
        if thin == fresh
            || self.body.slots[fresh.0] != EntityType::Value(new_plan.callable)
            || !matches!(reborrow.op, ROp::SharedReborrow { source } if source == outer_provider.elem_loan)
            || !matches!(&formed.op, ROp::ClosureConstruct { closure, thunk, captures }
                if *closure == new_plan.callable && *thunk == new_plan.thunk && *captures == reborrow.results)
            || !matches!(retired.op, ROp::Drop { owner } if owner == thin)
            || !matches!(install.op, ROp::Alias { source } if source == *constructed)
            || install.results != [fresh]
            || !matches!(end.op, ROp::BorrowEnd { loan } if loan == element)
            || !self.consumed_drops.contains(&old.row)
            || self.borrowed.get(&site.donor) != Some(&outer_provider.elem_loan)
        {
            return Err(error(LoweringErrorKind::MissingFact, span));
        }

        let [first_loan] = reborrow.results.as_slice() else {
            return Err(error(LoweringErrorKind::MissingFact, span));
        };
        let first_loan = *first_loan;
        let child = self.body.slot(self.body.slots[first_loan.0]);
        let cursor = inner_provider.cursor;
        let advance = |builder: &mut Self| -> Result<(), LoweringError> {
            let next = builder.value(
                ROp::Binary {
                    operator: BinaryOperator::Add,
                    left: cursor,
                    right: inner_provider.step,
                },
                EntityType::Value(inner_provider.int_ty),
                span,
            )?;
            builder.push(ROp::Alias { source: next }, vec![cursor], span)
        };
        let steady = self.body.block();
        let repeat = self.body.block();
        let final_capture = self.body.block();
        let joined = self.body.block();
        let pins = [
            fresh,
            child,
            source,
            outer_provider.source_loan,
            outer_provider.elem_loan,
        ];
        for block in [steady, repeat, final_capture] {
            self.body.blocks[block.0].pinned.extend(pins);
        }
        self.body.blocks[steady.0].preserve_header = true;
        self.push(ROp::Alias { source: first_loan }, vec![child], span)?;
        advance(self)?;
        self.goto(steady, span)?;

        let mark = self.enter(steady);
        self.leave_unclaimed(mark, span)?;
        let int_bool = self
            .inputs
            .typed
            .types()
            .builtin(BuiltinType::Boolean)
            .ok_or_else(|| error(LoweringErrorKind::MissingFact, span))?;
        let cond = self.value(
            ROp::Compare {
                operator: ComparisonOperator::LessThan,
                left: cursor,
                right: length,
            },
            EntityType::Value(self.ssa_type(int_bool, span)?),
            span,
        )?;
        self.terminate(
            RTerm::Branch {
                condition: cond,
                when_true: repeat,
                when_false: final_capture,
            },
            span,
        )?;
        let mark = self.enter(repeat);
        self.leave_unclaimed(mark, span)?;
        let place = self.value(
            ROp::ContainerElementPlace {
                owner: source,
                index: cursor,
            },
            EntityType::Place(inner_provider_elem_type(self, element, span)?),
            span,
        )?;
        let flag = self.value(
            ROp::BorrowBegin {
                place,
                kind: LoanKind::Shared,
            },
            self.body.slots[element.0],
            span,
        )?;
        self.loops
            .last_mut()
            .ok_or_else(|| error(LoweringErrorKind::MissingFact, span))?
            .seq_for
            .as_mut()
            .ok_or_else(|| error(LoweringErrorKind::MissingFact, span))?
            .elem_loan = flag;
        // The steady role uses the same authorized source retirement,
        // but a different physical owner. Consumption remains monotonic.
        if self
            .nested_borrowed_rebind
            .continuation
            .replace((old, fresh))
            .is_some()
        {
            return Err(error(LoweringErrorKind::MissingFact, span));
        }
        let cut = self.body.blocks[repeat.0].statements.len();
        if self.statement(body)? != Lowered::Unit || self.block != Some(repeat) {
            return Err(error(LoweringErrorKind::MissingFact, span));
        }
        let ops = &self.body.blocks[repeat.0].statements[cut..];
        let [borrow, form, retire, install, ended] = ops else {
            return Err(error(LoweringErrorKind::MissingFact, span));
        };
        let [new_loan] = borrow.results.as_slice() else {
            return Err(error(LoweringErrorKind::MissingFact, span));
        };
        let [new_owner] = form.results.as_slice() else {
            return Err(error(LoweringErrorKind::MissingFact, span));
        };
        let plan = self
            .inputs
            .callables
            .get(&self.unit(site.lambda))
            .ok_or_else(|| error(LoweringErrorKind::MissingFact, span))?;
        if *new_loan == first_loan
            || *new_loan == child
            || !matches!(borrow.op, ROp::SharedReborrow { source } if source == outer_provider.elem_loan)
            || !matches!(&form.op, ROp::ClosureConstruct { closure, thunk, captures }
                if *closure == plan.callable && *thunk == plan.thunk && *captures == [*new_loan])
            || !matches!(retire.op, ROp::Drop { owner } if owner == fresh)
            || !matches!(install.op, ROp::Alias { source } if source == *new_owner)
            || install.results != [fresh]
            || !matches!(ended.op, ROp::BorrowEnd { loan } if loan == flag)
            || !self.consumed_drops.contains(&old.row)
            || self.nested_borrowed_rebind.continuation.is_some()
        {
            return Err(error(LoweringErrorKind::MissingFact, span));
        }
        let new_loan = *new_loan;
        self.push(ROp::Alias { source: new_loan }, vec![child], span)?;
        advance(self)?;
        self.goto(steady, span)?;

        let terminal = site.terminal_retirement;
        if self.consumed_drops.contains(&terminal.row) {
            return Err(error(LoweringErrorKind::MissingFact, span));
        }
        let frame = self
            .loops
            .pop()
            .ok_or_else(|| error(LoweringErrorKind::MissingFact, span))?;
        for (index, (block, selected)) in [(zero, thin), (final_capture, fresh)]
            .into_iter()
            .enumerate()
        {
            if index > 0
                && self
                    .nested_borrowed_rebind
                    .continuation
                    .replace((terminal, selected))
                    .is_some()
            {
                return Err(error(LoweringErrorKind::MissingFact, span));
            }
            self.bindings.insert(site.symbol, selected);
            self.loops.push(frame);
            let mark = self.enter(block);
            self.leave_unclaimed(mark, span)?;
            let begin = self.body.blocks[block.0].statements.len();
            self.drops(UnitDropPoint::LoopExit(site.inner))?;
            self.loops.pop();
            if self.statement(site.terminal.statement())? != Lowered::Unit
                || self.block != Some(block)
            {
                return Err(error(LoweringErrorKind::MissingFact, span));
            }
            let ops = &self.body.blocks[block.0].statements[begin..];
            let [end, invoke, retire] = ops else {
                return Err(error(LoweringErrorKind::MissingFact, span));
            };
            if !matches!(end.op, ROp::BorrowEnd { loan } if loan == source)
                || !matches!(&invoke.op, ROp::CallableInvoke { callable, arguments } if *callable == selected && arguments.is_empty())
                || !matches!(retire.op, ROp::Drop { owner } if owner == selected)
                || self.borrowed.get(&site.donor) != Some(&outer_provider.elem_loan)
                || !self.consumed_drops.contains(&terminal.row)
                || self.nested_borrowed_rebind.continuation.is_some()
            {
                return Err(error(LoweringErrorKind::MissingFact, span));
            }
            self.goto(joined, span)?;
        }

        if self
            .nested_borrowed_rebind
            .terminal
            .replace((site.scope, site.terminal))
            .is_some()
        {
            return Err(error(LoweringErrorKind::MissingFact, span));
        }
        let mark = self.enter(joined);
        self.leave_unclaimed(mark, span)?;

        Ok(true)
    }
}

fn inner_provider_elem_type(
    builder: &Builder<'_, '_>,
    loan: Slot,
    span: Span,
) -> Result<crate::ssa::model::SsaTypeId, LoweringError> {
    let EntityType::Loan {
        kind: LoanKind::Shared,
        target,
    } = builder.body.slots[loan.0]
    else {
        return Err(error(LoweringErrorKind::MissingFact, span));
    };
    Ok(target)
}

#[cfg(test)]
mod native_roles;

pub(in crate::ssa::refine) mod owned_nested_loop;

pub(in crate::ssa::refine) mod prior_current;
