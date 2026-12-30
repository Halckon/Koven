//! One actual guarded complementary pair, jointly observed before the normal
//! planner intersects owner states. No change to the ordinary state lattice.
use super::*;
pub(in crate::ownership_checking::compilation_unit::dataflow::drop_planner) mod triple_probe;
use crate::{
    ast::ItemId,
    ownership_checking::{
        LoanKind, PreparedGuardedComplementaryResource, PreparedPartialResource,
        PreparedResourceColumn, UnitLoanTarget,
    },
    parser::{FunctionBody, FunctionForm, Item, NameMarker, VariableKind},
    source::Span,
    type_checking::{NominalKind, UnitStatementId, UnitTypeId, UnitTypeKind},
};

pub(in super::super) struct Watch {
    callable: crate::type_checking::UnitItemId,
    inner: UnitExpressionId,
    arms: [StatementId; 2],
    returned: UnitExpressionId,
    resource: UnitTypeId,
    row: PreparedGuardedComplementaryResource,
    edge: Option<PartialResourceEdges>,
    phase: u8,
    facts_start: usize,
    output_arg: UnitExpressionId,
}

fn statement_expr(checker: &Checker<'_>, id: StatementId) -> Option<ExpressionId> {
    let Statement::Expression { expression } =
        checker.parsed.ast().statements().get(id).ok()?.payload()
    else {
        return None;
    };
    Some(*expression)
}
fn local(checker: &Checker<'_>, id: StatementId) -> Option<(UnitSymbolId, UnitExpressionId, Span)> {
    let ast = checker.parsed.ast();
    let Statement::LocalVariable { declaration } = ast.statements().get(id).ok()?.payload() else {
        return None;
    };
    let Item::Variable {
        name,
        kind: VariableKind::Val,
        initializer,
        ..
    } = ast.items().get(*declaration).ok()?.payload()
    else {
        return None;
    };
    let NameMarker::Present(span) = name else {
        return None;
    };
    Some((
        *checker.marker_symbol(*name)?,
        checker.unit_expression(*initializer),
        *span,
    ))
}
fn marker(id: UnitExpressionId) -> UnitOwnershipDeferredFact {
    UnitOwnershipDeferredFact::new(id, OwnershipDeferredReason::ResourceLifetime)
}
fn exact(state: &ValueState, expected: &[&OwnedValue]) -> bool {
    settled(state)
        && state.values.len() == expected.len()
        && state
            .values
            .iter()
            .zip(expected)
            .all(|(a, b)| peer_exit::same_generation(a, b))
}
fn caller(checker: &Checker<'_>, item: ItemId, selectors: [UnitSymbolId; 2]) -> Option<()> {
    let declarations = checker.names.index().declarations();
    let mut rows = declarations.iter().filter(|row| {
        row.source_unit() == checker.source_unit
            && row.root() == item
            && row.kind() == crate::name_resolution::SymbolKind::Function
    });
    let row = rows.next()?;
    if rows.next().is_some() {
        return None;
    }
    let sig = checker
        .typed
        .signatures()
        .declaration(row.id())?
        .callable()?;
    let [a, b] = sig.parameters() else {
        return None;
    };
    (sig.has_body()
        && sig.receiver().is_none()
        && sig.type_parameters().is_empty()
        && Some(sig.return_type()) == checker.typed.types().builtin(BuiltinType::Unit)
        && [a, b].into_iter().zip(selectors).all(|(param, symbol)| {
            param.symbol() == Some(symbol)
                && param.mode() == ParameterMode::Borrow
                && Some(param.ty()) == checker.typed.types().builtin(BuiltinType::Boolean)
        }))
    .then_some(())
}
impl Watch {
    fn recognize(checker: &Checker<'_>, item: ItemId, body: StatementId) -> Option<Self> {
        if checker.constant_control || !checker.diagnostics.is_empty() {
            return None;
        }
        let ast = checker.parsed.ast();
        let Item::Function {
            name,
            parameters,
            type_parameters,
            extension_receiver: None,
            form:
                FunctionForm::Explicit {
                    body: FunctionBody::Block(actual),
                    ..
                },
            ..
        } = ast.items().get(item).ok()?.payload()
        else {
            return None;
        };
        let [enabled, take] = parameters.as_slice() else {
            return None;
        };
        if *actual != body
            || !type_parameters.is_empty()
            || checker.receiver_context(*name).is_some()
            || enabled.mode_marker.is_some()
            || take.mode_marker.is_some()
        {
            return None;
        }
        let selectors = [
            *checker.marker_symbol(enabled.name)?,
            *checker.marker_symbol(take.name)?,
        ];
        if selectors[0] == selectors[1] {
            return None;
        }
        let Statement::Block { elements } = ast.statements().get(body).ok()?.payload() else {
            return None;
        };
        let [a, b, c, guard, print, ret] = elements.as_slice() else {
            return None;
        };
        let [a, b, c] = [
            local(checker, *a)?,
            local(checker, *b)?,
            local(checker, *c)?,
        ];
        let roots = [a.0, b.0, c.0];
        if roots
            .iter()
            .enumerate()
            .any(|(i, root)| roots[..i].contains(root) || selectors.contains(root))
        {
            return None;
        }
        let formations = [a.1, b.1, c.1];
        let origins = [a.2, b.2, c.2];
        let resource = checker.typed.symbol_type(a.0)?;
        let UnitTypeKind::Nominal {
            declaration,
            arguments,
        } = checker.typed.types().get(resource)?
        else {
            return None;
        };
        let nominal = checker
            .typed
            .signatures()
            .declaration(*declaration)?
            .nominal()?;
        if !arguments.is_empty()
            || nominal.kind() != NominalKind::Class
            || checker.typed.is_resource_type(resource) != Some(true)
            || checker
                .names
                .index()
                .declarations()
                .get(declaration.index())?
                .source_unit()
                != checker.source_unit
            || roots.iter().zip(formations).any(|(root, formation)| {
                checker.typed.symbol_type(*root) != Some(resource)
                    || !checker.formed_owned_locals.contains(root)
                    || checker
                        .typed
                        .construction(formation)
                        .is_none_or(|row| row.result_type() != resource)
            })
        {
            return None;
        }
        // This bounded site has three real, inert literal-String
        // constructor operands; no provider or side-effectful acquisition
        // expression is admitted by matching only the result type.
        for formation in formations {
            let ctor = checker.typed.construction(formation)?;
            let [argument] = ctor.arguments() else {
                return None;
            };
            let node = ast
                .expressions()
                .get(argument.argument().expression())
                .ok()?;
            if ctor.expression() != formation
                || argument.argument().source_unit() != checker.source_unit
                || argument.parameter_index() != 0
                || argument.evaluation_index() != 0
                || Some(argument.parameter_type())
                    != checker.typed.types().builtin(BuiltinType::String)
                || !matches!(node.payload(), Expression::String { parts, .. } if parts.iter().all(|part| matches!(part,crate::parser::StringPart::Text(_))))
            {
                return None;
            }
        }
        let outer = statement_expr(checker, *guard)?;
        let Expression::If {
            condition: outer_cond,
            then_branch,
            else_branch,
            ..
        } = ast.expressions().get(outer).ok()?.payload()
        else {
            return None;
        };
        // CF-X01 approved 2026-12-27: existing two-column join, plus either
        // an authored empty false arm or one lexical resource with inert
        // String construction and one literal output. It does not transport
        // the false-arm local, admit another sink, or broaden either selector.
        let mut false_local = None;
        let false_arm = else_branch.map(|id| UnitStatementId::new(checker.source_unit, id));
        if let Some(branch) = else_branch {
            let Statement::ControlBody { elements } = ast.statements().get(*branch).ok()?.payload()
            else {
                return None;
            };
            match elements.as_slice() {
                [] => {}
                [binding, printed] => {
                    let (root, formation, origin) = local(checker, *binding)?;
                    if roots.contains(&root)
                        || selectors.contains(&root)
                        || checker.typed.symbol_type(root) != Some(resource)
                        || !checker.formed_owned_locals.contains(&root)
                    {
                        return None;
                    }
                    let ctor = checker.typed.construction(formation)?;
                    let [argument] = ctor.arguments() else {
                        return None;
                    };
                    let node = ast
                        .expressions()
                        .get(argument.argument().expression())
                        .ok()?;
                    if ctor.expression() != formation
                        || ctor.result_type() != resource
                        || argument.argument().source_unit() != checker.source_unit
                        || argument.parameter_index() != 0
                        || argument.evaluation_index() != 0
                        || Some(argument.parameter_type())
                            != checker.typed.types().builtin(BuiltinType::String)
                        || !matches!(node.payload(), Expression::String { parts, .. } if parts.iter().all(|part| matches!(part, crate::parser::StringPart::Text(_))))
                    {
                        return None;
                    }
                    let output = checker.unit_expression(statement_expr(checker, *printed)?);
                    static_output(checker, output.expression())?;
                    let desc = checker.typed.call(output)?;
                    let [mapped] = desc.arguments() else {
                        return None;
                    };
                    if !matches!(desc.target(), UnitCallTarget::External(_))
                        || mapped.argument_index() != 0
                        || mapped.parameter_index() != 0
                        || mapped.mode() != ParameterMode::Borrow
                        || mapped.crosses_thread()
                        || !checker.entered_calls.contains(&output)
                    {
                        return None;
                    }
                    false_local = Some((root, formation, origin, output));
                }
                _ => return None,
            }
        }
        let inner = arm_expression(checker, *then_branch)?;
        let Expression::If {
            condition: inner_cond,
            then_branch,
            else_branch: Some(other),
            ..
        } = ast.expressions().get(inner.expression()).ok()?.payload()
        else {
            return None;
        };
        let arms = [*then_branch, *other];
        let conditions = [
            checker.unit_expression(*outer_cond),
            checker.unit_expression(*inner_cond),
        ];
        for (id, symbol) in conditions.into_iter().zip(selectors) {
            let node = ast.expressions().get(id.expression()).ok()?;
            if !matches!(node.payload(), Expression::Name)
                || checker.reference_symbol(node.span()) != Some(symbol)
                || checker.typed.expression_type(id)
                    != checker.typed.types().builtin(BuiltinType::Boolean)
            {
                return None;
            }
        }
        let output = checker.unit_expression(statement_expr(checker, *print)?);
        let returned = checker.unit_expression(statement_expr(checker, *ret)?);
        if !matches!(
            ast.expressions().get(returned.expression()).ok()?.payload(),
            Expression::Return { value: None, .. }
        ) {
            return None;
        }
        let output_arg = checker.unit_expression(static_output(checker, output.expression())?);
        let typed = checker.typed.call(output)?;
        let [argument] = typed.arguments() else {
            return None;
        };
        if !matches!(typed.target(), UnitCallTarget::External(_))
            || argument.argument_index() != 0
            || argument.parameter_index() != 0
            || argument.mode() != ParameterMode::Borrow
            || argument.crosses_thread()
            || !checker.entered_calls.contains(&output)
        {
            return None;
        }
        let sink_sources = arms.map(|arm| {
            let call = arm_expression(checker, arm)?;
            let UnitCallTarget::Declaration(target) = checker.typed.call(call)?.target() else {
                return None;
            };
            let decl = checker.names.index().declarations().get(target.index())?;
            (decl.id() == target).then_some(decl.source_unit())
        });
        let [Some(a), Some(b)] = sink_sources else {
            return None;
        };
        if a == checker.source_unit || b == checker.source_unit || a == b {
            return None;
        }
        Some(Self {
            callable: crate::type_checking::UnitItemId::new(checker.source_unit, item),
            inner,
            arms,
            returned,
            resource,
            edge: None,
            phase: 0,
            facts_start: 0,
            output_arg,
            row: PreparedGuardedComplementaryResource {
                third: None,
                outer_marker: marker(checker.unit_expression(outer)),
                conditions,
                selectors,
                formations,
                roots,
                origins,
                output,
                false_arm,
                false_local,
            },
        })
    }
    fn validate_scope(&self, checker: &Checker<'_>) -> Option<()> {
        caller(checker, self.callable.item(), self.row.selectors)?;
        let mut loans = checker
            .loans
            .iter()
            .filter(|loan| loan.call() == self.row.output);
        if let Some(loan) = loans.next()
            && (loan.argument() != self.output_arg
                || loan.kind() != LoanKind::Shared
                || loan.target() != &UnitLoanTarget::Temporary(self.output_arg)
                || loans.next().is_some())
        {
            return None;
        }
        if let Some((root, _, _, output)) = self.row.false_local() {
            let arg = checker.unit_expression(static_output(checker, output.expression())?);
            let mut loans = checker.loans.iter().filter(|loan| loan.call() == output);
            if let Some(loan) = loans.next()
                && (loan.argument() != arg
                    || loan.kind() != LoanKind::Shared
                    || loan.target() != &UnitLoanTarget::Temporary(arg)
                    || loans.next().is_some())
            {
                return None;
            }
            if checker.loans.iter().any(|loan| matches!(loan.target(), UnitLoanTarget::Place(place) if place.root() == root)) {
                return None;
            }
        }
        if checker.loans.iter().any(|loan| matches!(loan.target(), UnitLoanTarget::Place(place) if self.row.roots.contains(&place.root()))) {
            return None;
        }
        Some(())
    }
    fn before(
        &mut self,
        checker: &Checker<'_>,
        control: UnitExpressionId,
        incoming: &ValueState,
        states: &[ValueState],
        facts: &[PlannerDropFact],
        deferred: &[UnitOwnershipDeferredFact],
    ) -> Option<()> {
        let [yes, no] = states else { return None };
        if self.phase == 0 && control == self.inner && deferred.is_empty() {
            if !facts.is_empty() {
                return None;
            }
            let [first, peer, second] = incoming.values.as_slice() else {
                return None;
            };
            if !settled(incoming)
                || [first, peer, second]
                    .into_iter()
                    .enumerate()
                    .any(|(i, row)| {
                        row.symbol != self.row.roots[i]
                            || row.origin != self.row.origins[i]
                            || row.declaration != self.row.origins[i]
                            || row.scope_depth != first.scope_depth
                            || row.indexed_generation.is_some()
                    })
            {
                return None;
            }
            let edge = multi::paired_columns(checker, control, self.arms, incoming, states)?;
            let additional = edge.additional.as_ref()?;
            if edge.absent_arm != 0
                || !additional.opposite
                || edge.original_rank != 0
                || additional.rank != 2
                || edge.retained.symbol != first.symbol
                || additional.retained.symbol != second.symbol
                || edge.unaffected.as_slice() != std::slice::from_ref(peer)
            {
                return None;
            }
            // Three distinct user sources, not a same-source or one-sibling route.
            let declarations = checker.names.index().declarations();
            let target_source = |movement: NormalResourceMove| {
                let target = movement.free_declaration()?;
                let row = declarations.get(target.index())?;
                let sig = checker.typed.signatures().declaration(target)?.callable()?;
                (row.id() == target
                    && sig.has_body()
                    && sig.receiver().is_none()
                    && sig.type_parameters().is_empty())
                .then_some(row.source_unit())
            };
            let a = target_source(edge.transferred)?;
            let b = target_source(additional.transfer)?;
            if a == checker.source_unit || b == checker.source_unit || a == b {
                return None;
            }
            self.edge = Some(edge);
        } else if self.phase == 2 && control == self.row.outer() && deferred == [marker(self.inner)]
        {
            let edge = self.edge.as_ref()?;
            let peer = edge.unaffected.first()?;
            let second = &edge.additional.as_ref()?.retained;
            let originals = [&edge.retained, peer, second];
            match self.row.false_local() {
                None if facts.is_empty() => {}
                Some((root, _, origin, output)) => {
                    let arm = self.row.false_arm()?;
                    let argument = static_output(checker, output.expression())?;
                    let literal = checker
                        .parsed
                        .ast()
                        .expressions()
                        .get(argument)
                        .ok()?
                        .span();
                    // The actual borrowed String temporary retires at print return,
                    // before the branch-local resource's lexical retirement. Both
                    // ordinary rows are consumed by Refine; neither is a new carrier.
                    let expected = [
                        PlannerDropFact::new(
                            PlannerDropPoint::CallReturn(output.expression()),
                            PlannerDropTarget::Temporary(argument),
                            literal,
                        ),
                        PlannerDropFact::new(
                            PlannerDropPoint::AfterStatement(arm.statement()),
                            PlannerDropTarget::Named(root),
                            origin,
                        ),
                    ];
                    if facts != expected {
                        return None;
                    }
                }
                _ => return None,
            }
            if !exact(incoming, &originals) || !exact(yes, &[peer]) || !exact(no, &originals) {
                return None;
            }
        } else {
            return None;
        }
        self.phase += 1;
        Some(())
    }
    fn after(
        &mut self,
        control: UnitExpressionId,
        state: &ValueState,
        deferred: &[UnitOwnershipDeferredFact],
    ) -> Option<()> {
        let edge = self.edge.as_ref()?;
        let peer = edge.unaffected.first()?;
        if !exact(state, &[peer]) {
            return None;
        }
        match self.phase {
            1 if control == self.inner && deferred == [marker(self.inner)] => (),
            3 if control == self.row.outer()
                && deferred == [marker(self.inner), self.row.outer_marker] => {}
            _ => return None,
        }
        self.phase += 1;
        Some(())
    }
    fn finish(
        self,
        checker: &Checker<'_>,
        actual: &[PlannerDropFact],
    ) -> Option<PreparedPartialResource> {
        let edge = self.edge?;
        let column = edge.additional?;
        let ranked = [
            (edge.original_rank, &edge.retained),
            (column.rank, &column.retained),
        ];
        let mut order = exit_order::checked_exit_order(
            self.returned.expression(),
            &edge.unaffected,
            &ranked,
            actual,
        )?;
        if order.next() != Some(exit_order::ExitLane::Conditional(column.retained.symbol))
            || !matches!(order.next(), Some(exit_order::ExitLane::Ordinary(_)))
            || order.next() != Some(exit_order::ExitLane::Conditional(edge.retained.symbol))
            || order.next().is_some()
        {
            return None;
        }
        let proof = PreparedPartialResource {
            #[cfg(any(test, feature = "e2-two-source-test-support"))]
            pending_factory: None,
            guarded: Some(self.row),
            callable: self.callable,
            control: self.inner,
            marker: marker(self.inner),
            reinit: None,
            returned: self.returned,
            propagation: None,
            propagation_drops: Vec::new(),
            late_peer_closes: None,
            third_acquisition: None,
            acquisitions: None,
            inter_acquisition_drop: None,
            suffix_errors: None,
            early: None,
            absent_arm: 0,
            additional: Some(PreparedResourceColumn {
                root: column.retained.symbol,
                original: column.retained.origin,
                resource: column.resource,
                call: column.transfer.call,
                argument: column.transfer.argument,
                callee: column.transfer.target,
                propagation: None,
                error_drop: None,
                rank: 0,
                split: None,
                opposite: true,
            }),
            root: edge.retained.symbol,
            original: edge.retained.origin,
            resource: self.resource,
            call: edge.transferred.call,
            argument: edge.transferred.argument,
            callee: edge.transferred.target,
            preceding: 2,
            ordinary: actual
                .iter()
                .map(|fact| fact.into_unit(checker.source_unit))
                .collect(),
        };
        proof.validates(self.inner, checker.typed).then_some(proof)
    }
}

