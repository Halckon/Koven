//! A closed lexical child lease followed by a direct-place shared cursor.
//! This is an admission proof for the existing physical lowerer, not a new
//! borrow origin, a generic CFG authorization, or a change to cursor rebasing.
use super::*;
use lang_frontend::{
    name_resolution::UnitReferenceTarget,
    ownership_checking::UnitCallArgumentOwnershipKind,
    parser::{
        AssignmentOperator, BinaryOperator, FunctionBody, FunctionForm, Item, LiteralKind,
        NameMarker, StringPart, VariableKind,
    },
    type_checking::{
        Copyability, ExpressionCategory, NominalKind, UnitAggregateProjectionDescriptor,
        UnitAggregateProjectionKind, UnitConstructionDescriptor, UnitNonNullUseDescriptor,
        UnitNullComparisonDescriptor, UnitTypeId,
    },
};
use std::collections::{HashMap, HashSet};

type Binding = BorrowBindingFact<UnitExpressionId, UnitSymbolId, UnitLoanTarget>;
type Rebind = lang_frontend::ownership_checking::BorrowRebindFact<UnitExpressionId, UnitSymbolId>;
type Delivery = lang_frontend::ownership_checking::UnitCallArgumentOwnershipContract;

/// Index the actual published identities only once. Duplicate rows are
/// ambiguous, not a reason to select the first witness.
struct Evidence<'a> {
    markers: HashMap<Span, Option<&'a Binding>>,
    rebinds: HashMap<UnitSymbolId, Option<&'a Rebind>>,
    deliveries: HashMap<UnitExpressionId, Option<&'a Delivery>>,
    projections: HashMap<UnitExpressionId, Option<UnitAggregateProjectionDescriptor>>,
    non_null: HashMap<UnitExpressionId, Option<UnitNonNullUseDescriptor>>,
    comparisons: HashMap<UnitExpressionId, Option<UnitNullComparisonDescriptor>>,
    constructions: HashMap<UnitExpressionId, Option<&'a UnitConstructionDescriptor>>,
    fields: HashMap<(DeclarationId, UnitSymbolId), Option<UnitTypeId>>,
    ends: lexical_end::LexicalEnds,
}

impl<'a> Evidence<'a> {
    fn new(owned: &'a dyn UnitPreflightFacts, typed: &'a CompilationUnitTypes) -> Self {
        let facts = owned.borrow_results();
        let mut markers = HashMap::new();
        let mut rebinds = HashMap::new();
        let mut deliveries = HashMap::new();
        for fact in facts.bindings() {
            markers
                .entry(fact.marker_span())
                .and_modify(|value| *value = None)
                .or_insert(Some(fact));
        }
        for fact in facts.rebinds() {
            rebinds
                .entry(fact.binding())
                .and_modify(|value| *value = None)
                .or_insert(Some(fact));
        }
        for fact in owned.call_argument_contracts() {
            deliveries
                .entry(fact.call())
                .and_modify(|value| *value = None)
                .or_insert(Some(fact));
        }
        let mut projections = HashMap::new();
        let mut non_null = HashMap::new();
        let mut comparisons = HashMap::new();
        let mut constructions = HashMap::new();
        let mut fields = HashMap::new();
        for row in typed.aggregate_projections() {
            projections
                .entry(row.expression())
                .and_modify(|value| *value = None)
                .or_insert(Some(*row));
        }
        for row in typed.non_null_uses() {
            non_null
                .entry(row.expression())
                .and_modify(|value| *value = None)
                .or_insert(Some(*row));
        }
        for row in typed.null_comparisons() {
            comparisons
                .entry(row.expression())
                .and_modify(|value| *value = None)
                .or_insert(Some(*row));
        }
        for row in typed.constructions() {
            constructions
                .entry(row.expression())
                .and_modify(|value| *value = None)
                .or_insert(Some(row));
        }
        for declaration in typed.signatures().declarations() {
            if let Some(nominal) = declaration.nominal() {
                for field in nominal.fields() {
                    fields
                        .entry((declaration.declaration(), field.symbol()))
                        .and_modify(|value| *value = None)
                        .or_insert(Some(field.ty()));
                }
            }
        }
        Self {
            markers,
            rebinds,
            deliveries,
            projections,
            non_null,
            comparisons,
            constructions,
            fields,
            ends: lexical_end::LexicalEnds::build(facts.ends()),
        }
    }

