//! Exact carrier-return candidate through an ordinary same-source identity leaf.
use super::*;
use crate::{
    name_resolution::SourceUnitId,
    parser::LiteralKind,
    type_checking::{
        BuiltinType, IntrinsicTypeConstructor, ParameterMode, UnitCallTarget, UnitTypeKind,
    },
};

pub(in crate::ownership_checking) fn inline_identity_take(
    parsed: &ParsedFile,
    names: &CompilationUnitNames,
    typed: &CompilationUnitTypes,
    source: SourceUnitId,
    returned: ExpressionId,
) -> Option<(ExpressionId, ExpressionId)> {
    let id = |expression| UnitExpressionId::new(source, expression);
    let ast = parsed.ast();
    let outer = typed.call(id(returned))?;
    let CallableResultSource::Carrier(contract) = outer.result_source() else {
        return None;
    };
    let UnitCallTarget::Declaration(take) = outer.target() else {
        return None;
    };
    let declaration = names.index().declarations().get(take.index())?;
    let package = names
        .index()
        .packages()
        .get(declaration.package().index())?
        .name()?;
    let Expression::Call { arguments, .. } = ast.expressions().get(returned).ok()?.payload() else {
        return None;
    };
    let [first, count] = arguments.as_slice() else {
        return None;
    };
    let [take_root, take_count] = outer.arguments() else {
        return None;
    };
    if declaration.id() != take
        || declaration.source_unit() != source
        || declaration.name() != "take"
        || package.segments() != ["koven", "algorithms"]
        || outer.receiver().is_some()
        || outer.aborts()
        || contract.origin() != BorrowReturnOrigin::Parameter(0)
        || arguments
            .iter()
            .any(|arg| arg.named_prefix.is_some() || arg.mode_marker.is_some())
        || !matches!(
            ast.expressions().get(count.value).ok()?.payload(),
            Expression::Literal(LiteralKind::Integer(_))
        )
        || typed.types().get(typed.expression_type(id(count.value))?)
            != Some(&UnitTypeKind::Builtin(BuiltinType::Int))
        || [take_root, take_count]
            .into_iter()
            .enumerate()
            .any(|(i, arg)| {
                arg.argument_index() != i
                    || arg.parameter_index() != i
                    || arg.mode() != ParameterMode::Borrow
                    || arg.crosses_thread()
            })
    {
        return None;
    }
    let inner = typed.call(id(first.value))?;
    let UnitCallTarget::Declaration(leaf) = inner.target() else {
        return None;
    };
    let declaration = names.index().declarations().get(leaf.index())?;
    let signature = typed.signatures().declaration(leaf)?.callable()?;
    let [formal] = signature.parameters() else {
        return None;
    };
    let [incoming] = inner.arguments() else {
        return None;
    };
    let Expression::Call { arguments, .. } = ast.expressions().get(first.value).ok()?.payload()
    else {
        return None;
    };
    let [operand] = arguments.as_slice() else {
        return None;
    };
    let Item::Function {
        extension_receiver: None,
        type_parameters,
        form:
            FunctionForm::Explicit {
                body: FunctionBody::Expression { expression, .. },
                result_source: Some(FunctionResultSource::Borrow(_)),
                ..
            },
        ..
    } = ast.items().get(declaration.root()).ok()?.payload()
    else {
        return None;
    };
    if declaration.id() != leaf
        || declaration.source_unit() != source
        || leaf == take
        || !type_parameters.is_empty()
        || !inner.instance().type_arguments().is_empty()
        || inner.receiver().is_some()
        || inner.aborts()
        || inner.borrow_return()?.origin() != BorrowReturnOrigin::Parameter(0)
        || incoming.argument_index() != 0
        || incoming.parameter_index() != 0
        || incoming.mode() != ParameterMode::Borrow
        || incoming.crosses_thread()
        || operand.named_prefix.is_some()
        || operand.mode_marker.is_some()
        || formal.mode() != ParameterMode::Borrow
        || formal.ty() != inner.return_type()
        || incoming.parameter_type() != formal.ty()
        || take_root.parameter_type() != formal.ty()
        || typed.expression_type(id(operand.value)) != Some(formal.ty())
        || !matches!(typed.types().get(formal.ty()),
            Some(UnitTypeKind::Intrinsic { constructor: IntrinsicTypeConstructor::List, arguments })
            if matches!(arguments.as_slice(), [item] if typed.types().get(*item) == Some(&UnitTypeKind::Builtin(BuiltinType::Int))))
        || !matches!(
            ast.expressions().get(operand.value).ok()?.payload(),
            Expression::Name
        )
    {
        return None;
    }
    let body = ast.expressions().get(*expression).ok()?;
    if !matches!(body.payload(), Expression::Name)
        || !names.references().iter().any(|r| r.source_unit() == source && r.span() == body.span()
            && matches!(r.target(), UnitReferenceTarget::Symbol(symbol) if Some(*symbol) == formal.symbol()))
    { return None; }
    Some((first.value, operand.value))
}
