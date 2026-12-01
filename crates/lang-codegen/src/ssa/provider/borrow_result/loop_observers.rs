//! Bounded preflight for ordinary reads of a named Range inside its own iteration.
use super::*;
use lang_frontend::{
    ast::{ExpressionId, StatementId},
    ownership_checking::NamedRangeLoopContinuation,
    parser::{Expression, ParsedFile, Statement},
};
use std::collections::{BTreeSet, HashMap};

type Binding = BorrowBindingFact<UnitExpressionId, UnitSymbolId, UnitLoanTarget>;
pub(super) type Continuations = HashMap<UnitStatementId, NamedRangeLoopContinuation>;

type Context<'a, 'r> = (
    &'r ParsedFile,
    &'r ValidatedCompilationUnitNames,
    &'r CompilationUnitTypes,
    &'a dyn UnitPreflightFacts,
    &'r Binding,
    Option<StatementId>,
    Option<&'r ScopeIndexes<'a>>,
    &'r mut Option<BTreeSet<usize>>,
);
pub(super) fn allow(context: Context<'_, '_>) {
    let (file, names, typed, owned, fact, scope, indexes, controls) = context;
    if let (Some(scope), Some(indexes), Some(controls)) = (scope, indexes, controls)
        && let Some(shape) = shape(file, scope, fact)
        && admitted(
            file,
            names,
            typed,
            fact,
            indexes
                .branch_children
                .get_or_init(|| branch_child::Index::build(names, owned)),
            shape,
            owned,
        )
    {
        controls.insert(shape.control.index());
        if let Some(control) = shape
            .preceding
            .and_then(|first| first.break_)
            .map(|row| row.control)
        {
            controls.insert(control.index());
        }
    }
}

#[derive(Clone, Copy)]
struct Shape {
    preceding: Option<PrecedingProvider>,
    scope: StatementId,
    iteration: StatementId,
    body: StatementId,
    source: ExpressionId,
    control: ExpressionId,
    condition: ExpressionId,
    reads: [ExpressionId; 3],
    tail_continue: Option<ExpressionId>,
}

#[derive(Clone, Copy)]
struct PrecedingProvider {
    break_: Option<PrecedingBreak>,
    iteration: StatementId,
    body: StatementId,
    source: ExpressionId,
    read: ExpressionId,
}

#[derive(Clone, Copy)]
struct PrecedingBreak {
    control: ExpressionId,
    condition: ExpressionId,
    jump: ExpressionId,
}

