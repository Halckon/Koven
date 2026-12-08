//! Match a checked non-null use against a whole owned local, never a projection.
use super::RefineInputs;
use lang_frontend::{
    ast::ExpressionId,
    name_resolution::UnitSymbolId,
    parser::Expression,
    type_checking::{Copyability, NominalKind, UnitExpressionId, UnitTypeId, UnitTypeKind},
};

pub(super) fn source(
    inputs: &RefineInputs<'_>,
    expression: ExpressionId,
    declared: UnitTypeId,
) -> Option<(UnitSymbolId, UnitTypeId)> {
    let ast = inputs.parsed.ast();
    let mut root = expression;
    let node = loop {
        let node = ast.expressions().get(root).ok()?;
        match node.payload() {
            Expression::Group { expression } => root = *expression,
            Expression::Name => break node,
            _ => return None,
        }
    };
    let span = node.span();
    let symbol = *inputs.references.get(&(span.start(), span.end()))?;
    if inputs.parameters.contains(&symbol)
        || inputs
            .owned
            .formed_owned_locals()
            .binary_search(&symbol)
            .is_err()
    {
        return None;
    }
    let at = |id| UnitExpressionId::new(inputs.source_unit, id);
    let fact = inputs.typed.non_null_use(at(root))?;
    if inputs.typed.nullable_when_use(at(root)).is_some() {
        return None;
    }
    let inner = inputs.concrete(declared)?;
    let wrapper = inputs.concrete(inputs.typed.symbol_type(symbol)?)?;
    let types = inputs.typed.types();
    let UnitTypeKind::Nominal {
        declaration,
        arguments,
    } = types.get(inner)?
    else {
        return None;
    };
    (symbol == fact.symbol()
        && inputs.concrete(fact.declared_type())? == wrapper
        && inputs.concrete(fact.narrowed_type())? == inner
        && inputs.concrete(inputs.typed.expression_type(at(expression))?)? == inner
        && types.get(wrapper) == Some(&UnitTypeKind::Nullable(inner))
        && inputs.typed.copyability(inner) == Copyability::MoveOnly
        && inputs.typed.is_resource_type(inner) == Some(false)
        && arguments.is_empty()
        && inputs
            .typed
            .signatures()
            .declaration(*declaration)?
            .nominal()?
            .kind()
            == NominalKind::Class)
        .then_some((symbol, inner))
}