    fn binding(&self, marker: Span, owned: &dyn UnitPreflightFacts) -> Option<&'a Binding> {
        let selected = self.markers.get(&marker).copied().flatten()?;
        let facts = owned.borrow_results().bindings();
        let symbol = selected.binding();
        let first = facts.partition_point(|fact| fact.binding() < symbol);
        let last = facts.partition_point(|fact| fact.binding() <= symbol);
        matches!(&facts[first..last], [actual] if actual == selected).then_some(selected)
    }
}

/// Only the actual local child may bypass the older whole-function
/// preflight. The independently verified cursor and direct owner field
/// continue through their respective existing admission paths.
pub(super) fn prepare(
    files: &[&ParsedFile],
    names: &ValidatedCompilationUnitNames,
    typed: &CompilationUnitTypes,
    owned: &dyn UnitPreflightFacts,
) -> HashSet<UnitSymbolId> {
    let bindings = owned.borrow_results().bindings();
    let cursor_roots: HashSet<_> = bindings
        .iter()
        .filter_map(|row| {
            if !row.is_cursor() || row.source_loan().is_some() {
                return None;
            }
            let UnitLoanTarget::Place(place) = row.origin() else {
                return None;
            };
            place.is_root().then_some(place.root())
        })
        .collect();
    let sources: HashSet<_> = bindings.iter()
        .filter(|row| {
            !row.is_cursor()
                && row.parent().is_some()
                && row.source_loan().is_none()
                && row.storage() == BorrowBindingStorage::BorrowedStorage
                && matches!(row.origin(), UnitLoanTarget::Place(place) if cursor_roots.contains(&place.root()))
        })
        .map(|row| row.marker_span().source_id())
        .collect();
    if sources.is_empty() {
        return HashSet::new();
    }
    let evidence = Evidence::new(owned, typed);
    let mut children = HashMap::new();
    for file in files
        .iter()
        .filter(|file| sources.contains(&file.source_id()))
    {
        for &root in file.roots() {
            let Ok(item) = file.ast().items().get(root) else {
                continue;
            };
            let Item::Function {
                form:
                    FunctionForm::ImplicitUnitBlock(body)
                    | FunctionForm::Explicit {
                        body: FunctionBody::Block(body),
                        ..
                    },
                ..
            } = item.payload()
            else {
                continue;
            };
            let Some(child) = admit(file, names, typed, owned, &evidence, *body) else {
                continue;
            };
            children
                .entry(child)
                .and_modify(|unique| *unique = false)
                .or_insert(true);
        }
    }
    children
        .into_iter()
        .filter_map(|(symbol, unique)| unique.then_some(symbol))
        .collect()
}

fn variable(
    file: &ParsedFile,
    statement: StatementId,
) -> Option<(VariableKind, Span, ExpressionId)> {
    let Statement::LocalVariable { declaration } =
        file.ast().statements().get(statement).ok()?.payload()
    else {
        return None;
    };
    let Item::Variable {
        kind,
        name: NameMarker::Present(name),
        initializer,
        ..
    } = file.ast().items().get(*declaration).ok()?.payload()
    else {
        return None;
    };
    Some((*kind, *name, *initializer))
}

fn expression(file: &ParsedFile, statement: StatementId) -> Option<ExpressionId> {
    let Statement::Expression { expression } =
        file.ast().statements().get(statement).ok()?.payload()
    else {
        return None;
    };
    Some(*expression)
}

fn resolve(
    file: &ParsedFile,
    names: &ValidatedCompilationUnitNames,
    node: UnitExpressionId,
    expected: UnitSymbolId,
) -> bool {
    node.source_unit() == expected.source_unit()
        && file
            .ast()
            .expressions()
            .get(node.expression())
            .is_ok_and(|node| {
                matches!(node.payload(), Expression::Name)
                    && matches!(names.names().references_at(expected.source_unit(), node.span()),
                    [reference] if reference.target() == &UnitReferenceTarget::Symbol(expected))
            })
}

