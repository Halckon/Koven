//! Proves an isolated borrow/retirement inside a normal borrowed List iteration.
use super::*;
use crate::{
    ast::StatementId,
    ownership_checking::{
        BorrowBindingStorage, UnitDropPoint, UnitIterationCleanupAction, UnitIterationExitKind,
    },
    parser::{Expression, Item, NameMarker, Statement, VariableKind},
    type_checking::{
        BorrowReturnOrigin, BuiltinType, IterationProvider, ParameterMode, SequentialContainerKind,
        UnitCallTarget, UnitSequentialIterationBinding, UnitStatementId, UnitTypeKind,
    },
};
use std::{cell::RefCell, collections::BTreeSet};
mod guarded;
mod terminal;

#[derive(Clone, Copy)]
pub(super) struct Site {
    statement: UnitStatementId,
    binding: UnitSymbolId,
    owner: UnitSymbolId,
    provider: UnitSymbolId,
    initializer: UnitExpressionId,
    operand: UnitExpressionId,
    observation: UnitStatementId,
    sink: UnitExpressionId,
    marker: Span,
    start: usize,
    ends: usize,
    guard: Option<guarded::Site>,
    terminal: Option<terminal::Site>,
}

impl Site {
    fn at_body_if_selected(self, point: UnitDropPoint) -> bool {
        if let Some(guard) = self.guard {
            return point == UnitDropPoint::AfterStatement(guard.body);
        }
        true
    }

    fn guarded_jump(self) -> Option<UnitExpressionId> {
        self.guard.map(|guard| guard.jump)
    }
}
struct Witness {
    site: Site,
    body: bool,
    // The planner records these operations in its actual append order.
    order: Option<u8>,
    guarded_cuts: guarded::Cuts,
}
impl Witness {
    fn cleanup_complete(&self) -> bool {
        if self.site.guard.is_some() {
            return self.guarded_cuts.complete().is_some();
        }
        self.order == Some(2)
    }
}
#[derive(Default)]
pub(super) struct Session {
    active: Option<Site>,
    guarded_read: Option<bool>,
    primary: BTreeMap<UnitStatementId, RefCell<Witness>>,
    bindings: BTreeMap<UnitSymbolId, UnitStatementId>,
}

