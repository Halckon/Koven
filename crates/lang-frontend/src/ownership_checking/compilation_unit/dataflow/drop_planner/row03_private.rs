//! Private Row03 observations only. Tokens follow the actual local planner
//! states; they never authorize a drop or change ordinary availability.
use super::*;
use crate::{
    name_resolution::{ScopeKind, SourceUnitInput, SymbolKind, ValidatedCompilationUnitNames},
    ownership_checking::{
        CompilationUnitOwnership, LoanKind, UnitIterationCleanupAction, UnitLoanFact,
        UnitLoanTarget,
    },
    parser::{LiteralKind, NameMarker, PrefixOperator, VariableKind, WhenCondition},
    source::{SourceId, SourceMap},
    type_checking::{
        CallableResultSource, TypeEnvironment, UnitAggregateProjectionReceiver, UnitTypeRefId,
        ValidatedCompilationUnitTypes,
    },
};
use std::{cell::RefCell, sync::Arc};

#[derive(Clone, Debug)]
pub(super) struct Generation {
    pub(super) root: UnitSymbolId,
    token: Arc<()>,
    pub(super) removed_end: Option<bool>,
}

impl Generation {
    pub(super) fn same(&self, other: &Self) -> bool {
        self.root == other.root && Arc::ptr_eq(&self.token, &other.token)
    }
}

/// Nominations are not authority: the actual planner independently resolves
/// the loop, binding, typed calls, Result cases and explicit source projections.
#[derive(Clone, Copy, Debug)]
pub struct Row03Site {
    /// Nominated source identity for the actual unit.
    pub source: SourceId,
    /// Nominated per-round Result owner symbol.
    pub root: UnitSymbolId,
    /// Nominated containing loop statement.
    pub loop_statement: UnitStatementId,
    /// Nominated terminal control expression within the loop.
    pub control: UnitExpressionId,
}

#[derive(Clone, Copy, Debug)]
struct Shape {
    body: StatementId,
    binding: StatementId,
    birth: ExpressionId,
    take: ExpressionId,
    child: UnitSymbolId,
    child_binding: StatementId,
    append_argument: ExpressionId,
    append: UnitExpressionId,
    or: ExpressionId,
    timeout: ExpressionId,
    argument: ExpressionId,
}

/// Snapshot of the actual planner state at one observed control edge.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row03EdgeObservation {
    /// Authored branch ordinal supplied by the planner.
    pub branch: usize,
    /// Whether the nominated root is present in this state.
    pub root_present: bool,
    /// Whether the actual root matches the originally formed owner and token.
    pub same_generation: bool,
    /// Whether the planner considers this state settled.
    pub settled: bool,
    /// Removal flag for the matching generation, absent if not retained or unknown.
    pub removed_end: Option<bool>,
    /// Owner symbols actually retained in the planner state.
    pub owners: Vec<UnitSymbolId>,
}

/// Counts and observations, not a lowering receipt. In particular the
/// normal-return removal of a pending loan is not a published direct-call End.
#[derive(Clone, Debug, Default)]
pub struct Row03Observation {
    /// Count of matching loop-local root formations observed.
    pub formed: usize,
    /// Root take sites and whether each matches the exact formed owner and transfer.
    pub root_takes: Vec<(UnitExpressionId, bool)>,
    /// Count of matching payload-child bindings observed after the root take.
    pub child_bound: usize,
    /// Authenticated append call and child symbol identified from the source shape.
    pub append: Option<(UnitExpressionId, UnitSymbolId)>,
    /// Child take sites and whether each matches the expected append argument transfer.
    pub child_takes: Vec<(UnitExpressionId, bool)>,
    /// Actual matching pending Shared call loans removed by the planner.
    pub removed_call_loans: Vec<UnitLoanFact>,
    /// Number of ordinary published direct-call ends matching those removed loans.
    pub published_call_ends: usize,
    /// Actual branch-state snapshots for each observed short-circuit control.
    pub short_circuit: Vec<Vec<Row03EdgeObservation>>,
    /// Actual branch-state snapshots for each observed terminal control.
    pub terminal: Vec<Vec<Row03EdgeObservation>>,
    /// Actual state snapshot at each matching natural loop-body closure.
    pub natural_body: Vec<Row03EdgeObservation>,
    /// Named-root drop fact count at each matching natural loop-body closure.
    pub natural_root_drops: Vec<usize>,
}

