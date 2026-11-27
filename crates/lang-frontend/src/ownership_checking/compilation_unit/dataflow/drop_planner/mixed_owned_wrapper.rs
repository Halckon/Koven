//! A source-qualified candidate for one closed mixed-layout wrapper continuation.
use super::*;
use crate::{
    name_resolution::{DeclarationId, UnitReferenceTarget},
    ownership_checking::{ClosureCaptureEffect, ClosureCaptureMode, UnitClosureCaptureSource},
    parser::VariableKind,
    type_checking::{CallableResultSource, UnitCallTarget},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Site {
    pub(super) scope: StatementId,
    pub(super) statements: [StatementId; 4],
    pub(super) list: ExpressionId,
    pub(super) root: UnitSymbolId,
    pub(super) split: ExpressionId,
    pub(super) condition: ExpressionId,
    pub(super) formation: ExpressionId,
    pub(super) factory: ExpressionId,
    pub(super) factory_target: DeclarationId,
    pub(super) child: UnitSymbolId,
    pub(super) wrapper: ExpressionId,
    pub(super) holder: UnitSymbolId,
    pub(super) terminal: ExpressionId,
}

impl Site {
    pub(super) fn recognize(
        checker: &Checker<'_>,
        scope: StatementId,
        elements: &[StatementId],
    ) -> Option<Self> {
        let &[list_stmt, child_stmt, wrapper_stmt, terminal_stmt] = elements else {
            return None;
        };
        Self::recognize_producers(
            checker,
            scope,
            [list_stmt, child_stmt, wrapper_stmt, terminal_stmt],
            None,
        )
    }

    fn recognize_producers(
        checker: &Checker<'_>,
        scope: StatementId,
        [list_stmt, child_stmt, wrapper_stmt, terminal_stmt]: [StatementId; 4],
        replacement: Option<(UnitSymbolId, crate::source::Span)>,
    ) -> Option<Self> {
        let ast = checker.parsed.ast();
        let expr = |id| ast.expressions().get(id).ok();
        let stmt = |id| ast.statements().get(id).ok().map(|node| node.payload());
        let local = |id| {
            let Statement::LocalVariable { declaration } = stmt(id)? else {
                return None;
            };
            let Item::Variable {
                kind: VariableKind::Val,
                name,
                initializer,
                ..
            } = ast.items().get(*declaration).ok()?.payload()
            else {
                return None;
            };
            Some((*checker.marker_symbol(*name)?, *initializer))
        };
        let name = |id| {
            let node = expr(id)?;
            matches!(node.payload(), Expression::Name)
                .then(|| (checker.reference_symbol(node.span()), node.span()))
        };
        let (root, list) = local(list_stmt)?;
        let (child, split) = local(child_stmt)?;
        let (holder, wrapper) = local(wrapper_stmt)?;
        let (_, terminal) = local(terminal_stmt)?;
        if [root, child, holder]
            .iter()
            .any(|&symbol| !checker.is_move_only_variable(symbol))
            || root == child
            || root == holder
            || child == holder
        {
            return None;
        }
        let qual = |id| checker.unit_expression(id);
        if !checker.typed.expression_falls_through(qual(list))? {
            return None;
        }
        let Expression::If {
            condition,
            then_branch,
            else_branch: Some(other),
            ..
        } = expr(split)?.payload()
        else {
            return None;
        };
        let condition = *condition;
        let (Some(_), _) = name(condition)? else {
            return None;
        };
        if checker
            .typed
            .types()
            .get(checker.typed.expression_type(qual(condition))?)
            != Some(&UnitTypeKind::Builtin(BuiltinType::Boolean))
        {
            return None;
        }
        let tail = |id| {
            let node = match stmt(id)? {
                Statement::Block { elements } | Statement::ControlBody { elements } => {
                    let [one] = elements.as_slice() else {
                        return None;
                    };
                    stmt(*one)?
                }
                other => other,
            };
            let Statement::Expression { expression } = node else {
                return None;
            };
            let mut id = *expression;
            while let Expression::Group { expression } = expr(id)?.payload() {
                id = *expression;
            }
            Some(id)
        };
        let [formation, factory] = [tail(*then_branch)?, tail(*other)?];
        let child_type = checker.typed.expression_type(qual(split))?;
        if [formation, factory].into_iter().any(|id| {
            checker.typed.expression_type(qual(id)) != Some(child_type)
                || checker.typed.expression_falls_through(qual(id)) != Some(true)
        }) {
            return None;
        }
        let desc = checker.typed.call(qual(factory))?;
        let UnitCallTarget::Declaration(factory_target) = desc.target() else {
            return None;
        };
        if desc.aborts()
            || desc.receiver().is_some()
            || !desc.arguments().is_empty()
            || !desc.instance().type_arguments().is_empty()
            || desc.result_source() != CallableResultSource::Owned
        {
            return None;
        }
        let owned_slot = |lambda, source| {
            let Expression::Lambda { parameters, .. } = expr(lambda)?.payload() else {
                return None;
            };
            if !parameters.is_empty() {
                return None;
            }
            let mut captures = checker.captures_of(lambda);
            let field = captures.next()?;
            (captures.next().is_none()
                && field.source() == UnitClosureCaptureSource::Symbol(source)
                && field.mode() == ClosureCaptureMode::Owned
                && field.effect() == ClosureCaptureEffect::Move)
                .then_some(field.reference_span())
        };
        owned_slot(formation, root)?;
        let child_use = owned_slot(wrapper, child)?;
        let Expression::Call {
            callee, arguments, ..
        } = expr(terminal)?.payload()
        else {
            return None;
        };
        let (Some(actual_holder), holder_use) = name(*callee)? else {
            return None;
        };
        let desc = checker.typed.call(qual(terminal))?;
        if actual_holder != replacement.map_or(holder, |(symbol, _)| symbol)
            || !arguments.is_empty()
            || desc.target() != UnitCallTarget::FunctionValue
            || desc.aborts()
            || desc.receiver().is_some()
            || checker.typed.types().get(desc.return_type())
                != Some(&UnitTypeKind::Builtin(BuiltinType::Unit))
        {
            return None;
        }
        let Expression::Lambda { body, .. } = expr(wrapper)?.payload() else {
            return None;
        };
        let Statement::LambdaBody { elements } = stmt(*body)? else {
            return None;
        };
        let [use_child] = elements.as_slice() else {
            return None;
        };
        let (_, inner_call) = local(*use_child)?;
        let Expression::Call {
            callee: read_child,
            arguments: inner_args,
            ..
        } = expr(inner_call)?.payload()
        else {
            return None;
        };
        let inner = checker.typed.call(qual(inner_call))?;
        if name(*read_child)? != (Some(child), child_use)
            || !inner_args.is_empty()
            || inner.target() != UnitCallTarget::FunctionValue
            || inner.aborts()
            || inner.receiver().is_some()
            || checker.typed.types().get(inner.return_type())
                != Some(&UnitTypeKind::Builtin(BuiltinType::Unit))
        {
            return None;
        }
        let units = checker.names.index().source_units();
        let key = units[checker.source_unit.index()].key();
        let root_span = ast.statements().get(scope).ok()?.span();
        let refs = checker.names.references();
        let start = refs.partition_point(|r| {
            let candidate = units[r.source_unit().index()].key();
            candidate < key || (candidate == key && r.span().start() < root_span.start())
        });
        let mut seen = [false; 2];
        for r in refs[start..].iter().take_while(|r| {
            r.source_unit() == checker.source_unit && r.span().start() < root_span.end()
        }) {
            match r.target() {
                UnitReferenceTarget::Symbol(s) if *s == child => {
                    if seen[0] || r.span() != child_use {
                        return None;
                    }
                    seen[0] = true;
                }
                UnitReferenceTarget::Symbol(s) if *s == holder => {
                    if seen[1]
                        || r.span() != replacement.map_or(holder_use, |(_, use_span)| use_span)
                    {
                        return None;
                    }
                    seen[1] = true;
                }
                UnitReferenceTarget::Symbols(s) if s.contains(&child) || s.contains(&holder) => {
                    return None;
                }
                _ => {}
            }
        }
        if seen != [true, true] {
            return None;
        }
        // Only a fully matched structural candidate can trigger the Unit index.
        if !checker.indexed_list_forms()?.contains_key(&qual(list)) {
            return None;
        }
        Some(Self {
            scope,
            statements: [list_stmt, child_stmt, wrapper_stmt, terminal_stmt],
            list,
            root,
            split,
            condition,
            formation,
            factory,
            factory_target,
            child,
            wrapper,
            holder,
            terminal,
        })
    }
}

// Separate closed named-provider Break producer.
pub(in crate::ownership_checking::compilation_unit) mod mixed_break_site;

/// One in-flight ordinary planner traversal. The final factory return proof is
/// necessarily checked later, once unit-wide callable provenance has closed.
pub(super) struct Transaction {
    site: Site,
    start: usize,
    list_complete: bool,
    list_value: Option<OwnedValue>,
    list_captured: bool,
    factory_complete: bool,
    arm_completed: [bool; 2],
    child_value: Option<OwnedValue>,
    child_captured: bool,
    holder_value: Option<OwnedValue>,
    invoked: bool,
    poisoned: bool,
}

#[derive(Debug, PartialEq, Eq)]
pub(in crate::ownership_checking::compilation_unit::dataflow) struct Completed {
    pub(super) site: Site,
    pub(super) source_unit: crate::name_resolution::SourceUnitId,
    pub(super) drops: [UnitDropFact; 3],
}

impl Transaction {
    pub(super) fn completed_break_prefix(&self) -> bool {
        !self.poisoned
            && self.list_complete
            && self.list_captured
            && self.factory_complete
            && self.arm_completed == [true; 2]
            && self.child_captured
            && self.invoked
            && self.list_value.is_some()
            && self.child_value.is_some()
            && self.holder_value.is_some()
    }

    pub(super) fn new(site: Site, start: usize) -> Self {
        Self {
            site,
            start,
            list_complete: false,
            list_value: None,
            list_captured: false,
            factory_complete: false,
            arm_completed: [false; 2],
            child_value: None,
            child_captured: false,
            holder_value: None,
            invoked: false,
            poisoned: false,
        }
    }

    pub(super) fn scope(&self) -> StatementId {
        self.site.scope
    }

    pub(super) fn completed_expression(
        &mut self,
        id: ExpressionId,
        usage: DropExpressionUse,
        continues: bool,
    ) {
        if id == self.site.list {
            self.poisoned |=
                self.list_complete || !continues || usage != DropExpressionUse::Consume;
            self.list_complete = true;
        } else if id == self.site.factory {
            self.poisoned |=
                self.factory_complete || !continues || usage != DropExpressionUse::Consume;
            self.factory_complete = true;
        } else if id == self.site.terminal {
            self.poisoned |= self.invoked || !continues || self.holder_value.is_none();
            self.invoked = true;
        }
    }

    pub(super) fn bound(
        &mut self,
        id: StatementId,
        initializer: ExpressionId,
        symbol: UnitSymbolId,
        state: &ValueState,
    ) {
        let Some(value) = state
            .position(symbol)
            .and_then(|index| state.values.get(index))
        else {
            return;
        };
        let site = self.site;
        if id == site.statements[0] {
            self.poisoned |= !self.list_complete
                || initializer != site.list
                || symbol != site.root
                || self.list_value.replace(value.clone()).is_some();
        } else if id == site.statements[1] {
            self.poisoned |= self.arm_completed != [true; 2]
                || initializer != site.split
                || symbol != site.child
                || self.child_value.replace(value.clone()).is_some();
        } else if id == site.statements[2] {
            self.poisoned |= !self.child_captured
                || initializer != site.wrapper
                || symbol != site.holder
                || self.holder_value.replace(value.clone()).is_some();
        }
    }

    pub(super) fn captured(
        &mut self,
        expression: ExpressionId,
        slot: usize,
        symbol: UnitSymbolId,
        value: Option<&OwnedValue>,
    ) {
        let site = self.site;
        if expression == site.formation {
            self.poisoned |= self.list_captured
                || slot != 0
                || symbol != site.root
                || value.is_none()
                || value != self.list_value.as_ref();
            self.list_captured = true;
        } else if expression == site.wrapper {
            self.poisoned |= self.child_captured
                || slot != 0
                || symbol != site.child
                || value.is_none()
                || value != self.child_value.as_ref();
            self.child_captured = true;
        }
    }

    pub(super) fn arm(
        &mut self,
        split: ExpressionId,
        side: usize,
        completed_tail: Option<ExpressionId>,
        state: &ValueState,
        parsed: &crate::parser::ParsedFile,
    ) {
        if split != self.site.split {
            return;
        }
        let Some(expected) = [self.site.formation, self.site.factory].get(side).copied() else {
            self.poisoned = true;
            return;
        };
        let mut tail = completed_tail;
        while let Some(Expression::Group { expression }) = tail.and_then(|id| {
            parsed
                .ast()
                .expressions()
                .get(id)
                .ok()
                .map(|node| node.payload())
        }) {
            tail = Some(*expression);
        }
        self.poisoned |= self.arm_completed[side]
            || tail != Some(expected)
            || state.position(self.site.root).is_some()
            || state.position(self.site.child).is_some()
            || if side == 0 {
                !self.list_captured
            } else {
                !self.factory_complete
            };
        self.arm_completed[side] = true;
    }

    pub(super) fn finish(
        self,
        checker: &Checker<'_>,
        facts: &[PlannerDropFact],
    ) -> Option<Completed> {
        if self.poisoned || self.arm_completed != [true; 2] || !self.child_captured || !self.invoked
        {
            return None;
        }
        let list = self.list_value?;
        let holder = self.holder_value?;
        let [a, b, c] = facts.get(self.start..)? else {
            return None;
        };
        let qualify = |fact: &PlannerDropFact| fact.into_unit(checker.source_unit);
        let drops = [qualify(a), qualify(b), qualify(c)];
        use crate::ownership_checking::{UnitDropPoint, UnitDropTarget};
        let scope = UnitDropPoint::AfterStatement(UnitStatementId::new(
            checker.source_unit,
            self.site.scope,
        ));
        let (split, wrapper) = (
            checker.unit_expression(self.site.split),
            checker.unit_expression(self.site.wrapper),
        );
        if drops[0].point()
            != (UnitDropPoint::BranchExit {
                control: split,
                branch: 1,
            })
            || drops[0].target() != UnitDropTarget::Named(self.site.root)
            || drops[0].value_origin() != list.origin
            || drops[1].point() != scope
            || drops[1].target()
                != (UnitDropTarget::Captured {
                    closure: wrapper,
                    source: UnitClosureCaptureSource::Symbol(self.site.child),
                })
            || drops[2].point() != scope
            || drops[2].target() != UnitDropTarget::Named(self.site.holder)
            || drops[2].value_origin() != holder.origin
        {
            return None;
        }
        Some(Completed {
            site: self.site,
            source_unit: checker.source_unit,
            drops,
        })
    }
}

pub(in crate::ownership_checking::compilation_unit) type Receipts =
    BTreeMap<UnitStatementId, crate::ownership_checking::UnitMixedOwnedWrapper>;

impl Completed {
    pub(in crate::ownership_checking::compilation_unit::dataflow) fn origins(
        &self,
    ) -> [UnitExpressionId; 2] {
        [self.site.factory, self.site.formation]
            .map(|id| UnitExpressionId::new(self.source_unit, id))
    }
}

/// Planner normal-lane events are not sufficient without whole-Unit callable proof.
pub(in crate::ownership_checking::compilation_unit::dataflow) fn seal(
    candidates: Vec<Completed>,
    (facts, typed): (
        &crate::ownership_checking::callable_provenance::UnitCallableFacts,
        &crate::type_checking::CompilationUnitTypes,
    ),
    healthy: bool,
    origins: &BTreeMap<UnitExpressionId, Option<crate::ownership_checking::UnitCallableOrigin>>,
) -> Receipts {
    use crate::ownership_checking::UnitMixedOwnedWrapper;
    if candidates.is_empty() || !healthy || !typed.has_valid_type_facts() {
        return BTreeMap::new();
    }
    let mut out = BTreeMap::new();
    for candidate in candidates {
        let site = candidate.site;
        let q = |id| UnitExpressionId::new(candidate.source_unit, id);
        let stmt = |id| UnitStatementId::new(candidate.source_unit, id);
        let Some(returned) = qualified_variants(site, candidate.source_unit, facts, typed, origins)
        else {
            continue;
        };
        let scope = stmt(site.scope);
        let plan = UnitMixedOwnedWrapper {
            scope,
            statements: site.statements.map(stmt),
            selection: q(site.split),
            condition: q(site.condition),
            producers: [q(site.formation), q(site.factory)],
            factory: (site.factory_target, returned),
            wrapper: q(site.wrapper),
            call: q(site.terminal),
            bindings: [site.root, site.child, site.holder],
            drops: candidate.drops,
        };
        if out.insert(scope, plan).is_some() {
            return BTreeMap::new();
        }
    }
    out
}

/// Independently authenticate the actual same-source literal and completed direct
/// factory against the whole-Unit callable evidence, not against a drop scope.
fn qualified_variants(
    site: Site,
    source_unit: crate::name_resolution::SourceUnitId,
    facts: &crate::ownership_checking::callable_provenance::UnitCallableFacts,
    typed: &crate::type_checking::CompilationUnitTypes,
    origins: &BTreeMap<UnitExpressionId, Option<crate::ownership_checking::UnitCallableOrigin>>,
) -> Option<UnitExpressionId> {
    use crate::{
        ownership_checking::{UnitCallableOrigin, UnitPointerCallableReturnOrigin},
        type_checking::UnitCallableTarget,
    };
    let qualify = |expression| UnitExpressionId::new(source_unit, expression);
    let target = UnitCallableTarget::Declaration(site.factory_target);
    let index = facts
        .returns
        .partition_point(|summary| summary.target() < target);
    let summary = facts
        .returns
        .get(index)
        .filter(|summary| summary.target() == target)?;
    let UnitPointerCallableReturnOrigin::Lambda(returned) = summary.origin() else {
        return None;
    };
    (typed.expression_type(qualify(site.factory)) == Some(summary.function_type())
        && origins.get(&qualify(site.factory))
            == Some(&Some(UnitCallableOrigin::FactoryResult(qualify(
                site.factory,
            ))))
        && origins.get(&qualify(site.formation))
            == Some(&Some(UnitCallableOrigin::Lambda(qualify(site.formation))))
        && !facts
            .returns
            .get(index + 1)
            .is_some_and(|later| later.target() == target))
    .then_some(returned)
}

pub(in crate::ownership_checking::compilation_unit::dataflow) fn seal_all(
    mixed_wrapper_candidates: Vec<Completed>,
    mixed_break_candidates: Vec<mixed_break_site::BreakCompleted>,
    callable_provenance: &crate::ownership_checking::callable_provenance::UnitCallableFacts,
    typed: &crate::type_checking::CompilationUnitTypes,
    healthy: bool,
) -> (
    Receipts,
    BTreeMap<UnitStatementId, crate::ownership_checking::UnitMixedOwnedBreak>,
) {
    let mixed_healthy = healthy && typed.has_valid_type_facts();
    let mut mixed_origins = BTreeMap::new();
    if mixed_healthy && (!mixed_break_candidates.is_empty() || !mixed_wrapper_candidates.is_empty())
    {
        let expected: std::collections::BTreeSet<_> = mixed_break_candidates
            .iter()
            .flat_map(|candidate| candidate.origins())
            .chain(
                mixed_wrapper_candidates
                    .iter()
                    .flat_map(|candidate| candidate.origins()),
            )
            .collect();
        for fact in &callable_provenance.origins {
            if expected.contains(&fact.expression()) {
                mixed_origins
                    .entry(fact.expression())
                    .and_modify(|origin| *origin = None)
                    .or_insert(Some(fact.origin()));
            }
        }
    }
    let mixed_owned_breaks = if mixed_healthy {
        let mut out = BTreeMap::new();
        let mut duplicate = std::collections::BTreeSet::new();
        for candidate in mixed_break_candidates {
            if let Some(proof) = candidate.seal(callable_provenance, typed, &mixed_origins) {
                let scope = proof.scope;
                if out.insert(scope, proof).is_some() {
                    duplicate.insert(scope);
                }
            }
        }
        out.retain(|scope, _| !duplicate.contains(scope));
        out
    } else {
        BTreeMap::new()
    };
    let mixed_owned_wrappers = seal(
        mixed_wrapper_candidates,
        (callable_provenance, typed),
        mixed_healthy,
        &mixed_origins,
    );
    (mixed_owned_wrappers, mixed_owned_breaks)
}
