//! Private planner lane replay and a sink before ordinary flat drop deduplication.
use super::{owner_cleanup::OwnerTeardown, *};
use crate::ownership_checking::{UnitDropPoint, UnitDropTarget};

/// Holds both authenticated terminal lanes together across the planner boundary.
#[derive(Debug, PartialEq, Eq)]
#[repr(transparent)]
pub(in crate::ownership_checking::compilation_unit) struct TerminalPlanPair(Box<[Plan; 2]>);

impl TerminalPlanPair {
    pub(in crate::ownership_checking::compilation_unit) fn into_boxed(self) -> Box<[Plan; 2]> {
        self.0
    }
}

#[derive(Clone, Copy)]
pub(super) struct Site {
    scope: UnitStatementId,
    tail: [StatementId; 3],
    pub(super) split: UnitExpressionId,
    pub(super) call: UnitExpressionId,
    pub(super) provider: UnitStatementId,
    pub(super) base: UnitSymbolId,
    pub(super) slots: [UnitSymbolId; 2],
    pub(super) outer: UnitSymbolId,
    pub(super) wrapper: UnitExpressionId,
    pub(super) formations: [[ExpressionId; 2]; 2],
}

pub(super) struct Lane {
    site: Site,
    side: usize,
    selected: bool,
    moved: Vec<(UnitSymbolId, ExpressionId, OwnedValue)>,
    entered: Option<OwnedValue>,
    exhausted: Option<OwnedValue>,
    steps: Vec<UnitDropFact>,
}

impl Lane {
    pub(super) fn new(site: Site, side: usize) -> Self {
        Self {
            site,
            side,
            selected: false,
            moved: Vec::new(),
            entered: None,
            exhausted: None,
            steps: Vec::new(),
        }
    }

    fn from_actual_edge(site: Site, side: usize, state: &ValueState) -> Option<Self> {
        let expected = *site.formations.get(side)?;
        if state.position(site.base).is_some()
            || state.closures.contains_key(&site.base)
            || site
                .slots
                .into_iter()
                .zip(expected)
                .any(|(slot, formation)| {
                    state.position(slot).is_none() || state.closures.get(&slot) != Some(&formation)
                })
            || state.this.is_some()
            || state.lambda.is_some()
            || !state.iterations.is_empty()
            || !state.replacements.is_empty()
            || !state.pending_loans.is_empty()
            || !state.pending_borrows.is_empty()
            || !state.pending_capture_borrows.is_empty()
            || !state.pending_temporaries.is_empty()
        {
            return None;
        }
        let mut lane = Self::new(site, side);
        lane.selected = true;
        Some(lane)
    }

    pub(super) fn moved(
        &mut self,
        wrapper: ExpressionId,
        symbol: UnitSymbolId,
        child: Option<ExpressionId>,
        value: Option<&OwnedValue>,
        state: &ValueState,
    ) {
        if self.selected
            && self.site.wrapper.expression() == wrapper
            && let (Some(child), Some(value)) = (child, value)
            && self.site.slots.contains(&symbol)
            && state.position(symbol).is_none()
            && !state.closures.contains_key(&symbol)
        {
            self.moved.push((symbol, child, value.clone()));
        }
    }

    pub(super) fn provider(&mut self, statement: UnitStatementId, exit: bool, state: &ValueState) {
        if !self.selected
            || statement != self.site.provider
            || state.closures.get(&self.site.outer) != Some(&self.site.wrapper.expression())
        {
            return;
        }
        let Some(index) = state.position(self.site.outer) else {
            return;
        };
        let target = if exit {
            &mut self.exhausted
        } else {
            &mut self.entered
        };
        assert!(target.replace(state.values[index].clone()).is_none());
    }

    pub(super) fn record(
        &mut self,
        point: PlannerDropPoint,
        target: &OwnerTeardown,
        fact: UnitDropFact,
    ) {
        if self.exhausted.is_some()
            && point == PlannerDropPoint::CallReturn(self.site.call.expression())
            && matches!(target, OwnerTeardown::Captured { wrapper, .. } | OwnerTeardown::Named { _closure: Some(wrapper), .. } if *wrapper == self.site.wrapper.expression())
        {
            self.steps.push(fact);
        }
    }

    pub(super) fn finish(self) -> Option<Plan> {
        let [f, g] = self.moved.as_slice() else {
            return None;
        };
        let [g_drop, f_drop, outer] = self.steps.as_slice() else {
            return None;
        };
        let captured = |symbol| UnitDropTarget::Captured {
            closure: self.site.wrapper,
            source: UnitClosureCaptureSource::Symbol(symbol),
        };
        if self.entered.is_none()
            || self.entered != self.exhausted
            || [f.0, g.0] != self.site.slots
            || [f.1, g.1] != self.site.formations[self.side]
            || g_drop.target() != captured(g.0)
            || f_drop.target() != captured(f.0)
            || outer.target() != UnitDropTarget::Named(self.site.outer)
            || self
                .steps
                .iter()
                .any(|row| row.point() != UnitDropPoint::CallReturn(self.site.call))
        {
            return None;
        }
        Some(Plan {
            split: self.site.split,
            call: self.site.call,
            side: self.side,
            scope: self.site.scope,
            provider: self.site.provider,
            wrapper: self.site.wrapper,
            slots: self.site.slots,
            members: [f.1, g.1].map(|id| UnitExpressionId::new(self.site.split.source_unit(), id)),
            steps: [*g_drop, *f_drop, *outer],
        })
    }
}