pub(super) fn begin(
    checker: &Checker<'_>,
    statement: UnitStatementId,
    body: StatementId,
    next: &State,
) -> Option<Site> {
    if checker.constant_control || checker.fresh_list_body.active.is_some() {
        return None;
    }
    let plan = checker.iterations.get(&statement)?;
    let descriptor = plan.descriptor();
    if descriptor.provider() != IterationProvider::Sequential(SequentialContainerKind::List)
        || plan.source_access() != crate::ownership_checking::UnitIterationSourceAccess::Shared
        || descriptor.binding() != &UnitSequentialIterationBinding::Discard
        || descriptor.delivery() != ParameterMode::Borrow
        || checker.typed.types().get(descriptor.element_type())
            != Some(&UnitTypeKind::Builtin(BuiltinType::Int))
    {
        return None;
    }
    let Some(UnitLoanTarget::Place(real_provider)) = plan.source() else {
        return None;
    };
    let provider = real_provider.root();
    if !real_provider.is_root()
        || !next.loans.iter().any(|loan| {
            loan.owner == ActiveLoanOwner::IterationSource(statement)
                && loan.kind == LoanKind::Shared
                && !loan.reserved
                && matches!(&loan.target, ActiveLoanTarget::Place(place) if place == real_provider)
        })
    {
        return None;
    }
    let ast = checker.parsed.ast();
    let Statement::Block { elements } = ast.statements().get(body).ok()?.payload() else {
        return None;
    };
    let terminal = terminal::shape(checker, statement, body, elements);
    let elements = terminal
        .as_ref()
        .map_or(elements.as_slice(), |site| &site.local[..]);
    let (local, observe) = match elements {
        [local, observe] => (local, observe),
        [local, observe, _] => (local, observe),
        _ => return None,
    };
    let guard = match elements {
        [_, _, tail] => Some(guarded::shape(checker, *tail, body)?),
        _ => None,
    };
    let Statement::LocalVariable { declaration } = ast.statements().get(*local).ok()?.payload()
    else {
        return None;
    };
    let Item::Variable {
        name,
        kind: VariableKind::BorrowVal(marker),
        initializer,
        ..
    } = ast.items().get(*declaration).ok()?.payload()
    else {
        return None;
    };
    let binding = checker.marker_symbol(*name).copied()?;
    let init = checker.unit_expression(*initializer);
    let Expression::Call {
        callee,
        arguments,
        type_arguments,
        ..
    } = ast.expressions().get(*initializer).ok()?.payload()
    else {
        return None;
    };
    let [arg] = arguments.as_slice() else {
        return None;
    };
    if !type_arguments.is_empty()
        || arg.mode_marker.is_some()
        || arg.named_prefix.is_some()
        || !matches!(
            ast.expressions().get(*callee).ok()?.payload(),
            Expression::Name
        )
        || !matches!(
            ast.expressions().get(arg.value).ok()?.payload(),
            Expression::Name
        )
    {
        return None;
    }
    let place = checker.place(arg.value).ok()??;
    let owner = place.root();
    if !place.is_root()
        || owner == provider
        || owner == binding
        || !checker.is_move_only_variable(owner)
        || next.moved.contains_key(&owner)
        || next.non_owning.contains_key(&owner)
        || next.borrow_bindings.contains_key(&binding)
        || next.loans.iter().any(
            |loan| matches!(&loan.target, ActiveLoanTarget::Place(place) if place.root() == owner),
        )
    {
        return None;
    }
    let call = checker.typed.call(init)?;
    if call.receiver().is_some()
        || call.aborts()
        || !matches!(call.target(), UnitCallTarget::Declaration(_))
        || call.borrow_return()?.origin() != BorrowReturnOrigin::Parameter(0)
        || checker.typed.types().get(call.return_type())
            != Some(&UnitTypeKind::Builtin(BuiltinType::String))
        || !matches!(call.arguments(), [arg] if arg.mode() == ParameterMode::Borrow
            && arg.argument_index() == 0 && arg.parameter_index() == 0 && !arg.crosses_thread())
    {
        return None;
    }
    let Statement::Expression { expression } = ast.statements().get(*observe).ok()?.payload()
    else {
        return None;
    };
    let Expression::Call { arguments, .. } = ast.expressions().get(*expression).ok()?.payload()
    else {
        return None;
    };
    let [alias] = arguments.as_slice() else {
        return None;
    };
    if checker.reference_symbol(ast.expressions().get(alias.value).ok()?.span()) != Some(binding)
        || !checker
            .typed
            .call(checker.unit_expression(*expression))
            .is_some_and(|call| call.prints_line())
    {
        return None;
    }
    let condition = guard.map(|shape| shape.condition);
    let condition = terminal.as_ref().map(|site| site.condition).or(condition);
    let sink = exact_owner_cuts(checker, statement, owner, provider, condition)?;
    if let Some(terminal) = &terminal {
        terminal.confirm_sink(checker, owner, sink)?;
    }
    let site = Site {
        statement,
        binding,
        owner,
        provider,
        initializer: init,
        operand: checker.unit_expression(arg.value),
        observation: UnitStatementId::new(statement.source_unit(), *observe),
        marker: *marker,
        sink,
        start: checker.borrow_results.bindings.len(),
        ends: checker.borrow_results.ends.len(),
        guard,
        terminal,
    };
    Some(site)
}

