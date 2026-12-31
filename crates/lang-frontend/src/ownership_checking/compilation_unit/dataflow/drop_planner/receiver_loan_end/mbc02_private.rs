//! Explicit test-only observer of an actual registered child of a direct Map
//! callback formal and its normal removal. No ordinary End or route is published.
use super::*;
use crate::{
    name_resolution::{SourceUnitInput, ValidatedCompilationUnitNames},
    ownership_checking::{CompilationUnitOwnership, OwnershipCheckingError},
    parser::VariableKind,
    source::{SourceId, SourceMap},
    type_checking::{
        ExpressionCategory, TypeEnvironment, UnitAggregateProjectionReceiver, UnitExpressionId,
        ValidatedCompilationUnitTypes,
    },
};
use std::{cell::RefCell, sync::Arc};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Mbc02Site {
    pub source: SourceId,
    pub query: UnitExpressionId,
    pub action: UnitExpressionId,
    pub formal: UnitSymbolId,
    pub call: UnitExpressionId,
    pub operand: UnitExpressionId,
    pub field: UnitSymbolId,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Mbc02Observation {
    pub site: Mbc02Site,
    pub token: UnitLoanFact,
    pub point: crate::ownership_checking::UnitDropPoint,
}

#[derive(Default)]
struct Pending {
    first: Option<UnitLoanFact>,
    finished: Option<Mbc02Observation>,
    poisoned: bool,
}
struct Request {
    typed: Arc<()>,
    sites: BTreeMap<UnitExpressionId, (Mbc02Site, Pending)>,
}
thread_local! { static REQUEST: RefCell<Option<Request>> = const { RefCell::new(None) }; }

fn exact(
    planner: &DropPlanner<'_, '_>,
    lambda: Option<ExpressionId>,
    no_iterations: bool,
    site: Mbc02Site,
    loan: &UnitLoanFact,
) -> Option<()> {
    let checker = planner.checker;
    let typed = checker.typed;
    let ast = checker.parsed.ast();
    if lambda != Some(site.action.expression())
        || !no_iterations
        || !planner.loop_boundaries.is_empty()
        || checker.constant_control
        || !checker.diagnostics.is_empty()
        || !checker.entered_calls.contains(&site.call)
        || checker.call_dispatch.get(&site.call) != Some(&true)
        || !checker.completed_arguments.contains(&site.operand)
        || loan.call() != site.call
        || loan.argument() != site.operand
        || loan.kind() != LoanKind::Shared
    {
        return None;
    }
    let map = typed.map_with_value(site.query)?;
    if map.expression() != site.query
        || map.action() != site.action
        || checker.symbol_kind(site.formal) != Some(SymbolKind::LambdaParameter)
        || checker.bindings.get(&site.formal)?.kind() != OwnershipBindingKind::Shared
        || typed.symbol_type(site.formal) != Some(map.value_type())
        || typed.expression_type(site.action) != Some(map.action_type())
    {
        return None;
    }
    let UnitTypeKind::Function {
        parameters,
        return_type,
        move_only: false,
    } = typed.types().get(map.action_type())?
    else {
        return None;
    };
    let [parameter] = parameters.as_slice() else {
        return None;
    };
    let unit = typed.types().builtin(BuiltinType::Unit)?;
    let string = typed.types().builtin(BuiltinType::String)?;
    if parameter.mode() != ParameterMode::Borrow
        || parameter.ty() != map.value_type()
        || *return_type != unit
    {
        return None;
    }
    let Expression::Lambda {
        parameters,
        arrow_span: Some(_),
        ..
    } = ast
        .expressions()
        .get(site.action.expression())
        .ok()?
        .payload()
    else {
        return None;
    };
    let [formal_span] = parameters.as_slice() else {
        return None;
    };
    if checker
        .symbols_by_span
        .get(&super::super::super::span_key(*formal_span))
        != Some(&site.formal)
    {
        return None;
    }
    let UnitTypeKind::Nominal {
        declaration,
        arguments,
    } = typed.types().get(map.value_type())?
    else {
        return None;
    };
    let nominal = typed.signatures().declaration(*declaration)?.nominal()?;
    if !arguments.is_empty()
        || !nominal.type_parameters().is_empty()
        || nominal.kind() != NominalKind::ValueClass
        || !nominal
            .fields()
            .iter()
            .any(|field| field.symbol() == site.field && field.ty() == string)
        || checker.field_kinds.get(&site.field) != Some(&VariableKind::Val)
    {
        return None;
    }
    let projection = typed.aggregate_projection(site.operand)?;
    let UnitAggregateProjectionReceiver::Expression(receiver) = projection.receiver() else {
        return None;
    };
    let receiver_node = ast.expressions().get(receiver.expression()).ok()?;
    let operand_node = ast.expressions().get(site.operand.expression()).ok()?;
    if receiver.source_unit() != checker.source_unit
        || !matches!(receiver_node.payload(), Expression::Name)
        || !matches!(operand_node.payload(), Expression::Member { receiver: actual, safe: false, .. } if *actual == receiver.expression())
        || checker.reference_symbol(receiver_node.span()) != Some(site.formal)
        || typed.expression_type(receiver) != Some(map.value_type())
        || projection.expression() != site.operand
        || projection.field() != site.field
        || projection.ty() != string
        || typed.expression_category(site.operand) != Some(ExpressionCategory::Place)
    {
        return None;
    }
    let actual = checker.place(site.operand.expression()).ok()??;
    if actual.root() != site.formal
        || actual.as_field_path() != Some(&[site.field][..])
        || !matches!(loan.target(), UnitLoanTarget::Place(place) if place == &actual)
    {
        return None;
    }
    let call = typed.call(site.call)?;
    let [parameter] = call.arguments() else {
        return None;
    };
    let [contract] = checker.contracts_by_call.get(&site.call)?.as_slice() else {
        return None;
    };
    let call_node = ast.expressions().get(site.call.expression()).ok()?;
    let Expression::Call { arguments, .. } = call_node.payload() else {
        return None;
    };
    let [argument] = arguments.as_slice() else {
        return None;
    };
    (call.expression() == site.call
        && matches!(call.target(), UnitCallTarget::External(_))
        && call.prints_line()
        && !call.aborts()
        && call.receiver().is_none()
        && call.return_type() == unit
        && call.result_source() == CallableResultSource::Owned
        && argument.value == site.operand.expression()
        && parameter.argument_index() == 0
        && parameter.parameter_index() == 0
        && parameter.mode() == ParameterMode::Borrow
        && parameter.parameter_type() == string
        && contract.call() == site.call
        && contract.argument() == site.operand
        && contract.parameter_index() == 0
        && contract.parameter_type() == string
        && contract.kind() == super::super::super::UnitCallArgumentOwnershipKind::SharedLoan
        && !contract.crosses_thread()
        && loan.begin_span() == operand_node.span()
        && loan.end_span() == call_node.span())
    .then_some(())
}

pub(in crate::ownership_checking::compilation_unit::dataflow::drop_planner) fn record(
    planner: &DropPlanner<'_, '_>,
    lambda: Option<ExpressionId>,
    no_iterations: bool,
    action: &Action,
    begin: bool,
) {
    let Action::EndCallLoan(loan) = action else {
        return;
    };
    REQUEST.with(|slot| {
        let mut slot = slot.borrow_mut();
        let Some(request) = slot
            .as_mut()
            .filter(|request| Arc::ptr_eq(&request.typed, planner.checker.typed.analysis_owner()))
        else {
            return;
        };
        let Some((site, pending)) = request.sites.get_mut(&loan.call()) else {
            return;
        };
        if pending.poisoned || site.source != planner.checker.parsed.source_id() {
            return;
        }
        if exact(planner, lambda, no_iterations, *site, loan).is_none()
            || pending.finished.is_some()
        {
            pending.poisoned = true;
            return;
        }
        if begin && pending.first.is_none() {
            pending.first = Some(loan.clone());
        } else if !begin && pending.first.as_ref() == Some(loan) {
            pending.finished = Some(Mbc02Observation {
                site: *site,
                token: loan.clone(),
                point: crate::ownership_checking::UnitDropPoint::CallReturn(site.call),
            });
        } else {
            pending.poisoned = true;
        }
    });
}

/// No ordinary ownership fact is altered. Only exact normal begin/removal
/// pairs in this sealed type analysis can leave a test observation.
#[doc(hidden)]
pub fn observe_mbc02_private(
    sources: &SourceMap,
    inputs: &[SourceUnitInput<'_>],
    names: &ValidatedCompilationUnitNames,
    env: &TypeEnvironment,
    typed: &ValidatedCompilationUnitTypes,
    sites: &[Mbc02Site],
) -> Result<(CompilationUnitOwnership, Vec<Mbc02Observation>), OwnershipCheckingError> {
    let mut selected = BTreeMap::<_, (Mbc02Site, Pending)>::new();
    for &site in sites {
        let unit = site.call.source_unit();
        if [site.query, site.action, site.operand]
            .iter()
            .any(|id| id.source_unit() != unit)
            || site.formal.source_unit() != unit
            || site.field.source_unit() != unit
            || !names
                .names()
                .index()
                .source_units()
                .get(unit.index())
                .is_some_and(|row| row.id() == unit && row.source_id() == site.source)
            || inputs
                .iter()
                .filter(|input| input.source_id() == site.source)
                .count()
                != 1
        {
            continue;
        }
        selected
            .entry(site.call)
            .and_modify(|(_, pending)| pending.poisoned = true)
            .or_insert((site, Pending::default()));
    }
    struct Reset;
    impl Drop for Reset {
        fn drop(&mut self) {
            REQUEST.with(|slot| {
                slot.borrow_mut().take();
            });
        }
    }
    REQUEST.with(|slot| {
        let mut slot = slot.borrow_mut();
        assert!(slot.is_none(), "private MBC02 scope is not reentrant");
        *slot = Some(Request {
            typed: typed.types().analysis_owner().clone(),
            sites: selected,
        });
    });
    let _reset = Reset;
    let product = crate::ownership_checking::check_compilation_unit_ownership(
        sources, inputs, names, env, typed,
    )?;
    let request = REQUEST.with(|slot| slot.borrow_mut().take().unwrap());
    let observed = if product.diagnostics().is_empty() && product.deferred().is_empty() {
        request
            .sites
            .into_values()
            .filter_map(|(_, pending)| (!pending.poisoned).then_some(pending.finished).flatten())
            .collect()
    } else {
        Vec::new()
    };
    Ok((product, observed))
}
