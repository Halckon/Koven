//! Source-qualified plans for the exact rotating pair followed by an owning wrapper.
use super::*;
use crate::ssa::{model::CallableSignature, unit_plan::UnitPlannedInstance};
use lang_frontend::{
    ownership_checking::{
        UnitDropPoint, UnitDropTarget, UnitIterationCleanupAction as Action,
        UnitIterationExitKind as Exit, UnitIterationSourceAccess, UnitLoanTarget,
    },
    parser::{
        AssignmentOperator, FunctionBody, FunctionForm, Item, NameMarker, ParsedFile, Statement,
        VariableKind,
    },
    type_checking::{
        ContainerConstructionKind, IterationProvider, SequentialContainerKind, UnitCallTarget,
        UnitSequentialIterationBinding, UnitStatementId,
    },
};

type Token = crate::ssa::lowering_support::callable_instances::SourceToken;
pub(in crate::ssa) type Plans = BTreeMap<Token, Plan>;
#[derive(Clone, Copy)]
pub(in crate::ssa) struct Site {
    pub scope: UnitStatementId,
    pub provider: UnitStatementId,
    pub body: StatementId,
    pub f: UnitSymbolId,
    pub g: UnitSymbolId,
    pub ga: UnitExpressionId,
    pub fa: UnitExpressionId,
    pub rhs: UnitExpressionId,
    pub old_g: UnitExpressionId,
    pub outer: UnitExpressionId,
    pub outer_symbol: UnitSymbolId,
    pub outer_stmt: StatementId,
    pub terminal: StatementId,
    pub idle: Option<(UnitStatementId, UnitSymbolId)>,
    pub call: UnitExpressionId,
    donor: UnitSymbolId,
    thin: [UnitExpressionId; 2],
}
pub(in crate::ssa) struct Plan {
    pub site: Site,
    pub thunks: [CallablePlan; 3],
    pub thin: SsaTypeId,
    pub captured: SsaTypeId,
    pub symbol_types: [[SsaTypeId; 2]; 3],
}
impl Plan {
    pub(in crate::ssa) fn matches(&self, inputs: &crate::ssa::refine::RefineInputs<'_>) -> bool {
        let site = self.site;
        self.thunks[0].source_token == inputs.source_token
            && matches!(inputs.body,crate::ssa::refine::RefineBody::Block(root) if site.scope==UnitStatementId::new(inputs.source_unit,root))
            && match site.idle {
                None => {
                    inputs.modes.as_slice() == [ParameterMode::Borrow]
                        && inputs.parameters.as_slice() == [site.donor]
                }
                Some((provider, donor)) => {
                    inputs.modes.as_slice() == [ParameterMode::Borrow; 2]
                        && inputs.parameters.as_slice() == [site.donor, donor]
                        && matches!(inputs.owned.iteration(provider).and_then(|p| p.source()),
                       Some(UnitLoanTarget::Place(place)) if place.is_root() && place.root() == donor)
                }
            }
            && matches!(inputs.owned.iteration(site.provider).and_then(|plan|plan.source()),
           Some(UnitLoanTarget::Place(place)) if place.is_root() && place.root()==self.site.donor)
    }
}

