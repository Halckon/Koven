//! Private two-source custody at the real Range operand completion, before publication.
use super::super::{ActiveLoanOwner, ActiveLoanTarget, Checker, Flows, State, UnitSymbolId};
use super::{Destination, Scope, Upstream};
use crate::{
    ast::ExpressionId,
    ownership_checking::{LoanKind, OwnershipCheckingError, UnitLoanFact, UnitLoanTarget},
    parser::{Expression, NameMarker},
    type_checking::{IntrinsicTypeConstructor, UnitCallTarget, UnitExpressionId, UnitTypeKind},
};

#[derive(Clone, Copy)]
pub(in crate::ownership_checking::compilation_unit::dataflow) struct Site {
    pub(in crate::ownership_checking::compilation_unit::dataflow) binding: UnitSymbolId,
    pub(in crate::ownership_checking::compilation_unit::dataflow) owner: UnitSymbolId,
    pub(in crate::ownership_checking::compilation_unit::dataflow) caller: UnitExpressionId,
    outer: UnitExpressionId,
    inner: UnitExpressionId,
    operand: UnitExpressionId,
    pub(in crate::ownership_checking::compilation_unit::dataflow) terminal: UnitExpressionId,
    pub(in crate::ownership_checking::compilation_unit::dataflow) end:
        crate::type_checking::UnitStatementId,
}
#[derive(Default)]
pub(in crate::ownership_checking::compilation_unit::dataflow) struct Selection {
    active: Option<Site>,
    proof: Option<(Site, [UnitLoanFact; 2])>,
    bound: Option<(Site, [UnitLoanFact; 3])>,
}

// This receipt is exclusively for a four-statement, parameter-free body.
// Source or declaration names play no part in selecting either call.
fn lexical_binding(
    checker: &Checker<'_>,
    carrier: ExpressionId,
    binding: UnitSymbolId,
    owner: UnitSymbolId,
) -> Option<(crate::type_checking::UnitStatementId, UnitExpressionId)> {
    use crate::{
        parser::{FunctionBody, FunctionForm, Item, Statement, VariableKind},
        type_checking::{BuiltinType, CallableResultSource, ParameterMode, UnitStatementId},
    };
    let ast = checker.parsed.ast();
    let active = checker.active_same_backing_item?;
    let Item::Function {
        form,
        parameters,
        type_parameters,
        extension_receiver: None,
        ..
    } = ast.items().get(active.item()).ok()?.payload()
    else {
        return None;
    };
    if !parameters.is_empty() || !type_parameters.is_empty() {
        return None;
    }
    let body = match form {
        FunctionForm::ImplicitUnitBlock(body)
        | FunctionForm::Explicit {
            body: FunctionBody::Block(body),
            ..
        } => *body,
        _ => return None,
    };
    let Statement::Block { elements } = ast.statements().get(body).ok()?.payload() else {
        return None;
    };
    let [birth, formed, observe, consume] = elements.as_slice() else {
        return None;
    };
    let local = |statement| {
        let Statement::LocalVariable { declaration } =
            ast.statements().get(statement).ok()?.payload()
        else {
            return None;
        };
        ast.items().get(*declaration).ok()
    };
    let Item::Variable {
        name,
        kind: VariableKind::Val,
        ..
    } = local(*birth)?.payload()
    else {
        return None;
    };
    let Item::Variable {
        name: formed_name,
        kind: VariableKind::BorrowVal(_),
        initializer,
        ..
    } = local(*formed)?.payload()
    else {
        return None;
    };
    // Keep the authored initializer ID; a Group is transparent only for
    // comparison to the exact typed provider call, never to arbitrary wrappers.
    if checker.marker_symbol(*name).copied() != Some(owner)
        || checker.marker_symbol(*formed_name).copied() != Some(binding)
        || checker.borrow_result_call(*initializer) != Some(carrier)
    {
        return None;
    }
    let direct = |statement, symbol, mode| {
        let Statement::Expression { expression } = ast.statements().get(statement).ok()?.payload()
        else {
            return None;
        };
        let Expression::Call { arguments, .. } = ast.expressions().get(*expression).ok()?.payload()
        else {
            return None;
        };
        let [argument] = arguments.as_slice() else {
            return None;
        };
        let place = checker.place(argument.value).ok()??;
        let call = checker.typed.call(checker.unit_expression(*expression))?;
        let [parameter] = call.arguments() else {
            return None;
        };
        (matches!(call.target(), UnitCallTarget::Declaration(_))
            && call.receiver().is_none()
            && !call.aborts()
            && call.result_source() == CallableResultSource::Owned
            && parameter.argument_index() == 0
            && parameter.parameter_index() == 0
            && parameter.mode() == mode
            && place.is_root()
            && place.root() == symbol)
            .then(|| checker.unit_expression(argument.value))
    };
    // The inverted sequence is still evaluated by the real checker so the
    // original owner move while the Range is live reports L0135. It cannot
    // produce a receipt because its actual lexical end cannot precede the move.
    let (observe, terminal) = if let Some(terminal) = direct(*consume, owner, ParameterMode::Value)
        && direct(*observe, binding, ParameterMode::Borrow).is_some()
    {
        (*observe, terminal)
    } else {
        direct(*consume, binding, ParameterMode::Borrow)?;
        (*consume, direct(*observe, owner, ParameterMode::Value)?)
    };
    // Query the resolved signature only after the fixed-size statement and
    // typed operand filters. Source item identity, not a callable name.
    let mut declarations = checker.names.index().declarations().iter().filter(|entry| {
        entry.source_unit() == checker.source_unit && entry.root() == active.item()
    });
    let signature = checker
        .typed
        .signatures()
        .declaration(declarations.next()?.id())?
        .callable()?;
    if declarations.next().is_some()
        || checker.typed.types().get(signature.return_type())
            != Some(&UnitTypeKind::Builtin(BuiltinType::Unit))
    {
        return None;
    }
    Some((UnitStatementId::new(checker.source_unit, observe), terminal))
}