impl Preparation {
    pub(in super::super) fn begin_guarded(
        &mut self,
        checker: &Checker<'_>,
        item: ItemId,
        _body: StatementId,
    ) {
        // Nominate once in this source. This closed lane authorizes only
        // one claimant, so no per-candidate scan of the full declaration,
        // move, loan or cleanup tables is needed.
        if !self.guarded_indexed {
            self.guarded_indexed = true;
            self.guarded_third_pending = triple_probe::Watch::nominate(checker).map(Box::new);
            let ast = checker.parsed.ast();
            let mut candidates = checker.parsed.roots().iter().filter_map(|&item| {
                let Item::Function {
                    form:
                        FunctionForm::Explicit {
                            body: FunctionBody::Block(body),
                            ..
                        },
                    ..
                } = ast.items().get(item).ok()?.payload()
                else {
                    return None;
                };
                Watch::recognize(checker, item, *body)
            });
            if let Some(watch) = candidates.next()
                && candidates.next().is_none()
                && watch.validate_scope(checker).is_some()
            {
                self.guarded_pending = Some(Box::new(watch));
            }
        }
        self.guarded_third_watch = self
            .guarded_third_pending
            .take_if(|watch| watch.callable() == item);
        self.guarded_watch = self
            .guarded_pending
            .take_if(|watch| watch.callable.item() == item);
    }
    pub(in super::super) fn observe_guarded_before(
        &mut self,
        checker: &Checker<'_>,
        id: ExpressionId,
        reaches: (bool, bool),
        (incoming, states): (&ValueState, &[ValueState]),
        (facts, deferred): (&[PlannerDropFact], &[UnitOwnershipDeferredFact]),
    ) {
        if let Some(watch) = self.guarded_third_watch.as_mut()
            && !watch.observe_before(checker, id, reaches, (incoming, states), (facts, deferred))
        {
            self.guarded_third_watch = None;
        }
        if let Some(watch) = self.guarded_watch.as_mut()
            && (reaches != (true, true)
                || watch
                    .before(
                        checker,
                        checker.unit_expression(id),
                        incoming,
                        states,
                        facts,
                        deferred,
                    )
                    .is_none())
        {
            self.guarded_watch = None;
        }
    }
    pub(in super::super) fn observe_guarded_after(
        &mut self,
        checker: &Checker<'_>,
        id: ExpressionId,
        state: &ValueState,
        deferred: &[UnitOwnershipDeferredFact],
    ) {
        if let Some(watch) = self.guarded_third_watch.as_mut()
            && !watch.observe_after(checker, id, state, deferred)
        {
            self.guarded_third_watch = None;
        }
        if let Some(watch) = self.guarded_watch.as_mut()
            && watch
                .after(checker.unit_expression(id), state, deferred)
                .is_none()
        {
            self.guarded_watch = None;
        }
    }
    pub(in super::super) fn take_guarded_return(
        &mut self,
        checker: &Checker<'_>,
        id: ExpressionId,
        state: &ValueState,
        facts: &[PlannerDropFact],
        deferred: &[UnitOwnershipDeferredFact],
    ) -> Option<Watch> {
        let mut watch = self.guarded_watch.take()?;
        let peer = watch.edge.as_ref()?.unaffected.first()?;
        if watch.phase != 4
            || watch.returned != checker.unit_expression(id)
            || deferred != [marker(watch.inner), watch.row.outer_marker]
            || !exact(state, &[peer])
        {
            return None;
        }
        // No earlier caller-side destruction of these three original owners.
        if facts.iter().any(|fact|matches!(fact.target(),PlannerDropTarget::Named(root) if watch.row.roots.contains(&root))) {return None}
        watch.facts_start = facts.len();
        Some(*watch)
    }
    pub(in super::super) fn seal_guarded_return(
        &mut self,
        checker: &Checker<'_>,
        watch: Watch,
        state: &ValueState,
        facts: &[PlannerDropFact],
    ) {
        if !exact(state, &[]) || !self.completed.is_empty() || !self.loop_receipts.is_empty() {
            return;
        }
        let Some(actual) = facts.get(watch.facts_start..) else {
            return;
        };
        let control = watch.inner;
        if let Some(proof) = watch.finish(checker, actual) {
            self.completed.insert(control, proof);
        }
    }
}