/// Opaque result of an exact planner lane. Only the owning analysis can produce it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Plan {
    scope: UnitStatementId,
    provider: UnitStatementId,
    wrapper: UnitExpressionId,
    slots: [UnitSymbolId; 2],
    pub(super) split: UnitExpressionId,
    pub(super) call: UnitExpressionId,
    pub(super) side: usize,
    pub(super) members: [UnitExpressionId; 2],
    pub(super) steps: [UnitDropFact; 3],
}

impl Plan {
    /// Exact enclosing lexical scope.
    pub fn scope(&self) -> UnitStatementId {
        self.scope
    }

    /// Exact control producing the two alternatives.
    pub fn split(&self) -> UnitExpressionId {
        self.split
    }
    /// Validate that this receipt belongs to the consumer's source-qualified physical lane.
    pub fn authorizes(
        &self,
        key: (
            usize,
            UnitExpressionId,
            UnitExpressionId,
            UnitStatementId,
            UnitExpressionId,
        ),
        members: [UnitExpressionId; 2],
        slots: [UnitSymbolId; 2],
        outer: UnitSymbolId,
    ) -> bool {
        let (side, split, call, provider, wrapper) = key;
        (side, split, call, provider, wrapper)
            == (
                self.side,
                self.split,
                self.call,
                self.provider,
                self.wrapper,
            )
            && members == self.members
            && slots == self.slots
            && self.steps[2].target() == UnitDropTarget::Named(outer)
    }
}

pub(super) fn exact_site(checker: &Checker<'_>, root: ItemId) -> Option<Site> {
    use crate::parser::{AssignmentOperator, VariableKind};
    let ast = checker.parsed.ast();
    let body_elements = |id| match ast.statements().get(id).ok()?.payload() {
        Statement::Block { elements } | Statement::ControlBody { elements } => {
            Some(elements.as_slice())
        }
        _ => None,
    };
    let expr = |id| ast.expressions().get(id).ok();
    let stmt = |id| ast.statements().get(id).ok().map(|n| n.payload());
    let leaf = |id| match stmt(id)? {
        Statement::Expression { expression } => Some(*expression),
        _ => None,
    };
    let name = |id| {
        let node = expr(id)?;
        matches!(node.payload(), Expression::Name).then(|| checker.reference_symbol(node.span()))?
    };
    let binding = |id, expected| {
        let Statement::LocalVariable { declaration } = stmt(id)? else {
            return None;
        };
        let Item::Variable {
            name,
            kind,
            initializer,
            ..
        } = ast.items().get(*declaration).ok()?.payload()
        else {
            return None;
        };
        (*kind == expected).then_some((*checker.marker_symbol(*name)?, *initializer))
    };
    let Item::Function { form, .. } = ast.items().get(root).ok()?.payload() else {
        return None;
    };
    let root_body = match form {
        FunctionForm::ImplicitUnitBlock(body)
        | FunctionForm::Explicit {
            body: FunctionBody::Block(body),
            ..
        } => *body,
        _ => return None,
    };
    let &[base, f, g, split, outer_site, provider, terminal] = body_elements(root_body)? else {
        return None;
    };
    let (base, initial) = binding(base, VariableKind::Var)?;
    let (f, thin_f) = binding(f, VariableKind::Var)?;
    let (g, thin_g) = binding(g, VariableKind::Var)?;
    let (outer, wrapper) = binding(outer_site, VariableKind::Var)?;
    let (_, call) = binding(terminal, VariableKind::Val)?;
    let split = leaf(split)?;
    let Expression::If {
        condition,
        then_branch,
        else_branch: Some(else_branch),
        ..
    } = expr(split)?.payload()
    else {
        return None;
    };
    name(*condition)?;
    let Expression::Call {
        callee, arguments, ..
    } = expr(call)?.payload()
    else {
        return None;
    };
    if name(*callee)? != outer
        || !arguments.is_empty()
        || checker
            .typed
            .expression_type(checker.unit_expression(call))?
            != checker.typed.types().builtin(BuiltinType::Unit)?
    {
        return None;
    }
    let Statement::For { source, body, .. } = stmt(provider)? else {
        return None;
    };
    name(*source)?;
    if !body_elements(*body)?.is_empty() {
        return None;
    }
    let moved = |lambda, expected: &[UnitSymbolId]| {
        matches!(
            expr(lambda).map(|n| n.payload()),
            Some(Expression::Lambda { .. })
        ) && checker.captures_of(lambda).count() == expected.len()
            && checker
                .captures_of(lambda)
                .zip(expected)
                .all(|(field, root)| {
                    field.source() == UnitClosureCaptureSource::Symbol(*root)
                        && field.mode() == ClosureCaptureMode::Owned
                        && field.effect() == ClosureCaptureEffect::Move
                })
    };
    let arm = |body, slot| {
        let &[set] = body_elements(body)? else {
            return None;
        };
        let Expression::Assignment {
            operator: AssignmentOperator::Assign,
            target,
            value,
            ..
        } = expr(leaf(set)?)?.payload()
        else {
            return None;
        };
        (name(*target)? == slot && moved(*value, &[base])).then_some(*value)
    };
    let [selected_f, selected_g] = [arm(*then_branch, f)?, arm(*else_branch, g)?];
    let mut roots = checker.captures_of(initial);
    let UnitClosureCaptureSource::Symbol(owned_root) = roots.next()?.source() else {
        return None;
    };
    if !moved(initial, &[owned_root])
        || !moved(thin_f, &[])
        || !moved(thin_g, &[])
        || !moved(wrapper, &[f, g])
    {
        return None;
    }
    Some(Site {
        scope: UnitStatementId::new(checker.source_unit, root_body),
        tail: [outer_site, provider, terminal],
        split: checker.unit_expression(split),
        call: checker.unit_expression(call),
        provider: UnitStatementId::new(checker.source_unit, provider),
        base,
        slots: [f, g],
        outer,
        wrapper: checker.unit_expression(wrapper),
        formations: [[selected_f, thin_g], [thin_f, selected_g]],
    })
}

