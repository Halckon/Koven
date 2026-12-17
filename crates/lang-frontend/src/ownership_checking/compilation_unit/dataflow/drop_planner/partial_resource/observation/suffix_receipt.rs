//! Read-only query for resource acquisition and close after one conditional join.
//! The exact ordinary proof supplies the two additional propagation exits.
use super::{MemberErrorExit, Preparation};
use crate::ownership_checking::compilation_unit::dataflow::drop_planner::{
    Checker, ExpressionId, OwnedValue, PlannerDropFact, PlannerDropPoint, StatementId,
    UnitExpressionId, ValueState,
    loan_region::AdmissionIndex,
    model::marker_span,
    partial_resource::{NormalResourceMove, ReturnCandidate, exit_order, receiver_move, settled},
};
use crate::{
    parser::{FunctionBody, FunctionForm, Item, Statement, VariableKind},
    type_checking::BuiltinType,
};
use std::cell::OnceCell;

#[derive(Debug, PartialEq, Eq)]
pub(in super::super) struct SuffixReceipt {
    acquired: OwnedValue,
    acquire_error: PlannerDropFact,
    close_error: PlannerDropFact,
}

#[derive(Clone, Copy)]
pub(in super::super) struct Site {
    pub(in super::super) binding: StatementId,
    pub(in super::super) acquire: UnitExpressionId,
    pub(in super::super) close: UnitExpressionId,
}

/// Owned evidence for the future SSA consumer: distinct Err rows plus the real
/// successful payload and receiver Move. Not a drop plan or a publication.
pub(in super::super) struct ObservedSuffix {
    // Typed payload and actual Move were compared at the sealing point; the
    // ordinary body lowerer still consumes its own typed/ownership facts.
    pub(in super::super) body_control: UnitExpressionId,
    pub(in super::super) site: Site,
    pub(in super::super) acquire_error: PlannerDropFact,
    pub(in super::super) close_error: PlannerDropFact,
}

/// These are the ordinary planner snapshots from successful binding, before
/// receiver consumption and after close's operand. Supply only the newly emitted
/// drops for the actual close Err; the acquire Err must come from the loan ledger.
pub(in super::super) struct ObservedExit<'a> {
    pub(in super::super) binding: &'a ValueState,
    pub(in super::super) before_close: &'a ValueState,
    pub(in super::super) after_operand: &'a ValueState,
    pub(in super::super) close_rows: &'a [PlannerDropFact],
}

impl Preparation {
    pub(in super::super::super) fn expects_suffix_close(&self, id: UnitExpressionId) -> bool {
        self.suffix_binding.is_some() && self.suffix_site().is_some_and(|site| site.close == id)
    }

    pub(in super::super) fn suffix_site(&self) -> Option<Site> {
        self.pending.as_ref()?.site.result?.suffix
    }

    pub(in super::super::super) fn observe_suffix_binding(
        &mut self,
        id: StatementId,
        state: &ValueState,
    ) {
        if self.suffix_site().is_some_and(|site| site.binding == id) {
            self.suffix_binding = Some(state.clone());
        }
    }

    pub(in super::super::super) fn observe_suffix_close(
        &mut self,
        checker: &Checker<'_>,
        close: UnitExpressionId,
        before_close: &ValueState,
        after_operand: &ValueState,
        close_rows: &[PlannerDropFact],
        index: &OnceCell<AdmissionIndex>,
    ) {
        let Some(site) = self.suffix_site().filter(|site| site.close == close) else {
            return;
        };
        let Some(binding) = self.suffix_binding.take() else {
            return;
        };
        self.suffix_finished = self.checked_post_join_suffix(
            checker,
            site,
            ObservedExit {
                binding: &binding,
                before_close,
                after_operand,
                close_rows,
            },
            index,
        );
    }

    /// Can be called for an already observed split while its exact candidate
    /// remains pending. NO fallback to AST-only knowledge, and no state mutation.
    pub(in super::super) fn checked_post_join_suffix(
        &self,
        checker: &Checker<'_>,
        site: Site,
        observed: ObservedExit<'_>,
        index: &OnceCell<AdmissionIndex>,
    ) -> Option<ObservedSuffix> {
        let pending = self.pending.as_ref()?;
        let edge = &pending.edge;
        let [outer] = edge.unaffected.as_slice() else {
            return None;
        };
        if pending.site.sequential.is_some()
            || edge.reinit.is_some()
            || edge.additional.is_some()
            || edge.absent_arm != 0
            || edge.original_rank != 1
            || edge.control.source_unit() != checker.source_unit
            || !exact(outer, observed.binding.values.first()?)
        {
            return None;
        }
        adjacent_suffix(checker, pending, site)?;
        let (receipt, _) = checked_close(self, checker, site, &edge.retained, observed, index)?;
        Some(ObservedSuffix {
            body_control: edge.control,
            site,
            acquire_error: receipt.acquire_error,
            close_error: receipt.close_error,
        })
    }
}

