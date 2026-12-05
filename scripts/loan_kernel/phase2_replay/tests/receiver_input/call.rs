//! 从已选函数、方法体和实参的交付模式，恢复一次预留期间实际发生的操作。
use super::{Facts, Root};
use koven_offline_kernel::{
    input::{Argument, Span},
    receiver::SharedEnd,
};
use lang_frontend::{
    ast::{ExpressionId, ItemId},
    name_resolution::UnitSymbolId,
    parser::{Expression, FunctionBody, FunctionForm, Item, LiteralKind, NameMarker},
    type_checking::{
        BuiltinType, CallableResultSource, ExpressionCategory, ParameterMode, UnitCallDescriptor,
        UnitCallReceiverOrigin, UnitCallTarget, UnitCallableSignature, UnitCallableTarget,
        UnitTypeKind,
    },
};

struct Call<'a> {
    selected: &'a UnitCallDescriptor,
    callee: ExpressionId,
    operand: Option<ExpressionId>,
    close: Span,
}

fn call<'a>(facts: &Facts<'a>, id: ExpressionId, source: &str) -> Result<Call<'a>, String> {
    let node = facts.expression(id)?;
    let Expression::Call {
        callee,
        arguments,
        type_arguments,
        ..
    } = node.payload()
    else {
        return Err("expected a direct synchronous call".into());
    };
    let expr = facts.id(id);
    let selected = facts.typed.call(expr).ok_or("missing selected call")?;
    if !type_arguments.is_empty()
        || !selected.instance().type_arguments().is_empty()
        || selected.aborts()
        || selected.result_source() != CallableResultSource::Owned
        || facts.typed.expression_type(expr) != Some(selected.return_type())
    {
        return Err("requires a synchronous monomorphic call with owned result".into());
    }
    let operand = match (arguments.as_slice(), selected.arguments()) {
        ([], []) => None,
        ([arg], [formal])
            if arg.named_prefix.is_none()
                && arg.mode_marker.is_none()
                && arg.span == facts.expression(arg.value)?.span()
                && formal.argument_index() == 0
                && formal.parameter_index() == 0
                && !formal.crosses_thread()
                && facts.typed.expression_type(facts.id(arg.value))
                    == Some(formal.parameter_type())
                && facts.typed.expression_category(facts.id(arg.value))
                    == Some(formal.category()) =>
        {
            Some(arg.value)
        }
        _ => return Err("requires zero or one positional argument".into()),
    };
    // 普通调用节点止于 parser 已消费的右括号。源码后缀核对同时拒绝尾随 lambda。
    let span = node.span();
    let prefix = source
        .get(span.start()..span.end())
        .and_then(|text| text.strip_suffix(')'))
        .ok_or("missing closing parenthesis at the call boundary")?;
    Ok(Call {
        selected,
        callee: *callee,
        operand,
        close: Span {
            start: span.start() + prefix.len(),
            end: span.end(),
        },
    })
}

fn matches_signature(call: &UnitCallDescriptor, signature: &UnitCallableSignature) -> bool {
    signature.type_parameters().is_empty()
        && signature.return_type() == call.return_type()
        && signature.result_source() == call.result_source()
        && signature.parameters().len() == call.arguments().len()
        && signature
            .parameters()
            .iter()
            .zip(call.arguments())
            .all(|(p, a)| p.mode() == a.mode() && p.ty() == a.parameter_type())
}

fn body(
    facts: &Facts<'_>,
    item: ItemId,
    signature: &UnitCallableSignature,
) -> Result<FunctionBody, String> {
    match facts.item(item)? {
        Item::Function {
            name: NameMarker::Present(name),
            extension_receiver: None,
            form,
            ..
        } if *name == signature.name_span() => match form {
            FunctionForm::ImplicitUnitBlock(block) => Ok(FunctionBody::Block(*block)),
            FunctionForm::Explicit {
                result_source: None,
                body,
                ..
            } => Ok(*body),
            _ => Err("unsupported callable body".into()),
        },
        _ => Err("selected callable does not match its declaration".into()),
    }
}