struct Request {
    site: Row03Site,
    typed: Arc<()>,
    shape: Option<Shape>,
    generation: Option<Generation>,
    root_owner: Option<OwnedValue>,
    child_owner: Option<OwnedValue>,
    observed: Row03Observation,
}

thread_local! { static REQUEST: RefCell<Option<Request>> = const { RefCell::new(None) }; }

fn same_product(request: &Request, planner: &DropPlanner<'_, '_>) -> bool {
    request.site.source == planner.checker.parsed.source_id()
        && request.site.root.source_unit() == planner.checker.source_unit
        && Arc::ptr_eq(&request.typed, planner.checker.typed.analysis_owner())
}

fn shape(planner: &DropPlanner<'_, '_>, site: Row03Site) -> Option<Shape> {
    let checker = planner.checker;
    let typed = checker.typed;
    if checker.constant_control
        || !checker.diagnostics.is_empty()
        || !planner.resource_deferred.is_empty()
    {
        return None;
    }
    let ast = checker.parsed.ast();
    let stmt = |id| ast.statements().get(id).ok().map(|n| n.payload());
    let expr = |id| ast.expressions().get(id).ok().map(|n| n.payload());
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
    let leaf = |id| match stmt(id)? {
        Statement::Expression { expression } => Some(*expression),
        _ => None,
    };
    let block = |id| match stmt(id)? {
        Statement::Block { elements } | Statement::ControlBody { elements } => {
            Some(elements.as_slice())
        }
        _ => None,
    };
    let reference = |id| {
        let node = ast.expressions().get(id).ok()?;
        matches!(node.payload(), Expression::Name).then(|| checker.reference_symbol(node.span()))?
    };
    let item = planner.function_block_item?;
    let Item::Function {
        name: NameMarker::Present(name),
        extension_receiver: None,
        type_parameters,
        form,
        ..
    } = ast.items().get(item).ok()?.payload()
    else {
        return None;
    };
    if checker
        .receiver_context(NameMarker::Present(*name))
        .is_some()
        || !type_parameters.is_empty()
    {
        return None;
    }
    let unit = checker.source_unit;
    let source = checker.names.index().source_units().get(unit.index())?;
    let local_names = checker.names.source_units().get(unit.index())?;
    let resolution = local_names.resolution();
    let symbol = *checker.marker_symbol(NameMarker::Present(*name))?;
    let function = resolution.symbols().get(symbol.symbol().index())?;
    let scope = resolution.scopes().get(function.scope().index())?;
    if source.id() != unit
        || source.source_id() != site.source
        || local_names.source_unit() != unit
        || resolution.source_id() != site.source
        || symbol.source_unit() != unit
        || function.id() != symbol.symbol()
        || function.kind() != SymbolKind::Function
        || function.is_synthetic()
        || function.span() != *name
        || scope.id() != function.scope()
        || scope.kind() != ScopeKind::File
        || scope.parent().is_some()
    {
        return None;
    }
    let mut declarations =
        checker.names.index().declarations().iter().filter(|row| {
            row.source_unit() == unit && row.root() == item && row.name_span() == *name
        });
    let declaration = declarations.next()?;
    if declarations.next().is_some() || declaration.kind() != SymbolKind::Function {
        return None;
    }
    let signature = typed
        .signatures()
        .declaration(declaration.id())?
        .callable()?;
    if signature.target() != crate::type_checking::UnitCallableTarget::Declaration(declaration.id())
        || signature.receiver().is_some()
        || signature.extension_receiver_symbol().is_some()
        || !signature.type_parameters().is_empty()
        || !signature.has_body()
        || signature.return_type() != typed.types().builtin(BuiltinType::Unit)?
    {
        return None;
    }
    let outer = match form {
        FunctionForm::ImplicitUnitBlock(body)
        | FunctionForm::Explicit {
            result_source: None,
            body: FunctionBody::Block(body),
            ..
        } => *body,
        _ => return None,
    };
    let [loop_id] = block(outer)? else {
        return None;
    };
    if *loop_id != site.loop_statement.statement() {
        return None;
    }
    let Statement::While {
        condition, body, ..
    } = stmt(*loop_id)?
    else {
        return None;
    };
    if !matches!(
        expr(*condition)?,
        Expression::Literal(LiteralKind::Boolean(true))
    ) {
        return None;
    }
    let [binding, terminal] = block(*body)? else {
        return None;
    };
    let (root, birth) = local(*binding)?;
    let control = leaf(*terminal)?;
    if root != site.root
        || checker.unit_expression(control) != site.control
        || typed.expression_type(site.control)? != typed.types().builtin(BuiltinType::Unit)?
    {
        return None;
    }
    let birth_id = checker.unit_expression(birth);
    let call = typed.call(birth_id)?;
    let root_ty = typed.symbol_type(root)?;
    if call.expression() != birth_id
        || call.result_source() != CallableResultSource::Owned
        || !matches!(
            call.target(),
            crate::type_checking::UnitCallTarget::Declaration(_)
                | crate::type_checking::UnitCallTarget::Symbol(_)
        )
        || call.aborts()
        || call.return_type() != root_ty
        || typed.expression_type(birth_id) != Some(root_ty)
        || typed.is_resource_type(root_ty) != Some(true)
        || !checker.entered_calls.contains(&birth_id)
        || checker.call_dispatch.get(&birth_id) != Some(&true)
    {
        return None;
    }
    let UnitTypeKind::Nominal {
        declaration,
        arguments,
    } = typed.types().get(root_ty)?
    else {
        return None;
    };
    let [ok_ty, err_ty] = arguments.as_slice() else {
        return None;
    };
    if *declaration != checker.names.builtin_result_declaration()?
        || typed.copyability(*ok_ty) != Copyability::MoveOnly
        || typed.copyability(*err_ty) != Copyability::MoveOnly
    {
        return None;
    }
    let nominal = typed.signatures().declaration(*declaration)?.nominal()?;
    let [ok_param, err_param] = nominal.type_parameters() else {
        return None;
    };
    let Expression::When {
        subject: Some(subject),
        entries,
        ..
    } = expr(control)?
    else {
        return None;
    };
    let [ok, err] = entries.as_slice() else {
        return None;
    };
    if reference(*subject)? != root || typed.when_closed_after(site.control) != Some(2) {
        return None;
    }
    let case = |entry: &crate::parser::WhenEntry, parameter| {
        let [
            WhenCondition::TypeTest {
                negated: false,
                type_ref,
                ..
            },
        ] = entry.conditions.as_slice()
        else {
            return None;
        };
        let ty = typed.type_ref_type(UnitTypeRefId::new(checker.source_unit, *type_ref))?;
        let UnitTypeKind::EnumCase { root: actual, case } = typed.types().get(ty)? else {
            return None;
        };
        if *actual != root_ty {
            return None;
        }
        let mut rows = nominal
            .enum_cases()
            .iter()
            .filter(|row| row.type_symbol() == *case);
        let [payload] = rows.next()?.payloads() else {
            return None;
        };
        if rows.next().is_some()
            || !matches!(typed.types().get(payload.ty()), Some(UnitTypeKind::TypeParameter(p)) if *p == parameter)
        {
            return None;
        }
        Some((ty, payload.symbol()))
    };
    let (ok_case, ok_field) = case(ok, *ok_param)?;
    let (err_case, err_field) = case(err, *err_param)?;
    if ok_field == err_field || ok_case == err_case {
        return None;
    }
    let projected = |id, case_ty, field, ty| {
        let id = checker.unit_expression(id);
        let projection = typed.aggregate_projection(id)?;
        let UnitAggregateProjectionReceiver::Expression(receiver) = projection.receiver() else {
            return None;
        };
        (projection.expression() == id
            && projection.field() == field
            && projection.ty() == ty
            && receiver.source_unit() == checker.source_unit
            && typed.expression_type(receiver) == Some(case_ty)
            && reference(receiver.expression())? == root)
            .then_some(())
    };
    let [child_binding, append] = block(ok.body)? else {
        return None;
    };
    let (child, take) = local(*child_binding)?;
    projected(take, ok_case, ok_field, *ok_ty)?;
    if typed.symbol_type(child)? != *ok_ty {
        return None;
    }
    let append = typed.container_append(checker.unit_expression(leaf(*append)?))?;
    if reference(append.element().expression())? != child || append.element_type() != *ok_ty {
        return None;
    }
    let [guard] = block(err.body)? else {
        return None;
    };
    let Expression::If {
        condition: or,
        then_branch,
        else_branch: None,
        ..
    } = expr(leaf(*guard)?)?
    else {
        return None;
    };
    let Expression::Binary {
        operator: BinaryOperator::LogicalOr,
        right,
        ..
    } = expr(*or)?
    else {
        return None;
    };
    let Expression::Prefix {
        operator: PrefixOperator::Not,
        operand: timeout,
        ..
    } = expr(*right)?
    else {
        return None;
    };
    let Expression::Call { arguments, .. } = expr(*timeout)? else {
        return None;
    };
    let [argument] = arguments.as_slice() else {
        return None;
    };
    let argument = argument.value;
    projected(argument, err_case, err_field, *err_ty)?;
    let abort = leaf(*then_branch).or_else(|| {
        let [statement] = block(*then_branch)? else {
            return None;
        };
        leaf(*statement)
    })?;
    let timeout_call = typed.call(checker.unit_expression(*timeout))?;
    let [param] = timeout_call.arguments() else {
        return None;
    };
    if timeout_call.aborts()
        || timeout_call.receiver().is_some()
        || !matches!(
            timeout_call.target(),
            crate::type_checking::UnitCallTarget::Declaration(_)
                | crate::type_checking::UnitCallTarget::Symbol(_)
        )
        || timeout_call.result_source() != CallableResultSource::Owned
        || param.mode() != ParameterMode::Borrow
        || param.parameter_type() != *err_ty
        || timeout_call.return_type() != typed.types().builtin(BuiltinType::Boolean)?
        || typed.expression_falls_through(checker.unit_expression(abort)) != Some(false)
    {
        return None;
    }
    Some(Shape {
        body: *body,
        binding: *binding,
        birth,
        take,
        child,
        child_binding: *child_binding,
        append_argument: append.element().expression(),
        append: append.expression(),
        or: *or,
        timeout: *timeout,
        argument,
    })
}

