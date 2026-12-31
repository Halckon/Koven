//! Exact readonly List element → two class-field lexical binding nomination.
//! Shared pure matcher for ordinary checking and the historical private probe.
use super::*;
use crate::ownership_checking::{BorrowBindingStorage, UnitLoanTarget};
use crate::{
    ast::ItemId,
    name_resolution::{CompilationUnitNames, SourceUnitInput, SymbolKind},
    parser::{
        FunctionBody, FunctionForm, IntegerLiteralKind, Item, LiteralKind, Statement, VariableKind,
    },
    type_checking::{
        CompilationUnitTypes, ContainerConstructionKind, NominalKind, SequentialContainerKind,
        UnitAggregateProjectionDescriptor, UnitAggregateProjectionKind,
        UnitAggregateProjectionReceiver, UnitContainerAppendDescriptor, UnitElementPlaceDescriptor,
        UnitItemId, UnitStatementId, UnitTypeId,
    },
};
use std::{collections::BTreeMap, sync::Arc};
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::ownership_checking::compilation_unit::dataflow) struct Candidate {
    pub(super) owner: UnitSymbolId,
    pub(super) binding: UnitSymbolId,
    pub(super) function: UnitItemId,
    pub(super) formation: UnitExpressionId,
    pub(super) initializer: UnitExpressionId,
    pub(super) address: UnitElementPlaceDescriptor,
    pub(super) fields: [UnitAggregateProjectionDescriptor; 2],
    pub(super) index: u32,
    pub(super) conflicting_move_control: bool,
    pub(super) output: UnitStatementId,
}

pub(super) type Unique<K, V> = BTreeMap<K, Option<V>>;
pub(super) fn unique<K: Ord, V>(map: &mut Unique<K, V>, key: K, value: V) {
    map.entry(key)
        .and_modify(|row| *row = None)
        .or_insert(Some(value));
}

