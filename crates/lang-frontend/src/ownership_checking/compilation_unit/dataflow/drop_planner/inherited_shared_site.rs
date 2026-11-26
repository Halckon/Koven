//! Retain the borrowed source of one concretely moved child in a closed local holder.
use super::*;
use crate::ownership_checking::{
    ClosureCaptureEffect, ClosureCaptureMode, LoanKind, UnitClosureCaptureSource, UnitLoanTarget,
};
use crate::{name_resolution::UnitReferenceTarget, parser::VariableKind};

#[derive(Clone, Copy, Debug)]
pub(super) struct Site {
    pub(super) holder: UnitSymbolId,
    pub(super) wrapper: ExpressionId,
    pub(super) child: UnitSymbolId,
    pub(super) formation: ExpressionId,
    pub(super) root: UnitSymbolId,
    pub(super) root_decl: crate::source::Span,
}

pub(super) fn recognize(checker: &Checker<'_>, id: ItemId) -> Option<Site> {
    if checker.capture_index.borrowed_sources.is_empty() {
        return None;
    }
    let ast = checker.parsed.ast();
    let item = ast.items().get(id).ok()?;
    let Item::Function {
        form, parameters, ..
    } = item.payload()
    else {
        return None;
    };
    let body = match form {
        FunctionForm::ImplicitUnitBlock(body)
        | FunctionForm::Explicit {
            body: FunctionBody::Block(body),
            ..
        } => *body,
        _ => return None,
    };
    let stmt = |id| ast.statements().get(id).ok().map(|n| n.payload());
    let block = |id| match stmt(id)? {
        Statement::Block { elements } | Statement::ControlBody { elements } => {
            Some(elements.as_slice())
        }
        _ => None,
    };
    let local = |id| {
        let Statement::LocalVariable { declaration } = stmt(id)? else {
            return None;
        };
        let Item::Variable {
            name,
            kind: VariableKind::Val,
            initializer,
            ..
        } = ast.items().get(*declaration).ok()?.payload()
        else {
            return None;
        };
        Some((*checker.marker_symbol(*name)?, *initializer))
    };
    let expr = |id| ast.expressions().get(id).ok();
    let call = |id| {
        let Expression::Call {
            callee, arguments, ..
        } = expr(id)?.payload()
        else {
            return None;
        };
        let d = checker.typed.call(checker.unit_expression(id))?;
        if !arguments.is_empty()
            || !matches!(expr(*callee)?.payload(), Expression::Name)
            || d.target() != crate::type_checking::UnitCallTarget::FunctionValue
            || d.aborts()
            || d.receiver().is_some()
            || d.borrow_return().is_some()
            || checker.typed.types().get(d.return_type())
                != Some(&UnitTypeKind::Builtin(BuiltinType::Unit))
        {
            return None;
        }
        let span = expr(*callee)?.span();
        Some((checker.reference_symbol(span)?, span))
    };
    let [
        prefix @ ..,
        child_stmt,
        holder_stmt,
        provider_stmt,
        terminal_stmt,
    ] = block(body)?
    else {
        return None;
    };
    for &id in prefix {
        let (name, init) = local(id)?;
        if checker.is_move_only_variable(name)
            || !matches!(expr(init)?.payload(), Expression::Literal(_))
        {
            return None;
        }
    }
    let (child, formation) = local(*child_stmt)?;
    let (holder, wrapper) = local(*holder_stmt)?;
    if !checker.is_move_only_variable(holder) || !checker.is_move_only_variable(child) {
        return None;
    }
    let (actual_holder, holder_span) = call(local(*terminal_stmt)?.1)?;
    if actual_holder != holder {
        return None;
    }
    let Statement::For { body, source, .. } = stmt(*provider_stmt)? else {
        return None;
    };
    if !block(*body)?.is_empty() || !matches!(expr(*source)?.payload(), Expression::Name) {
        return None;
    }
    let provider = checker
        .iterations
        .get(&UnitStatementId::new(checker.source_unit, *provider_stmt))?;
    use crate::ownership_checking::UnitIterationSourceAccess;
    use crate::type_checking::{
        IterationProvider, SequentialContainerKind, UnitSequentialIterationBinding,
    };
    if provider.descriptor().provider()
        != IterationProvider::Sequential(SequentialContainerKind::List)
        || provider.descriptor().source() != checker.unit_expression(*source)
        || provider.source_access() != UnitIterationSourceAccess::Shared
        || !matches!(
            provider.descriptor().binding(),
            UnitSequentialIterationBinding::Discard
        )
    {
        return None;
    }
    let UnitLoanTarget::Place(provider_root) = provider.source()? else {
        return None;
    };
    if !provider_root.is_root()
        || checker.reference_symbol(expr(*source)?.span())? != provider_root.root()
    {
        return None;
    }
    let mut fields = checker.captures_of(formation);
    let shared = fields.next()?;
    let UnitClosureCaptureSource::Symbol(root) = shared.source() else {
        return None;
    };
    if fields.next().is_some()
        || shared.mode() != ClosureCaptureMode::Shared
        || shared.borrow_kind() != Some(LoanKind::Shared)
        || root == provider_root.root()
        || !checker.is_move_only_variable(root)
    {
        return None;
    }
    if !parameters.iter().any(|parameter| {
        matches!(
            parameter.mode_marker,
            Some(crate::parser::ParameterModeMarker::Own(_))
        ) && checker.marker_symbol(parameter.name) == Some(&root)
    }) {
        return None;
    }
    let root_decl = checker.symbol_span(root).ok()?;
    let Expression::Lambda { body, .. } = expr(wrapper)?.payload() else {
        return None;
    };
    let Statement::LambdaBody { elements } = stmt(*body)? else {
        return None;
    };
    let (last, prefix) = elements.split_last()?;
    for &id in prefix {
        let (name, init) = local(id)?;
        if checker.is_move_only_variable(name) || !matches!(expr(init)?.payload(), Expression::Name)
        {
            return None;
        }
    }
    let (actual_child, child_span) = call(local(*last)?.1)?;
    if actual_child != child {
        return None;
    }
    let mut moved = 0;
    for field in checker.captures_of(wrapper) {
        match (field.mode(), field.effect(), field.source()) {
            (
                ClosureCaptureMode::Owned,
                ClosureCaptureEffect::Move,
                UnitClosureCaptureSource::Symbol(symbol),
            ) if symbol == child && field.reference_span() == child_span => moved += 1,
            (ClosureCaptureMode::Owned, ClosureCaptureEffect::Copy, _) => {}
            _ => return None,
        }
    }
    if moved != 1 {
        return None;
    }
    let units = checker.names.index().source_units();
    let key = units[checker.source_unit.index()].key();
    let refs = checker.names.references();
    let span = item.span();
    let start = refs.partition_point(|r| {
        let rkey = units[r.source_unit().index()].key();
        rkey < key || (rkey == key && r.span().start() < span.start())
    });
    let mut counts = [0, 0];
    for r in refs[start..]
        .iter()
        .take_while(|r| r.source_unit() == checker.source_unit && r.span().start() < span.end())
    {
        match r.target() {
            UnitReferenceTarget::Symbol(s) if *s == holder && r.span() == holder_span => {
                counts[0] += 1
            }
            UnitReferenceTarget::Symbol(s) if *s == child && r.span() == child_span => {
                counts[1] += 1
            }
            UnitReferenceTarget::Symbol(s) if [holder, child].contains(s) => return None,
            UnitReferenceTarget::Symbols(s) if s.contains(&holder) || s.contains(&child) => {
                return None;
            }
            _ => {}
        }
    }
    (counts == [1, 1]).then_some(Site {
        holder,
        wrapper,
        child,
        formation,
        root,
        root_decl,
    })
}

