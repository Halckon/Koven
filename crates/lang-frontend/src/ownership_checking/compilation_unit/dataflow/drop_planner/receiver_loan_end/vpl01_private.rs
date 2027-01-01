//! Exact pending token registered and removed on the normal VPL-01 call edge.
//! Ordinary publication is one scoped receipt; the opt-in test observer remains independent.
use super::*;
use crate::{
    name_resolution::DeclarationId,
    parser::{Item, NameMarker, VariableKind},
    source::{SourceId, Span},
    type_checking::{
        IntrinsicTypeConstructor, SequentialContainerKind, UnitAggregateProjectionKind,
        UnitAggregateProjectionReceiver, UnitExpressionId, UnitItemId,
    },
};
use std::cell::RefCell;
#[cfg(feature = "loan-observation-test-support")]
use {
    crate::{
        name_resolution::{SourceUnitInput, ValidatedCompilationUnitNames},
        ownership_checking::{CompilationUnitOwnership, OwnershipCheckingError},
        source::SourceMap,
        type_checking::{TypeEnvironment, ValidatedCompilationUnitTypes},
    },
    std::sync::Arc,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[doc(hidden)]
pub struct Vpl01Site {
    /// Exact parsed source identity.
    pub source: SourceId,
    /// Exact selected normal call.
    pub call: UnitExpressionId,
    /// Typed mutable field expression.
    pub operand: UnitExpressionId,
    /// Typed aggregate or list element expression.
    pub parent: UnitExpressionId,
    /// Written list index; absent for an Inout aggregate formal.
    pub index: Option<UnitExpressionId>,
    /// Exact named storage binding.
    pub root: UnitSymbolId,
    /// Concrete value-class identity.
    pub declaration: DeclarationId,
    /// Exact selected mutable field symbol.
    pub field: UnitSymbolId,
}

#[derive(Clone, Debug, PartialEq, Eq)]
#[doc(hidden)]
pub struct Vpl01Observation {
    /// Selected source-qualified site.
    pub site: Vpl01Site,
    /// Actual pending loan begin span.
    pub begin: Span,
    /// Actual normal retirement span.
    pub end: Span,
    /// Whether the token is an activated receiver.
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
    function: Option<UnitItemId>,
    poisoned: bool,
    first: Option<Action>,
    lexical_owner: Option<super::super::model::OwnedValue>,
    finished: Option<Vpl01Observation>,
}

#[cfg(feature = "loan-observation-test-support")]
struct Request {
    typed: Arc<()>,
    sites: BTreeMap<UnitExpressionId, (Vpl01Site, Pending)>,
}

#[cfg(feature = "loan-observation-test-support")]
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
    let index = checker.indexed_lexical_index?;
    let projection = index.vpl_field(typed, site.operand)?;
    if site.call.source_unit() != checker.source_unit
        || site.operand.source_unit() != checker.source_unit
        || site.parent.source_unit() != checker.source_unit
        || site
            .index
            .is_some_and(|index| index.source_unit() != checker.source_unit)
        || site.root.source_unit() != checker.source_unit
        || site.source != checker.parsed.source_id()
        || projection.kind() != UnitAggregateProjectionKind::Field
        || projection.expression() != site.operand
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
        || index.vpl_nominal(typed, owner) != Some((site.field, projection.ty()))
        || typed
            .signatures()
            .declaration(*declaration)?
            .nominal()?
            .kind()
            != NominalKind::ValueClass
    {
        return None;
    }
    // The same-analysis indexed descriptor and actual pending token suffice:
    // do not reconstruct a generic Place (which repeatedly scans typed rows).
    let member = ast.expressions().get(site.operand.expression()).ok()?;
    if !matches!(member.payload(), Expression::Member { receiver, safe: false, .. } if *receiver == site.parent.expression())
    {
        return None;
    }
    let root_expression = if let Some(index) = site.index {
        let element = checker
            .indexed_lexical_index?
            .vpl_element(typed, site.parent)?;
        if element.expression() != site.parent
            || element.index() != index
            || element.element_type() != owner
            || element.container() != SequentialContainerKind::MutableList
        {
            return None;
        }
        let node = ast.expressions().get(site.parent.expression()).ok()?;
        if !matches!(node.payload(), Expression::Index { receiver, index: written } if *receiver == element.receiver().expression() && *written == index.expression())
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
    let actual = match action {
        Action::EndReceiverLoan(fact) => match fact.target() {
            UnitReceiverOwnershipTarget::Place(place) => place,
            _ => return None,
        },
        Action::EndCallLoan(loan) => match loan.target() {
            UnitLoanTarget::Place(place) => place,
            _ => return None,
        },
        _ => return None,
    };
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
            let append = index.vpl_append(typed, site.call)?;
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

fn exact_owned_local(
    values: &[super::super::model::OwnedValue],
    symbol: UnitSymbolId,
    declaration: Span,
) -> Option<&super::super::model::OwnedValue> {
    // ValueState.insert maintains declaration order; a narrow lookup need
    // not rescan unrelated live owners at each call or binding.
    let start = values.partition_point(|value| value.declaration.start() < declaration.start());
    let mut matching = values
        .get(start..)?
        .iter()
        .take_while(|value| value.declaration.start() == declaration.start())
        .filter(|value| value.symbol == symbol && value.declaration == declaration);
    let owner = matching.next()?;
    (matching.next().is_none() && owner.indexed_generation.is_none()).then_some(owner)
}

fn observe(
    planner: &DropPlanner<'_, '_>,
    values: &[super::super::model::OwnedValue],
    action: &Action,
    phase: Phase,
    site: Vpl01Site,
    pending: &mut Pending,
) {
    let Some(item) = planner.function_block_item else {
        pending.poisoned = true;
        return;
    };
    let function = UnitItemId::new(planner.checker.source_unit, item);
    if pending.function.is_some_and(|old| old != function) {
        pending.poisoned = true;
        return;
    }
    pending.function = Some(function);
    let Some((begin, end, receiver)) = exact(planner, site, action) else {
        pending.poisoned = true;
        return;
    };
    let root = site.root;
    let lexical_owner = match planner.checker.symbol_kind(root) {
        Some(SymbolKind::Variable)
            if site.index.is_some() && planner.loan_provenance().formed_owned.contains(&root) =>
        {
            let Some(owner) = planner
                .checker
                .symbol_span(root)
                .ok()
                .and_then(|span| exact_owned_local(values, root, span))
            else {
                pending.poisoned = true;
                return;
            };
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
            site,
            begin,
            end,
            receiver,
            token: action.clone(),
        });
    }
}

/// A proven ordinary VPL-01 release. It cannot be created from typed descriptors
/// or by constructing an external Site; the only constructor is the planner.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UnitVpl01Receipt(Vpl01Observation, UnitItemId, Option<LocalFormation>);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct LocalFormation {
    declaration: Span,
    initializer: UnitExpressionId,
    initializer_span: Span,
}