pub(super) fn checked(
    instance: &UnitPlannedInstance,
    parsed: &ParsedFile,
    names: &ValidatedCompilationUnitNames,
    typed: &lang_frontend::type_checking::CompilationUnitTypes,
    owned: &dyn UnitLoweringFacts,
    references: &BTreeMap<(usize, usize), UnitSymbolId>,
) -> Option<Site> {
    if instance.owner().is_some()
        || !instance.substitutions().is_empty()
        || instance.key().static_self().is_some()
    {
        return None;
    }
    let ast = parsed.ast();
    let Item::Function {
        form:
            FunctionForm::ImplicitUnitBlock(root)
            | FunctionForm::Explicit {
                body: FunctionBody::Block(root),
                ..
            },
        ..
    } = ast.items().get(instance.item()).ok()?.payload()
    else {
        return None;
    };
    let expr = |i| ast.expressions().get(i).ok().map(|n| n.payload());
    let stmt = |i| ast.statements().get(i).ok().map(|n| n.payload());
    let block = |i| match stmt(i)? {
        Statement::Block { elements } => Some(elements.as_slice()),
        _ => None,
    };
    let es = |i| match stmt(i)? {
        Statement::Expression { expression } => Some(*expression),
        _ => None,
    };
    let local = |i, want| {
        let Statement::LocalVariable { declaration } = stmt(i)? else {
            return None;
        };
        let Item::Variable {
            kind,
            name: NameMarker::Present(span),
            initializer,
            ..
        } = ast.items().get(*declaration).ok()?.payload()
        else {
            return None;
        };
        (*kind == want).then_some((*span, *initializer))
    };
    let m = instance.source_unit();
    let uid = |i| UnitExpressionId::new(m, i);
    let sid = |i| UnitStatementId::new(m, i);
    let resolution = names.names().source_units().get(m.index())?.resolution();
    let symbol_span = |id: UnitSymbolId| {
        (id.source_unit() == m)
            .then(|| {
                resolution
                    .symbols()
                    .get(id.symbol().index())
                    .map(|s| s.span())
            })
            .flatten()
    };
    let name = |i| {
        let n = ast.expressions().get(i).ok()?;
        matches!(n.payload(), Expression::Name)
            .then(|| references.get(&span_key(n.span())).copied())
            .flatten()
    };
    let lambda = |i| {
        let Expression::Lambda {
            body,
            move_span: Some(_),
            parameters,
            ..
        } = expr(i)?
        else {
            return None;
        };
        let Statement::LambdaBody { elements } = stmt(*body)? else {
            return None;
        };
        parameters.is_empty().then_some(elements.as_slice())
    };
    let assign = |i| {
        let Expression::Assignment { target, value, .. } = expr(i)? else {
            return None;
        };
        let check = typed.assignment(uid(i))?;
        (check.target() == uid(*target)
            && check.value() == uid(*value)
            && check.falls_through()
            && check.operator() == AssignmentOperator::Assign)
            .then_some((name(*target)?, *value))
    };
    let (f_decl, g_decl, loop_stmt, outer_stmt, idle_statement, last_stmt) = match block(*root)? {
        [f, g, repeated, outer, terminal] => (f, g, repeated, outer, None, terminal),
        [f, g, repeated, outer, idle, terminal] => (f, g, repeated, outer, Some(*idle), terminal),
        _ => return None,
    };
    let (f_span, f_init) = local(*f_decl, VariableKind::Var)?;
    let (g_span, g_init) = local(*g_decl, VariableKind::Var)?;
    if !lambda(f_init)?.is_empty() || !lambda(g_init)?.is_empty() {
        return None;
    }
    let Statement::For { source, body, .. } = stmt(*loop_stmt)? else {
        return None;
    };
    let provider = sid(*loop_stmt);
    let plan = owned.iteration(provider)?;
    let [a, b] = plan.exits() else {
        return None;
    };
    let (fall, end) = if a.kind() == Exit::Fallthrough {
        (a, b)
    } else {
        (b, a)
    };
    let donor = name(*source)?;
    if plan.descriptor().source() != uid(*source)
        || plan.descriptor().provider()
            != IterationProvider::Sequential(SequentialContainerKind::List)
        || plan.descriptor().binding() != &UnitSequentialIterationBinding::Discard
        || typed.types().get(plan.descriptor().element_type())
            != Some(&UnitTypeKind::Builtin(BuiltinType::Int))
        || plan.source_access() != UnitIterationSourceAccess::Shared
        || !plan.bindings().is_empty()
        || !matches!(plan.source(),Some(UnitLoanTarget::Place(place)) if place.is_root()&&place.root()==donor)
        || fall.kind() != Exit::Fallthrough
        || fall.point() != UnitDropPoint::AfterStatement(sid(*body))
        || fall.actions() != [Action::EndElement(provider)]
        || end.kind() != Exit::Exhaustion
        || end.point() != UnitDropPoint::LoopExit(provider)
        || end.actions()
            != [
                Action::FinishProvider(provider),
                Action::EndSource(provider),
            ]
    {
        return None;
    }
    let idle = if let Some(statement) = idle_statement {
        let Statement::For { source, body, .. } = stmt(statement)? else {
            return None;
        };
        let id = sid(statement);
        let root = name(*source)?;
        let idle = owned.iteration(id)?;
        let [fall, end] = idle.exits() else {
            return None;
        };
        if root == donor
            || id == provider
            || !block(*body)?.is_empty()
            || idle.descriptor().source() != uid(*source)
            || idle.descriptor().source_type() != plan.descriptor().source_type()
            || idle.descriptor().provider() != plan.descriptor().provider()
            || idle.descriptor().binding() != &UnitSequentialIterationBinding::Discard
            || idle.source_access() != UnitIterationSourceAccess::Shared
            || !idle.bindings().is_empty()
            || !matches!(idle.source(), Some(UnitLoanTarget::Place(place)) if place.is_root() && place.root() == root)
            || fall.kind() != Exit::Fallthrough
            || fall.point() != UnitDropPoint::AfterStatement(sid(*body))
            || fall.actions() != [Action::EndElement(id)]
            || end.kind() != Exit::Exhaustion
            || end.point() != UnitDropPoint::LoopExit(id)
            || end.actions() != [Action::FinishProvider(id), Action::EndSource(id)]
            || owned.drops().iter().any(|fact| {
                matches!(fact.point(), p if p == fall.point()
                || p == end.point() || p == UnitDropPoint::AfterStatement(id))
            })
        {
            return None;
        }
        Some((id, root))
    } else {
        None
    };
    let [rotate, xs, fresh] = block(*body)? else {
        return None;
    };
    let ga = es(*rotate)?;
    let [fresh] = block(*fresh)? else {
        return None;
    };
    let fa = es(*fresh)?;
    let (g, old_g) = assign(ga)?;
    let (f, rhs) = assign(fa)?;
    if f == g
        || name(old_g) != Some(f)
        || symbol_span(f) != Some(f_span)
        || symbol_span(g) != Some(g_span)
    {
        return None;
    }
    if [f, g].iter().any(|symbol| {
        typed
            .symbol_type(*symbol)
            .is_none_or(|ty| typed.copyability(ty) != Copyability::MoveOnly)
    }) {
        return None;
    }
    let (xs_span, xs_init) = local(*xs, VariableKind::Val)?;
    let list = typed.container_construction(uid(xs_init))?;
    let Expression::Call { arguments, .. } = expr(xs_init)? else {
        return None;
    };
    let [arg] = arguments.as_slice() else {
        return None;
    };
    if list.kind() != ContainerConstructionKind::ListForm
        || list.container() != SequentialContainerKind::List
        || list.element_type() != plan.descriptor().element_type()
        || !matches!(
            expr(arg.value)?,
            Expression::Literal(lang_frontend::parser::LiteralKind::Integer(_))
        )
    {
        return None;
    }
    let inner = owned.captures_of(uid(rhs)).collect::<Vec<_>>();
    let [inner] = inner.as_slice() else {
        return None;
    };
    let UnitClosureCaptureSource::Symbol(xs) = inner.source() else {
        return None;
    };
    let is_move =
        |mode, effect| mode == ClosureCaptureMode::Owned && effect == ClosureCaptureEffect::Move;
    if !is_move(inner.mode(), inner.effect()) || symbol_span(xs) != Some(xs_span) {
        return None;
    }
    let (outer_span, outer) = local(*outer_stmt, VariableKind::Var)?;
    let fields = owned.captures_of(uid(outer)).collect::<Vec<_>>();
    let [left, right] = fields.as_slice() else {
        return None;
    };
    for (field, expected) in [left, right].into_iter().zip([f, g]) {
        if field.source() != UnitClosureCaptureSource::Symbol(expected)
            || !is_move(field.mode(), field.effect())
        {
            return None;
        }
    }
    let call = |i, target, parameter| {
        let Expression::Call {
            callee, arguments, ..
        } = expr(i)?
        else {
            return None;
        };
        let info = typed.call(uid(i))?;
        if info.receiver().is_some()
            || info.aborts()
            || info.borrow_return().is_some()
            || typed.types().get(typed.expression_type(uid(i))?)
                != Some(&UnitTypeKind::Builtin(BuiltinType::Unit))
            || owned.call_may_dispatch(uid(i)) != Some(true)
        {
            return None;
        }
        match (parameter, arguments.as_slice(), info.arguments()) {
            (None, [], [])
                if info.target() == UnitCallTarget::FunctionValue
                    && name(*callee) == Some(target) =>
            {
                Some(())
            }
            (Some(p), [arg], [mode])
                if matches!(info.target(), UnitCallTarget::Declaration(_))
                    && name(arg.value) == Some(p)
                    && mode.mode() == ParameterMode::Borrow =>
            {
                Some(())
            }
            _ => None,
        }
    };
    let [read] = lambda(rhs)? else {
        return None;
    };
    call(es(*read)?, xs, Some(xs))?;
    let [first, second] = lambda(outer)? else {
        return None;
    };
    call(local(*first, VariableKind::Val)?.1, f, None)?;
    call(local(*second, VariableKind::Val)?.1, g, None)?;
    let (_, last) = local(*last_stmt, VariableKind::Val)?;
    let Expression::Call { callee, .. } = expr(last)? else {
        return None;
    };
    let outer_symbol = name(*callee)?;
    if symbol_span(outer_symbol) != Some(outer_span) {
        return None;
    }
    call(last, outer_symbol, None)?;
    let drops = |point| {
        owned
            .drops()
            .iter()
            .filter(|fact| fact.point() == point)
            .collect::<Vec<_>>()
    };
    let old = drops(UnitDropPoint::AfterExpression(uid(old_g)));
    let [old] = old.as_slice() else {
        return None;
    };
    if old.target() != UnitDropTarget::Named(g)
        || old.value_origin() != g_span
        || old.is_conditional_temporary()
        || !drops(UnitDropPoint::AfterExpression(uid(rhs))).is_empty()
    {
        return None;
    }
    let end = drops(UnitDropPoint::CallReturn(uid(last)));
    let [second, first, tail] = end.as_slice() else {
        return None;
    };
    if [second, first]
        .into_iter()
        .zip([g, f])
        .any(|(fact, symbol)| {
            fact.target()
                != (UnitDropTarget::Captured {
                    closure: uid(outer),
                    source: UnitClosureCaptureSource::Symbol(symbol),
                })
                || fact.is_conditional_temporary()
        })
        || tail.target() != UnitDropTarget::Named(outer_symbol)
        || tail.value_origin() != outer_span
        || tail.is_conditional_temporary()
    {
        return None;
    }
    Some(Site {
        scope: sid(*root),
        provider,
        body: *body,
        f,
        g,
        ga: uid(ga),
        fa: uid(fa),
        rhs: uid(rhs),
        old_g: uid(old_g),
        outer: uid(outer),
        outer_symbol,
        outer_stmt: *outer_stmt,
        terminal: *last_stmt,
        idle,
        call: uid(last),
        donor,
        thin: [uid(f_init), uid(g_init)],
    })
}