pub(in crate::ownership_checking::compilation_unit::dataflow) fn arm(
    checker: &mut Checker<'_>,
    name: NameMarker,
    carrier: ExpressionId,
    actual: Option<ExpressionId>,
    state: &State,
) -> bool {
    let select = || {
        let caller = checker.unit_expression(carrier);
        if checker.nested_range.active.is_some()
            || checker.nested_range.bound.is_some()
            || checker.nested_range.proof.is_some()
            || checker.inline_range.is_some()
            || checker.constant_control
            || checker.active_same_backing_item.is_none()
        {
            return None;
        }
        let binding = *checker.marker_symbol(name)?;
        let outer = checker.inline_named_range_source(carrier)?;
        let inner = checker.borrowed_call_source(outer)?;
        let operand = checker.borrowed_call_source(inner)?;
        if actual != Some(operand) || outer == inner {
            return None;
        }
        let place = checker.place(operand).ok()??;
        let origin = place.root();
        let ty = checker
            .typed
            .expression_type(checker.unit_expression(operand))?;
        if !place.is_root()
            || !checker.is_move_only_variable(origin)
            || !checker.formed_owned_locals.contains(&origin)
            || state.moved.contains_key(&origin)
            || state.non_owning.contains_key(&origin)
            || !state.loans.is_empty()
            || !matches!(
                checker.typed.types().get(ty),
                Some(UnitTypeKind::Intrinsic {
                    constructor: IntrinsicTypeConstructor::List,
                    ..
                })
            )
            || !matches!(
                checker
                    .parsed
                    .ast()
                    .expressions()
                    .get(operand)
                    .ok()?
                    .payload(),
                Expression::Name
            )
        {
            return None;
        }
        let (end, terminal) = lexical_binding(checker, carrier, binding, origin)?;
        let outer = checker.unit_expression(outer);
        let inner = checker.unit_expression(inner);
        let a = checker.typed.call(outer)?;
        let b = checker.typed.call(inner)?;
        if a.target() == b.target()
            || ![a.target(), b.target()]
                .into_iter()
                .all(|target| matches!(target, UnitCallTarget::Declaration(_)))
        {
            return None;
        }
        Some((
            Site {
                binding,
                owner: origin,
                caller,
                outer,
                inner,
                operand: checker.unit_expression(operand),
                terminal,
                end,
            },
            ty,
        ))
    };
    let Some((site, ty)) = select() else {
        return false;
    };
    if !checker.select_list_range_pair(site.outer.expression(), site.owner, ty) {
        return false;
    }
    checker.inline_range = Some(Scope {
        carrier,
        destination: Destination::Binding(site.binding),
        producer: site.outer.expression(),
        loan: None,
    });
    checker.nested_range.active = Some(site);
    true
}

pub(in crate::ownership_checking::compilation_unit::dataflow) fn disarm(
    checker: &mut Checker<'_>,
) -> Option<Upstream> {
    checker.nested_range.active = None;
    checker.restore_nested_borrow_return(None);
    checker.inline_range.take()?.loan
}