// Authenticated one-analysis roster and descriptor indexes. Duplicate rows
// are permanently ambiguous; not a first-match permission. Index once per
// complete Unit, not once per borrow.
pub(in crate::ownership_checking::compilation_unit::dataflow) struct Index {
    pub(super) analysis: Arc<()>,
    pub(super) fields: Unique<UnitExpressionId, UnitAggregateProjectionDescriptor>,
    appends: Unique<UnitExpressionId, UnitContainerAppendDescriptor>,
    vpl_nominals: Unique<UnitTypeId, (UnitSymbolId, UnitTypeId)>,
    pub(super) elements: Unique<UnitExpressionId, UnitElementPlaceDescriptor>,
    pub(super) formations:
        Unique<UnitExpressionId, crate::type_checking::UnitContainerConstructionDescriptor>,
    pub(super) bodies: Unique<UnitExpressionId, ItemId>,
    pub(super) nominal_fields: Unique<(UnitTypeId, UnitSymbolId), UnitTypeId>,
}
impl Index {
    pub(in crate::ownership_checking::compilation_unit::dataflow) fn new(
        typed: &CompilationUnitTypes,
        names: &CompilationUnitNames,
        inputs: &[SourceUnitInput<'_>],
    ) -> Self {
        let mut result = Self {
            analysis: typed.analysis_owner().clone(),
            fields: BTreeMap::new(),
            appends: BTreeMap::new(),
            vpl_nominals: BTreeMap::new(),
            elements: BTreeMap::new(),
            formations: BTreeMap::new(),
            bodies: BTreeMap::new(),
            nominal_fields: BTreeMap::new(),
        };
        for &row in typed.aggregate_projections() {
            unique(&mut result.fields, row.expression(), row);
        }
        for &row in typed.container_appends() {
            unique(&mut result.appends, row.expression(), row);
        }
        for &row in typed.element_places() {
            unique(&mut result.elements, row.expression(), row);
        }
        for row in typed.container_constructions() {
            unique(&mut result.formations, row.expression(), row.clone());
        }
        for declaration in typed.signatures().declarations() {
            let Some(nominal) = declaration.nominal() else {
                continue;
            };
            if nominal.kind() == NominalKind::ValueClass && nominal.type_parameters().is_empty() {
                result
                    .vpl_nominals
                    .entry(nominal.ty())
                    .and_modify(|row| *row = None)
                    .or_insert_with(|| vpl_nominal_field(typed, nominal));
            }
            if nominal.kind() != NominalKind::Class || !nominal.type_parameters().is_empty() {
                continue;
            }
            for field in nominal.fields() {
                unique(
                    &mut result.nominal_fields,
                    (nominal.ty(), field.symbol()),
                    field.ty(),
                );
            }
        }
        let mut parsed = std::collections::HashMap::new();
        for input in inputs {
            parsed
                .entry(input.source_id())
                .and_modify(|row| *row = None)
                .or_insert(Some(input.parsed()));
        }
        for row in names.index().declarations() {
            if row.kind() != SymbolKind::Function {
                continue;
            }
            let Some(source) = names.index().source_units().get(row.source_unit().index()) else {
                continue;
            };
            if source.id() != row.source_unit() || source.source_id() != row.name_span().source_id()
            {
                continue;
            }
            let Some(Some(file)) = parsed.get(&source.source_id()) else {
                continue;
            };
            let ast = file.ast();
            let Ok(node) = ast.items().get(row.root()) else {
                continue;
            };
            let Item::Function {
                form:
                    FunctionForm::Explicit {
                        body: FunctionBody::Block(body),
                        ..
                    },
                ..
            } = node.payload()
            else {
                continue;
            };
            let Ok(block) = ast.statements().get(*body) else {
                continue;
            };
            let Statement::Block { elements } = block.payload() else {
                continue;
            };
            let Some(&binding) = elements.get(1) else {
                continue;
            };
            let Ok(statement) = ast.statements().get(binding) else {
                continue;
            };
            let Statement::LocalVariable { declaration } = statement.payload() else {
                continue;
            };
            let Ok(local) = ast.items().get(*declaration) else {
                continue;
            };
            let Item::Variable {
                kind: VariableKind::BorrowVal(_),
                initializer,
                ..
            } = local.payload()
            else {
                continue;
            };
            unique(
                &mut result.bodies,
                UnitExpressionId::new(row.source_unit(), *initializer),
                row.root(),
            );
        }
        result
    }
    // Reuse the same-analysis duplicate-aware aggregate/element indexes for
    // the exact VPL pending loan; no new unit-wide scan per candidate.
    pub(in crate::ownership_checking::compilation_unit::dataflow) fn vpl_nominal(
        &self,
        typed: &CompilationUnitTypes,
        owner: UnitTypeId,
    ) -> Option<(UnitSymbolId, UnitTypeId)> {
        Arc::ptr_eq(&self.analysis, typed.analysis_owner()).then_some(())?;
        self.vpl_nominals.get(&owner).copied().flatten()
    }
    pub(in crate::ownership_checking::compilation_unit::dataflow) fn vpl_field(
        &self,
        typed: &CompilationUnitTypes,
        expr: UnitExpressionId,
    ) -> Option<UnitAggregateProjectionDescriptor> {
        Arc::ptr_eq(&self.analysis, typed.analysis_owner()).then_some(())?;
        self.fields.get(&expr).copied().flatten()
    }
    pub(in crate::ownership_checking::compilation_unit::dataflow) fn vpl_element(
        &self,
        typed: &CompilationUnitTypes,
        expr: UnitExpressionId,
    ) -> Option<UnitElementPlaceDescriptor> {
        Arc::ptr_eq(&self.analysis, typed.analysis_owner()).then_some(())?;
        self.elements.get(&expr).copied().flatten()
    }
    pub(in crate::ownership_checking::compilation_unit::dataflow) fn vpl_construction(
        &self,
        typed: &CompilationUnitTypes,
        expr: UnitExpressionId,
    ) -> Option<&crate::type_checking::UnitContainerConstructionDescriptor> {
        Arc::ptr_eq(&self.analysis, typed.analysis_owner()).then_some(())?;
        self.formations.get(&expr)?.as_ref()
    }
    pub(in crate::ownership_checking::compilation_unit::dataflow) fn vpl_append(
        &self,
        typed: &CompilationUnitTypes,
        expr: UnitExpressionId,
    ) -> Option<UnitContainerAppendDescriptor> {
        Arc::ptr_eq(&self.analysis, typed.analysis_owner()).then_some(())?;
        self.appends.get(&expr).copied().flatten()
    }
}

// Classify each concrete nominal once in the unit index. A VPL-01 value
// has exactly one MutableList<Int> field, one ordinary non-null Resource
// sibling with deinit, and only Copyable other fields.
fn vpl_nominal_field(
    typed: &CompilationUnitTypes,
    nominal: &crate::type_checking::UnitNominalSignature,
) -> Option<(UnitSymbolId, UnitTypeId)> {
    use crate::type_checking::Copyability;
    if typed.copyability(nominal.ty()) != Copyability::MoveOnly {
        return None;
    }
    let int = typed.types().builtin(BuiltinType::Int)?;
    let mut selected = None;
    let mut resources = 0;
    for field in nominal.fields() {
        if matches!(typed.types().get(field.ty()), Some(UnitTypeKind::Intrinsic { constructor: IntrinsicTypeConstructor::MutableList, arguments }) if arguments.as_slice() == [int])
        {
            if selected.replace((field.symbol(), field.ty())).is_some() {
                return None;
            }
            continue;
        }
        if typed.copyability(field.ty()) == Copyability::Copyable {
            continue;
        }
        let UnitTypeKind::Nominal {
            declaration,
            arguments,
        } = typed.types().get(field.ty())?
        else {
            return None;
        };
        let resource = typed.signatures().declaration(*declaration)?.nominal()?;
        if !arguments.is_empty() || resource.kind() != NominalKind::Class || !resource.has_deinit()
        {
            return None;
        }
        resources += 1;
    }
    (resources == 1).then_some(selected).flatten()
}

fn local(
    checker: &Checker<'_>,
    statement: StatementId,
) -> Option<(VariableKind, NameMarker, ExpressionId)> {
    let ast = checker.parsed.ast();
    let Statement::LocalVariable { declaration } = ast.statements().get(statement).ok()?.payload()
    else {
        return None;
    };
    let Item::Variable {
        kind,
        name,
        initializer,
        ..
    } = ast.items().get(*declaration).ok()?.payload()
    else {
        return None;
    };
    Some((*kind, *name, *initializer))
}

fn named(checker: &Checker<'_>, id: ExpressionId) -> Option<UnitSymbolId> {
    let node = checker.parsed.ast().expressions().get(id).ok()?;
    if !matches!(node.payload(), Expression::Name) {
        return None;
    }
    let root = checker.reference_symbol(node.span())?;
    let row = checker
        .names
        .source_units()
        .get(root.source_unit().index())?
        .resolution()
        .symbols()
        .get(root.symbol().index())?;
    (root.source_unit() == checker.source_unit
        && row.id() == root.symbol()
        && row.kind() == SymbolKind::Variable
        && !row.is_synthetic())
    .then_some(root)
}

// Exact initial direct-body slice. The extra move statement is a diagnostic
// control only, not an admissible continuation. No other uses or escaping
// body form are represented by this staged request.
fn authored_body(
    checker: &Checker<'_>,
    index: &Index,
    name: NameMarker,
    init: ExpressionId,
    root: UnitSymbolId,
) -> Option<(ItemId, ExpressionId, bool, UnitStatementId)> {
    let ast = checker.parsed.ast();
    let binding = *checker.marker_symbol(name)?;
    let item_id = *index.bodies.get(&checker.unit_expression(init))?.as_ref()?;
    let item = ast.items().get(item_id).ok()?;
    let Item::Function {
        extension_receiver: None,
        type_parameters,
        parameters,
        form:
            FunctionForm::Explicit {
                result_source: None,
                body: FunctionBody::Block(body),
                ..
            },
        ..
    } = item.payload()
    else {
        return None;
    };
    if !type_parameters.is_empty() || !parameters.is_empty() {
        return None;
    }
    let Statement::Block { elements } = ast.statements().get(*body).ok()?.payload() else {
        return None;
    };
    let (owner_stmt, bind_stmt, move_stmt, output) = match elements.as_slice() {
        [owner, bind, output] => (*owner, *bind, None, *output),
        [owner, bind, moved, output] => (*owner, *bind, Some(*moved), *output),
        _ => return None,
    };
    let Some((VariableKind::BorrowVal(_), actual_name, actual_init)) = local(checker, bind_stmt)
    else {
        return None;
    };
    if actual_name != name || actual_init != init {
        return None;
    }
    let (VariableKind::Val, owner_name, formation) = local(checker, owner_stmt)? else {
        return None;
    };
    if checker.marker_symbol(owner_name).copied() != Some(root) {
        return None;
    }
    if let Some(moved) = move_stmt {
        let (VariableKind::Val, _, operand) = local(checker, moved)? else {
            return None;
        };
        if named(checker, operand) != Some(root) {
            return None;
        }
    }
    let Statement::Expression { expression } = ast.statements().get(output).ok()?.payload() else {
        return None;
    };
    let Expression::Call { arguments, .. } = ast.expressions().get(*expression).ok()?.payload()
    else {
        return None;
    };
    let [argument] = arguments.as_slice() else {
        return None;
    };
    let desc = checker.typed.call(checker.unit_expression(*expression))?;
    if !desc.prints_line()
        || desc.receiver().is_some()
        || !matches!(desc.arguments(), [arg] if arg.mode() == ParameterMode::Borrow && arg.argument_index() == 0)
        || named(checker, argument.value) != Some(binding)
    {
        return None;
    }
    Some((
        item_id,
        formation,
        move_stmt.is_some(),
        UnitStatementId::new(checker.source_unit, output),
    ))
}

fn plain_field(
    checker: &Checker<'_>,
    index: &Index,
    field: ExpressionId,
) -> Option<(UnitAggregateProjectionDescriptor, ExpressionId)> {
    let node = checker.parsed.ast().expressions().get(field).ok()?;
    let Expression::Member {
        receiver,
        safe: false,
        ..
    } = node.payload()
    else {
        return None;
    };
    let id = checker.unit_expression(field);
    let row = *index.fields.get(&id)?.as_ref()?;
    if row.expression() != id
        || row.kind() != UnitAggregateProjectionKind::Field
        || row.receiver()
            != UnitAggregateProjectionReceiver::Expression(checker.unit_expression(*receiver))
        || checker.field_kinds.get(&row.field()) != Some(&VariableKind::Val)
        || checker.typed.expression_type(id) != Some(row.ty())
    {
        return None;
    }
    Some((row, *receiver))
}

fn concrete_field(
    checker: &Checker<'_>,
    indexes: &Index,
    parent: UnitTypeId,
    row: UnitAggregateProjectionDescriptor,
) -> Option<()> {
    let UnitTypeKind::Nominal {
        declaration,
        arguments,
    } = checker.typed.types().get(parent)?
    else {
        return None;
    };
    let nominal = checker
        .typed
        .signatures()
        .declaration(*declaration)?
        .nominal()?;
    if !arguments.is_empty()
        || !nominal.type_parameters().is_empty()
        || nominal.kind() != NominalKind::Class
    {
        return None;
    }
    (indexes.nominal_fields.get(&(parent, row.field())) == Some(&Some(row.ty()))).then_some(())
}

pub(super) fn candidate(
    checker: &Checker<'_>,
    indexes: &Index,
    name: NameMarker,
    initializer: ExpressionId,
    state: &State,
) -> Option<Candidate> {
    if !Arc::ptr_eq(&indexes.analysis, checker.typed.analysis_owner())
        || checker.current_receiver.is_some()
        || checker.checking_borrow_return
    {
        return None;
    }
    let (leaf, middle_id) = plain_field(checker, indexes, initializer)?;
    let (middle, element) = plain_field(checker, indexes, middle_id)?;
    let ast = checker.parsed.ast();
    let Expression::Index { receiver, index } = ast.expressions().get(element).ok()?.payload()
    else {
        return None;
    };
    let root = named(checker, *receiver)?;
    let binding = *checker.marker_symbol(name)?;
    let (function, formation, conflicting_move_control, output) =
        authored_body(checker, indexes, name, initializer, root)?;
    if root == binding
        || checker.variable_kinds.get(&root) != Some(&VariableKind::Val)
        || !checker.is_move_only_variable(root)
        || !checker.indexed_lexical_formed.contains(&root)
        || state.moved.contains_key(&root)
        || state.non_owning.contains_key(&root)
        || state.borrow_bindings.contains_key(&root)
        || !state.loans.is_empty()
    {
        return None;
    }
    let index_node = ast.expressions().get(*index).ok()?;
    if !matches!(
        index_node.payload(),
        Expression::Literal(LiteralKind::Integer(IntegerLiteralKind::Unsuffixed))
    ) {
        return None;
    }
    let value = checker
        .sources
        .slice(index_node.span())
        .ok()?
        .parse::<u32>()
        .ok()?;
    if value > i32::MAX as u32
        || checker
            .typed
            .expression_type(checker.unit_expression(*index))
            != checker.typed.types().builtin(BuiltinType::Int)
    {
        return None;
    }
    let id = checker.unit_expression(element);
    let address = *indexes.elements.get(&id)?.as_ref()?;
    if address.expression() != id
        || address.container() != SequentialContainerKind::List
        || address.is_mutable()
        || address.receiver() != checker.unit_expression(*receiver)
        || address.index() != checker.unit_expression(*index)
    {
        return None;
    }
    let root_type = checker.typed.symbol_type(root)?;
    if checker.typed.is_resource_type(root_type) != Some(false) {
        return None;
    }
    let UnitTypeKind::Intrinsic {
        constructor: IntrinsicTypeConstructor::List,
        arguments,
    } = checker.typed.types().get(root_type)?
    else {
        return None;
    };
    if arguments.as_slice() != [address.element_type()]
        || checker.typed.expression_type(address.receiver()) != Some(root_type)
        || checker.typed.expression_type(id) != Some(address.element_type())
    {
        return None;
    }
    let formation = checker.unit_expression(formation);
    let formed = indexes.formations.get(&formation)?.as_ref()?;
    if formed.expression() != formation
        || formed.kind() != ContainerConstructionKind::ListForm
        || formed.container() != SequentialContainerKind::List
        || formed.container_type() != root_type
        || formed.element_type() != address.element_type()
    {
        return None;
    }
    concrete_field(checker, indexes, address.element_type(), middle)?;
    concrete_field(checker, indexes, middle.ty(), leaf)?;
    if checker.typed.types().builtin(BuiltinType::String) != Some(leaf.ty())
        || checker.typed.symbol_type(binding) != Some(leaf.ty())
    {
        return None;
    }
    Some(Candidate {
        owner: root,
        binding,
        function: UnitItemId::new(checker.source_unit, function),
        formation,
        initializer: checker.unit_expression(initializer),
        address,
        fields: [middle, leaf],
        index: value,
        conflicting_move_control,
        output,
    })
}

pub(super) fn committed_matches(
    selected: Candidate,
    fact: &BorrowBindingFact<UnitExpressionId, UnitSymbolId, UnitLoanTarget>,
    state: &State,
) -> bool {
    if fact.binding() != selected.binding
        || fact.initializer() != selected.initializer
        || fact.storage() != BorrowBindingStorage::BorrowedStorage
        || fact.parent().is_some()
        || fact.source_loan().is_some()
        || fact.upstream_range_source().is_some()
        || fact.is_cursor()
        || state.non_owning.get(&selected.binding) != Some(&fact.marker_span())
        || !state
            .borrow_bindings
            .get(&selected.binding)
            .is_some_and(|place| place.is_root() && place.root() == selected.owner)
        || !matches!(fact.origin(), UnitLoanTarget::Place(place) if place.is_root() && place.root() == selected.owner)
        || !matches!(state.loans.as_slice(), [loan] if loan.owner == ActiveLoanOwner::BorrowBinding(selected.binding)
            && loan.kind == LoanKind::Shared && !loan.reserved && loan.origin == fact.marker_span()
            && matches!(&loan.target, ActiveLoanTarget::Place(place) if place.is_root() && place.root() == selected.owner))
    {
        return false;
    }
    true
}

use crate::ownership_checking::{
    OwnershipDeferredReason, UnitDropPoint, UnitDropTarget, UnitIterationCleanupAction,
    UnitLoanAction, UnitLoanActionId, UnitOwnershipDeferredFact,
};
use crate::source::SourceId;

/// Sealed ordinary, exact readonly indexed lexical String borrow.
/// This is not general element disjointness or a callable escape certificate.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UnitIndexedLexicalBorrow {
    candidate: Candidate,
    source: SourceId,
    marker: Span,
    owner_origin: Span,
    actions: [UnitLoanActionId; 2],
}
impl UnitIndexedLexicalBorrow {
    /// Source containing the authenticated function and all recorded spans.
    pub const fn source(&self) -> SourceId {
        self.source
    }
    /// Authored function owning this exact lexical borrow.
    pub const fn function(&self) -> UnitItemId {
        self.candidate.function
    }
    /// Named readonly List owner retained through the lexical output.
    pub const fn owner(&self) -> UnitSymbolId {
        self.candidate.owner
    }
    /// Lexical Shared borrow binding introduced by the initializer.
    pub const fn binding(&self) -> UnitSymbolId {
        self.candidate.binding
    }
    /// Initializer expression whose committed address was verified.
    pub const fn initializer(&self) -> UnitExpressionId {
        self.candidate.initializer
    }
    /// Checked List element address descriptor for the constant index.
    pub const fn address(&self) -> UnitElementPlaceDescriptor {
        self.candidate.address
    }
    /// Two ordered checked class-field projections from the element to String.
    pub const fn fields(&self) -> [UnitAggregateProjectionDescriptor; 2] {
        self.candidate.fields
    }
    /// Checked container formation expression for the named owner.
    pub const fn formation(&self) -> UnitExpressionId {
        self.candidate.formation
    }
    /// Constant element index proved by the checked address.
    pub const fn index(&self) -> u32 {
        self.candidate.index
    }
    /// Final output statement after which the borrow ends and owner drops.
    pub const fn output(&self) -> UnitStatementId {
        self.candidate.output
    }
    /// Original lexical borrow marker span.
    pub const fn marker(&self) -> Span {
        self.marker
    }
    /// Declaration span of the owner matched by its cleanup action.
    pub const fn owner_origin(&self) -> Span {
        self.owner_origin
    }
    /// Ordered actual action identities: lexical borrow end, then owner drop.
    pub fn actions(&self) -> &[UnitLoanActionId; 2] {
        &self.actions
    }
}
pub(super) fn record_commit(checker: &mut Checker<'_>, site: Candidate, valid: bool) {
    checker
        .indexed_lexical_committed
        .entry(site.initializer)
        .and_modify(|row| *row = None)
        .or_insert(valid.then_some(site));
}
pub(in crate::ownership_checking::compilation_unit::dataflow) fn address(
    checker: &Checker<'_>,
    expression: UnitExpressionId,
) -> Option<ExpressionId> {
    let site = checker
        .indexed_lexical_committed
        .get(&expression)?
        .as_ref()?;
    (expression.source_unit() == checker.source_unit)
        .then_some(site.address.expression().expression())
}
pub(in crate::ownership_checking::compilation_unit::dataflow) fn record_address(
    addresses: &mut Unique<UnitExpressionId, ExpressionId>,
    expression: UnitExpressionId,
    address: ExpressionId,
) {
    unique(addresses, expression, address);
}

