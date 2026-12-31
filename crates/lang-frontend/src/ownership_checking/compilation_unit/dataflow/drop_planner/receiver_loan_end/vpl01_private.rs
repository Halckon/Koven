//! Explicit test-only observation of the exact pending token registered and removed on
//! the normal VPL-01 call edge. No action/catalog/ownership state is published or changed.
use super::*;
use crate::{
    name_resolution::{DeclarationId, SourceUnitInput, ValidatedCompilationUnitNames},
    ownership_checking::{CompilationUnitOwnership, OwnershipCheckingError},
    parser::{Item, NameMarker, VariableKind},
    source::{SourceId, SourceMap, Span},
    type_checking::{
        SequentialContainerKind, TypeEnvironment, UnitAggregateProjectionReceiver,
        UnitExpressionId, ValidatedCompilationUnitTypes,
    },
};
use std::{cell::RefCell, sync::Arc};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Vpl01Site {
    pub source: SourceId,
    pub call: UnitExpressionId,
    pub operand: UnitExpressionId,
    pub parent: UnitExpressionId,
    pub index: Option<UnitExpressionId>,
    pub root: UnitSymbolId,
    pub declaration: DeclarationId,
    pub field: UnitSymbolId,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Vpl01Observation {
    pub site: Vpl01Site,
    pub begin: Span,
    pub end: Span,
    pub receiver: bool,
    /// The actual token moved out of the pending queue, not reconstructed from its final descriptor.
    pub token: crate::ownership_checking::UnitIterationCleanupAction,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(in crate::ownership_checking::compilation_unit::dataflow::drop_planner) enum Phase {
    Begin,
    Activate,
    End,
}

#[derive(Default)]
struct Pending {
    // Duplicate/reordered events poison the selected source call.
    phases: Vec<Phase>,
    poisoned: bool,
    first: Option<Action>,
    lexical_owner: Option<super::super::model::OwnedValue>,
    finished: Option<Vpl01Observation>,
}

struct Request {
    typed: Arc<()>,
    sites: BTreeMap<UnitExpressionId, (Vpl01Site, Pending)>,
}

thread_local! { static REQUEST: RefCell<Option<Request>> = const { RefCell::new(None) }; }

fn exact(
    planner: &DropPlanner<'_, '_>,
    site: Vpl01Site,
    action: &Action,
) -> Option<(Span, Span, bool)> {
    let checker = planner.checker;
    let typed = checker.typed;
    if checker.constant_control
        || !checker.diagnostics.is_empty()
        || !planner.resource_deferred.is_empty()
        || !planner.loop_boundaries.is_empty()
        || !checker.entered_calls.contains(&site.call)
        || checker.call_dispatch.get(&site.call) != Some(&true)
    {
        return None;
    }
    let ast = checker.parsed.ast();
    let Item::Function {
        name: NameMarker::Present(name),
        extension_receiver: None,
        type_parameters,
        ..
    } = ast
        .items()
        .get(planner.function_block_item?)
        .ok()?
        .payload()
    else {
        return None;
    };
    if !type_parameters.is_empty()
        || checker
            .receiver_context(NameMarker::Present(*name))
            .is_some()
    {
        return None;
    }
    let projection = typed.aggregate_projection(site.operand)?;
    if projection.expression() != site.operand
        || projection.field() != site.field
        || projection.receiver() != UnitAggregateProjectionReceiver::Expression(site.parent)
        || checker.field_kinds.get(&site.field) != Some(&VariableKind::Var)
    {
        return None;
    }
    let owner = typed.expression_type(site.parent)?;
    let UnitTypeKind::Nominal {
        declaration,
        arguments,
    } = typed.types().get(owner)?
    else {
        return None;
    };
    if *declaration != site.declaration
        || !arguments.is_empty()
        || typed
            .signatures()
            .declaration(*declaration)?
            .nominal()?
            .kind()
            != NominalKind::ValueClass
    {
        return None;
    }
    let root_expression = if let Some(index) = site.index {
        let element = typed.element_place(site.parent)?;
        if element.expression() != site.parent
            || element.index() != index
            || element.element_type() != owner
            || element.container() != SequentialContainerKind::MutableList
        {
            return None;
        }
        element.receiver()
    } else {
        site.parent
    };
    let root = ast.expressions().get(root_expression.expression()).ok()?;
    if root_expression.source_unit() != checker.source_unit
        || !matches!(root.payload(), Expression::Name)
        || checker.reference_symbol(root.span()) != Some(site.root)
    {
        return None;
    }
    let actual = checker
        .borrowed_operand_place(site.operand.expression())
        .ok()??;
    if actual.root() != site.root {
        return None;
    }
    if let Some(index) = site.index {
        let (fields, elements) = actual.as_terminal_element_path()?;
        let expected = crate::ownership_checking::element_index::element_index_identity(
            checker.sources,
            checker.parsed,
            index.expression(),
        )
        .ok()?;
        if !fields.is_empty() || elements != [expected] {
            return None;
        }
    } else if actual.as_field_path() != Some(&[site.field][..]) {
        return None;
    }
    let provenance = planner.loan_provenance();
    if provenance.iteration_providers.contains(&site.root)
        || provenance.borrow_bindings.contains(&site.root)
    {
        return None;
    }
    let call_span = ast.expressions().get(site.call.expression()).ok()?.span();
    let operand_span = ast
        .expressions()
        .get(site.operand.expression())
        .ok()?
        .span();
    match action {
        Action::EndReceiverLoan(fact) => {
            let append = typed.container_append(site.call)?;
            let contract = checker.receiver_contracts_by_call.get(&site.call)?;
            if fact.call() != site.call
                || append.expression() != site.call
                || append.receiver() != site.operand
                || append.container_type() != projection.ty()
                || !checker.completed_arguments.contains(&append.element())
                || fact.source() != UnitCallReceiverOrigin::Expression(site.operand)
                || fact.kind() != UnitReceiverOwnershipKind::ExclusiveLoan
                || !fact.is_receiver_reservation()
                || fact.activation_point() != Some(site.call)
                || fact.receiver_type() != projection.ty()
                || !matches!(fact.target(), UnitReceiverOwnershipTarget::Place(place) if place == &actual)
                || contract.source() != fact.source()
                || contract.receiver_span() != operand_span
                || fact.begin_span() != contract.receiver_span()
                || fact.end_span() != call_span
            {
                return None;
            }
            Some((fact.begin_span(), fact.end_span(), true))
        }
        Action::EndCallLoan(loan) => {
            let call = typed.call(site.call)?;
            let arguments = call.source_arguments(checker.parsed)?;
            if arguments.iter().any(|argument| {
                !checker
                    .completed_arguments
                    .contains(&checker.unit_expression(argument.value))
            }) {
                return None;
            }
            let mut contracts = checker
                .contracts_by_call
                .get(&site.call)?
                .iter()
                .filter(|contract| contract.argument() == site.operand);
            let contract = contracts.next()?;
            if !matches!(call.target(), UnitCallTarget::Declaration(_))
                || call.receiver().is_some()
                || loan.call() != site.call
                || loan.argument() != site.operand
                || loan.kind() != LoanKind::Exclusive
                || !checker.completed_arguments.contains(&site.operand)
                || !matches!(loan.target(), UnitLoanTarget::Place(place) if place == &actual)
                || contracts.next().is_some()
                || contract.kind()
                    != crate::ownership_checking::UnitCallArgumentOwnershipKind::ExclusiveLoan
                || contract.argument_span() != operand_span
                || contract.loan_begin_span() != loan.begin_span()
                || contract.parameter_span() != loan.parameter_span()
                || loan.end_span() != call_span
            {
                return None;
            }
            Some((loan.begin_span(), loan.end_span(), false))
        }
        _ => None,
    }
}

pub(in crate::ownership_checking::compilation_unit::dataflow::drop_planner) fn record(
    planner: &DropPlanner<'_, '_>,
    values: &[super::super::model::OwnedValue],
    action: &Action,
    phase: Phase,
) {
    REQUEST.with(|slot| {
        let mut slot = slot.borrow_mut();
        let Some(request) = slot
            .as_mut()
            .filter(|request| Arc::ptr_eq(&request.typed, planner.checker.typed.analysis_owner()))
        else {
            return;
        };
        let call = match action {
            Action::EndReceiverLoan(fact) => fact.call(),
            Action::EndCallLoan(loan) => loan.call(),
            _ => return,
        };
        let Some((site, pending)) = request.sites.get_mut(&call) else {
            return;
        };
        if pending.poisoned
            || site.source != planner.checker.parsed.source_id()
            || call.source_unit() != planner.checker.source_unit
        {
            return;
        }
        let Some((begin, end, receiver)) = exact(planner, *site, action) else {
            pending.poisoned = true;
            return;
        };
        let root = site.root;
        let lexical_owner = match planner.checker.symbol_kind(root) {
            Some(SymbolKind::Variable)
                if site.index.is_some()
                    && planner.loan_provenance().formed_owned.contains(&root) =>
            {
                let mut roots = values.iter().filter(|value| value.symbol == root);
                let Some(owner) = roots.next().filter(|v| v.indexed_generation.is_none()) else {
                    pending.poisoned = true;
                    return;
                };
                if roots.next().is_some() {
                    pending.poisoned = true;
                    return;
                }
                Some(owner.clone())
            }
            Some(SymbolKind::ValueParameter)
                if planner
                    .checker
                    .bindings
                    .get(&root)
                    .is_some_and(|b| b.kind() == OwnershipBindingKind::Exclusive) =>
            {
                None
            }
            _ => {
                pending.poisoned = true;
                return;
            }
        };
        let expected: &[Phase] = if receiver {
            &[Phase::Begin, Phase::Activate, Phase::End]
        } else {
            &[Phase::Begin, Phase::End]
        };
        if expected.get(pending.phases.len()) != Some(&phase) {
            pending.poisoned = true;
            return;
        }
        if phase == Phase::Begin {
            pending.first = Some(action.clone());
            pending.lexical_owner = lexical_owner;
        } else if pending.first.as_ref() != Some(action) || pending.lexical_owner != lexical_owner {
            pending.poisoned = true;
            return;
        }
        pending.phases.push(phase);
        if phase == Phase::End {
            pending.finished = Some(Vpl01Observation {
                site: *site,
                begin,
                end,
                receiver,
                token: action.clone(),
            });
        }
    });
}

/// Run ordinary ownership once inside this explicit test observer. The output product
/// is unmodified; no missing observation confers authority. Repeated nominations poison
/// the call rather than merging evidence.
#[doc(hidden)]
pub fn observe_vpl01_private(
    sources: &SourceMap,
    inputs: &[SourceUnitInput<'_>],
    names: &ValidatedCompilationUnitNames,
    env: &TypeEnvironment,
    typed: &ValidatedCompilationUnitTypes,
    sites: &[Vpl01Site],
) -> Result<(CompilationUnitOwnership, Vec<Vpl01Observation>), OwnershipCheckingError> {
    let mut selected = BTreeMap::<_, (Vpl01Site, Pending)>::new();
    for &site in sites {
        let unit = site.call.source_unit();
        let valid = site.operand.source_unit() == unit
            && site.parent.source_unit() == unit
            && site.index.is_none_or(|idx| idx.source_unit() == unit)
            && site.root.source_unit() == unit
            && names
                .names()
                .index()
                .source_units()
                .get(unit.index())
                .is_some_and(|row| row.id() == unit && row.source_id() == site.source)
            && inputs
                .iter()
                .filter(|input| input.source_id() == site.source)
                .count()
                == 1;
        if !valid {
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
        assert!(slot.is_none(), "private VPL-01 scope is not reentrant");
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
