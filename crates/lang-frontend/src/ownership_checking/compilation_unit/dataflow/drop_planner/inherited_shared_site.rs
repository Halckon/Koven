//! Retain the shared root of concrete children moved into a closed local holder.
use super::*;
use crate::ownership_checking::{
    ClosureCaptureEffect, ClosureCaptureMode, LoanKind, UnitClosureCaptureSource, UnitLoanTarget,
};
use crate::{name_resolution::UnitReferenceTarget, parser::VariableKind};

#[derive(Clone, Copy, Debug)]
pub(super) struct Site {
    pub(super) holder: UnitSymbolId,
    pub(super) wrapper: ExpressionId,
    children: [Option<Child>; 2],
    pub(super) root: UnitSymbolId,
    pub(super) root_decl: crate::source::Span,
}

#[derive(Clone, Copy, Debug)]
struct Child {
    symbol: UnitSymbolId,
    formation: ExpressionId,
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
    let (child, formation) = local(*child_stmt)?;
    let (holder, wrapper) = local(*holder_stmt)?;
    if !checker.is_move_only_variable(holder) || !checker.is_move_only_variable(child) {
        return None;
    }
    let last_child = Child {
        symbol: child,
        formation,
    };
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
    let parameter_backed = parameters.iter().any(|parameter| {
        matches!(
            parameter.mode_marker,
            Some(crate::parser::ParameterModeMarker::Own(_))
        ) && checker.marker_symbol(parameter.name) == Some(&root)
    });
    let (children, root_spans) = if parameter_backed {
        for &id in prefix {
            let (name, init) = local(id)?;
            if checker.is_move_only_variable(name)
                || !matches!(expr(init)?.payload(), Expression::Literal(_))
            {
                return None;
            }
        }
        ([Some(last_child), None], None)
    } else {
        // Separate, closed straight-line formation sites only. This cannot
        // authenticate two dynamic instances at a single loop formation.
        let [root_stmt, first_stmt] = prefix else {
            return None;
        };
        let (local_root, init) = local(*root_stmt)?;
        let (first, first_formation) = local(*first_stmt)?;
        let constructor = checker
            .typed
            .container_construction(checker.unit_expression(init))?;
        let Expression::Call { arguments, .. } = expr(init)?.payload() else {
            return None;
        };
        if local_root != root
            || first == child
            || first_formation == formation
            || !checker.is_move_only_variable(first)
            || constructor.kind() != crate::type_checking::ContainerConstructionKind::ListForm
            || checker.typed.symbol_type(root) != Some(constructor.container_type())
            || !arguments.iter().all(|argument| {
                matches!(
                    expr(argument.value).map(|n| n.payload()),
                    Some(Expression::Literal(_))
                )
            })
        {
            return None;
        }
        let mut captures = checker.captures_of(first_formation);
        let left = captures.next()?;
        if captures.next().is_some()
            || left.source() != UnitClosureCaptureSource::Symbol(root)
            || left.mode() != ClosureCaptureMode::Shared
            || left.borrow_kind() != Some(LoanKind::Shared)
        {
            return None;
        }
        (
            [
                Some(Child {
                    symbol: first,
                    formation: first_formation,
                }),
                Some(last_child),
            ],
            Some([left.reference_span(), shared.reference_span()]),
        )
    };
    let root_decl = checker.symbol_span(root).ok()?;
    let Expression::Lambda { body, .. } = expr(wrapper)?.payload() else {
        return None;
    };
    let Statement::LambdaBody { elements } = stmt(*body)? else {
        return None;
    };
    let mut use_spans = [None; 2];
    if let [Some(first), Some(second)] = children {
        let [left, right] = elements.as_slice() else {
            return None;
        };
        for (index, (statement, child)) in
            [(*left, first), (*right, second)].into_iter().enumerate()
        {
            let (actual, span) = call(local(statement)?.1)?;
            if actual != child.symbol {
                return None;
            }
            use_spans[index] = Some(span);
        }
    } else {
        let (last, prefix) = elements.split_last()?;
        for &id in prefix {
            let (name, init) = local(id)?;
            if checker.is_move_only_variable(name)
                || !matches!(expr(init)?.payload(), Expression::Name)
            {
                return None;
            }
        }
        let (actual_child, child_span) = call(local(*last)?.1)?;
        if actual_child != child {
            return None;
        }
        use_spans[0] = Some(child_span);
    }
    let mut moved = [false; 2];
    for field in checker.captures_of(wrapper) {
        match (field.mode(), field.effect(), field.source()) {
            (
                ClosureCaptureMode::Owned,
                ClosureCaptureEffect::Move,
                UnitClosureCaptureSource::Symbol(symbol),
            ) => {
                let index = children
                    .iter()
                    .position(|child| child.is_some_and(|child| child.symbol == symbol))?;
                if moved[index] || use_spans[index] != Some(field.reference_span()) {
                    return None;
                }
                moved[index] = true;
            }
            (ClosureCaptureMode::Owned, ClosureCaptureEffect::Copy, _) if children[1].is_none() => {
            }
            _ => return None,
        }
    }
    if moved != children.map(|child| child.is_some()) {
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
    let mut counts = [0, 0, 0];
    let mut root_counts = [0, 0];
    for r in refs[start..]
        .iter()
        .take_while(|r| r.source_unit() == checker.source_unit && r.span().start() < span.end())
    {
        let selected_child = |symbol| {
            children
                .iter()
                .position(|child| child.is_some_and(|child| child.symbol == symbol))
        };
        match r.target() {
            UnitReferenceTarget::Symbol(s) if *s == holder && r.span() == holder_span => {
                counts[0] += 1
            }
            UnitReferenceTarget::Symbol(s) if *s == holder => return None,
            UnitReferenceTarget::Symbol(s) if selected_child(*s).is_some() => {
                let index = selected_child(*s)?;
                if use_spans[index] != Some(r.span()) {
                    return None;
                }
                counts[1 + index] += 1;
            }
            UnitReferenceTarget::Symbol(s) if *s == root && root_spans.is_some() => {
                let index = root_spans?.iter().position(|span| *span == r.span())?;
                root_counts[index] += 1;
            }
            UnitReferenceTarget::Symbols(s)
                if s.iter().any(|symbol| {
                    *symbol == holder
                        || selected_child(*symbol).is_some()
                        || (root_spans.is_some() && *symbol == root)
                }) =>
            {
                return None;
            }
            _ => {}
        }
    }
    (counts == [1, 1, usize::from(children[1].is_some())]
        && (root_spans.is_none() || root_counts == [1, 1]))
    .then_some(Site {
        holder,
        wrapper,
        children,
        root,
        root_decl,
    })
}

// The actual selected ValueState carries this bounded plan through the idle loop.
// No ordinary owner or unrelated scope needs a scan or a second root map.
#[derive(Clone, Copy, Debug)]
pub(super) enum Retention {
    AwaitChild(Site, u8),
    AwaitBinding(Site),
    Held(Site, crate::source::Span),
}

pub(super) fn record_move(
    state: &mut ValueState,
    wrapper: ExpressionId,
    formation: Option<ExpressionId>,
    removed: Option<&OwnedValue>,
) {
    let Some(Retention::AwaitChild(site, seen)) = state.inherited_shared else {
        return;
    };
    if wrapper != site.wrapper {
        return;
    }
    let matched = site.children.iter().position(|child| {
        child.is_some_and(|child| {
            formation == Some(child.formation)
                && removed.is_some_and(|value| value.symbol == child.symbol)
        })
    });
    state.inherited_shared = matched.and_then(|index| {
        let bit = 1 << index;
        if seen & bit != 0
            || !state
                .position(site.root)
                .is_some_and(|index| state.values[index].declaration == site.root_decl)
        {
            return None;
        }
        let seen = seen | bit;
        let complete = if site.children[1].is_some() { 3 } else { 1 };
        Some(if seen == complete {
            Retention::AwaitBinding(site)
        } else {
            Retention::AwaitChild(site, seen)
        })
    });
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

/// The qualified nested receipt supplies a previously observed physical
/// source-slot move, not a generic inference from a named callable type.

pub(super) fn hold_observed_first_wrapper(
    state: &mut ValueState,
    holder: UnitSymbolId,
    wrapper: ExpressionId,
    moved_child: (UnitSymbolId, ExpressionId),
    root: UnitSymbolId,
    root_decl: crate::source::Span,
) -> Option<()> {
    let holder_slot = state.position(holder)?;
    if state.inherited_shared.is_some()
        || state.closures.get(&holder) != Some(&wrapper)
        || state.position(moved_child.0).is_some()
        || state.values[state.position(root)?].declaration != root_decl
    {
        return None;
    }
    let (symbol, formation) = moved_child;
    let site = Site {
        holder,
        wrapper,
        root,
        root_decl,
        children: [Some(Child { symbol, formation }), None],
    };
    state.inherited_shared = Some(Retention::Held(site, state.values[holder_slot].declaration));
    Some(())
}
