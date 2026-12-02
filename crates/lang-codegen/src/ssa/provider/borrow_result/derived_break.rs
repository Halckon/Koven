//! Authenticate a derived child's exact loop jump or paired function return.
use super::*;
use lang_frontend::{
    ast::{ExpressionId, StatementId},
    ownership_checking::DerivedNamedRangeReturn,
    parser::{CallArgument, Expression, FunctionBody, FunctionForm, Item, ParsedFile, Statement},
};
use std::collections::{HashMap, HashSet};

#[derive(Clone, Copy)]
pub(super) struct Control {
    control: UnitExpressionId,
    jump: Option<UnitExpressionId>,
    guard: Option<UnitExpressionId>,
}

#[derive(Default)]
pub(in crate::ssa) struct DerivedReturns {
    by_jump: HashMap<UnitExpressionId, Option<DerivedNamedRangeReturn>>,
}
impl DerivedReturns {
    pub(in crate::ssa) fn at(&self, jump: UnitExpressionId) -> Option<DerivedNamedRangeReturn> {
        self.by_jump.get(&jump).copied().flatten()
    }
}

type Binding = BorrowBindingFact<UnitExpressionId, UnitSymbolId, UnitLoanTarget>;

fn unique<K: std::hash::Hash + Eq, V>(map: &mut HashMap<K, Option<V>>, key: K, value: V) {
    map.entry(key)
        .and_modify(|row| *row = None)
        .or_insert(Some(value));
}

pub(super) fn prepare<'a>(
    indexes: &mut ScopeIndexes<'a>,
    files: &[&ParsedFile],
    names: &ValidatedCompilationUnitNames,
    typed: &CompilationUnitTypes,
    owned: &'a dyn UnitPreflightFacts,
    allow_return: bool,
) -> DerivedReturns {
    let mut result = DerivedReturns::default();
    let bindings = owned.borrow_results().bindings();
    let mut possible = HashSet::new();
    let mut sources = HashSet::new();
    for row in bindings {
        if row.storage() == BorrowBindingStorage::NewRangeDescriptor
            && !sources.insert(row.binding().source_unit())
        {
            possible.insert(row.binding().source_unit());
        }
    }
    if possible.is_empty() {
        return result;
    }
    let returns = if allow_return {
        owned.derived_named_range_returns()
    } else {
        Default::default()
    };
    let units = names
        .names()
        .index()
        .source_units()
        .iter()
        .map(|source| (source.source_id(), source.id()))
        .collect::<HashMap<_, _>>();
    let by_marker = indexes
        .markers
        .get_or_init(|| lexical_marker::LexicalMarkers::build(bindings));
    let ends = indexes
        .ends
        .get_or_init(|| lexical_end::LexicalEnds::build(owned.borrow_results().ends()));
    let facts = indexes
        .branch_children
        .get_or_init(|| branch_child::Index::build(names, owned));
    for file in files {
        let Some(&unit) = units
            .get(&file.source_id())
            .filter(|unit| possible.contains(unit))
        else {
            continue;
        };
        for &root in file.roots() {
            let Some((parent, child, control, returned)) = prove(
                file,
                names,
                typed,
                unit,
                root,
                |marker| bindings.get(by_marker.ordinal(marker)?),
                ends,
                facts,
                owned,
                &returns,
            ) else {
                continue;
            };
            unique(&mut indexes.derived_breaks, parent, control);
            unique(&mut indexes.derived_breaks, child, control);
            if let Some((jump, proof)) = returned {
                unique(&mut result.by_jump, jump, proof);
            }
        }
    }
    result
}

pub(super) fn allow(
    indexes: Option<&ScopeIndexes<'_>>,
    binding: UnitSymbolId,
    controls: &mut Option<std::collections::BTreeSet<usize>>,
) {
    if let Some((Some(control), controls)) = indexes
        .and_then(|index| index.derived_breaks.get(&binding))
        .zip(controls.as_mut())
    {
        controls.insert(control.control.expression().index());
        if let Some(jump) = control.jump {
            controls.insert(jump.expression().index());
        }
        if let Some(guard) = control.guard {
            controls.insert(guard.expression().index());
        }
    }
}

type DerivedBreakEvidence = (
    UnitSymbolId,
    UnitSymbolId,
    Control,
    Option<(UnitExpressionId, DerivedNamedRangeReturn)>,
);

