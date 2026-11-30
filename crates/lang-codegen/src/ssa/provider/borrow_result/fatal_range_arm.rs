//! One fatal standard call in an already qualified lexical Range scope.
//! Borrowing/cleanup facts stay on the ordinary path; fatal Abort does not
//! synthesize a return, unwind, or end for loans on the terminal edge.
use super::*;
use lang_frontend::{
    name_resolution::{Namespace, UnitReferenceTarget},
    parser::{StringPart, VariableKind},
    type_checking::{BuiltinType, UnitCallTarget, UnitTypeKind},
};

type ScopeBody = (StatementId, StatementId);
type DirectScopes = std::collections::HashMap<usize, Option<ScopeBody>>;
#[derive(Default)]
pub(super) struct Bodies(
    std::cell::RefCell<std::collections::HashMap<lang_frontend::source::SourceId, DirectScopes>>,
);

type Binding = BorrowBindingFact<UnitExpressionId, UnitSymbolId, UnitLoanTarget>;

pub(super) fn admit(
    file: &ParsedFile,
    names: &ValidatedCompilationUnitNames,
    typed: &CompilationUnitTypes,
    fact: &Binding,
    scope: StatementId,
    bodies: &Bodies,
) -> Option<ExpressionId> {
    if fact.storage() != BorrowBindingStorage::NewRangeDescriptor || fact.parent().is_some() {
        return None;
    }
    let UnitLoanTarget::Place(root) = fact.origin() else {
        return None;
    };
    if !root.is_root() {
        return None;
    }
    let unit = fact.binding().source_unit();
    let ast = file.ast();
    let id = |expression| UnitExpressionId::new(unit, expression);
    let expression = |statement| match ast.statements().get(statement).ok()?.payload() {
        Statement::Expression { expression } => Some(*expression),
        _ => None,
    };
    let Statement::Block { elements } = ast.statements().get(scope).ok()?.payload() else {
        return None;
    };
    let [binding, control, tail] = elements.as_slice() else {
        return None;
    };
    if local_if::binding_marker(file, *binding) != Some(fact.marker_span()) {
        return None;
    }
    let control = expression(*control)?;
    let Expression::If {
        condition,
        then_branch,
        else_branch: Some(other),
        ..
    } = ast.expressions().get(control).ok()?.payload()
    else {
        return None;
    };
    let builtin = |expression| {
        typed
            .expression_type(id(expression))
            .and_then(|ty| typed.types().get(ty))
    };
    if !matches!(
        ast.expressions().get(*condition).ok()?.payload(),
        Expression::Name
    ) || builtin(*condition) != Some(&UnitTypeKind::Builtin(BuiltinType::Boolean))
        || builtin(control) != Some(&UnitTypeKind::Builtin(BuiltinType::Unit))
        || typed.expression_falls_through(id(control)) != Some(true)
    {
        return None;
    }
    let one = |branch| {
        let Statement::ControlBody { elements } = ast.statements().get(branch).ok()?.payload()
        else {
            return None;
        };
        let [only] = elements.as_slice() else {
            return None;
        };
        expression(*only)
    };
    let fatal = one(*then_branch)?;
    let otherwise = one(*other)?;
    let names = names.names();
    let units = names.index().source_units();
    let unit_key = units.get(unit.index())?.key();
    let reference = |operand| {
        let node = ast.expressions().get(operand).ok()?;
        if !matches!(node.payload(), Expression::Name) {
            return None;
        }
        let span = node.span();
        // Unit references are ordered by source key, full span, then namespace.
        // Narrow to that exact range before filtering value identity.
        let references = names.references();
        let key = |r: &lang_frontend::name_resolution::UnitNameReference| {
            (
                units[r.source_unit().index()].key(),
                r.span().start(),
                r.span().end(),
            )
        };
        let start = references.partition_point(|r| key(r) < (unit_key, span.start(), span.end()));
        let mut matching = references[start..]
            .iter()
            .take_while(|r| key(r) == (unit_key, span.start(), span.end()))
            .filter(|r| {
                r.source_unit() == unit
                    && r.span() == span
                    && r.namespace() == Some(Namespace::Value)
            });
        let target = matching.next()?.target();
        matching.next().is_none().then_some(target)
    };
    let resolves =
        |operand, symbol| reference(operand) == Some(&UnitReferenceTarget::Symbol(symbol));
    let argument = |call| {
        let Expression::Call {
            callee,
            type_arguments,
            arguments,
            ..
        } = ast.expressions().get(call).ok()?.payload()
        else {
            return None;
        };
        let [only] = arguments.as_slice() else {
            return None;
        };
        (type_arguments.is_empty()
            && matches!(
                ast.expressions().get(*callee).ok()?.payload(),
                Expression::Name
            )
            && only.mode_marker.is_none()
            && only.named_prefix.is_none())
        .then_some((*callee, only.value))
    };
    let (callee, message) = argument(fatal)?;
    let abort = typed.call(id(fatal))?;
    let [mapping] = abort.arguments() else {
        return None;
    };
    let UnitCallTarget::External(error) = abort.target() else {
        return None;
    };
    // An authenticated external Abort with this signature has exactly one
    // compiler interpretation: lower_call emits AbortReason::Error, never
    // external dispatch. A local Nothing-returning declaration cannot confer it.
    let same_external = match reference(callee) {
        Some(UnitReferenceTarget::External(actual)) => *actual == error,
        Some(UnitReferenceTarget::ExternalOverloadSet(actual)) => actual.as_slice() == [error],
        _ => false,
    };
    if !same_external
        || !abort.aborts()
        || abort.receiver().is_some()
        || abort.result_source() != CallableResultSource::Owned
        || mapping.mode() != ParameterMode::Borrow
        || mapping.crosses_thread()
        || mapping.argument_index() != 0
        || mapping.parameter_index() != 0
        || typed.types().get(mapping.parameter_type())
            != Some(&UnitTypeKind::Builtin(BuiltinType::String))
        || builtin(fatal) != Some(&UnitTypeKind::Builtin(BuiltinType::Nothing))
        || typed.expression_falls_through(id(fatal)) != Some(false)
        || !matches!(ast.expressions().get(message).ok()?.payload(),
            Expression::String { parts } if parts.iter().all(|p| matches!(p, StringPart::Text(_))))
    {
        return None;
    }

    let source_names = names.source_units().get(unit.index())?;
    let read = |call| {
        let descriptor = typed.call(id(call))?;
        let [only] = descriptor.arguments() else {
            return None;
        };
        (matches!(descriptor.target(), UnitCallTarget::Declaration(_))
            && descriptor.receiver().is_none()
            && !descriptor.aborts()
            && descriptor.result_source() == CallableResultSource::Owned
            && only.mode() == ParameterMode::Borrow
            && !only.crosses_thread()
            && builtin(call) == Some(&UnitTypeKind::Builtin(BuiltinType::Unit))
            && resolves(argument(call)?.1, fact.binding()))
        .then_some(descriptor.target())
    };
    if read(otherwise)? != read(expression(*tail)?)? {
        return None;
    }

    let (definition, transfer) = bodies
        .0
        .borrow_mut()
        .entry(file.source_id())
        .or_insert_with(|| direct_scopes(file))
        .get(&scope.index())
        .copied()
        .flatten()?;
    let Statement::LocalVariable { declaration } = ast.statements().get(definition).ok()?.payload()
    else {
        return None;
    };
    let Item::Variable {
        name: lang_frontend::parser::NameMarker::Present(name),
        kind: VariableKind::Val,
        ..
    } = ast.items().get(*declaration).ok()?.payload()
    else {
        return None;
    };
    if source_names
        .resolution()
        .symbols()
        .get(root.root().symbol().index())?
        .span()
        != *name
    {
        return None;
    }
    let transfer = expression(transfer)?;
    let descriptor = typed.call(id(transfer))?;
    let [only] = descriptor.arguments() else {
        return None;
    };
    (matches!(descriptor.target(), UnitCallTarget::Declaration(_))
        && descriptor.receiver().is_none()
        && !descriptor.aborts()
        && descriptor.result_source() == CallableResultSource::Owned
        && only.mode() == ParameterMode::Value
        && !only.crosses_thread()
        && typed.copyability(only.parameter_type())
            == lang_frontend::type_checking::Copyability::MoveOnly
        && builtin(transfer) == Some(&UnitTypeKind::Builtin(BuiltinType::Unit))
        && resolves(argument(transfer)?.1, root.root()))
    .then_some(control)
}

// Once per participating physical source, and only after a candidate passes
// lexical, effect and observer checks. Duplicate body ownership is a veto.
fn direct_scopes(file: &ParsedFile) -> DirectScopes {
    let ast = file.ast();
    let mut scopes = DirectScopes::new();
    for &item in file.roots() {
        let Some(Item::Function { form, .. }) =
            ast.items().get(item).ok().map(|item| item.payload())
        else {
            continue;
        };
        let (FunctionForm::ImplicitUnitBlock(body)
        | FunctionForm::Explicit {
            body: FunctionBody::Block(body),
            ..
        }) = form
        else {
            continue;
        };
        let Some(Statement::Block { elements }) =
            ast.statements().get(*body).ok().map(|node| node.payload())
        else {
            continue;
        };
        let [declaration, scope, transfer] = elements.as_slice() else {
            continue;
        };
        scopes
            .entry(scope.index())
            .and_modify(|slot| *slot = None)
            .or_insert(Some((*declaration, *transfer)));
    }
    scopes
}