pub(super) fn bound(
    planner: &DropPlanner<'_, '_>,
    statement: StatementId,
    initializer: ExpressionId,
    symbol: UnitSymbolId,
    state: &mut ValueState,
) {
    REQUEST.with(|slot| {
        let mut slot = slot.borrow_mut();
        let Some(request) = slot.as_mut() else {
            return;
        };
        if !same_product(request, planner) {
            return;
        }
        if let Some(shape) = request.shape
            && symbol == shape.child
            && statement == shape.child_binding
            && initializer == shape.take
            && request.observed.root_takes.len() == 1
            && request.observed.root_takes[0].1
            && state.position(request.site.root).is_none()
            && state.row03_generation.is_none()
            && state.values.len() == 1
            && let Some(owner) = state.values.first()
            && owner.symbol == symbol
            && owner.scope_depth == planner.scope_depth
            && owner.indexed_generation.is_none()
        {
            request.observed.child_bound += 1;
            if request.child_owner.is_none() {
                request.child_owner = Some(owner.clone());
            }
        }
        if symbol != request.site.root {
            return;
        }
        let Some(shape) = shape(planner, request.site) else {
            return;
        };
        if statement != shape.binding
            || initializer != shape.birth
            || planner.loop_boundaries.len() != 1
            || !super::partial_resource::settled(state)
            || state.row03_generation.is_some()
        {
            return;
        }
        let [owner] = state.values.as_slice() else {
            return;
        };
        if owner.symbol != symbol
            || owner.scope_depth != planner.scope_depth
            || owner.scope_depth <= planner.loop_boundaries[0]
            || owner.indexed_generation.is_some()
        {
            return;
        }
        request.observed.formed += 1;
        if request.generation.is_some() {
            return;
        }
        let generation = Generation {
            root: symbol,
            token: Arc::new(()),
            removed_end: Some(false),
        };
        state.row03_generation = Some(generation.clone());
        request.generation = Some(generation);
        request.root_owner = Some(owner.clone());
        request.observed.append = Some((shape.append, shape.child));
        request.shape = Some(shape);
    });
}