#[allow(clippy::too_many_arguments)]
fn prove<'a>(
    file: &ParsedFile,
    names: &ValidatedCompilationUnitNames,
    typed: &CompilationUnitTypes,
    unit: SourceUnitId,
    root_item: lang_frontend::ast::ItemId,
    binding: impl Fn(lang_frontend::source::Span) -> Option<&'a Binding>,
    ends: &lexical_end::LexicalEnds,
    facts: &branch_child::Index<'_>,
    owned: &dyn UnitPreflightFacts,
    returns: &HashMap<UnitStatementId, DerivedNamedRangeReturn>,
) -> Option<DerivedBreakEvidence> {
    let ast = file.ast();
    let id = |expression| UnitExpressionId::new(unit, expression);
    let stmt = |statement| UnitStatementId::new(unit, statement);
    let expression = |statement| match ast.statements().get(statement).ok()?.payload() {
        Statement::Expression { expression } => Some(*expression),
        _ => None,
    };
    let block = |statement| match ast.statements().get(statement).ok()?.payload() {
        Statement::Block { elements } => Some(elements.as_slice()),
        _ => None,
    };
    let arguments = |expression| match ast.expressions().get(expression).ok()?.payload() {
        Expression::Call { arguments, .. } => Some(arguments.as_slice()),
        _ => None,
    };
    let bare = |arg: &CallArgument| arg.mode_marker.is_none() && arg.named_prefix.is_none();
    let name = |expr: ExpressionId, symbol| {
        let node = ast.expressions().get(expr).ok()?;
        (matches!(node.payload(), Expression::Name)
            && facts.symbols.get(&(unit, node.span())).copied().flatten() == Some(symbol))
        .then_some(())
    };
    let builtin = |expr, which| {
        typed
            .expression_type(id(expr))
            .and_then(|ty| typed.types().get(ty))
            == Some(&UnitTypeKind::Builtin(which))
    };
    let Item::Function {
        extension_receiver: None,
        type_parameters,
        parameters,
        form:
            FunctionForm::Explicit {
                body: FunctionBody::Block(body),
                ..
            },
        ..
    } = ast.items().get(root_item).ok()?.payload()
    else {
        return None;
    };
    if !type_parameters.is_empty() || parameters.len() != 1 {
        return None;
    }
    let [formation, parent_scope, consume] = block(*body)? else {
        return None;
    };
    if !matches!(
        ast.statements().get(*formation).ok()?.payload(),
        Statement::LocalVariable { .. }
    ) {
        return None;
    }
    let [parent_stmt, child_scope, read_parent] = block(*parent_scope)? else {
        return None;
    };
    let [child_stmt, iteration, read_child] = block(*child_scope)? else {
        return None;
    };
    let parent = binding(local_if::binding_marker(file, *parent_stmt)?)?;
    let child = binding(local_if::binding_marker(file, *child_stmt)?)?;
    let UnitLoanTarget::Place(root) = parent.origin() else {
        return None;
    };
    if !root.is_root()
        || root.root().source_unit() != unit
        || parent.binding() == child.binding()
        || parent.origin() != child.origin()
        || child.binding().source_unit() != unit
        || parent.binding().source_unit() != unit
    {
        return None;
    }
    let carrier = |row: &Binding, expected, source| {
        if row.storage() != BorrowBindingStorage::NewRangeDescriptor
            || row.parent().is_some()
            || row.upstream_range_source().is_some()
        {
            return None;
        }
        let expression = row.initializer();
        if expression.source_unit() != unit {
            return None;
        }
        let call = typed.call(expression)?;
        let [arg, count] = arguments(expression.expression())? else {
            return None;
        };
        let [mapping, second] = call.arguments() else {
            return None;
        };
        let UnitCallTarget::Declaration(declaration) = call.target() else {
            return None;
        };
        let declared = names
            .names()
            .index()
            .declarations()
            .get(declaration.index())?;
        let package = names
            .names()
            .index()
            .packages()
            .get(declared.package().index())?
            .name()?;
        let loan = row.source_loan()?;
        if declared.name() != expected
            || declared.source_unit() == unit
            || package.segments() != ["koven", "algorithms"]
            || call.aborts()
            || call.receiver().is_some()
            || !matches!(call.result_source(), CallableResultSource::Carrier(result) if result.origin() == BorrowReturnOrigin::Parameter(0))
            || !bare(arg)
            || !bare(count)
            || ![mapping, second]
                .into_iter()
                .enumerate()
                .all(|(slot, mapping)| {
                    mapping.argument_index() == slot
                        && mapping.parameter_index() == slot
                        && mapping.mode() == ParameterMode::Borrow
                        && !mapping.crosses_thread()
                })
            || !matches!(
                ast.expressions().get(count.value).ok()?.payload(),
                Expression::Literal(lang_frontend::parser::LiteralKind::Integer(_))
            )
            || loan.call() != expression
            || loan.argument() != id(arg.value)
            || facts
                .shared
                .get(&(loan.call(), loan.argument()))
                .copied()
                .flatten()
                != Some(row.origin())
        {
            return None;
        }
        name(arg.value, source)?;
        Some((declared.source_unit(), loan))
    };
    let (parent_provider, parent_loan) = carrier(parent, "take", root.root())?;
    let (child_provider, child_loan) = carrier(child, "drop", parent.binding())?;
    if parent_provider != child_provider || parent_loan == child_loan {
        return None;
    }
    let Statement::For { source, body, .. } = ast.statements().get(*iteration).ok()?.payload()
    else {
        return None;
    };
    name(*source, child.binding())?;
    let loop_id = stmt(*iteration);
    let [read_item, control] = block(*body)? else {
        return None;
    };
    let control = expression(*control)?;
    let Expression::If {
        condition,
        then_branch,
        else_branch: None,
        ..
    } = ast.expressions().get(control).ok()?.payload()
    else {
        return None;
    };
    if !builtin(*condition, BuiltinType::Boolean) {
        return None;
    }
    let named = matches!(
        ast.expressions().get(*condition).ok()?.payload(),
        Expression::Name
    );
    let condition = id(*condition);
    let Statement::ControlBody { elements } = ast.statements().get(*then_branch).ok()?.payload()
    else {
        return None;
    };
    let [terminal] = elements.as_slice() else {
        return None;
    };
    let jump = id(match ast.statements().get(*terminal).ok()?.payload() {
        Statement::Block { elements } => {
            // This block owns no locals and has exactly the actual bare Return.
            // The independent arm check and FE ordered retirement below still
            // authenticate the same source-qualified jump.
            let [only] = elements.as_slice() else {
                return None;
            };
            let jump = expression(*only)?;
            if !matches!(
                ast.expressions().get(jump).ok()?.payload(),
                Expression::Return { value: None, .. }
            ) {
                return None;
            }
            jump
        }
        _ => expression(*terminal)?,
    });
    let transfer = match ast.expressions().get(jump.expression()).ok()?.payload() {
        Expression::Break { .. } => NamedRangeLoopTransfer::Break(jump),
        Expression::Continue { .. } => NamedRangeLoopTransfer::Continue(jump),
        Expression::Return { value: None, .. } => NamedRangeLoopTransfer::Return(jump),
        _ => return None,
    };
    if !exact_range_loop_transfer_arm(file, typed, id(control), transfer) {
        return None;
    }
    let returned = match transfer {
        NamedRangeLoopTransfer::Return(_) => Some(*returns.get(&loop_id)?),
        NamedRangeLoopTransfer::Break(_) | NamedRangeLoopTransfer::Continue(_) => {
            if !ends.ends_at(
                parent.binding(),
                UnitDropPoint::AfterStatement(stmt(*parent_scope)),
            ) || !ends.ends_at(
                child.binding(),
                UnitDropPoint::AfterStatement(stmt(*child_scope)),
            ) {
                return None;
            }
            None
        }
    };
    let inspect = |statement: StatementId,
                   symbol,
                   mode: Option<ParameterMode>,
                   origin: Option<&UnitLoanTarget>| {
        let inspected = expression(statement)?;
        let [arg] = arguments(inspected)? else {
            return None;
        };
        let call = typed.call(id(inspected))?;
        let [mapping] = call.arguments() else {
            return None;
        };
        if !bare(arg)
            || call.receiver().is_some()
            || call.aborts()
            || !matches!(call.target(), UnitCallTarget::Declaration(_))
            || call.result_source() != CallableResultSource::Owned
            || !builtin(inspected, BuiltinType::Unit)
            || mapping.crosses_thread()
            || mapping.argument_index() != 0
            || mapping.parameter_index() != 0
            || typed.expression_type(id(arg.value)) != Some(mapping.parameter_type())
            || !matches!(mapping.mode(), ParameterMode::Borrow | ParameterMode::Value)
            || mode.is_some_and(|wanted| wanted != mapping.mode())
            || origin.is_some_and(|target| {
                facts
                    .shared
                    .get(&(id(inspected), id(arg.value)))
                    .copied()
                    .flatten()
                    != Some(target)
            })
        {
            return None;
        }
        name(arg.value, symbol)?;
        Some((id(inspected), id(arg.value)))
    };
    inspect(
        *read_child,
        child.binding(),
        Some(ParameterMode::Borrow),
        Some(child.origin()),
    )?;
    inspect(
        *read_parent,
        parent.binding(),
        Some(ParameterMode::Borrow),
        Some(parent.origin()),
    )?;
    let (consume, operand) = inspect(*consume, root.root(), Some(ParameterMode::Value), None)?;
    let mut guard = None;
    let element = if let Some(proof) = returned {
        if !named {
            if !proof.exact_return_guard(id(control), condition, jump) {
                return None;
            }
            guard = Some(condition);
        }
        proof.element_for(
            id(*source),
            stmt(*body),
            jump,
            [child.binding(), parent.binding()],
            [stmt(*child_scope), stmt(*parent_scope)],
            (consume, operand),
        )?
    } else {
        let continuation = facts
            .loop_evidence
            .get_or_init(|| owned.named_range_observer_continuations())
            .get(&loop_id)?;
        if !named {
            if !continuation.exact_transfer_guard(id(control), condition, transfer) {
                return None;
            }
            guard = Some(condition);
        }
        continuation.jump_element(
            child.binding(),
            id(*source),
            stmt(*body),
            stmt(*child_scope),
            transfer,
            consume,
            operand,
        )?
    };
    let (_, item) = inspect(*read_item, element, None, None)?;
    if !builtin(item.expression(), BuiltinType::Int) {
        return None;
    }
    Some((
        parent.binding(),
        child.binding(),
        Control {
            control: id(control),
            jump: returned.map(|_| jump),
            guard,
        },
        returned.map(|proof| (jump, proof)),
    ))
}