fn symbol_at(names: &ValidatedCompilationUnitNames, symbol: UnitSymbolId, span: Span) -> bool {
    names
        .names()
        .source_units()
        .get(symbol.source_unit().index())
        .filter(|source| source.source_unit() == symbol.source_unit())
        .and_then(|source| source.resolution().symbols().get(symbol.symbol().index()))
        .is_some_and(|actual| actual.span() == span)
}

/// The canonical lease is still the parent's path. Independently authenticate
/// a *physical* field step against its real receiver type and nominal field.
fn field(
    file: &ParsedFile,
    names: &ValidatedCompilationUnitNames,
    typed: &CompilationUnitTypes,
    evidence: &Evidence<'_>,
    member: UnitExpressionId,
    receiver_symbol: UnitSymbolId,
    allow_narrowed: bool,
) -> Option<(UnitSymbolId, UnitTypeId)> {
    let unit = receiver_symbol.source_unit();
    let projection = evidence.projections.get(&member).copied().flatten()?;
    let UnitAggregateProjectionReceiver::Expression(receiver) = projection.receiver() else {
        return None;
    };
    if member.source_unit() != unit
        || projection.expression() != member
        || projection.kind() != UnitAggregateProjectionKind::Field
        || typed.expression_category(member) != Some(ExpressionCategory::Place)
        || typed.expression_type(member) != Some(projection.ty())
        || !matches!(file.ast().expressions().get(member.expression()).ok()?.payload(), Expression::Member { receiver: syntax_receiver, safe: false, .. } if *syntax_receiver == receiver.expression())
        || !resolve(file, names, receiver, receiver_symbol)
    {
        return None;
    }
    let declared = typed.symbol_type(receiver_symbol)?;
    let receiver_type = if allow_narrowed {
        let proof = evidence.non_null.get(&receiver).copied().flatten()?;
        if proof.symbol() != receiver_symbol
            || proof.declared_type() != declared
            || !matches!(typed.types().get(declared), Some(UnitTypeKind::Nullable(inner)) if *inner == proof.narrowed_type())
        {
            return None;
        }
        proof.narrowed_type()
    } else {
        if typed.expression_type(receiver) != Some(declared) {
            return None;
        }
        declared
    };
    let Some(UnitTypeKind::Nominal {
        declaration,
        arguments,
    }) = typed.types().get(receiver_type)
    else {
        return None;
    };
    let nominal = typed.signatures().declaration(*declaration)?.nominal()?;
    if nominal.kind() != NominalKind::Class
        || !arguments.is_empty()
        || !nominal.type_parameters().is_empty()
        || typed.copyability(receiver_type) != Copyability::MoveOnly
    {
        return None;
    }
    if evidence
        .fields
        .get(&(*declaration, projection.field()))
        .copied()
        .flatten()
        != Some(projection.ty())
    {
        return None;
    }
    Some((projection.field(), projection.ty()))
}

/// A synchronous compiler-bound observation of a Copyable field, optionally
/// rendered as text; no escaping callback, additional loan or transfer.
fn observes(
    file: &ParsedFile,
    names: &ValidatedCompilationUnitNames,
    typed: &CompilationUnitTypes,
    evidence: &Evidence<'_>,
    statement: StatementId,
    symbol: UnitSymbolId,
    narrowed: bool,
) -> Option<()> {
    let id = |expr| UnitExpressionId::new(symbol.source_unit(), expr);
    let call = typed.call(id(expression(file, statement)?))?;
    if !call.prints_line()
        || call.receiver().is_some()
        || call.aborts()
        || call.result_source() != CallableResultSource::Owned
        || typed.expression_falls_through(call.expression()) != Some(true)
    {
        return None;
    }
    let arguments = call.source_arguments(file)?;
    let [arg] = arguments.as_slice() else {
        return None;
    };
    let value = arg.value;
    let direct = |value| {
        field(file, names, typed, evidence, id(value), symbol, narrowed)
            .is_some_and(|(_, ty)| typed.copyability(ty) == Copyability::Copyable)
    };
    match file.ast().expressions().get(value).ok()?.payload() {
        Expression::String { parts } => {
            let mut items = parts.iter().filter_map(|part| match part {
                StringPart::Interpolation { expression, .. } => Some(Some(*expression)),
                StringPart::Error(_) => Some(None),
                StringPart::Text(_) => None,
            });
            if !items.next().flatten().is_some_and(direct) || items.next().is_some() {
                return None;
            }
        }
        _ if direct(value) => {}
        _ => return None,
    }
    Some(())
}