// Match the real formed value, not just its stable symbol, and do not
// confuse this private loop token with an existing indexed-List generation.
fn matches_formed(expected: Option<&OwnedValue>, actual: Option<&OwnedValue>) -> bool {
    expected.zip(actual).is_some_and(|(expected, actual)| {
        expected == actual
            && expected.indexed_generation.is_none()
            && actual.indexed_generation.is_none()
    })
}

fn matches_generation(request: &Request, state: &ValueState) -> bool {
    request
        .generation
        .as_ref()
        .zip(state.row03_generation.as_ref())
        .is_some_and(|(a, b)| a.same(b))
        && matches_formed(
            request.root_owner.as_ref(),
            state
                .position(request.site.root)
                .and_then(|index| state.values.get(index)),
        )
}

fn snapshot(request: &Request, branch: usize, state: &ValueState) -> Row03EdgeObservation {
    Row03EdgeObservation {
        branch,
        root_present: state.position(request.site.root).is_some(),
        same_generation: matches_generation(request, state),
        settled: super::partial_resource::settled(state),
        removed_end: state
            .row03_generation
            .as_ref()
            .filter(|_| matches_generation(request, state))
            .and_then(|generation| generation.removed_end),
        owners: state.values.iter().map(|owner| owner.symbol).collect(),
    }
}