pub(in crate::ownership_checking::compilation_unit::dataflow) fn seal_source(
    checker: &Checker<'_>,
    analysis: &super::super::drop_planner::Analysis,
    out: &mut BTreeMap<UnitItemId, UnitIndexedLexicalBorrow>,
    deferred: &mut Vec<UnitOwnershipDeferredFact>,
) {
    if checker.indexed_lexical_committed.is_empty()
        || !checker.diagnostics.is_empty()
        || !checker.checker_deferred.is_empty()
        || !analysis.deferred.is_empty()
    {
        return;
    }
    let source = checker.parsed.source_id();
    let unit = checker.source_unit;
    let mut bindings = BTreeMap::new();
    let mut formed = BTreeMap::new();
    let mut ends = BTreeMap::new();
    let mut drops = BTreeMap::new();
    for row in &checker.borrow_results.bindings {
        unique(&mut bindings, row.binding(), row);
    }
    for root in &checker.formed_owned_locals {
        unique(&mut formed, *root, ());
    }
    for row in &analysis.no_carry.ends {
        unique(&mut ends, row.binding(), row);
    }
    for row in &analysis.drops {
        if let UnitDropTarget::Named(root) = row.target() {
            unique(&mut drops, root, row);
        }
    }
    let catalog = match analysis.loan_action_observations.as_slice() {
        [catalog] if catalog.source() == unit => Some(catalog),
        _ => None,
    };
    let mut action_ends = BTreeMap::new();
    let mut action_drops = BTreeMap::new();
    if let Some(catalog) = catalog {
        for (i, row) in catalog.actions().iter().enumerate() {
            match row {
                UnitLoanAction::BorrowBindingEnd(end) => {
                    unique(&mut action_ends, end.binding(), (i, end))
                }
                UnitLoanAction::Cleanup {
                    point,
                    action: UnitIterationCleanupAction::Drop(drop),
                } => {
                    if let UnitDropTarget::Named(root) = drop.target() {
                        unique(&mut action_drops, root, (i, *point, drop));
                    }
                }
                _ => {}
            }
        }
    }
    for (&expression, site) in &checker.indexed_lexical_committed {
        let seal = || -> Option<UnitIndexedLexicalBorrow> {
            let site = *site.as_ref()?;
            if site.conflicting_move_control
                || site.initializer != expression
                || expression.source_unit() != unit
                || site.function.source_unit() != unit
                || site.owner.source_unit() != unit
                || site.binding.source_unit() != unit
                || site.output.source_unit() != unit
                || analysis.indexed_lexical_addresses.get(&expression)
                    != Some(&Some(site.address.expression().expression()))
                || formed.get(&site.owner) != Some(&Some(()))
            {
                return None;
            }
            let row = checker.names.source_units().get(unit.index())?;
            let actual = row
                .resolution()
                .symbols()
                .get(site.owner.symbol().index())?;
            let binding = *bindings.get(&site.binding)?.as_ref()?;
            let marker = binding.marker_span();
            let owner_origin = actual.span();
            if row.source_unit() != unit
                || actual.id() != site.owner.symbol()
                || marker.source_id() != source
                || owner_origin.source_id() != source
                || binding.initializer() != expression
                || binding.storage() != BorrowBindingStorage::BorrowedStorage
                || binding.parent().is_some()
                || binding.source_loan().is_some()
                || binding.upstream_range_source().is_some()
                || binding.is_cursor()
                || !matches!(binding.origin(),UnitLoanTarget::Place(place) if place.is_root() && place.root()==site.owner)
            {
                return None;
            }
            let point = UnitDropPoint::AfterStatement(site.output);
            let end = *ends.get(&site.binding)?.as_ref()?;
            let drop = *drops.get(&site.owner)?.as_ref()?;
            let (ei, ae) = *action_ends.get(&site.binding)?.as_ref()?;
            let (di, dp, ad) = *action_drops.get(&site.owner)?.as_ref()?;
            if end.point() != point
                || drop.point() != point
                || dp != point
                || drop.value_origin() != owner_origin
                || drop.is_conditional_temporary()
                || ae != end
                || ad != drop
                || ei >= di
            {
                return None;
            }
            let catalog = catalog?;
            let actions = [catalog.action_id(ei)?, catalog.action_id(di)?];
            Some(UnitIndexedLexicalBorrow {
                candidate: site,
                source,
                marker,
                owner_origin,
                actions,
            })
        }();
        if let Some(seal) = seal {
            if out.insert(seal.function(), seal).is_none() {
                continue;
            }
        }
        deferred.push(UnitOwnershipDeferredFact::new(
            expression,
            OwnershipDeferredReason::IndexPlace,
        ));
    }
}
