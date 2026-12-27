//! 只消费已核销的 B04 调用和本轮声明。所有权产物不会参与选择实参、根或借用范围。
use super::{Effect, Operand, Root};
use crate::call_graph::{Body, Call, Kind, Step};
use lang_frontend::{
    ast::{ExpressionId, StatementId},
    name_resolution::{SymbolKind, UnitSymbolId},
    parser::{
        BinaryOperator, Expression, FunctionBody, FunctionForm, Item, NameMarker,
        ParameterModeMarker, Statement, StringPart, VariableKind,
    },
    type_checking::{
        BuiltinType, CallableResultSource, ExpressionCategory, NominalKind, ParameterMode,
        UnitCallReceiverOrigin, UnitCallTarget, UnitCallableSignature, UnitCallableTarget,
        UnitExpressionId, UnitTypeKind,
    },
};
use std::collections::BTreeMap;

fn literal(expr: &Expression) -> bool {
    matches!(expr, Expression::Literal(_))
        || matches!(expr, Expression::String { parts } if parts.iter().all(|p| matches!(p, StringPart::Text(_))))
}

pub(super) fn caller_block(body: &Body<'_>) -> Result<StatementId, String> {
    let f = body.facts();
    let signature = body.signature();
    let Item::Function { form, .. } = f.item(body.declaration().root())? else {
        return Err("B05: unsupported caller".into());
    };
    match *form {
        FunctionForm::ImplicitUnitBlock(b)
        | FunctionForm::Explicit {
            body: FunctionBody::Block(b),
            ..
        } if signature.receiver().is_none()
            && signature.type_parameters().is_empty()
            && signature.result_source() == CallableResultSource::Owned =>
        {
            Ok(b)
        }
        _ => Err("B05: unsupported caller signature or body".into()),
    }
}

// 只准入新建根和直接调用。拒绝未建模的表达式语句、别名初始化和构造参数移出。
pub(super) fn roots(
    body: &Body<'_>,
    branches: &[UnitExpressionId],
) -> Result<BTreeMap<UnitSymbolId, Root>, String> {
    let f = body.facts();
    let signature = body.signature();
    let block = caller_block(body)?;
    let mut roots = BTreeMap::new();
    for p in signature.parameters() {
        let symbol = p.symbol().ok_or("B05: missing parameter symbol")?;
        let name = f.names.source_units()[symbol.source_unit().index()]
            .resolution()
            .symbols()[symbol.symbol().index()]
        .span();
        roots.insert(
            symbol,
            Root {
                name,
                init: p.span(),
                ty: p.ty(),
                mode: p.mode(),
                mutable: p.mode() == ParameterMode::Inout,
            },
        );
    }
    for &s in f.block(block)? {
        let node = f.statement(s)?;
        match *node.payload() {
            Statement::LocalVariable { declaration } => {
                let Item::Variable {
                    name: NameMarker::Present(name),
                    kind,
                    initializer,
                    ..
                } = f.item(declaration)?
                else {
                    return Err("B05: unsupported unnamed root".into());
                };
                let symbol = f.symbol_at(*name, SymbolKind::Variable)?;
                let ty = f
                    .typed
                    .symbol_type(symbol)
                    .ok_or("B05: missing root type")?;
                let init = f.expression(*initializer)?.payload();
                // 正在核对的短路表达式仍由条件臂交付实参。布尔结果本身不占用资源槽。
                if branches.contains(&f.id(*initializer))
                    && *kind == VariableKind::Val
                    && ty == f.builtin(BuiltinType::Boolean)?
                    && f.typed.expression_type(f.id(*initializer)) == Some(ty)
                    && matches!(
                        init,
                        Expression::Binary {
                            operator: BinaryOperator::LogicalAnd | BinaryOperator::LogicalOr,
                            ..
                        }
                    )
                {
                    continue;
                }
                if matches!(
                    kind,
                    VariableKind::BorrowVal(_) | VariableKind::BorrowVar(_)
                ) || (!literal(init) && !matches!(init, Expression::Call { .. }))
                    || f.typed.expression_type(f.id(*initializer)) != Some(ty)
                {
                    return Err("B05: unsupported non-fresh local".into());
                }
                roots.insert(
                    symbol,
                    Root {
                        name: *name,
                        init: node.span(),
                        ty,
                        mode: ParameterMode::Value,
                        mutable: *kind == VariableKind::Var,
                    },
                );
            }
            Statement::Expression { expression } if branches.contains(&f.id(expression)) => {}
            Statement::Expression { expression }
                if matches!(
                    f.expression(expression)?.payload(),
                    Expression::Call { .. } | Expression::Return { .. }
                ) => {}
            _ => return Err("B05: unsupported statement".into()),
        }
    }
    Ok(roots)
}