pub(super) fn taken(
    planner: &DropPlanner<'_, '_>,
    expression: ExpressionId,
    symbol: UnitSymbolId,
    before_generation: Option<&Generation>,
    returned: Option<&OwnedValue>,
    state: &ValueState,
) {
    REQUEST.with(|slot| {
        let mut slot = slot.borrow_mut();
        let Some(request) = slot.as_mut().filter(|r| same_product(r, planner)) else {
            return;
        };
        let Some(shape) = request.shape else {
            return;
        };
        if symbol == request.site.root {
            let exact = expression == shape.take
                && request
                    .generation
                    .as_ref()
                    .zip(before_generation)
                    .is_some_and(|(a, b)| a.same(b))
                && matches_formed(request.root_owner.as_ref(), returned)
                && returned.is_some_and(|value| value.symbol == symbol)
                && state.position(symbol).is_none()
                && state.row03_generation.is_none()
                && planner
                    .checker
                    .place(expression)
                    .ok()
                    .flatten()
                    .is_some_and(|place| {
                        planner
                            .checker
                            .consumes_narrowed_case_subject(&place, expression)
                    });
            request
                .observed
                .root_takes
                .push((planner.checker.unit_expression(expression), exact));
        } else if symbol == shape.child {
            request.observed.child_takes.push((
                planner.checker.unit_expression(expression),
                expression == shape.append_argument
                    && request.observed.child_bound == 1
                    && matches_formed(request.child_owner.as_ref(), returned)
                    && returned.is_some_and(|value| value.symbol == symbol)
                    && before_generation.is_none()
                    && state.row03_generation.is_none()
                    && state.position(symbol).is_none()
                    && state.position(request.site.root).is_none(),
            ));
        }
    });
}

pub(super) fn removed(
    planner: &DropPlanner<'_, '_>,
    call: UnitExpressionId,
    action: &UnitIterationCleanupAction,
    generation: Option<&Generation>,
) -> bool {
    REQUEST.with(|slot| {
        let mut slot = slot.borrow_mut();
        let Some(request) = slot.as_mut().filter(|r| same_product(r, planner)) else { return false; };
        let Some(shape) = request.shape else { return false; };
        if call.expression() != shape.timeout || !request.generation.as_ref().zip(generation).is_some_and(|(a,b)| a.same(b)) { return false; }
        let UnitIterationCleanupAction::EndCallLoan(loan) = action else { return false; };
        if loan.call() == call && loan.argument() == planner.checker.unit_expression(shape.argument)
            && planner.checker.entered_calls.contains(&call)
            && planner.checker.completed_arguments.contains(&loan.argument())
            && planner.checker.call_dispatch.get(&call)==Some(&true)
            && loan.kind() == LoanKind::Shared
            && matches!(loan.target(), UnitLoanTarget::Place(place) if place.root()==request.site.root && place.fields().len()==1 && place.elements().is_empty()
                && planner.checker.typed.aggregate_projection(loan.argument()).is_some_and(|p| place.fields()==[p.field()]))
        {
            request.observed.removed_call_loans.push(loan.clone());
            return true;
        }
        false
    })
}