impl UnitVpl01Receipt {
    /// Actual enclosing ordinary function item, frozen on the planner edge.
    pub fn function(&self) -> UnitItemId {
        self.1
    }

    /// Exact completed original local MutableList construction, if the same
    /// actual lexical owner survived through the selected call edge.
    pub fn local_formation(&self) -> Option<(Span, UnitExpressionId, Span)> {
        self.2
            .map(|row| (row.declaration, row.initializer, row.initializer_span))
    }

    /// The exact source-qualified call, operand, parent, root, and index identity.
    pub fn site(&self) -> Vpl01Site {
        self.0.site
    }
    /// The actual pending token removed on the successful normal call edge.
    pub fn token(&self) -> &crate::ownership_checking::UnitIterationCleanupAction {
        &self.0.token
    }
    /// The actual begin span, not a reconstructed source marker.
    pub fn begin(&self) -> Span {
        self.0.begin
    }
    /// The actual end span of the selected loan.
    pub fn end(&self) -> Span {
        self.0.end
    }
    /// True for the selected activated append receiver, false for an Inout argument.
    pub fn receiver(&self) -> bool {
        self.0.receiver
    }
}

/// First narrow source candidate. The remaining token, owner-generation and
/// activation checks are performed by `observe` at each actual planner transition.
fn nominate(planner: &DropPlanner<'_, '_>, action: &Action) -> Option<Vpl01Site> {
    let checker = planner.checker;
    if checker.constant_control || !planner.loop_boundaries.is_empty() {
        return None;
    }
    let typed = checker.typed;
    let index = checker.indexed_lexical_index?;
    let (call, operand) = match action {
        Action::EndReceiverLoan(fact)
            if fact.kind() == UnitReceiverOwnershipKind::ExclusiveLoan =>
        {
            let append = index.vpl_append(typed, fact.call())?;
            (fact.call(), append.receiver())
        }
        Action::EndCallLoan(loan) if loan.kind() == LoanKind::Exclusive => {
            (loan.call(), loan.argument())
        }
        _ => return None,
    };
    let projection = index.vpl_field(typed, operand)?;
    if projection.kind() != UnitAggregateProjectionKind::Field || projection.expression() != operand
    {
        return None;
    }
    let UnitAggregateProjectionReceiver::Expression(parent) = projection.receiver() else {
        return None;
    };
    let owner = typed.expression_type(parent)?;
    let UnitTypeKind::Nominal {
        declaration,
        arguments,
    } = typed.types().get(owner)?
    else {
        return None;
    };
    let int = typed.types().builtin(BuiltinType::Int)?;
    let is_list = |ty, element| matches!(typed.types().get(ty), Some(UnitTypeKind::Intrinsic { constructor: IntrinsicTypeConstructor::MutableList, arguments }) if arguments.as_slice() == [element]);
    if !arguments.is_empty()
        || checker.imported_grouped_field_rows().has_non_null(parent)
        || !is_list(projection.ty(), int)
        || index.vpl_nominal(typed, owner) != Some((projection.field(), projection.ty()))
    {
        return None;
    }
    let (root_expression, index) = if let Some(element) = index.vpl_element(typed, parent) {
        if element.expression() != parent
            || element.container() != SequentialContainerKind::MutableList
            || element.element_type() != owner
            || typed.expression_type(element.index()) != Some(int)
            || typed.expression_falls_through(element.index()) != Some(true)
        {
            return None;
        }
        (element.receiver(), Some(element.index()))
    } else {
        (parent, None)
    };
    let root = checker
        .parsed
        .ast()
        .expressions()
        .get(root_expression.expression())
        .ok()?;
    if !matches!(root.payload(), Expression::Name)
        || checker
            .imported_grouped_field_rows()
            .has_non_null(root_expression)
    {
        return None;
    }
    let root = checker.reference_symbol(root.span())?;
    let root_type = typed.symbol_type(root)?;
    if index.is_some() {
        if !is_list(root_type, owner) {
            return None;
        }
    } else if root_type != owner || checker.symbol_kind(root) != Some(SymbolKind::ValueParameter) {
        return None;
    }
    // Only a single mutation call. Other arguments must be plain Int values;
    // competing loans or borrowed/returning callbacks have no receipt.
    if let Some(append) = checker.indexed_lexical_index?.vpl_append(typed, call) {
        if append.element_type() != int
            || append.result_type() != typed.types().builtin(BuiltinType::Unit)?
        {
            return None;
        }
    } else {
        let desc = typed.call(call)?;
        if !matches!(desc.target(), UnitCallTarget::Declaration(_))
            || desc.receiver().is_some()
            || desc.aborts()
            || desc.borrow_return().is_some()
            || desc.return_type() != typed.types().builtin(BuiltinType::Unit)?
            || !desc.instance().type_arguments().is_empty()
            || desc
                .arguments()
                .iter()
                .filter(|arg| {
                    arg.mode() == ParameterMode::Inout && arg.parameter_type() == projection.ty()
                })
                .count()
                != 1
            || desc
                .arguments()
                .iter()
                .filter(|arg| arg.mode() == ParameterMode::Inout)
                .count()
                != 1
            || desc.arguments().iter().any(|arg| {
                arg.mode() != ParameterMode::Inout
                    && (arg.mode() != ParameterMode::Value || arg.parameter_type() != int)
            })
        {
            return None;
        }
    }
    let contracts = checker
        .contracts_by_call
        .get(&call)
        .map(Vec::as_slice)
        .unwrap_or(&[]);
    let exclusive = contracts
        .iter()
        .filter(|contract| {
            contract.kind()
                == crate::ownership_checking::UnitCallArgumentOwnershipKind::ExclusiveLoan
        })
        .count();
    if contracts.iter().any(|contract| {
        contract.kind() == crate::ownership_checking::UnitCallArgumentOwnershipKind::SharedLoan
    }) || exclusive != usize::from(matches!(action, Action::EndCallLoan(_)))
    {
        return None;
    }
    Some(Vpl01Site {
        source: checker.parsed.source_id(),
        call,
        operand,
        parent,
        index,
        root,
        declaration: *declaration,
        field: projection.field(),
    })
}