pub(in crate::ownership_checking::compilation_unit::dataflow) fn selected(
    checker: &Checker<'_>,
    caller: ExpressionId,
    argument: ExpressionId,
) -> bool {
    checker.nested_range.active.is_some_and(|site| {
        site.caller == checker.unit_expression(caller)
            && site.outer == checker.unit_expression(argument)
    })
}

// An evaluation-state handoff, not a synchronous-use fact or a cleanup cut.
// It follows State rollback and is conservatively lost at conflicting merges.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::ownership_checking::compilation_unit::dataflow) struct Transport {
    source: crate::ownership_checking::BorrowSourceLoan<UnitExpressionId>,
    target: UnitLoanTarget,
    begin: crate::source::Span,
}

pub(in crate::ownership_checking::compilation_unit::dataflow) fn selected_inner(
    checker: &Checker<'_>,
    call: UnitExpressionId,
    argument: UnitExpressionId,
) -> bool {
    checker
        .nested_range
        .active
        .is_some_and(|site| (call, argument) == (site.outer, site.inner))
}

pub(in crate::ownership_checking::compilation_unit::dataflow) fn is_transport_edge(
    checker: &Checker<'_>,
    call: UnitExpressionId,
    argument: UnitExpressionId,
    source: crate::ownership_checking::BorrowSourceLoan<UnitExpressionId>,
) -> bool {
    checker.nested_range.active.is_some_and(|site| {
        (call, argument, source.call(), source.argument())
            == (site.outer, site.inner, site.inner, site.operand)
    })
}

pub(in crate::ownership_checking::compilation_unit::dataflow) fn record_transport(
    checker: &Checker<'_>,
    state: &mut State,
    call: UnitExpressionId,
    source: crate::ownership_checking::BorrowSourceLoan<UnitExpressionId>,
    target: UnitLoanTarget,
    begin: crate::source::Span,
) {
    let site = checker
        .nested_range
        .active
        .expect("exact selected transport");
    if call != site.outer
        || !matches!(&target, UnitLoanTarget::Place(place)
            if place.is_root() && place.root() == site.owner)
        || state.selected_range_transport.is_some()
    {
        state.selected_range_transport = None;
        return;
    }
    state.selected_range_transport = Some(Transport {
        source,
        target,
        begin,
    });
    if transport_root(checker, state, call, source.call()).is_none() {
        state.selected_range_transport = None;
    }
}

pub(in crate::ownership_checking::compilation_unit::dataflow) fn transport_root(
    checker: &Checker<'_>,
    state: &State,
    call: UnitExpressionId,
    argument: UnitExpressionId,
) -> Option<UnitLoanTarget> {
    let row = state.selected_range_transport.as_ref()?;
    if !is_transport_edge(checker, call, argument, row.source) {
        return None;
    }
    let UnitLoanTarget::Place(root) = &row.target else {
        return None;
    };
    let mut matches = state.loans.iter().filter(|loan| {
        loan.owner == ActiveLoanOwner::Call(call)
            && loan.origin == row.begin
            && loan.kind == LoanKind::Shared
            && !loan.reserved
            && matches!(&loan.target, ActiveLoanTarget::Place(place) if place == root)
    });
    matches.next()?;
    matches.next().is_none().then(|| row.target.clone())
}