fn exact_owner_cuts(
    checker: &Checker<'_>,
    statement: UnitStatementId,
    owner: UnitSymbolId,
    provider: UnitSymbolId,
    condition: Option<UnitSymbolId>,
) -> Option<UnitExpressionId> {
    use crate::parser::{FunctionBody, FunctionForm, StringPart};
    let ast = checker.parsed.ast();
    let item = checker.active_same_backing_item?;
    let Item::Function {
        extension_receiver: None,
        parameters,
        type_parameters,
        form:
            FunctionForm::Explicit {
                body: FunctionBody::Block(body),
                ..
            },
        ..
    } = ast.items().get(item.item()).ok()?.payload()
    else {
        return None;
    };
    let formal = match (parameters.as_slice(), condition) {
        ([formal], None) => formal,
        ([formal, flag], Some(condition))
            if checker.marker_symbol(flag.name).copied() == Some(condition) =>
        {
            formal
        }
        _ => return None,
    };
    if !type_parameters.is_empty()
        || checker.marker_symbol(formal.name).copied() != Some(provider)
        || checker.bindings.get(&provider)?.kind() != OwnershipBindingKind::Shared
    {
        return None;
    }
    let Statement::Block { elements } = ast.statements().get(*body).ok()?.payload() else {
        return None;
    };
    let [first, control, tail] = elements.as_slice() else {
        return None;
    };
    if *control != statement.statement() {
        return None;
    }
    let Statement::LocalVariable { declaration } = ast.statements().get(*first).ok()?.payload()
    else {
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
    let clone = checker
        .typed
        .string_operation(checker.unit_expression(*initializer))?;
    if checker.marker_symbol(*name).copied() != Some(owner)
        || clone.receiver().source_unit() != statement.source_unit()
        || !matches!(ast.expressions().get(clone.receiver().expression()).ok()?.payload(),
            Expression::String { parts } if parts.iter().all(|part| matches!(part, StringPart::Text(_))))
    {
        return None;
    }
    let Statement::Expression { expression } = ast.statements().get(*tail).ok()?.payload() else {
        return None;
    };
    let Expression::Call {
        callee,
        arguments,
        type_arguments,
        ..
    } = ast.expressions().get(*expression).ok()?.payload()
    else {
        return None;
    };
    let [arg] = arguments.as_slice() else {
        return None;
    };
    let operand = ast.expressions().get(arg.value).ok()?;
    let sink = checker.unit_expression(*expression);
    let call = checker.typed.call(sink)?;
    let [mapping] = call.arguments() else {
        return None;
    };
    (!call.aborts()
        && call.receiver().is_none()
        && type_arguments.is_empty()
        && call.instance().type_arguments().is_empty()
        && arg.mode_marker.is_none()
        && arg.named_prefix.is_none()
        && matches!(
            ast.expressions().get(*callee).ok()?.payload(),
            Expression::Name
        )
        && matches!(operand.payload(), Expression::Name)
        && checker.reference_symbol(operand.span()) == Some(owner)
        && matches!(call.target(), UnitCallTarget::Declaration(_))
        && mapping.mode() == ParameterMode::Value
        && mapping.parameter_type() == clone.result_type()
        && mapping.argument_index() == 0
        && mapping.parameter_index() == 0
        && !mapping.crosses_thread()
        && call.result_source() == crate::type_checking::CallableResultSource::Owned
        && checker.typed.types().get(call.return_type())
            == Some(&UnitTypeKind::Builtin(BuiltinType::Unit)))
    .then_some(sink)
}

pub(super) fn allows(
    checker: &Checker<'_>,
    name: NameMarker,
    initializer: ExpressionId,
    marker: Span,
    state: &State,
) -> bool {
    checker.fresh_list_body.active.is_some_and(|site| {
        let statement = site.statement;
        marker == site.marker
            && checker.marker_symbol(name).copied() == Some(site.binding)
            && checker.unit_expression(initializer) == site.initializer
            && state.loans.iter().any(|loan| {
                loan.owner == ActiveLoanOwner::IterationSource(statement)
                    && matches!(&loan.target, ActiveLoanTarget::Place(place) if place.root() == site.provider)
            })
    })
}

pub(super) fn finish(
    checker: &mut Checker<'_>,
    site: Option<Site>,
    incoming: &State,
    flow: &Result<Flows, OwnershipCheckingError>,
) {
    let Some(site) = site else {
        return;
    };
    let session = &mut checker.fresh_list_body;
    let guarded_read = session.guarded_read.take() == Some(true);
    session.active = None;
    session.bindings.insert(site.binding, site.statement);
    let (row, unique) = match session.primary.entry(site.statement) {
        std::collections::btree_map::Entry::Vacant(entry) => (
            entry.insert(RefCell::new(Witness {
                site,
                body: false,
                order: Some(0),
                guarded_cuts: Default::default(),
            })),
            true,
        ),
        std::collections::btree_map::Entry::Occupied(entry) => (entry.into_mut(), false),
    };
    let row = row.get_mut();
    row.body = false;
    if !unique {
        return;
    }
    let Ok(flow) = flow else {
        return;
    };
    let Some(next) = flow.next.as_ref() else {
        return;
    };
    let Some([binding]) = checker.borrow_results.bindings.get(site.start..) else {
        return;
    };
    let checked_end = match checker.borrow_results.ends.get(site.ends..) {
        Some([]) if site.guarded_jump().is_some() => guarded_read,
        Some([end]) if site.guarded_jump().is_none() => {
            end.binding() == site.binding
                && end.point() == UnitDropPoint::AfterStatement(site.observation)
        }
        _ => false,
    };
    let no_local_state = |state: &State| {
        !state.non_owning.contains_key(&site.binding) && !state.borrow_bindings.contains_key(&site.binding)
            && !state.moved.contains_key(&site.owner)
            && state.loans.iter().all(|loan| !matches!(&loan.target, ActiveLoanTarget::Place(place) if place.root() == site.owner))
    };
    let cleaned = |edge: &State| no_local_state(edge) && incoming.loans == edge.loans;
    let abrupt = match site.guard.map(|guard| guard.transfer) {
        None => flow.breaks.is_none() && flow.continues.is_none(),
        Some(UnitIterationExitKind::Continue(_)) => {
            flow.breaks.is_none() && flow.continues.as_ref().is_some_and(cleaned)
        }
        Some(UnitIterationExitKind::Break(_)) => {
            flow.continues.is_none() && flow.breaks.as_ref().is_some_and(cleaned)
        }
        _ => false,
    };
    if abrupt
        && binding.binding() == site.binding
        && binding.initializer() == site.initializer
        && binding.storage() == BorrowBindingStorage::BorrowedStorage
        && binding.source_loan().is_some_and(|source| {
            source.call() == site.initializer && source.argument() == site.operand
        })
        && matches!(binding.origin(), UnitLoanTarget::Place(place) if place.is_root() && place.root() == site.owner)
        && checked_end
        && no_local_state(incoming)
        && no_local_state(next)
        && incoming.loans == next.loans
    {
        row.body = true;
    }
}

pub(super) fn observe_guarded_read(checker: &mut Checker<'_>, element: StatementId, flow: &Flows) {
    let Some(site) = checker
        .fresh_list_body
        .active
        .filter(|site| site.guard.is_some() && element == site.observation.statement())
    else {
        return;
    };
    let slot = &mut checker.fresh_list_body.guarded_read;
    *slot = Some(
        slot.is_none()
            && flow.next.as_ref().is_some_and(|state| {
                let is_owner =
                    |place: &UnitOwnershipPlace| place.is_root() && place.root() == site.owner;
                state.borrow_bindings.get(&site.binding).is_some_and(is_owner)
            && state.non_owning.contains_key(&site.binding)
            && !state.moved.contains_key(&site.owner)
            && state.loans.iter().filter(|loan| {
                loan.owner == ActiveLoanOwner::BorrowBinding(site.binding)
                    && loan.kind == LoanKind::Shared && !loan.reserved
                    && matches!(&loan.target, ActiveLoanTarget::Place(place) if is_owner(place))
            }).count() == 1
            && state.loans.iter().any(|loan| {
                loan.owner == ActiveLoanOwner::IterationSource(site.statement)
                    && loan.kind == LoanKind::Shared && !loan.reserved
                    && matches!(&loan.target, ActiveLoanTarget::Place(place)
                        if place.is_root() && place.root() == site.provider)
            })
            }),
    );
}

impl Session {
    pub(super) fn enter(&mut self, site: Option<Site>) {
        if let Some(site) = site {
            self.active = Some(site);
        }
    }

    pub(super) fn binding_end(
        &self,
        binding: UnitSymbolId,
        point: UnitDropPoint,
        record_index: usize,
    ) {
        if let Some(row) = self
            .bindings
            .get(&binding)
            .and_then(|key| self.primary.get(key))
        {
            let mut row = row.borrow_mut();
            if let Some(site) = row.site.guard {
                row.guarded_cuts.binding(site, point, record_index);
                return;
            }
            row.order = (row.order == Some(0)
                && point == UnitDropPoint::AfterStatement(row.site.observation))
            .then_some(1);
        }
    }

    pub(super) fn element_end(
        &self,
        statement: UnitStatementId,
        kind: UnitIterationExitKind,
        point: UnitDropPoint,
        record_index: usize,
    ) {
        if let Some(row) = self.primary.get(&statement) {
            let mut row = row.borrow_mut();
            if let Some(site) = row.site.guard {
                row.guarded_cuts.element(site, kind, point, record_index);
                return;
            }
            if let Some(terminal) = row.site.terminal {
                let edge = if kind == UnitIterationExitKind::Return(terminal.jump)
                    && point == UnitDropPoint::ControlTransfer(terminal.jump)
                {
                    2
                } else if kind == UnitIterationExitKind::Fallthrough
                    && point == UnitDropPoint::AfterStatement(terminal.body)
                {
                    4
                } else {
                    0
                };
                row.order = row
                    .order
                    .filter(|order| edge != 0 && order & 1 != 0 && order & edge == 0)
                    .map(|order| order | edge);
                return;
            }
            row.order =
                (row.order == Some(1) && kind == UnitIterationExitKind::Fallthrough).then_some(2);
        }
    }
}

pub(super) fn settle(
    checker: &mut Checker<'_>,
    analysis: &mut super::drop_planner::Analysis,
) -> Result<(), OwnershipCheckingError> {
    let Session { primary, .. } = std::mem::take(&mut checker.fresh_list_body);
    if primary.is_empty() || !checker.diagnostics.is_empty() || !analysis.deferred.is_empty() {
        return Ok(());
    }
    use crate::ownership_checking::UnitValueDeliveryKind;
    use UnitIterationCleanupAction as Action;
    use UnitIterationExitKind as Kind;
    let mut moves = BTreeMap::<_, usize>::new();
    for delivery in &checker.value_deliveries[checker.source_delivery_base..] {
        if delivery.kind() == UnitValueDeliveryKind::Move
            && let Some(place) = delivery.place().filter(|place| place.is_root())
        {
            *moves.entry((delivery.call(), place.root())).or_default() += 1;
        }
    }
    let mut provided = BTreeSet::new();
    let mut dropped_owners = None;
    for plan in &mut analysis.iterations {
        let expected = plan.descriptor().statement();
        let Some(witness) = primary.get(&expected) else {
            continue;
        };
        let witness = witness.borrow();
        let site = witness.site;
        let guarded_jump = site.guarded_jump();
        if let Some(terminal) = site.terminal {
            let dropped =
                dropped_owners.get_or_insert_with(|| dropped_owner_roots(&analysis.drops));
            if terminal.observed(
                checker,
                site,
                witness.body && witness.order == Some(7),
                plan,
                &moves,
                dropped,
            ) {
                provided.insert(expected);
                plan.fresh_local_borrow = Some(super::super::iteration::FreshLocalBorrow {
                    binding: site.binding,
                    initializer: site.initializer,
                    owner: site.owner,
                    control: Some(terminal.control),
                    terminal: Some(super::super::iteration::FreshLocalTerminal {
                        jump: terminal.jump,
                        early: terminal.early,
                        tail: site.sink,
                    }),
                });
            }
            continue;
        }
        if witness.body
            && witness.cleanup_complete()
            && checker.entered_calls.contains(&site.sink)
            && checker.call_dispatch.get(&site.sink) == Some(&true)
            && moves.get(&(site.sink, site.owner)) == Some(&1)
            && plan.exits().len() == if guarded_jump.is_some() { 3 } else { 2 }
            && site.guard.is_none_or(|guard| {
                plan.exits().iter().any(|exit| {
                    if exit.kind() != guard.transfer
                        || exit.point() != UnitDropPoint::ControlTransfer(guard.jump)
                    {
                        return false;
                    }
                    if matches!(guard.transfer, Kind::Break(_)) {
                        return exit.actions()
                            == &[
                                Action::EndElement(expected),
                                Action::FinishProvider(expected),
                                Action::EndSource(expected),
                            ]
                            && !dropped_owners
                                .get_or_insert_with(|| dropped_owner_roots(&analysis.drops))
                                .contains(&site.owner);
                    }
                    exit.actions() == &[Action::EndElement(expected)]
                })
            })
            && plan.exits().iter().any(|exit| {
                exit.kind() == Kind::Fallthrough
                    && site.at_body_if_selected(exit.point())
                    && exit.actions() == &[Action::EndElement(expected)]
            })
            && plan.exits().iter().any(|exit| {
                exit.kind() == Kind::Exhaustion
                    && (guarded_jump.is_none() || exit.point() == UnitDropPoint::LoopExit(expected))
                    && exit.actions()
                        == &[
                            Action::FinishProvider(expected),
                            Action::EndSource(expected),
                        ]
            })
        {
            provided.insert(expected);
            plan.fresh_local_borrow = Some(super::super::iteration::FreshLocalBorrow {
                binding: site.binding,
                initializer: site.initializer,
                owner: site.owner,
                control: site.guard.map(|guard| guard.control),
                terminal: None,
            });
        }
    }
    for (expected, witness) in primary {
        if !provided.contains(&expected) {
            checker.emit_borrow_binding_diagnostic(
                crate::diagnostic::codes::UNSUPPORTED_BORROW_FLOW,
                "unproven per-iteration borrow binding",
                witness.into_inner().site.marker,
            )?;
        }
    }
    Ok(())
}

fn dropped_owner_roots(
    drops: &[crate::ownership_checking::UnitDropFact],
) -> BTreeSet<UnitSymbolId> {
    drops
        .iter()
        .filter_map(|drop| match drop.target() {
            crate::ownership_checking::UnitDropTarget::Named(owner) => Some(owner),
            _ => None,
        })
        .collect()
}