#[derive(Default)]
pub(in crate::ownership_checking::compilation_unit::dataflow::drop_planner) struct Tracker {
    pending: RefCell<BTreeMap<UnitExpressionId, (Vpl01Site, Pending)>>,
    locals: RefCell<BTreeMap<UnitSymbolId, Option<LocalFormation>>>,
}

impl Tracker {
    pub(in crate::ownership_checking::compilation_unit::dataflow::drop_planner) fn finish(
        self,
    ) -> Vec<(UnitItemId, UnitExpressionId, Option<UnitVpl01Receipt>)> {
        let locals = self.locals.into_inner();
        self.pending
            .into_inner()
            .into_iter()
            .filter_map(|(call, (_, pending))| {
                let function = pending.function?;
                let local = pending.lexical_owner.as_ref().and_then(|owner| {
                    let row = locals.get(&owner.symbol).copied().flatten()?;
                    (owner.origin == owner.declaration && owner.declaration == row.declaration)
                        .then_some(row)
                });
                Some((
                    function,
                    call,
                    (!pending.poisoned)
                        .then_some(pending.finished)
                        .flatten()
                        .map(|proof| UnitVpl01Receipt(proof, function, local)),
                ))
            })
            .collect()
    }
}

/// Capture only a completed actual local MutableList<V> construction at
/// the owning binding transition. No general owner metadata is published.
pub(in crate::ownership_checking::compilation_unit::dataflow::drop_planner) fn record_local_formation(
    planner: &DropPlanner<'_, '_>,
    symbol: UnitSymbolId,
    initializer: crate::ast::ExpressionId,
    state: &super::super::model::ValueState,
) {
    use crate::type_checking::ContainerConstructionKind;
    if state.lambda.is_some()
        || planner.checker.constant_control
        || !planner.loop_boundaries.is_empty()
    {
        return;
    }
    let checker = planner.checker;
    let typed = checker.typed;
    let Some(index) = checker.indexed_lexical_index else {
        return;
    };
    let initializer = checker.unit_expression(initializer);
    let Some(construction) = index.vpl_construction(typed, initializer) else {
        return;
    };
    if construction.container() != SequentialContainerKind::MutableList
        || !matches!(
            construction.kind(),
            ContainerConstructionKind::ListForm | ContainerConstructionKind::EmptyMutableList
        )
        || typed.symbol_type(symbol) != Some(construction.container_type())
        || index
            .vpl_nominal(typed, construction.element_type())
            .is_none()
    {
        return;
    }
    let Some(owner) = checker
        .symbol_span(symbol)
        .ok()
        .and_then(|span| exact_owned_local(&state.values, symbol, span))
        .filter(|owner| owner.origin == owner.declaration)
    else {
        return;
    };
    let Ok(node) = checker
        .parsed
        .ast()
        .expressions()
        .get(initializer.expression())
    else {
        return;
    };
    let row = LocalFormation {
        declaration: owner.declaration,
        initializer,
        initializer_span: node.span(),
    };
    planner
        .vpl01
        .locals
        .borrow_mut()
        .entry(symbol)
        .and_modify(|entry| *entry = None)
        .or_insert(Some(row));
}