fn admit(
    file: &ParsedFile,
    names: &ValidatedCompilationUnitNames,
    typed: &CompilationUnitTypes,
    owned: &dyn UnitPreflightFacts,
    evidence: &Evidence<'_>,
    body: StatementId,
) -> Option<UnitSymbolId> {
    let ast = file.ast();
    let Statement::Block { elements } = ast.statements().get(body).ok()?.payload() else {
        return None;
    };
    // A direct lexical region between a sole owner formation and a later
    // cursor loop; no branch, nested cursor, additional root or tail escape.
    let [owner_stmt, lexical, cursor_stmt, loop_stmt, consume_stmt] = elements.as_slice() else {
        return None;
    };
    let Statement::Block { elements: locals } = ast.statements().get(*lexical).ok()?.payload()
    else {
        return None;
    };
    let [a_stmt, b_stmt, last_observer] = locals.as_slice() else {
        return None;
    };
    let binding = |stmt, cursor| {
        let (kind, span, init) = variable(file, stmt)?;
        let marker = match (kind, cursor) {
            (VariableKind::BorrowVal(marker), false) | (VariableKind::BorrowVar(marker), true) => {
                marker
            }
            _ => return None,
        };
        let row = evidence.binding(marker, owned)?;
        (row.is_cursor() == cursor
            && row.storage() == BorrowBindingStorage::BorrowedStorage
            && row.source_loan().is_none()
            && row.upstream_range_source().is_none()
            && row.marker_span().source_id() == file.source_id()
            && row.initializer() == UnitExpressionId::new(row.binding().source_unit(), init)
            && symbol_at(names, row.binding(), span))
        .then_some(row)
    };
    let a = binding(*a_stmt, false)?;
    let b = binding(*b_stmt, false)?;
    let cur = binding(*cursor_stmt, true)?;
    let unit = a.binding().source_unit();
    let id = |expr| UnitExpressionId::new(unit, expr);
    if b.binding().source_unit() != unit
        || cur.binding().source_unit() != unit
        || a.parent().is_some()
        || b.parent() != Some(a.binding())
        || cur.parent().is_some()
        || b.origin() != a.origin()
    {
        return None;
    }
    let (UnitLoanTarget::Place(place), UnitLoanTarget::Place(cursor_root)) =
        (a.origin(), cur.origin())
    else {
        return None;
    };
    let [first_field] = place.as_field_path()? else {
        return None;
    };
    let root = place.root();
    if root.source_unit() != unit
        || cursor_root.root() != root
        || !cursor_root.is_root()
        || owned.formed_owned_locals().binary_search(&root).is_err()
    {
        return None;
    }
    let (VariableKind::Val, name, root_initializer) = variable(file, *owner_stmt)? else {
        return None;
    };
    let root_type = typed.symbol_type(root)?;
    let formation = evidence
        .constructions
        .get(&id(root_initializer))
        .copied()
        .flatten()?;
    if !symbol_at(names, root, name)
        || formation.expression() != id(root_initializer)
        || formation.result_type() != root_type
        || typed.copyability(root_type) != Copyability::MoveOnly
    {
        return None;
    }
    let (first, aty) = field(file, names, typed, evidence, a.initializer(), root, false)?;
    let (_, bty) = field(
        file,
        names,
        typed,
        evidence,
        b.initializer(),
        a.binding(),
        false,
    )?;
    let (head, cty) = field(file, names, typed, evidence, cur.initializer(), root, false)?;
    if first != *first_field
        || first == head
        || typed.symbol_type(a.binding()) != Some(aty)
        || typed.symbol_type(b.binding()) != Some(bty)
        || typed.symbol_type(cur.binding()) != Some(cty)
        || typed.copyability(aty) != Copyability::MoveOnly
        || typed.copyability(bty) != Copyability::MoveOnly
        || !matches!(typed.types().get(cty), Some(UnitTypeKind::Nullable(_)))
    {
        return None;
    }
    // Both real ends follow the observer at this lexical cut, child first.
    observes(
        file,
        names,
        typed,
        evidence,
        *last_observer,
        b.binding(),
        false,
    )?;
    let end = evidence
        .ends
        .child_before_parent(b.binding(), a.binding())?;
    if end.source_unit() != unit
        || ![*lexical, *last_observer].contains(&end.statement())
        || ast.statements().get(end.statement()).ok()?.span().end() >= cur.marker_span().start()
        || !evidence.ends.ends_at(
            cur.binding(),
            UnitDropPoint::AfterStatement(UnitStatementId::new(unit, *loop_stmt)),
        )
    {
        return None;
    }
    let Statement::While {
        condition,
        body: loop_body,
        ..
    } = ast.statements().get(*loop_stmt).ok()?.payload()
    else {
        return None;
    };
    let Expression::Binary {
        left,
        operator: BinaryOperator::NotEqual,
        right,
        ..
    } = ast.expressions().get(*condition).ok()?.payload()
    else {
        return None;
    };
    let comparison = evidence
        .comparisons
        .get(&id(*condition))
        .copied()
        .flatten()?;
    if comparison.symbol() != cur.binding()
        || comparison.nullable_type() != cty
        || !comparison.non_null_when_true()
        || !resolve(file, names, id(*left), cur.binding())
        || !matches!(
            ast.expressions().get(*right).ok()?.payload(),
            Expression::Literal(LiteralKind::Null)
        )
    {
        return None;
    }
    let Statement::Block {
        elements: iteration,
    } = ast.statements().get(*loop_body).ok()?.payload()
    else {
        return None;
    };
    let [observer, replacement] = iteration.as_slice() else {
        return None;
    };
    observes(file, names, typed, evidence, *observer, cur.binding(), true)?;
    let assignment = expression(file, *replacement)?;
    let Expression::Assignment {
        target,
        operator: AssignmentOperator::Assign,
        value,
        ..
    } = ast.expressions().get(assignment).ok()?.payload()
    else {
        return None;
    };
    let rebind = evidence.rebinds.get(&cur.binding()).copied().flatten()?;
    if rebind.assignment() != id(assignment)
        || rebind.value() != id(*value)
        || rebind.source_loan().is_some()
        || !resolve(file, names, id(*target), cur.binding())
        || field(
            file,
            names,
            typed,
            evidence,
            id(*value),
            cur.binding(),
            true,
        )?
        .1 != cty
    {
        return None;
    }
    let consume = typed.call(id(expression(file, *consume_stmt)?))?;
    let [arg] = consume.arguments() else {
        return None;
    };
    let source_arguments = consume.source_arguments(file)?;
    let [source] = source_arguments.as_slice() else {
        return None;
    };
    let actual = evidence
        .deliveries
        .get(&consume.expression())
        .copied()
        .flatten()?;
    if !matches!(consume.target(), UnitCallTarget::Declaration(_))
        || consume.receiver().is_some()
        || consume.aborts()
        || consume.result_source() != CallableResultSource::Owned
        || !matches!(
            typed.types().get(consume.return_type()),
            Some(UnitTypeKind::Builtin(BuiltinType::Unit))
        )
        || arg.mode() != ParameterMode::Value
        || arg.parameter_type() != root_type
        || arg.crosses_thread()
        || !resolve(file, names, id(source.value), root)
        || actual.argument() != id(source.value)
        || actual.parameter_index() != arg.parameter_index()
        || actual.parameter_type() != root_type
        || actual.kind() != UnitCallArgumentOwnershipKind::Value
        || actual.category() != ExpressionCategory::Place
        || actual.crosses_thread()
    {
        return None;
    }
    Some(b.binding())
}