// The actual selected ValueState carries this bounded plan through the idle loop.
// No ordinary owner or unrelated scope needs a scan or a second root map.
#[derive(Clone, Copy, Debug)]
pub(super) enum Retention {
    AwaitChild(Site),
    AwaitBinding(Site),
    Held(Site, crate::source::Span),
}

pub(super) fn record_move(
    state: &mut ValueState,
    wrapper: ExpressionId,
    formation: Option<ExpressionId>,
    removed: Option<&OwnedValue>,
) {
    let Some(Retention::AwaitChild(site)) = state.inherited_shared else {
        return;
    };
    if wrapper != site.wrapper {
        return;
    }
    state.inherited_shared = (formation == Some(site.formation)
        && removed.is_some_and(|value| value.symbol == site.child)
        && state
            .position(site.root)
            .is_some_and(|index| state.values[index].declaration == site.root_decl))
    .then_some(Retention::AwaitBinding(site));
}

pub(super) fn record_binding(state: &mut ValueState, wrapper: ExpressionId, holder: UnitSymbolId) {
    let Some(Retention::AwaitBinding(site)) = state.inherited_shared else {
        return;
    };
    state.inherited_shared = (wrapper == site.wrapper
        && holder == site.holder
        && state.closures.get(&holder) == Some(&wrapper))
    .then(|| state.position(holder))
    .flatten()
    .map(|index| Retention::Held(site, state.values[index].declaration));
}

pub(super) fn protects(state: &ValueState, symbol: UnitSymbolId) -> bool {
    matches!(state.inherited_shared, Some(Retention::Held(site, _)) if site.root == symbol)
}

pub(super) fn retire(
    state: &mut ValueState,
    value: &OwnedValue,
    closure: Option<ExpressionId>,
) -> Option<UnitSymbolId> {
    let Some(Retention::Held(site, declaration)) = state.inherited_shared else {
        return None;
    };
    if value.symbol != site.holder
        || value.declaration != declaration
        || closure != Some(site.wrapper)
    {
        return None;
    }
    state.inherited_shared = None;
    state
        .position(site.root)
        .filter(|&index| state.values[index].declaration == site.root_decl)
        .map(|_| site.root)
}
