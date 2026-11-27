//! Bounded checked permission for two independent named descriptors with both arms continuing.
use super::*;
use lang_frontend::{
    ast::{ExpressionId, StatementId},
    ownership_checking::ContinuingRangePair,
    parser::{Expression, ParsedFile, Statement},
    source::Span,
};
use std::collections::HashMap;

type Binding = BorrowBindingFact<UnitExpressionId, UnitSymbolId, UnitLoanTarget>;
type Pairs = HashMap<UnitStatementId, ContinuingRangePair>;

pub(super) fn find<'a>(
    site: (&ParsedFile, StatementId, &[StatementId]),
    names: &ValidatedCompilationUnitNames,
    typed: &CompilationUnitTypes,
    binding: impl Fn(Span) -> Option<&'a Binding>,
    index: impl FnOnce() -> &'a branch_child::Index<'a>,
    pairs: impl FnOnce() -> &'a Pairs,
) -> Option<(UnitSymbolId, UnitSymbolId, ExpressionId)> {
    let (file, scope, suffix) = site;
    let ast = file.ast();
    let expression = |stmt| match ast.statements().get(stmt).ok()?.payload() {
        Statement::Expression { expression } => Some(*expression),
        _ => None,
    };
    let Statement::Block { elements } = ast.statements().get(scope).ok()?.payload() else {
        return None;
    };
    let [first, second, branch, read_left, read_right] = elements.as_slice() else {
        return None;
    };
    let [move_first, move_second] = suffix else {
        return None;
    };
    let actual = |stmt| binding(local_if::binding_marker(file, stmt)?);
    let left = actual(*first)?;
    let right = actual(*second)?;
    let unit = left.binding().source_unit();
    if left.binding() == right.binding()
        || right.binding().source_unit() != unit
        || left.origin() == right.origin()
    {
        return None;
    }
    let id = |e| UnitExpressionId::new(unit, e);
    let control = expression(*branch)?;
    let Expression::If {
        condition,
        then_branch,
        else_branch: Some(other),
        ..
    } = ast.expressions().get(control).ok()?.payload()
    else {
        return None;
    };
    if typed
        .expression_type(id(control))
        .and_then(|ty| typed.types().get(ty))
        != Some(&UnitTypeKind::Builtin(BuiltinType::Unit))
        || typed
            .expression_type(id(*condition))
            .and_then(|ty| typed.types().get(ty))
            != Some(&UnitTypeKind::Builtin(BuiltinType::Boolean))
        || !matches!(
            ast.expressions().get(*condition).ok()?.payload(),
            Expression::Name
        )
    {
        return None;
    }
    let arm = |stmt| {
        let Statement::ControlBody { elements } = ast.statements().get(stmt).ok()?.payload() else {
            return None;
        };
        let [only] = elements.as_slice() else {
            return None;
        };
        expression(*only)
    };
    let reads = [
        arm(*then_branch)?,
        arm(*other)?,
        expression(*read_left)?,
        expression(*read_right)?,
    ];
    let deliveries = [expression(*move_first)?, expression(*move_second)?];
    let paired = pairs().get(&UnitStatementId::new(unit, scope))?;
    let index = index();
    let symbol = |e| {
        let node = ast.expressions().get(e).ok()?;
        matches!(node.payload(), Expression::Name).then_some(())?;
        index.symbols.get(&(unit, node.span())).copied().flatten()
    };
    let shared = |call, arg, origin: &UnitLoanTarget| {
        index.shared.get(&(call, arg)).copied().flatten() == Some(origin)
    };
    let unary = |expr, mode| {
        let call = typed.call(id(expr))?;
        let UnitCallTarget::Declaration(target) = call.target() else {
            return None;
        };
        let [parameter] = call.arguments() else {
            return None;
        };
        let Expression::Call { arguments, .. } = ast.expressions().get(expr).ok()?.payload() else {
            return None;
        };
        let [arg] = arguments.as_slice() else {
            return None;
        };
        (parameter.mode() == mode
            && !parameter.crosses_thread()
            && call.receiver().is_none()
            && !call.aborts()
            && call.result_source() == CallableResultSource::Owned
            && typed.types().get(call.return_type())
                == Some(&UnitTypeKind::Builtin(BuiltinType::Unit))
            && arg.mode_marker.is_none()
            && arg.named_prefix.is_none())
        .then_some((target, arg.value))
    };
    let mut reader = None;
    for (expr, lane) in reads.into_iter().zip([left, left, left, right]) {
        let (target, arg) = unary(expr, ParameterMode::Borrow)?;
        if reader.replace(target).is_some_and(|prior| prior != target)
            || symbol(arg) != Some(lane.binding())
            || !shared(id(expr), id(arg), lane.origin())
        {
            return None;
        }
    }
    let mut provider = None;
    let mut sink = None;
    let mut owner_moves = Vec::new();
    for (lane, consume) in [left, right].into_iter().zip(deliveries) {
        let source = lane.source_loan()?;
        let UnitLoanTarget::Place(root) = lane.origin() else {
            return None;
        };
        let provider_call = typed.call(source.call())?;
        let UnitCallTarget::Declaration(decl) = provider_call.target() else {
            return None;
        };
        let index = names.names().index();
        let declared = index.declarations().get(decl.index())?;
        if source.call() != lane.initializer()
            || source.call().source_unit() != unit
            || source.argument().source_unit() != unit
            || symbol(source.argument().expression()) != Some(root.root())
            || !shared(source.call(), source.argument(), lane.origin())
            || declared.source_unit() == unit
            || declared.name() != "take"
            || index
                .packages()
                .get(declared.package().index())?
                .name()?
                .segments()
                != ["koven", "algorithms"]
            || !matches!(
                provider_call.result_source(),
                CallableResultSource::Carrier(_)
            )
            || provider.replace(decl).is_some_and(|prior| prior != decl)
        {
            return None;
        }
        let (target, arg) = unary(consume, ParameterMode::Value)?;
        if sink.replace(target).is_some_and(|prior| prior != target)
            || symbol(arg) != Some(root.root())
        {
            return None;
        }
        owner_moves.push((id(consume), id(arg)));
    }
    paired
        .matches(
            [left.binding(), right.binding()],
            owner_moves.try_into().ok()?,
            ast.statements().get(scope).ok()?.span(),
        )
        .then_some((left.binding(), right.binding(), control))
}