#[allow(clippy::too_many_arguments)]
pub(super) fn declare(
    module: &mut Module,
    token: Token,
    owned: &dyn UnitLoweringFacts,
    id: UnitExpressionId,
    span: Span,
    body: StatementId,
    return_type: UnitTypeId,
    layouts: &CallableLayouts,
    site: Site,
    plans: &mut Plans,
) -> Result<bool, LoweringError> {
    if id != site.outer {
        return Ok(false);
    }
    let missing = || lowering_error(LoweringErrorKind::MissingFact, span);
    let invalid = || lowering_error(LoweringErrorKind::InvalidModel, span);
    let a = layouts.get(&(token, site.thin[0])).ok_or_else(missing)?;
    let b = layouts.get(&(token, site.thin[1])).ok_or_else(missing)?;
    let made = layouts.get(&(token, site.rhs)).ok_or_else(missing)?;
    if a.callable != b.callable
        || a.identity == b.identity
        || !a.captures.is_empty()
        || !b.captures.is_empty()
        || made.environment.is_none()
        || made.callable == a.callable
    {
        return Err(invalid());
    }
    let [f, g] = owned
        .captures_of(id)
        .collect::<Vec<_>>()
        .try_into()
        .map_err(|_| missing())?;
    let signature = CallableSignature {
        parameters: vec![],
        returns: vec![],
        never_returns: false,
    };
    if [a, b, made]
        .iter()
        .any(|p| module.callable_signature(p.callable) != Some(&signature))
    {
        return Err(invalid());
    }
    let view = module
        .add_callable_view_type(signature.clone())
        .map_err(|_| invalid())?;
    let symbol_types = [
        [a.callable, b.callable],
        [made.callable, a.callable],
        [made.callable, made.callable],
    ];
    let mut thunks = Vec::new();
    for (role, fields) in symbol_types.into_iter().enumerate() {
        let identity = format!(
            "unit.rotate.s{}.e{}.role{role}",
            id.source_unit().index(),
            id.expression().index()
        );
        let (callable, environment, parameters) = declaration::environment(
            module,
            &identity,
            signature.clone(),
            vec![],
            fields.to_vec(),
            fields
                .map(|ty| ClosureCaptureType {
                    mode: SsaCaptureMode::Owned,
                    ty,
                })
                .to_vec(),
            span,
        )?;
        let thunk = declaration::thunk(module, &identity, callable, vec![], parameters, span)?;
        thunks.push(CallablePlan {
            scope: thunk,
            enclosing: None,
            source_token: token,
            source_unit: id.source_unit(),
            expression: id,
            callable,
            environment: Some(environment),
            thunk,
            body,
            span,
            parameter_symbols: vec![],
            parameter_modes: vec![],
            return_type,
            result_expression: None,
            captures: [f, g]
                .into_iter()
                .zip(fields)
                .zip([site.f, site.g])
                .map(|((fact, ty), symbol)| CapturePlan {
                    symbol,
                    unit_ty: fact.ty(),
                    ty,
                    storage: ty,
                    callable_view: Some(view),
                    concrete_view_source: None,
                    mode: ClosureCaptureMode::Owned,
                    effect: ClosureCaptureEffect::Move,
                    span: fact.reference_span(),
                })
                .collect(),
            substitutions: BTreeMap::new(),
            static_self: None,
        });
    }
    let thunks = thunks.try_into().map_err(|_| invalid())?;
    if plans
        .insert(
            token,
            Plan {
                site,
                thunks,
                thin: a.callable,
                captured: made.callable,
                symbol_types,
            },
        )
        .is_some()
    {
        return Err(invalid());
    }
    Ok(true)
}

#[cfg(test)]
mod tests;