fn selected<'a>(body: &Body<'a>, call: &Call) -> Result<&'a UnitCallableSignature, String> {
    let typed = body.facts().typed;
    let signatures = typed.signatures();
    let signature = match (call.target, call.receiver) {
        (UnitCallTarget::Declaration(id), None) => {
            signatures.declaration(id).and_then(|d| d.callable())
        }
        (UnitCallTarget::Symbol(id), Some(r)) => {
            let Some(UnitTypeKind::Nominal {
                declaration,
                arguments,
            }) = typed.types().get(r.ty())
            else {
                return Err("B05: unsupported non-class receiver".into());
            };
            signatures
                .declaration(*declaration)
                .and_then(|d| d.nominal())
                .filter(|n| n.kind() == NominalKind::Class && arguments.is_empty())
                .and_then(|n| {
                    n.members()
                        .iter()
                        .find(|m| m.target() == UnitCallableTarget::Symbol(id))
                })
        }
        _ => return Err("B05: unsupported non-source call".into()),
    }
    .ok_or("B05: missing selected source signature")?;
    if signature.result_source() != CallableResultSource::Owned
        || !signature.type_parameters().is_empty()
        || signature.parameters().len() != call.arguments.len()
        || signature.receiver().is_some() != call.receiver.is_some()
    {
        return Err("B05: unsupported generic, borrowed or indirect call".into());
    }
    Ok(signature)
}

pub(super) fn operands<'a>(
    body: &Body<'_>,
    steps: impl IntoIterator<Item = &'a Step>,
    roots: &BTreeMap<UnitSymbolId, Root>,
) -> Result<BTreeMap<UnitExpressionId, Operand>, String> {
    let f = body.facts();
    let mut operands = BTreeMap::new();
    for step in steps {
        let expr = f.expression(step.id.expression())?.payload();
        if matches!(step.kind, Kind::Construct(_)) {
            let Expression::Call { arguments, .. } = expr else {
                return Err("B05: missing constructor syntax".into());
            };
            for arg in arguments {
                if !literal(f.expression(arg.value)?.payload()) {
                    return Err("B05: unsupported constructor operand".into());
                }
            }
        }
        let Kind::Call(call) = &step.kind else {
            continue;
        };
        let Expression::Call { arguments, .. } = expr else {
            return Err("B05: unsupported property".into());
        };
        let signature = selected(body, call)?;
        if let (Some(r), Some(formal)) = (call.receiver, signature.receiver()) {
            let UnitCallReceiverOrigin::Expression(id) = r.origin() else {
                return Err("B05: unsupported implicit receiver".into());
            };
            if r.category() != ExpressionCategory::Place
                || formal.mode() != r.mode()
                || formal.ty() != r.ty()
                || r.is_qualified_super()
            {
                return Err("B05: unsupported receiver".into());
            }
            let span = f.expression(id.expression())?.span();
            let effect = match r.mode() {
                ParameterMode::Borrow => Effect::Shared,
                ParameterMode::Inout => Effect::Reserve,
                ParameterMode::Value => return Err("B05: unsupported owning receiver".into()),
            };
            operands.insert(
                id,
                Operand {
                    call: step.id,
                    target: call.target,
                    argument: id,
                    parameter: None,
                    formal: formal.marker_span().unwrap_or(formal.declaration_span()),
                    ty: r.ty(),
                    span,
                    begin: span,
                    call_span: step.span,
                    effect,
                    root: Some(root(body, roots, id.expression())?),
                },
            );
        }
        for (arg, syntax) in call.arguments.iter().zip(arguments) {
            let a = arg.selected;
            let formal = signature
                .parameters()
                .get(a.parameter_index())
                .ok_or("B05: missing formal")?;
            let value = f.expression(syntax.value)?;
            if a.crosses_thread()
                || a.mode() != formal.mode()
                || a.parameter_type() != formal.ty()
                || f.typed.expression_type(arg.id) != Some(formal.ty())
                || f.typed.expression_category(arg.id) != Some(a.category())
            {
                return Err("B05: unsupported operand conversion or contract".into());
            }
            let span = value.span();
            let begin = match (formal.mode(), syntax.mode_marker) {
                (ParameterMode::Inout, Some(ParameterModeMarker::Inout(marker))) => marker,
                (ParameterMode::Borrow | ParameterMode::Value, None) => span,
                _ => return Err("B05: different inout marker".into()),
            };
            let (root, effect) = match a.category() {
                ExpressionCategory::Place => {
                    let symbol = root(body, roots, syntax.value)?;
                    let effect = match formal.mode() {
                        ParameterMode::Borrow => Effect::Shared,
                        ParameterMode::Inout => Effect::Inout,
                        ParameterMode::Value => roots[&symbol].delivery(f.typed)?,
                    };
                    (Some(symbol), effect)
                }
                ExpressionCategory::Temporary
                    if formal.mode() == ParameterMode::Value
                        && (matches!(value.payload(), Expression::Call { .. })
                            || literal(value.payload())) =>
                {
                    (None, Effect::Temporary)
                }
                _ => return Err("B05: unsupported borrowed or computed temporary".into()),
            };
            operands.insert(
                arg.id,
                Operand {
                    call: step.id,
                    target: call.target,
                    argument: arg.id,
                    parameter: Some(a.parameter_index()),
                    formal: formal.span(),
                    ty: formal.ty(),
                    span,
                    begin,
                    call_span: step.span,
                    root,
                    effect,
                },
            );
        }
    }
    Ok(operands)
}

pub(super) fn root(
    body: &Body<'_>,
    roots: &BTreeMap<UnitSymbolId, Root>,
    id: ExpressionId,
) -> Result<UnitSymbolId, String> {
    let f = body.facts();
    let symbol = f
        .named_symbol(id)
        .map_err(|_| "B05: unsupported non-root place")?;
    if roots
        .get(&symbol)
        .is_none_or(|r| f.typed.expression_type(f.id(id)) != Some(r.ty))
    {
        return Err("B05: unsupported unbound or retyped root".into());
    }
    Ok(symbol)
}