fn shape(file: &ParsedFile, scope: StatementId, fact: &Binding) -> Option<Shape> {
    let ast = file.ast();
    let read = |stmt| match ast.statements().get(stmt).ok()?.payload() {
        Statement::Expression { expression } => Some(*expression),
        _ => None,
    };
    let Statement::Block { elements } = ast.statements().get(scope).ok()?.payload() else {
        return None;
    };
    let (binder, preceding, iteration, later) = match elements.as_slice() {
        [binder, iteration, later] => (binder, None, iteration, later),
        [binder, first, iteration, later] => (binder, Some(*first), iteration, later),
        _ => return None,
    };
    if local_if::binding_marker(file, *binder) != Some(fact.marker_span()) {
        return None;
    }
    let Statement::For { source, body, .. } = ast.statements().get(*iteration).ok()?.payload()
    else {
        return None;
    };
    let Statement::Block { elements } = ast.statements().get(*body).ok()?.payload() else {
        return None;
    };
    let [only] = elements.as_slice() else {
        return None;
    };
    let control = read(*only)?;
    let Expression::If {
        condition,
        then_branch,
        else_branch: Some(no),
        ..
    } = ast.expressions().get(control).ok()?.payload()
    else {
        return None;
    };
    let arm = |body, tail_allowed| {
        let Statement::ControlBody { elements } = ast.statements().get(body).ok()?.payload() else {
            return None;
        };
        match elements.as_slice() {
            [only] => Some((read(*only)?, None)),
            [observer, jump] if tail_allowed => {
                let jump = read(*jump)?;
                matches!(
                    ast.expressions().get(jump).ok()?.payload(),
                    Expression::Continue { .. }
                )
                .then_some((read(*observer)?, Some(jump)))
            }
            _ => None,
        }
    };
    let (yes, tail_continue) = arm(*then_branch, true)?;
    let (no, _) = arm(*no, false)?;
    let preceding = if let Some(iteration) = preceding {
        let Statement::For { source, body, .. } = ast.statements().get(iteration).ok()?.payload()
        else {
            return None;
        };
        let Statement::Block { elements } = ast.statements().get(*body).ok()?.payload() else {
            return None;
        };
        let (observed, break_) = match elements.as_slice() {
            [observed] => (*observed, None),
            [observed, control] => {
                let control = read(*control)?;
                let Expression::If {
                    condition,
                    then_branch,
                    else_branch: None,
                    ..
                } = ast.expressions().get(control).ok()?.payload()
                else {
                    return None;
                };
                let Statement::ControlBody { elements } =
                    ast.statements().get(*then_branch).ok()?.payload()
                else {
                    return None;
                };
                let [only] = elements.as_slice() else {
                    return None;
                };
                let jump = read(*only)?;
                if !matches!(
                    ast.expressions().get(jump).ok()?.payload(),
                    Expression::Break { .. }
                ) {
                    return None;
                }
                (
                    *observed,
                    Some(PrecedingBreak {
                        control,
                        condition: *condition,
                        jump,
                    }),
                )
            }
            _ => return None,
        };
        Some(PrecedingProvider {
            break_,
            iteration,
            body: *body,
            source: *source,
            read: read(observed)?,
        })
    } else {
        None
    };
    Some(Shape {
        preceding,
        scope,
        iteration: *iteration,
        body: *body,
        source: *source,
        control,
        condition: *condition,
        reads: [yes, no, read(*later)?],
        tail_continue,
    })
}