pub(in crate::ownership_checking::compilation_unit::dataflow::drop_planner) fn record(
    planner: &DropPlanner<'_, '_>,
    lambda: Option<crate::ast::ExpressionId>,
    values: &[super::super::model::OwnedValue],
    action: &Action,
    phase: Phase,
) {
    let call = match action {
        Action::EndCallLoan(loan) => Some(loan.call()),
        Action::EndReceiverLoan(fact) => Some(fact.call()),
        _ => None,
    };
    // A lambda planner retains the enclosing function_block_item. That is
    // not authority for its separate callable body. Never attribute a nested
    // lambda's local value-place token to the authored host function.
    if lambda.is_some() {
        if let Some(call) = call
            && let Some((_, pending)) = planner.vpl01.pending.borrow_mut().get_mut(&call)
        {
            pending.poisoned = true;
        }
        return;
    }
    if let Some(site) = nominate(planner, action) {
        let mut entries = planner.vpl01.pending.borrow_mut();
        let (frozen, pending) = entries
            .entry(site.call)
            .or_insert_with(|| (site, Pending::default()));
        if *frozen != site {
            pending.poisoned = true;
        }
        if !pending.poisoned {
            observe(planner, values, action, phase, site, pending);
        }
    } else if let Some(call) = call
        && let Some((_, pending)) = planner.vpl01.pending.borrow_mut().get_mut(&call)
    {
        pending.poisoned = true;
    }
    #[cfg(feature = "loan-observation-test-support")]
    record_test(planner, values, action, phase);
}

#[cfg(feature = "loan-observation-test-support")]
fn record_test(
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
        observe(planner, values, action, phase, *site, pending);
    });
}

/// Run ordinary ownership once inside this explicit test observer. The output product
/// is unmodified; no missing observation confers authority. Repeated nominations poison
/// the call rather than merging evidence.
#[cfg(feature = "loan-observation-test-support")]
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