/// No intervening statements, nested exits or replay: prove adjacency from
/// the existing candidate's real callable body and original result exit.
fn adjacent_suffix(checker: &Checker<'_>, prior: &ReturnCandidate, site: Site) -> Option<()> {
    let owner = prior.site.callable;
    if owner.source_unit() != checker.source_unit {
        return None;
    }
    let ast = checker.parsed.ast();
    let Item::Function { form, .. } = ast.items().get(owner.item()).ok()?.payload() else {
        return None;
    };
    let FunctionForm::Explicit {
        body: FunctionBody::Block(body),
        ..
    } = form
    else {
        return None;
    };
    let Statement::Block { elements } = ast.statements().get(*body).ok()?.payload() else {
        return None;
    };
    let [.., split, binding, close, returned] = elements.as_slice() else {
        return None;
    };
    let expression = |id| {
        let Statement::Expression { expression } = ast.statements().get(id).ok()?.payload() else {
            return None;
        };
        Some(checker.unit_expression(*expression))
    };
    (*binding == site.binding
        && expression(*split)? == prior.edge.control
        && expression(*close)? == site.close
        && expression(*returned)? == prior.site.returned)
        .then_some(())
}

// Bind the existing ordinary borrow-end/Err observation to the *actual*
// installed lexical binding. No new inference of receiver death or success.
fn checked_after_binding<'a>(
    ledger: &'a Preparation,
    checker: &Checker<'_>,
    site: Site,
    state: &'a ValueState,
) -> Option<(&'a MemberErrorExit, &'a OwnedValue)> {
    if !checker.diagnostics.is_empty()
        || checker.constant_control
        || site.acquire.source_unit() != checker.source_unit
        || site.close.source_unit() != checker.source_unit
    {
        return None;
    }
    let ast = checker.parsed.ast();
    let Statement::LocalVariable { declaration } =
        ast.statements().get(site.binding).ok()?.payload()
    else {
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
    let binding = *checker.marker_symbol(*name)?;
    let desc = checker.typed.result_propagation(site.acquire)?;
    let close = checker.typed.result_propagation(site.close)?;
    let observation = ledger.member_error_exits.get(&site.acquire)?.as_ref()?;
    let [outer, value] = state.values.as_slice() else {
        return None;
    };
    if checker.unit_expression(*initializer) != site.acquire
        || desc.operand() != observation.call
        || desc.return_carrier() != close.return_carrier()
        || close.return_carrier() != close.operand_carrier()
        || desc.error_type() != close.error_type()
        || desc.error_case() != close.error_case()
        || desc.error_field() != close.error_field()
        || Some(close.success_type()) != checker.typed.types().builtin(BuiltinType::Unit)
        || checker.typed.symbol_type(binding)? != desc.success_type()
        || checker.typed.is_resource_type(desc.success_type()) != Some(true)
        || !observation
            .acquired
            .as_ref()
            .is_some_and(|owner| exact(value, owner))
        || value.symbol != binding
        || value.declaration != marker_span(*name)
        || value.origin != value.declaration
        || !observation
            .snapshot
            .owner()
            .is_some_and(|owner| exact(outer, owner))
        || !settled(state)
    {
        return None;
    }
    Some((observation, value))
}

// Call only at the existing consuming receiver and propagation observations.
// The unit gate also checks the recent live C snapshot; a matching local
// symbol/nominal signature cannot establish that the original C was consumed.
fn checked_close(
    ledger: &Preparation,
    checker: &Checker<'_>,
    site: Site,
    conditional: &OwnedValue,
    observed: ObservedExit<'_>,
    index: &OnceCell<AdmissionIndex>,
) -> Option<(SuffixReceipt, NormalResourceMove)> {
    let (observation, acquired) = checked_after_binding(ledger, checker, site, observed.binding)?;
    let call = checker.typed.result_propagation(site.close)?.operand();
    // The admitted suffix closes its direct local, with no arbitrary
    // argument expressions that could retire or replace live owners.
    if !checker.typed.call(call)?.arguments().is_empty() {
        return None;
    }
    let movement = receiver_move::observe_normal_resource_receiver_move(
        checker,
        index,
        call,
        acquired.symbol,
        Some(site.close),
    )?;
    let receipt = seal(
        [site.acquire.expression(), site.close.expression()],
        Some(observation),
        conditional,
        observed.binding,
        observed.before_close,
        observed.after_operand,
        observed.close_rows,
    )?;
    Some((receipt, movement))
}

fn exact(left: &OwnedValue, right: &OwnedValue) -> bool {
    left == right && left.indexed_generation.is_none() && right.indexed_generation.is_none()
}

fn seal(
    [acquire, close]: [ExpressionId; 2],
    observation: Option<&MemberErrorExit>,
    conditional: &OwnedValue,
    binding_state: &ValueState,
    before_close: &ValueState,
    after_operand: &ValueState,
    close_rows: &[PlannerDropFact],
) -> Option<SuffixReceipt> {
    let observation = observation?;
    let [outer, acquired] = binding_state.values.as_slice() else {
        return None;
    };
    let [still_outer, still_acquired] = before_close.values.as_slice() else {
        return None;
    };
    let [survivor] = after_operand.values.as_slice() else {
        return None;
    };
    let acquire_point = PlannerDropPoint::ControlTransfer(acquire);
    let close_point = PlannerDropPoint::ControlTransfer(close);
    if acquire_point == close_point
        || !settled(binding_state)
        || !settled(before_close)
        || !settled(after_operand)
        || !observation
            .snapshot
            .owner()
            .is_some_and(|owner| exact(outer, owner))
        || !exact(still_outer, outer)
        || !exact(survivor, outer)
        || !exact(still_acquired, acquired)
        || conditional.indexed_generation.is_some()
        || outer.symbol == acquired.symbol
        || outer.symbol == conditional.symbol
        || acquired.symbol == conditional.symbol
        || ![outer, conditional, acquired].iter().all(|value| {
            value.scope_depth == 1
                && value.origin == value.declaration
                && value.declaration.source_id() == outer.declaration.source_id()
        })
        || !(outer.declaration.start() < conditional.declaration.start()
            && conditional.declaration.start() < acquired.declaration.start())
    {
        return None;
    }
    // Both ordinary rows must describe the actual outer owner on their own
    // respective transfer points. B is not a fabricated frontend Drop row.
    let [close_error] = close_rows else {
        return None;
    };
    let validate = |point, row| {
        exit_order::matches_ordinary_rows(point, std::slice::from_ref(outer), std::iter::once(row))
    };
    let [Some(acquire_error), None] = observation.drops else {
        return None;
    };
    if !validate(acquire_point, acquire_error) || !validate(close_point, *close_error) {
        return None;
    }
    Some(SuffixReceipt {
        acquired: acquired.clone(),
        acquire_error,
        close_error: *close_error,
    })
}

#[test]
fn suffix_receipt_rejects_replacement_wrong_rows_and_unsettled_loan() {
    use crate::ownership_checking::compilation_unit::{
        dataflow::drop_planner::PlannerDropTarget, formed_tests::Fixture,
    };
    let fixture = Fixture::new(&[(
        "main.ko",
        r#"fun work(): Unit {
        val outer = "a"; val conditional = "b"; val acquired = "c"; println("l")
    }"#,
    )]);
    let span = |text| {
        fixture.parsed[0]
            .ast()
            .expressions()
            .get(fixture.expression(0, text))
            .unwrap()
            .span()
    };
    let make = |name, source| OwnedValue {
        indexed_generation: None,
        owner: None,
        symbol: fixture.local(0, name),
        origin: span(source),
        declaration: span(source),
        scope_depth: 1,
    };
    let outer = make("outer", r#""a""#);
    let conditional = make("conditional", r#""b""#);
    let acquired = make("acquired", r#""c""#);
    let acquire = fixture.expression(0, r#""a""#);
    let close = fixture.expression(0, r#"println("l")"#);
    let row = |id| {
        PlannerDropFact::new(
            PlannerDropPoint::ControlTransfer(id),
            PlannerDropTarget::Named(outer.symbol),
            outer.origin,
        )
    };
    let observation = MemberErrorExit {
        call: UnitExpressionId::new(fixture.source(0), acquire),
        snapshot: super::MemberReturn {
            receiver: outer.symbol,
            owners: [Some(outer.clone()), None],
        },
        drops: [Some(row(acquire)), None],
        acquired: Some(acquired.clone()),
    };
    let binding = ValueState {
        values: vec![outer.clone(), acquired.clone()],
        ..ValueState::default()
    };
    let survivor = ValueState {
        values: vec![outer.clone()],
        ..ValueState::default()
    };
    let run = |receipt: Option<&MemberErrorExit>,
               before: &ValueState,
               after: &ValueState,
               drops: &[PlannerDropFact]| {
        seal(
            [acquire, close],
            receipt,
            &conditional,
            &binding,
            before,
            after,
            drops,
        )
    };
    let receipt = run(Some(&observation), &binding, &survivor, &[row(close)]).unwrap();
    assert_eq!(receipt.acquired, acquired);
    assert_eq!(receipt.acquire_error, row(acquire));
    assert_eq!(receipt.close_error, row(close));
    assert!(run(None, &binding, &survivor, &[row(close)]).is_none());
    assert!(run(Some(&observation), &binding, &survivor, &[row(acquire)]).is_none());
    let mut invalid = binding.clone();
    invalid.values[1].origin = span(r#""b""#);
    assert!(run(Some(&observation), &invalid, &survivor, &[row(close)]).is_none());
    invalid.values[1].origin = acquired.origin;
    invalid.values[1].indexed_generation = Some(std::sync::Arc::new(()));
    assert!(run(Some(&observation), &invalid, &survivor, &[row(close)]).is_none());
    let mut live_loan = survivor.clone();
    live_loan.pending_borrow_results.push(outer.symbol);
    assert!(run(Some(&observation), &binding, &live_loan, &[row(close)]).is_none());
    let bad_observation = MemberErrorExit {
        drops: [Some(row(close)), None],
        ..observation
    };
    assert!(run(Some(&bad_observation), &binding, &survivor, &[row(close)]).is_none());
}