pub(in crate::ownership_checking::compilation_unit::dataflow) fn handover(
    checker: &mut Checker<'_>,
    caller: ExpressionId,
    argument: ExpressionId,
    start: usize,
    flows: &mut Flows,
) -> Result<bool, OwnershipCheckingError> {
    if !selected(checker, caller, argument) {
        return Ok(false);
    }
    let site = checker.nested_range.active.unwrap();
    let authentic = (|| {
        let [inner, outer] = checker.loans.get(start..)? else {
            return None;
        };
        let root = |fact: &UnitLoanFact| {
            fact.kind() == LoanKind::Shared
                && matches!(fact.target(), UnitLoanTarget::Place(place) if place.is_root() && place.root() == site.owner)
        };
        if !root(inner)
            || !root(outer)
            || (inner.call(), inner.argument()) != (site.inner, site.operand)
            || (outer.call(), outer.argument()) != (site.outer, site.inner)
            || inner.begin_span() == outer.begin_span()
            || checker.nested_borrow_returns.pair(site.outer)? != &[inner.clone(), outer.clone()]
        {
            return None;
        }
        let state = flows.next.as_mut()?;
        if transport_root(checker, state, site.outer, site.inner).is_none()
            || checker
                .borrow_call_use(site.outer.expression(), site.inner.expression())
                .is_some()
        {
            return None;
        }
        // Both advancing tokens are still real active loans. Only the short-lived
        // edge witness expires as they are moved to the Range call.
        state.selected_range_transport = None;
        let mut indices = Vec::new();
        for fact in [inner, outer] {
            let mut hits = state.loans.iter().enumerate().filter(|(_, active)| {
                active.owner == ActiveLoanOwner::Call(site.outer)
                    && active.origin == fact.begin_span()
                    && active.kind == LoanKind::Shared
                    && !active.reserved
                    && matches!(&active.target, ActiveLoanTarget::Place(place)
                        if place.is_root() && place.root() == site.owner)
            });
            let (index, _) = hits.next()?;
            if hits.next().is_some() {
                return None;
            }
            indices.push(index);
        }
        let [a, b] = indices.as_slice() else {
            return None;
        };
        if a == b {
            return None;
        }
        state.loans[*a].owner = ActiveLoanOwner::Call(site.caller);
        state.loans[*b].owner = ActiveLoanOwner::Call(site.caller);
        Some([inner.clone(), outer.clone()])
    })();
    let span = checker.parsed.ast().expressions().get(argument)?.span();
    if let Some(rows) = authentic {
        use crate::ownership_checking::BorrowSourceLoan;
        let second = &rows[1];
        checker.inline_range.as_mut().unwrap().loan = Some(Upstream {
            source: BorrowSourceLoan {
                call: second.call(),
                argument: second.argument(),
            },
            target: second.target().clone(),
            begin: second.begin_span(),
        });
        checker.nested_range.proof = Some((site, rows));
    } else {
        checker.emit_borrow_binding_diagnostic(
            crate::diagnostic::codes::UNSUPPORTED_BORROW_FLOW,
            "selected Range source did not transfer two authentic Shared loans",
            span,
        )?;
    }
    Ok(true)
}

pub(in crate::ownership_checking::compilation_unit::dataflow) fn extra_at_carrier_completion(
    checker: &Checker<'_>,
    call: UnitExpressionId,
    state: &State,
) -> Option<crate::source::Span> {
    let site = checker.nested_range.active?;
    if call != site.caller {
        return None;
    }
    {
        let (_, [first, second]) = checker.nested_range.proof.as_ref()?;
        let same = |fact: &UnitLoanFact| {
            state
                .loans
                .iter()
                .filter(|active| {
                    active.owner == ActiveLoanOwner::Call(call)
                        && active.origin == fact.begin_span()
                        && active.kind == LoanKind::Shared
                        && !active.reserved
                        && matches!(&active.target, ActiveLoanTarget::Place(place)
                    if place.is_root() && place.root() == site.owner)
                })
                .count()
                == 1
        };
        (same(first) && same(second)).then_some(first.begin_span())
    }
}

pub(in crate::ownership_checking::compilation_unit::dataflow) fn bind_extra(
    checker: &mut Checker<'_>,
    binding: UnitSymbolId,
    state: &State,
) -> Option<crate::source::Span> {
    {
        let (site, preceding) = checker.nested_range.proof.take()?;
        if binding != site.binding {
            return None;
        }
        let outer = &preceding[1];
        let mut matching = checker.loans[checker.source_loan_base..]
            .iter()
            .filter(|fact| {
                fact.call() == site.caller
                    && fact.argument() == outer.call()
                    && fact.kind() == LoanKind::Shared
                    && fact.target() == outer.target()
            });
        let carrier = matching.next()?.clone();
        if matching.next().is_some() {
            return None;
        }
        let rows = [preceding[0].clone(), outer.clone(), carrier];
        let same = |fact: &UnitLoanFact| {
            state
                .loans
                .iter()
                .filter(|active| {
                    active.owner == ActiveLoanOwner::Call(site.caller)
                        && active.origin == fact.begin_span()
                        && active.kind == LoanKind::Shared
                        && !active.reserved
                        && matches!(&active.target, ActiveLoanTarget::Place(place)
                    if place.is_root() && place.root() == site.owner)
                })
                .count()
                == 1
        };
        if !rows.iter().all(same)
            || rows[2].begin_span() == rows[0].begin_span()
            || rows[2].begin_span() == rows[1].begin_span()
        {
            return None;
        }
        let extra = rows[0].begin_span();
        checker.nested_range.bound = Some((site, rows));
        Some(extra)
    }
}

pub(in crate::ownership_checking::compilation_unit::dataflow) fn bound(
    checker: &Checker<'_>,
) -> Option<(Site, [UnitLoanFact; 3])> {
    checker.nested_range.bound.clone()
}