fn admitted(
    file: &ParsedFile,
    names: &ValidatedCompilationUnitNames,
    typed: &CompilationUnitTypes,
    fact: &Binding,
    index: &branch_child::Index<'_>,
    shape: Shape,
    owned: &dyn UnitPreflightFacts,
) -> bool {
    (|| {
        let ast = file.ast();
        let unit = fact.binding().source_unit();
        let id = |e| UnitExpressionId::new(unit, e);
        let stmt = |s| UnitStatementId::new(unit, s);
        let symbol = |e, expected| {
            let node = ast.expressions().get(e).ok()?;
            (matches!(node.payload(), Expression::Name)
                && index.symbols.get(&(unit, node.span())).copied().flatten() == Some(expected))
            .then_some(())
        };
        if fact.storage() != BorrowBindingStorage::NewRangeDescriptor
            || fact.parent().is_some()
            || fact.upstream_range_source().is_some()
        {
            return None;
        }
        let UnitLoanTarget::Place(root) = fact.origin() else {
            return None;
        };
        if !root.is_root() {
            return None;
        }
        symbol(shape.source, fact.binding())?;
        let carrier = fact.source_loan()?;
        if carrier.call() != fact.initializer()
            || index
                .shared
                .get(&(carrier.call(), carrier.argument()))
                .copied()
                .flatten()
                != Some(fact.origin())
            || typed
                .expression_type(id(shape.control))
                .and_then(|ty| typed.types().get(ty))
                != Some(&UnitTypeKind::Builtin(BuiltinType::Unit))
            || typed
                .expression_type(id(shape.condition))
                .and_then(|ty| typed.types().get(ty))
                != Some(&UnitTypeKind::Builtin(BuiltinType::Boolean))
            || !matches!(
                ast.expressions().get(shape.condition).ok()?.payload(),
                Expression::Name
            )
        {
            return None;
        }
        let call = typed.call(carrier.call())?;
        let UnitCallTarget::Declaration(provider) = call.target() else {
            return None;
        };
        let declarations = names.names().index();
        let declared = declarations.declarations().get(provider.index())?;
        if declared.source_unit() == unit
            || declared.name() != "take"
            || declarations
                .packages()
                .get(declared.package().index())?
                .name()?
                .segments()
                != ["koven", "algorithms"]
            || !matches!(call.result_source(), CallableResultSource::Carrier(_))
        {
            return None;
        }
        let mut target = None;
        for read in shape.reads {
            let call = typed.call(id(read))?;
            let UnitCallTarget::Declaration(decl) = call.target() else {
                return None;
            };
            let [arg] = call.arguments() else {
                return None;
            };
            let Expression::Call { arguments, .. } = ast.expressions().get(read).ok()?.payload()
            else {
                return None;
            };
            let [source] = arguments.as_slice() else {
                return None;
            };
            symbol(source.value, fact.binding())?;
            if target
                .replace(decl)
                .is_some_and(|previous| previous != decl)
                || call.aborts()
                || call.receiver().is_some()
                || arg.mode() != ParameterMode::Borrow
                || arg.crosses_thread()
                || source.mode_marker.is_some()
                || source.named_prefix.is_some()
                || call.result_source() != CallableResultSource::Owned
                || typed.types().get(call.return_type())
                    != Some(&UnitTypeKind::Builtin(BuiltinType::Unit))
                || index
                    .shared
                    .get(&(id(read), id(source.value)))
                    .copied()
                    .flatten()
                    != Some(fact.origin())
            {
                return None;
            }
        }
        let evidence = index
            .loop_evidence
            .get_or_init(|| owned.named_range_observer_continuations());
        let proof = evidence.get(&stmt(shape.iteration))?;
        if let Some(first) = shape.preceding {
            // A shared descriptor does not make these the same provider.
            // The first Break and second Continue are each certified below.
            if first.source == shape.source {
                return None;
            }
            symbol(first.source, fact.binding())?;
            if let Some(branch) = first.break_ {
                if typed
                    .expression_type(id(branch.condition))
                    .and_then(|ty| typed.types().get(ty))
                    != Some(&UnitTypeKind::Builtin(BuiltinType::Boolean))
                    || typed
                        .expression_type(id(branch.control))
                        .and_then(|ty| typed.types().get(ty))
                        != Some(&UnitTypeKind::Builtin(BuiltinType::Unit))
                    || !matches!(
                        ast.expressions().get(branch.condition).ok()?.payload(),
                        Expression::Name
                    )
                {
                    return None;
                }
            }
            let element = evidence
                .get(&stmt(first.iteration))?
                .preceding_provider_element(
                    fact.binding(),
                    id(first.source),
                    stmt(first.body),
                    stmt(shape.scope),
                    ast.statements().get(shape.scope).ok()?.span(),
                    first.break_.map(|branch| id(branch.jump)),
                )?;
            let Expression::Call { arguments, .. } =
                ast.expressions().get(first.read).ok()?.payload()
            else {
                return None;
            };
            let [source] = arguments.as_slice() else {
                return None;
            };
            symbol(source.value, element)?;
            let call = typed.call(id(first.read))?;
            let [arg] = call.arguments() else {
                return None;
            };
            if call.aborts()
                || call.receiver().is_some()
                || !matches!(call.target(), UnitCallTarget::Declaration(_))
                || call.result_source() != CallableResultSource::Owned
                || typed.types().get(call.return_type())
                    != Some(&UnitTypeKind::Builtin(BuiltinType::Unit))
                || typed.types().get(arg.parameter_type())
                    != Some(&UnitTypeKind::Builtin(BuiltinType::Int))
                || typed.expression_type(id(source.value)) != Some(arg.parameter_type())
                || arg.argument_index() != 0
                || arg.parameter_index() != 0
                || !matches!(arg.mode(), ParameterMode::Borrow | ParameterMode::Value)
                || arg.crosses_thread()
                || source.mode_marker.is_some()
                || source.named_prefix.is_some()
            {
                return None;
            }
        }
        proof
            .matches(
                fact.binding(),
                id(shape.source),
                stmt(shape.body),
                stmt(shape.scope),
                ast.statements().get(shape.scope).ok()?.span(),
                shape.tail_continue.map(id),
            )
            .then_some(())
    })()
    .is_some()
}