pub(super) fn short_circuit(
    planner: &DropPlanner<'_, '_>,
    control: ExpressionId,
    branches: &[usize],
    states: &[ValueState],
) {
    REQUEST.with(|slot| {
        let mut slot = slot.borrow_mut();
        let Some(request) = slot.as_mut().filter(|r| same_product(r, planner)) else {
            return;
        };
        if request.shape.is_none_or(|shape| shape.or != control) || branches.len() != states.len() {
            return;
        }
        let rows = branches
            .iter()
            .zip(states)
            .map(|(&branch, state)| snapshot(request, branch, state))
            .collect();
        request.observed.short_circuit.push(rows);
    });
}

pub(super) fn terminal(
    planner: &DropPlanner<'_, '_>,
    control: ExpressionId,
    branches: &[usize],
    states: &[ValueState],
) {
    REQUEST.with(|slot| {
        let mut slot = slot.borrow_mut();
        let Some(request) = slot.as_mut().filter(|r| same_product(r, planner)) else {
            return;
        };
        if request.shape.is_none()
            || request.site.control != planner.checker.unit_expression(control)
            || branches.len() != states.len()
        {
            return;
        }
        let rows = branches
            .iter()
            .zip(states)
            .map(|(&branch, state)| snapshot(request, branch, state))
            .collect();
        request.observed.terminal.push(rows);
    });
}

pub(super) fn body_closed(planner: &DropPlanner<'_, '_>, body: StatementId, state: &ValueState) {
    REQUEST.with(|slot| {
        let mut slot = slot.borrow_mut();
        let Some(request) = slot.as_mut().filter(|r| same_product(r, planner)) else {
            return;
        };
        if request.shape.is_some_and(|shape| shape.body == body) {
            let row = snapshot(request, 0, state);
            request.observed.natural_body.push(row);
            request.observed.natural_root_drops.push(
                planner
                    .facts
                    .iter()
                    .filter(|fact| fact.target() == PlannerDropTarget::Named(request.site.root))
                    .count(),
            );
        }
    });
}

/// Observe the actual ordinary analysis invocation. No caller-supplied
/// product, cleanup, or state may enter; no altered product is returned.
#[doc(hidden)]
pub fn observe_row03_private(
    sources: &SourceMap,
    inputs: &[SourceUnitInput<'_>],
    names: &ValidatedCompilationUnitNames,
    env: &TypeEnvironment,
    typed: &ValidatedCompilationUnitTypes,
    site: Row03Site,
) -> Result<(CompilationUnitOwnership, Row03Observation), OwnershipCheckingError> {
    struct Reset;
    impl Drop for Reset {
        fn drop(&mut self) {
            REQUEST.with(|slot| {
                slot.borrow_mut().take();
            });
        }
    }
    let unit = site.root.source_unit();
    let valid = site.control.source_unit() == unit
        && site.loop_statement.source_unit() == unit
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
        let product = crate::ownership_checking::check_compilation_unit_ownership(
            sources, inputs, names, env, typed,
        )?;
        return Ok((product, Row03Observation::default()));
    }
    REQUEST.with(|slot| {
        let mut slot = slot.borrow_mut();
        assert!(slot.is_none(), "private Row03 scope is not reentrant");
        *slot = Some(Request {
            site,
            typed: typed.types().analysis_owner().clone(),
            shape: None,
            generation: None,
            root_owner: None,
            child_owner: None,
            observed: Row03Observation::default(),
        });
    });
    let _reset = Reset;
    let product = crate::ownership_checking::check_compilation_unit_ownership(
        sources, inputs, names, env, typed,
    )?;
    let mut observed = REQUEST.with(|slot| slot.borrow_mut().take().unwrap().observed);
    observed.published_call_ends = product
        .direct_call_loan_ends()
        .iter()
        .filter(|end| observed.removed_call_loans.contains(end.loan()))
        .count();
    Ok((product, observed))
}
