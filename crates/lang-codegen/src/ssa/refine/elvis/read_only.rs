//! Elvis 右侧只读取调用方存储的表达式。
//!
//! 右侧只在空值边求值，汇合的条件是它不移走、不改写、也不提前离开；具体能否降级仍由
//! 普通表达式准入逐层判断，这里不按形状列举。
use super::super::RefineInputs;
use lang_frontend::{
    ast::ExpressionId,
    parser::{BinaryOperator, Expression, PrefixOperator, StringPart},
    type_checking::{
        Copyability, ExpressionCategory, ParameterMode, UnitCallReceiverOrigin, UnitExpressionId,
    },
};

/// 递归上限：超出时按不支持处理，避免极深源码耗尽栈。
const DEPTH: usize = 64;

/// `expression` 只读取调用方的存储，并且必然得到值。
pub(super) fn read_only_fallback(inputs: &RefineInputs<'_>, expression: ExpressionId) -> bool {
    inputs
        .typed
        .expression_falls_through(UnitExpressionId::new(inputs.source_unit, expression))
        == Some(true)
        && reads(inputs, expression, false, 0)
}

/// `borrowed` 表示外层只借用本值；否则 MoveOnly 位置会被移走。
fn reads(
    inputs: &RefineInputs<'_>,
    expression: ExpressionId,
    borrowed: bool,
    depth: usize,
) -> bool {
    if depth > DEPTH {
        return false;
    }
    let Ok(node) = inputs.parsed.ast().expressions().get(expression) else {
        return false;
    };
    let id = UnitExpressionId::new(inputs.source_unit, expression);
    let next = |expression, borrowed| reads(inputs, expression, borrowed, depth + 1);
    let moves_place = !borrowed
        && inputs.typed.expression_category(id) == Some(ExpressionCategory::Place)
        && inputs
            .typed
            .expression_type(id)
            .and_then(|ty| inputs.concrete(ty))
            .is_none_or(|ty| inputs.typed.copyability(ty) != Copyability::Copyable);
    if moves_place {
        return false;
    }
    match node.payload() {
        Expression::Literal(_) | Expression::Name | Expression::This => true,
        Expression::Group { expression } => next(*expression, borrowed),
        Expression::String { parts } => parts.iter().all(|part| match part {
            StringPart::Text(_) => true,
            StringPart::Interpolation { expression, .. } => next(*expression, true),
            StringPart::Error(_) => false,
        }),
        Expression::Member { receiver, .. } => next(*receiver, true),
        Expression::Index { receiver, index } => next(*receiver, true) && next(*index, false),
        Expression::Prefix {
            operator: PrefixOperator::Plus | PrefixOperator::Minus | PrefixOperator::Not,
            operand,
            ..
        } => next(*operand, false),
        Expression::Binary {
            left,
            operator: BinaryOperator::Elvis,
            right,
            ..
        } if inputs
            .typed
            .expression_falls_through(UnitExpressionId::new(inputs.source_unit, *right))
            == Some(false) =>
        {
            next(*left, borrowed)
        }
        Expression::Binary {
            left,
            operator,
            right,
            ..
        } => {
            let borrows_operands = matches!(
                operator,
                BinaryOperator::Equal
                    | BinaryOperator::NotEqual
                    | BinaryOperator::Less
                    | BinaryOperator::LessEqual
                    | BinaryOperator::Greater
                    | BinaryOperator::GreaterEqual
                    | BinaryOperator::In
                    | BinaryOperator::NotIn
            ) || (*operator == BinaryOperator::Add
                && inputs
                    .typed
                    .expression_type(id)
                    .and_then(|ty| inputs.concrete(ty))
                    .is_some_and(|ty| {
                        matches!(
                            inputs.typed.types().get(ty),
                            Some(lang_frontend::type_checking::UnitTypeKind::Builtin(
                                lang_frontend::type_checking::BuiltinType::String
                            ))
                        )
                    }));
            next(*left, borrows_operands) && next(*right, borrows_operands)
        }
        Expression::Call { arguments, .. } => {
            let Some(call) = inputs.typed.call(id) else {
                // 构造得到新值，只要实参不移走调用方的存储即可。
                return (inputs.typed.construction(id).is_some()
                    || inputs.typed.container_construction(id).is_some())
                    && arguments
                        .iter()
                        .all(|actual| actual.mode_marker.is_none() && next(actual.value, false));
            };
            let receiver = call.receiver().is_none_or(|receiver| {
                receiver.mode() == ParameterMode::Borrow
                    && match receiver.origin() {
                        UnitCallReceiverOrigin::Expression(value) => {
                            value.source_unit() == inputs.source_unit
                                && next(value.expression(), true)
                        }
                        _ => true,
                    }
            });
            receiver
                && arguments.len() == call.arguments().len()
                && call.arguments().iter().all(|argument| {
                    let Some(actual) = arguments.get(argument.argument_index()) else {
                        return false;
                    };
                    match argument.mode() {
                        ParameterMode::Borrow => next(actual.value, true),
                        ParameterMode::Value => next(actual.value, false),
                        ParameterMode::Inout => false,
                    }
                })
        }
        _ => false,
    }
}