/// 用所选 member symbol 在 receiver 类型上找到真实方法体，不按方法名判定效果。
fn method(
    facts: &Facts<'_>,
    roots: &[Root],
    call: &Call<'_>,
    mode: ParameterMode,
) -> Result<(Argument, FunctionBody, UnitSymbolId), String> {
    let Expression::Member {
        receiver,
        safe: false,
        ..
    } = facts.expression(call.callee)?.payload()
    else {
        return Err("requires an explicit member receiver".into());
    };
    let root = facts.root(roots, *receiver)?;
    let ty = roots[root.local].ty;
    let descriptor = call
        .selected
        .receiver()
        .ok_or("missing selected receiver")?;
    let UnitCallTarget::Symbol(symbol) = call.selected.target() else {
        return Err("requires a source-defined instance method".into());
    };
    if descriptor.origin() != UnitCallReceiverOrigin::Expression(facts.id(*receiver))
        || descriptor.ty() != ty
        || descriptor.mode() != mode
        || descriptor.category() != ExpressionCategory::Place
        || descriptor.is_qualified_super()
    {
        return Err("requires the selected whole-root receiver".into());
    }
    let Some(UnitTypeKind::Nominal {
        declaration,
        arguments,
    }) = facts.typed.types().get(ty)
    else {
        return Err("requires a nominal receiver".into());
    };
    let nominal = facts
        .typed
        .signatures()
        .declaration(*declaration)
        .and_then(|d| d.nominal())
        .ok_or("missing nominal receiver signature")?;
    let signature = nominal
        .members()
        .iter()
        .find(|m| m.target() == UnitCallableTarget::Symbol(symbol))
        .ok_or("method must belong to the receiver type")?;
    if !arguments.is_empty()
        || !matches_signature(call.selected, signature)
        || !signature
            .receiver()
            .is_some_and(|r| r.ty() == ty && r.mode() == mode)
    {
        return Err("unsupported receiver method signature".into());
    }
    let [field] = nominal.fields() else {
        return Err("expected one stored field".into());
    };
    let owner = &facts.names.index().declarations()[declaration.index()];
    let Item::Classifier(class) = facts.item(owner.root())? else {
        return Err("expected a class".into());
    };
    for member in &class.body.as_ref().ok_or("missing class body")?.members {
        if matches!(facts.item(*member)?, Item::Function { name: NameMarker::Present(span), .. }
            if *span == signature.name_span())
        {
            return Ok((root, body(facts, *member, signature)?, field.symbol()));
        }
    }
    Err("missing selected method body".into())
}

// 形参声明只用于宿主对照。内核只需要实参根和交付效果。
pub(super) enum Operand {
    Shared(Argument, SharedEnd),
    Move(Argument, Span),
}

fn inner_effect(facts: &Facts<'_>, roots: &[Root], nested: &Call<'_>) -> Result<Operand, String> {
    let int = facts.builtin(BuiltinType::Int)?;
    if nested.selected.return_type() != int {
        return Err("expected an owned Int result".into());
    }
    if nested.selected.receiver().is_some() {
        let (root, method_body, field) = method(facts, roots, nested, ParameterMode::Borrow)?;
        let FunctionBody::Expression { expression, .. } = method_body else {
            return Err("requires a simple stored-field read".into());
        };
        if nested.operand.is_some()
            || facts.named_symbol(expression)? != field
            || facts.typed.expression_type(facts.id(expression)) != Some(int)
        {
            return Err("requires a read of the receiver's own Int field".into());
        }
        return Ok(Operand::Shared(root, SharedEnd::InnerReturn(nested.close)));
    }
    let (UnitCallTarget::Declaration(target), Some(operand), [arg]) = (
        nested.selected.target(),
        nested.operand,
        nested.selected.arguments(),
    ) else {
        return Err("expected a direct unary consumer".into());
    };
    let root = facts.root(roots, operand)?;
    let decl = &facts.names.index().declarations()[target.index()];
    let signature = facts
        .typed
        .signatures()
        .declaration(target)
        .and_then(|d| d.callable())
        .ok_or("missing consumer signature")?;
    if !matches!(facts.expression(nested.callee)?.payload(), Expression::Name)
        || decl.source_unit() != facts.unit
        || signature.receiver().is_some()
        || !matches_signature(nested.selected, signature)
        || arg.mode() != ParameterMode::Value
        || arg.parameter_type() != roots[root.local].ty
        || arg.category() != ExpressionCategory::Place
    {
        return Err("expected an Own consumer of this root".into());
    }
    let FunctionBody::Expression { expression, .. } = body(facts, decl.root(), signature)? else {
        return Err("requires a literal consumer body".into());
    };
    if !matches!(
        facts.expression(expression)?.payload(),
        Expression::Literal(LiteralKind::Integer(_))
    ) || facts.typed.expression_type(facts.id(expression)) != Some(int)
    {
        return Err("requires a literal Int consumer result".into());
    }
    Ok(Operand::Move(
        root,
        crate::host::bytes(signature.parameters()[0].span()),
    ))
}

pub(super) fn classify(
    facts: &Facts<'_>,
    roots: &[Root],
    expression: ExpressionId,
    source: &str,
) -> Result<(Argument, Operand, Span), String> {
    let outer = call(facts, expression, source)?;
    let (receiver, method_body, _) = method(facts, roots, &outer, ParameterMode::Inout)?;
    let FunctionBody::Block(block) = method_body else {
        return Err("requires an empty Unit method".into());
    };
    if outer.selected.return_type() != facts.builtin(BuiltinType::Unit)?
        || !facts.block(block)?.is_empty()
    {
        return Err("requires an empty Unit method".into());
    }
    let (Some(value), [arg]) = (outer.operand, outer.selected.arguments()) else {
        return Err("requires one outer argument".into());
    };
    let operand = match arg.mode() {
        ParameterMode::Borrow if arg.category() == ExpressionCategory::Place => {
            Operand::Shared(facts.root(roots, value)?, SharedEnd::CallReturn)
        }
        ParameterMode::Value
            if arg.parameter_type() == facts.builtin(BuiltinType::Int)?
                && arg.category() == ExpressionCategory::Temporary =>
        {
            inner_effect(facts, roots, &call(facts, value, source)?)?
        }
        _ => return Err("unsupported outer argument delivery".into()),
    };
    Ok((receiver, operand, outer.close))
}
