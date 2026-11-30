//! Qualified private admission for rotating two holders under one shared root.
//! A held source candidate has no lowering or publication authority.
pub(in crate::ownership_checking::compilation_unit) mod declaration;
pub(in crate::ownership_checking::compilation_unit) mod planner;

use super::{ActiveLoanOwner, ActiveLoanTarget, Checker, Flows, State};
use crate::{
    ast::StatementId,
    diagnostic::Diagnostic,
    name_resolution::UnitSymbolId,
    ownership_checking::{
        ClosureCaptureEffect, ClosureCaptureMode, LoanKind, UnitClosureCaptureDescriptor,
        UnitClosureCaptureSource, UnitIterationOwnershipPlan, UnitIterationSourceAccess,
        UnitLoanTarget,
    },
    parser::{AssignmentOperator, Expression, FunctionForm, Item, Statement, VariableKind},
    type_checking::{
        ContainerConstructionKind, IterationProvider, SequentialContainerKind, UnitExpressionId,
        UnitItemId, UnitSequentialIterationBinding, UnitStatementId,
    },
};

/// A Unit must have at most one candidate. This cheap lexical stage does
/// not grant ownership authority; `Site::recognize` checks resolved identities.
pub(super) fn select_source(
    inputs: &[crate::name_resolution::SourceUnitInput<'_>],
    names: &crate::name_resolution::CompilationUnitNames,
    has_captures: bool,
) -> Option<UnitItemId> {
    if !has_captures {
        return None;
    }
    let parsed = inputs
        .iter()
        .map(|input| (input.source_id(), input.parsed()))
        .collect::<std::collections::HashMap<_, _>>();
    let mut selected = None;
    for source in names.index().source_units() {
        let file = parsed.get(&source.source_id())?;
        let ast = file.ast();
        for &root in file.roots() {
            let Some(Item::Function {
                form: FunctionForm::ImplicitUnitBlock(scope),
                parameters,
                type_parameters,
                ..
            }) = ast.items().get(root).ok().map(|node| node.payload())
            else {
                continue;
            };
            if parameters.len() != 2 || !type_parameters.is_empty() {
                continue;
            }
            let Some(Statement::Block { elements }) =
                ast.statements().get(*scope).ok().map(|node| node.payload())
            else {
                continue;
            };
            let [_, _, _, first, _, next, _] = elements.as_slice() else {
                continue;
            };
            if ![*first, *next].into_iter().all(|id| {
                ast.statements()
                    .get(id)
                    .is_ok_and(|node| matches!(node.payload(), Statement::For { .. }))
            }) {
                continue;
            }
            if selected
                .replace(UnitItemId::new(source.id(), root))
                .is_some()
            {
                return None;
            }
        }
    }
    selected
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::ownership_checking::compilation_unit) struct Site {
    pub(in crate::ownership_checking::compilation_unit) function: UnitItemId,
    pub(in crate::ownership_checking::compilation_unit) scope: UnitStatementId,
    pub(in crate::ownership_checking::compilation_unit) backing_constructor: UnitExpressionId,
    pub(in crate::ownership_checking::compilation_unit) providers: [UnitStatementId; 2],
    pub(super) sources: [UnitSymbolId; 2],
    pub(super) bodies: [UnitStatementId; 2],
    transfer_rhs: UnitExpressionId,
    pub(in crate::ownership_checking::compilation_unit) bindings: [UnitSymbolId; 3], // current, prior, backing
    pub(in crate::ownership_checking::compilation_unit) assignments: [UnitExpressionId; 2],
    pub(in crate::ownership_checking::compilation_unit) atoms: [UnitExpressionId; 2],
    pub(in crate::ownership_checking::compilation_unit) capture: UnitClosureCaptureDescriptor,
    pub(in crate::ownership_checking::compilation_unit) outer: UnitExpressionId,
    pub(in crate::ownership_checking::compilation_unit) outer_holder: UnitSymbolId,
    pub(in crate::ownership_checking::compilation_unit) outer_fields:
        [UnitClosureCaptureDescriptor; 2],
    pub(in crate::ownership_checking::compilation_unit) terminal: UnitExpressionId,
}

impl Site {
    pub(super) fn recognize(checker: &Checker<'_>, function: UnitItemId) -> Option<Self> {
        use crate::type_checking::{BuiltinType, ParameterMode, UnitCallTarget, UnitTypeKind};
        let source = checker.source_unit;
        if function.source_unit() != source {
            return None;
        }
        let ast = checker.parsed.ast();
        let expr = |id| ast.expressions().get(id).ok();
        let stmt = |id| ast.statements().get(id).ok().map(|node| node.payload());
        let sid = |id| UnitStatementId::new(source, id);
        let uid = |id| UnitExpressionId::new(source, id);
        let local = |id, expected| {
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
        let name = |id| {
            let node = expr(id)?;
            matches!(node.payload(), Expression::Name)
                .then(|| checker.reference_symbol(node.span()))
                .flatten()
        };
        let block = |id| match stmt(id)? {
            Statement::Block { elements } | Statement::ControlBody { elements } => {
                Some(elements.as_slice())
            }
            _ => None,
        };
        let Item::Function {
            form: FunctionForm::ImplicitUnitBlock(scope),
            parameters,
            extension_receiver: None,
            type_parameters,
            ..
        } = ast.items().get(function.item()).ok()?.payload()
        else {
            return None;
        };
        let [flags_formal, next_formal] = parameters.as_slice() else {
            return None;
        };
        if !type_parameters.is_empty() {
            return None;
        }
        let [root, current, prior, rotate, wrapper, idle, final_call] = block(*scope)? else {
            return None;
        };
        let ((xs, init), (first, initial_first), (second, initial_second)) = (
            local(*root, VariableKind::Val)?,
            local(*current, VariableKind::Var)?,
            local(*prior, VariableKind::Var)?,
        );
        if first == second
            || [first, second].contains(&xs)
            || ![xs, first, second]
                .into_iter()
                .all(|id| checker.is_move_only_variable(id))
        {
            return None;
        }
        let providers = [sid(*rotate), sid(*idle)];
        let referenced = |id: StatementId| {
            let Statement::For { source, body, .. } = stmt(id)? else {
                return None;
            };
            let plan = checker.typed.diagnostic_sequential_iteration(sid(id))?;
            (plan.source() == uid(*source)
                && plan.provider() == IterationProvider::Sequential(SequentialContainerKind::List)
                && plan.binding() == &UnitSequentialIterationBinding::Discard
                && plan.delivery() == ParameterMode::Borrow
                && checker.typed.types().get(plan.element_type())
                    == Some(&UnitTypeKind::Builtin(BuiltinType::Int)))
            .then_some((name(*source)?, *body))
        };
        let ((flags, body), (next, idle_body)) = (referenced(*rotate)?, referenced(*idle)?);
        if flags == next
            || [xs, first, second].contains(&flags)
            || [xs, first, second].contains(&next)
            || checker.marker_symbol(flags_formal.name) != Some(&flags)
            || checker.marker_symbol(next_formal.name) != Some(&next)
            || !block(idle_body)?.is_empty()
        {
            return None;
        }
        let [transfer, replacement] = block(body)? else {
            return None;
        };
        let [replacement] = block(*replacement)? else {
            return None;
        };
        let assignment = |statement| {
            let Statement::Expression { expression } = stmt(statement)? else {
                return None;
            };
            let id = uid(*expression);
            let row = checker.typed.assignment(id)?;
            (row.operator() == AssignmentOperator::Assign && row.falls_through())
                .then_some((id, row))
        };
        let ((transfer, moved), (replacement, fresh)) =
            (assignment(*transfer)?, assignment(*replacement)?);
        if name(moved.target().expression())? != second
            || name(moved.value().expression())? != first
            || name(fresh.target().expression())? != first
        {
            return None;
        }
        let formation = fresh.value();
        let [initial_first, initial_second] = [uid(initial_first), uid(initial_second)];
        for id in [initial_first, initial_second, formation] {
            let Expression::Lambda { parameters, .. } = expr(id.expression())?.payload() else {
                return None;
            };
            let function_type = checker.typed.expression_type(id)?;
            let UnitTypeKind::Function {
                return_type,
                parameters: formals,
                ..
            } = checker.typed.types().get(function_type)?
            else {
                return None;
            };
            if !parameters.is_empty()
                || !formals.is_empty()
                || checker.typed.types().get(*return_type)
                    != Some(&UnitTypeKind::Builtin(BuiltinType::Unit))
            {
                return None;
            }
        }
        if [initial_first, initial_second]
            .iter()
            .any(|id| checker.captures_of(id.expression()).next().is_some())
        {
            return None;
        }
        let mut captures = checker.captures_of(formation.expression());
        let capture = captures.next()?;
        if captures.next().is_some()
            || capture.source() != UnitClosureCaptureSource::Symbol(xs)
            || capture.mode() != ClosureCaptureMode::Shared
            || capture.effect() != ClosureCaptureEffect::Borrow
            || capture.borrow_kind() != Some(LoanKind::Shared)
        {
            return None;
        }
        let backing_constructor = uid(init);
        let init = checker.typed.container_construction(backing_constructor)?;
        let Expression::Call { arguments, .. } = expr(backing_constructor.expression())?.payload()
        else {
            return None;
        };
        if init.kind() != ContainerConstructionKind::ListForm
            || init.container() != SequentialContainerKind::List
            || init.container_type() != capture.ty()
            || checker.typed.symbol_type(xs) != Some(init.container_type())
            || checker.typed.types().get(init.element_type())
                != Some(&UnitTypeKind::Builtin(BuiltinType::Int))
            || !arguments.iter().all(|arg| {
                matches!(
                    expr(arg.value).map(|node| node.payload()),
                    Some(Expression::Literal(crate::parser::LiteralKind::Integer(_)))
                ) && checker.typed.expression_type(uid(arg.value)) == Some(init.element_type())
            })
        {
            return None;
        }
        let (outer_holder, outer) = local(*wrapper, VariableKind::Var)?;
        let outer = uid(outer);
        let mut fields = checker.captures_of(outer.expression());
        let outer_fields = [fields.next()?, fields.next()?];
        if fields.next().is_some()
            || [first, second, xs, flags, next].contains(&outer_holder)
            || !outer_fields
                .iter()
                .zip([first, second])
                .all(|(capture, symbol)| {
                    capture.source() == UnitClosureCaptureSource::Symbol(symbol)
                        && capture.mode() == ClosureCaptureMode::Owned
                        && capture.effect() == ClosureCaptureEffect::Move
                })
        {
            return None;
        }
        let (_, terminal) = local(*final_call, VariableKind::Val)?;
        let Expression::Call {
            callee, arguments, ..
        } = expr(terminal)?.payload()
        else {
            return None;
        };
        let terminal = uid(terminal);
        let call = checker.typed.call(terminal)?;
        if !arguments.is_empty()
            || name(*callee)? != outer_holder
            || call.target() != UnitCallTarget::FunctionValue
            || call.aborts()
            || call.receiver().is_some()
            || call.borrow_return().is_some()
            || checker.typed.types().get(call.return_type())
                != Some(&UnitTypeKind::Builtin(BuiltinType::Unit))
        {
            return None;
        }
        Some(Self {
            function,
            scope: sid(*scope),
            backing_constructor,
            providers,
            sources: [flags, next],
            bodies: [sid(body), sid(idle_body)],
            transfer_rhs: moved.value(),
            bindings: [first, second, xs],
            assignments: [transfer, replacement],
            atoms: [initial_first, initial_second],
            capture,
            outer,
            outer_holder,
            outer_fields,
            terminal,
        })
    }
}

/// Callback-owned retention. No TLS, error suppression or output publication.
pub(super) struct Retention {
    site: Site,
    owner: std::sync::Arc<()>,
    first: Option<UnitIterationOwnershipPlan>,
    next: Option<UnitIterationOwnershipPlan>,
    obstruction: Option<Diagnostic>,
    invalid: bool,
    ordinary: bool,
    planner: Option<(planner::Receipt, declaration::Dispatch)>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::ownership_checking::compilation_unit) struct Ready {
    pub(in crate::ownership_checking::compilation_unit) site: Site,
    #[cfg(test)]
    pub(super) providers: [UnitIterationOwnershipPlan; 2],
    #[cfg(test)]
    pub(super) obstruction: Diagnostic,
    pub(in crate::ownership_checking::compilation_unit) planner: planner::Receipt,
    pub(in crate::ownership_checking::compilation_unit) published: bool,
    pub(in crate::ownership_checking::compilation_unit) declaration: declaration::Dispatch,
}

impl Retention {
    pub(super) fn new(
        site: Site,
        typed: &crate::type_checking::CompilationUnitTypes,
        ordinary: bool,
    ) -> Self {
        Self {
            site,
            owner: typed.analysis_owner().clone(),
            first: None,
            next: None,
            obstruction: None,
            invalid: false,
            ordinary,
            planner: None,
        }
    }

    pub(super) fn actual_provider(
        &mut self,
        plan: &UnitIterationOwnershipPlan,
        entry: &State,
        outcomes: &Flows,
    ) -> Option<()> {
        let provider = plan.descriptor().statement();
        let index = self.site.providers.iter().position(|id| *id == provider)?;
        let base = self.site.sources[index];
        if !matches!(plan.source(), Some(UnitLoanTarget::Place(place))
            if place.is_root() && place.root() == base)
            || !plan.exits().is_empty()
            || plan.source_access() != UnitIterationSourceAccess::Shared
            || entry
                .loans
                .iter()
                .filter(|loan| {
                    loan.owner == ActiveLoanOwner::IterationSource(provider)
                        && loan.kind == LoanKind::Shared
                        && !loan.reserved
                        && matches!(&loan.target, ActiveLoanTarget::Place(place)
                    if place.is_root() && place.root() == base)
                })
                .count()
                != 1
        {
            return None;
        }
        let actual = outcomes.next.as_ref()?;
        if outcomes.breaks.is_some() || outcomes.continues.is_some() {
            return None;
        }
        let [first, second, root] = self.site.bindings;
        if [entry, actual]
            .into_iter()
            .any(|state| state.moved.contains_key(&root) || state.non_owning.contains_key(&root))
        {
            return None;
        }
        if index == 0 && self.first.is_none() && self.next.is_none() {
            let [left, right] = self.site.atoms;
            let has = |state: &State, slot, origin| {
                state
                    .closures
                    .get(&slot)
                    .is_some_and(|origins| origins.len() == 1 && origins.contains(&origin))
            };
            let formed = self.site.capture.lambda();
            let live = |state: &State| {
                state
                    .loans
                    .iter()
                    .filter(|loan| {
                        loan.owner == ActiveLoanOwner::Closure(formed)
                            && loan.kind == LoanKind::Shared
                            && !loan.reserved
                            && matches!(&loan.target, ActiveLoanTarget::Place(place)
                        if place.is_root() && place.root() == root)
                    })
                    .count()
            };
            if !has(entry, first, left)
                || !has(entry, second, right)
                || !has(actual, first, formed)
                || !has(actual, second, left)
                || live(entry) != 0
                || live(actual) != 1
            {
                return None;
            }
            self.first = Some(plan.clone());
        } else if index == 1 && self.first.is_some() && self.next.is_none() {
            if !entry
                .closures
                .get(&self.site.outer_holder)
                .is_some_and(|origins| origins.len() == 1 && origins.contains(&self.site.outer))
            {
                return None;
            }
            self.next = Some(plan.clone());
        } else {
            return None;
        }
        Some(())
    }

    /// Must be called at the actual diagnostic producer, not by recognizing a
    /// matching error string after unrelated checker actions.
    pub(super) fn obstructed(
        &mut self,
        provider: UnitStatementId,
        body: UnitStatementId,
        diagnostic: &Diagnostic,
    ) -> Option<()> {
        if provider != self.site.providers[0]
            || body != self.site.bodies[0]
            || self.first.is_none()
            || self.obstruction.is_some()
            || diagnostic.code().to_string() != crate::diagnostic::codes::UNSUPPORTED_BORROW_FLOW
            || diagnostic.primary_span() != self.site.capture.reference_span()
        {
            return None;
        }
        self.obstruction = Some(diagnostic.clone());
        Some(())
    }

    /// Entire checked Unit can veto. No original diagnostics are edited.
    pub(super) fn seal(
        self,
        typed: &crate::type_checking::CompilationUnitTypes,
        diagnostics: &[Diagnostic],
        no_deferred: bool,
    ) -> Option<Ready> {
        let obstruction = self.obstruction?;
        if self.invalid
            || !std::sync::Arc::ptr_eq(typed.analysis_owner(), &self.owner)
            || !typed.has_valid_type_facts()
            || !no_deferred
            || if self.ordinary {
                !diagnostics.is_empty()
            } else {
                diagnostics != std::slice::from_ref(&obstruction)
            }
        {
            return None;
        }
        let (planner, declaration) = self.planner?;
        Some(Ready {
            site: self.site,
            #[cfg(test)]
            providers: [self.first?, self.next?],
            #[cfg(test)]
            obstruction,
            planner,
            published: self.ordinary,
            declaration,
        })
    }
}

#[derive(Clone, Copy)]
pub(in crate::ownership_checking::compilation_unit) enum Request {
    Ordinary,
    #[cfg(test)]
    Any,
}

/// The one candidate is held until the complete Unit can accept or restore its diagnostic.
#[derive(Default)]
pub(super) struct Observation {
    selected: Option<UnitItemId>,
    held: Option<Box<Retention>>,
    ordinary: bool,
}

impl Observation {
    pub(super) fn select(
        inputs: &[super::SourceUnitInput<'_>],
        names: &super::CompilationUnitNames,
        enabled: bool,
        request: Option<Request>,
    ) -> Self {
        Self {
            selected: request.and_then(|_| select_source(inputs, names, enabled)),
            held: None,
            ordinary: matches!(request, Some(Request::Ordinary)),
        }
    }

    pub(super) fn arm(&mut self, checker: &mut Checker<'_>) {
        if let Some(id) = self
            .selected
            .filter(|id| id.source_unit() == checker.source_unit)
        {
            self.selected = None;
            checker.test_state.rotation = Site::recognize(checker, id)
                .map(|site| Box::new(Retention::new(site, checker.typed, self.ordinary)));
        }
    }

    pub(super) fn retain(&mut self, checker: &mut Checker<'_>) {
        if let Some(retention) = checker.test_state.rotation.take() {
            self.held = Some(retention);
        }
    }

    pub(super) fn finish(
        self,
        typed: &super::CompilationUnitTypes,
        diagnostics: &mut Vec<Diagnostic>,
        deferred: &[super::UnitOwnershipDeferredFact],
    ) -> Option<Ready> {
        let held = self.held?;
        let original = (held.ordinary && held.planner.is_some())
            .then(|| held.obstruction.clone())
            .flatten();
        let ready = held.seal(typed, diagnostics, deferred.is_empty());
        if ready.is_none()
            && let Some(obstruction) = original
        {
            diagnostics.push(obstruction);
        }
        ready
    }
}

/// Temporarily permits only the shared ordinary Planner/validators to run
/// for the exact diagnosed owner. The original diagnostic remains owned by
/// this transaction and is restored on every named-declaration outcome.
pub(super) struct PendingPlan {
    obstruction: Diagnostic,
    declaration: declaration::Dispatch,
}

pub(super) fn begin_named_plan(checker: &mut Checker<'_>) -> Option<PendingPlan> {
    let retained = checker.test_state.rotation.as_ref()?;
    let [diagnostic] = checker.diagnostics.as_slice() else {
        return None;
    };
    if retained.invalid
        || retained.obstruction.as_ref() != Some(diagnostic)
        || !checker.typed.has_valid_type_facts()
        || !checker.checker_deferred.is_empty()
    {
        return None;
    }
    retained.first.as_ref()?;
    retained.next.as_ref()?;
    let declaration = declaration::Dispatch::collect(checker, retained.site)?;
    Some(PendingPlan {
        obstruction: checker.diagnostics.pop()?,
        declaration,
    })
}

impl PendingPlan {
    pub(super) fn finish(
        self,
        checker: &mut Checker<'_>,
        result: Result<super::drop_planner::Analysis, super::OwnershipCheckingError>,
    ) -> Result<super::drop_planner::Analysis, super::OwnershipCheckingError> {
        let locally_valid = checker.diagnostics.is_empty() && checker.checker_deferred.is_empty();
        let Self {
            obstruction,
            declaration,
        } = self;
        let actual = result?;
        if locally_valid
            && let Some(retention) = checker.test_state.rotation.as_ref()
            && let [Some(first), Some(next)] = [retention.first.as_ref(), retention.next.as_ref()]
            && let Some(receipt) = planner::Receipt::seal(
                checker,
                retention.site,
                [first, next],
                &actual,
                &declaration.reader_loan,
            )
            && let Some(residual) = receipt.partition_source(actual)
        {
            #[cfg(test)]
            receipt.assert_residual(&residual);
            let ordinary = retention.ordinary;
            let providers = retention.site.providers;
            checker
                .test_state
                .rotation
                .as_mut()
                .unwrap()
                .retain_planner((receipt, declaration));
            if ordinary {
                for id in providers {
                    checker.iterations.remove(&id);
                }
                // All later sources continue receiving full ordinary checking.
                // Unit-level settlement restores this same diagnostic on veto.
                return Ok(residual);
            }
        }
        checker.diagnostics.push(obstruction);
        Ok(super::drop_planner::Analysis::default())
    }
}

impl Ready {
    pub(in crate::ownership_checking::compilation_unit) fn named(
        &self,
        declaration: crate::name_resolution::DeclarationId,
        site: UnitItemId,
    ) -> Option<&Self> {
        (self.site.function == site && self.declaration.accepts(declaration)).then_some(self)
    }
}

impl Retention {
    pub(super) fn retain_planner(&mut self, receipt: (planner::Receipt, declaration::Dispatch)) {
        self.planner = Some(receipt);
    }

    pub(super) fn observe_provider(
        &mut self,
        plan: &UnitIterationOwnershipPlan,
        entry: &State,
        outcomes: &Flows,
    ) {
        if self.site.providers.contains(&plan.descriptor().statement())
            && self.actual_provider(plan, entry, outcomes).is_none()
        {
            self.invalid = true;
        }
    }

    pub(super) fn observe_obstruction(
        &mut self,
        provider: UnitStatementId,
        body: UnitStatementId,
        diagnostic: &Diagnostic,
    ) {
        if self.site.providers.contains(&provider)
            && self.obstructed(provider, body, diagnostic).is_none()
        {
            self.invalid = true;
        }
    }
}

#[test]
fn private_rotation_retains_real_provider_pair_but_not_unrelated_diagnostics() {
    use super::super::finite_route::TestPolicy;
    use super::super::formed_tests::Fixture;

    const ORIGINAL: &str = "fun read(xs: List<Int>) {}
fun run(flags: List<Int>, next: List<Int>) {
            val xs = listOf(1)
            var first: () -> Unit = {}
            var second: () -> Unit = {}
            for (_ in flags) {
                second = first
                block { first = { read(xs) } }
            }
            var outer: move () -> Unit = move { val a = first()
val b = second() }
            for (_ in next) {}
            val used = outer()
        }";
    let make = |other| Fixture::new(&[("rotation.ko", ORIGINAL), ("z/other.ko", other)]);
    for (layout, fixture) in [
        (
            "memory",
            Fixture::standard_source("rotation.ko", ORIGINAL, false),
        ),
        (
            "rooted",
            make("package z\nfun untouched(): Unit { val source = listOf(3) }"),
        ),
    ] {
        let parts = fixture.prepublication_parts();
        let ordinary = fixture.dataflow(&parts);
        let actual = fixture.dataflow_with_policy(&parts, TestPolicy::ObserveRotation);
        assert!(ordinary.rotation.is_none());
        assert_eq!(actual.diagnostics, ordinary.diagnostics, "{layout}");
        let sealed = actual.rotation.as_ref().expect(layout);
        assert_eq!(
            actual.diagnostics.as_slice(),
            std::slice::from_ref(&sealed.obstruction)
        );
        assert_eq!(sealed.site.function.source_unit(), fixture.source(0));
        assert_eq!(
            sealed
                .providers
                .each_ref()
                .map(|plan| plan.descriptor().statement()),
            sealed.site.providers,
        );
        assert_ne!(sealed.site.providers[0], sealed.site.providers[1]);
        assert_ne!(sealed.site.sources[0], sealed.site.sources[1]);
        assert_ne!(sealed.site.assignments[0], sealed.site.assignments[1]);
        assert_eq!(
            sealed.site.outer_fields.map(|capture| capture.source()),
            [sealed.site.bindings[0], sealed.site.bindings[1]]
                .map(UnitClosureCaptureSource::Symbol),
        );
        assert_eq!(sealed.site.terminal.source_unit(), fixture.source(0));
        sealed.planner.assert_observed_rows(sealed.site);
        assert_eq!(actual.drops, ordinary.drops);
        assert_eq!(actual.iterations, ordinary.iterations);
        let site = sealed.site;
        let formed = site.capture.lambda();
        let names = fixture.names.names().index();
        let owner = names
            .declarations()
            .iter()
            .find(|row| {
                row.source_unit() == site.function.source_unit()
                    && row.root() == site.function.item()
            })
            .unwrap();
        let wrong = names
            .declarations()
            .iter()
            .find(|row| {
                row.source_unit() == site.function.source_unit()
                    && row.root() != site.function.item()
            })
            .unwrap();
        let product = fixture.publish(parts, actual);
        let ordinary_public = fixture.shared();
        assert!(ordinary_public.diagnostics().is_empty());
        assert!(ordinary_public.validate().is_ok());
        let named = product
            .held_rotation_declaration(&fixture.typed, owner.id(), site.function)
            .expect("only exact checked owner and source reach declaration dispatch");
        assert_eq!(named.site.scope.source_unit(), fixture.source(0));
        assert_eq!(
            named.site.backing_constructor.source_unit(),
            fixture.source(0)
        );
        assert_eq!(named.site, site);
        let packet = &named.declaration;
        assert_eq!(
            packet.callables.map(|row| row.descriptor.expression()),
            [site.atoms[0], site.atoms[1], formed, site.outer]
        );
        assert_eq!(
            packet.callables[2].ty,
            fixture.typed.types().expression_type(formed).unwrap()
        );
        assert_eq!(
            packet.shared_read.target(),
            crate::type_checking::UnitCallTarget::Declaration(wrong.id())
        );
        assert_ne!(packet.wrapper_calls[0], packet.wrapper_calls[1]);
        assert!(
            product
                .held_rotation_declaration(&fixture.typed, wrong.id(), site.function)
                .is_none()
        );
        let wrong_item = UnitItemId::new(wrong.source_unit(), wrong.root());
        assert!(
            product
                .held_rotation_declaration(&fixture.typed, owner.id(), wrong_item)
                .is_none()
        );
        let foreign = Fixture::standard_source("foreign.ko", ORIGINAL, false);
        assert!(
            product
                .held_rotation_declaration(&foreign.typed, owner.id(), site.function)
                .is_none()
        );
        assert!(product.validate().is_err());
    }

    // A separately typed function in the same source must not disappear
    // from actual Planner output when the narrow rotation residue is split.
    let nearby = format!(
        "{ORIGINAL}\nfun unaffected(input: List<Int>) {{ val local = listOf(7); for (_ in input) {{}} }}"
    );
    let fixture = Fixture::standard_source("nearby.ko", &nearby, false);
    let parts = fixture.prepublication_parts();
    let nearby = fixture.dataflow_with_policy(&parts, TestPolicy::ObserveRotation);
    let other = nearby
        .rotation
        .as_ref()
        .expect("same-source healthy function preserves selection");
    let (ordinary_drops, ordinary_providers) = other.planner.residual_counts();
    assert!(ordinary_drops > 0);
    assert_eq!(ordinary_providers, 1);
    assert_eq!(nearby.diagnostics, std::slice::from_ref(&other.obstruction));
    let actual_nearby = fixture.shared();
    assert!(actual_nearby.diagnostics().is_empty());
    assert_eq!(actual_nearby.iterations().len(), 1);
    assert!(actual_nearby.validate().is_ok());

    let fixture = make(
        "package z\nfun identity(own item: String): String = item\nfun bad(item: String): Unit { val rejected = identity(item) }",
    );
    let parts = fixture.prepublication_parts();
    let ordinary = fixture.dataflow(&parts);
    let actual = fixture.dataflow_with_policy(&parts, TestPolicy::ObserveRotation);
    assert_eq!(actual.diagnostics, ordinary.diagnostics);
    assert!(actual.diagnostics.len() > 1);
    assert!(actual.rotation.is_none());
    let vetoed = fixture.shared();
    assert_eq!(vetoed.diagnostics(), ordinary.diagnostics.as_slice());
    assert!(vetoed.validate().is_err());
}