impl Site {
    pub(super) fn is_split(self, split: ExpressionId) -> bool {
        self.split.expression() == split
    }
}

impl DropPlanner<'_, '_> {
    pub(super) fn plan_alternative_terminal_tail(&mut self, site: Site, inputs: &[ValueState]) {
        let [left, right] = inputs else {
            return;
        };
        if self.scope_depth != 1 || !self.loop_boundaries.is_empty() {
            return;
        }
        let mut run = |side, input: &ValueState| -> Option<Plan> {
            let lane = Lane::from_actual_edge(site, side, input)?;
            // Only execute the three tokens from the actual enclosing lexical block.
            // Liveness is immutable and shared with the ordinary traversal.
            let liveness = self.liveness.share();
            let mut replay = DropPlanner::with_indices(self.checker, liveness, Some(self));
            replay.scope_depth = self.scope_depth;
            replay.owner_observation_enabled = false;
            replay.alternative_terminal = Some(lane);
            replay.binding_depths.extend(
                input
                    .values
                    .iter()
                    .map(|value| (value.symbol, value.scope_depth)),
            );
            let mut state = input.clone();
            for statement in site.tail {
                if !replay.statement(statement, &mut state).ok()? {
                    return None;
                }
            }
            if [site.outer, site.slots[0], site.slots[1], site.base]
                .into_iter()
                .any(|symbol| {
                    state.position(symbol).is_some() || state.closures.contains_key(&symbol)
                })
                || !replay.resource_deferred.is_empty()
                || replay.facts.len() != 3
                || replay
                    .facts
                    .iter()
                    .any(|row| row.point() != PlannerDropPoint::CallReturn(site.call.expression()))
            {
                return None;
            }
            let plans = replay.iteration_plans().ok()?;
            let [provider] = plans.as_slice() else {
                return None;
            };
            use crate::ownership_checking::UnitIterationCleanupAction as Action;
            use crate::ownership_checking::UnitIterationExitKind as Exit;
            if provider.descriptor().statement() != site.provider
                || provider.descriptor().provider()
                    != crate::type_checking::IterationProvider::Sequential(
                        crate::type_checking::SequentialContainerKind::List,
                    )
                || *provider.descriptor().binding()
                    != crate::type_checking::UnitSequentialIterationBinding::Discard
                || provider.source_access()
                    != crate::ownership_checking::UnitIterationSourceAccess::Shared
                || !matches!(provider.source(), Some(crate::ownership_checking::UnitLoanTarget::Place(place)) if place.is_root())
            {
                return None;
            }
            let [fall, exit] = provider.exits() else {
                return None;
            };
            if fall.kind() != Exit::Fallthrough
                || exit.kind() != Exit::Exhaustion
                || fall.actions() != [Action::EndElement(site.provider)]
                || exit.actions()
                    != [
                        Action::FinishProvider(site.provider),
                        Action::EndSource(site.provider),
                    ]
            {
                return None;
            }
            replay.alternative_terminal.take()?.finish()
        };
        if let (Some(left), Some(right)) = (run(0, left), run(1, right)) {
            self.alternative_terminals
                .push(TerminalPlanPair(Box::new([left, right])));
        }
    }
}
