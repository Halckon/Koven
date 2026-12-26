//! Call-argument admission helpers for Elvis fallback positions.
use super::super::RefineInputs;
use lang_frontend::{
    ast::ExpressionId,
    ownership_checking::{
        LoanKind, OwnershipBindingKind, UnitLoanTarget, UnitReceiverOwnershipKind,
        UnitReceiverOwnershipTarget,
    },
    parser::{CallArgument, Expression, StringPart},
    type_checking::{
        BuiltinType, CallableResultSource, Copyability, ExpressionCategory, ParameterMode,
        UnitCallArgumentDescriptor, UnitCallTarget, UnitExpressionId, UnitTypeId, UnitTypeKind,
    },
};

/// N03: admits calls whose positional unmarked actuals are Copyable scalar
/// reads (including nullable scalar parameters) or plain `String` literal temporaries
/// passed by `Borrow` whose loan closes inside the call.
pub(super) fn closed_string_call_arguments(
    inputs: &RefineInputs<'_>,
    source: ExpressionId,
) -> bool {
    let ast = inputs.parsed.ast();
    let types = inputs.typed.types();
    let at = |expr| UnitExpressionId::new(inputs.source_unit, expr);
    let Ok(Expression::Call { arguments, .. }) =
        ast.expressions().get(source).map(|node| node.payload())
    else {
        return false;
    };
    let Some(call) = inputs.typed.call(at(source)) else {
        return false;
    };
    let is_scalar = |t| {
        matches!(types.get(t), Some(UnitTypeKind::Builtin(b))
            if matches!(b, BuiltinType::Boolean | BuiltinType::Char)
                || crate::ssa::lowering_support::is_integer_builtin(*b)
                || crate::ssa::lowering_support::is_float_builtin(*b))
    };
    let simple_read = |mut expr: ExpressionId| loop {
        match ast.expressions().get(expr).map(|node| node.payload()) {
            Ok(Expression::Group { expression }) => expr = *expression,
            Ok(Expression::Literal(_) | Expression::Name) => return true,
            _ => return false,
        }
    };
    arguments.len() == call.arguments().len()
        && call.arguments().iter().enumerate().all(|(index, arg)| {
            let Some(actual) = arguments.get(index) else {
                return false;
            };
            let Some(ty) = inputs.concrete(arg.parameter_type()) else {
                return false;
            };
            let expr = at(actual.value);
            if actual.mode_marker.is_some()
                || actual.named_prefix.is_some()
                || arg.argument_index() != index
                || arg.parameter_index() != index
                || arg.crosses_thread()
                || inputs.typed.expression_falls_through(expr) != Some(true)
                || !inputs.owned.call_argument_completed(expr)
            {
                return false;
            }
            let actual_ty = inputs
                .typed
                .expression_type(expr)
                .and_then(|t| inputs.concrete(t));
            let scalar_ok = matches!(arg.mode(), ParameterMode::Value | ParameterMode::Borrow)
                && inputs.typed.copyability(ty) == Copyability::Copyable
                && simple_read(actual.value)
                && match types.get(ty) {
                    Some(UnitTypeKind::Nullable(inner)) => {
                        is_scalar(*inner)
                            && actual_ty.is_some_and(|a| {
                                a == ty || a == *inner || super::is_null_only(inputs, a)
                            })
                    }
                    _ => is_scalar(ty) && actual_ty == Some(ty),
                };
            let string_ok = arg.mode() == ParameterMode::Borrow
                && types.get(ty) == Some(&UnitTypeKind::Builtin(BuiltinType::String))
                && actual_ty == Some(ty)
                && inputs.typed.expression_category(expr) == Some(ExpressionCategory::Temporary)
                && ast.expressions().get(actual.value).is_ok_and(|node| {
                    matches!(node.payload(), Expression::String { parts }
                        if parts.iter().all(|part| matches!(part, StringPart::Text(_))))
                })
                && inputs.closed_shared_temporary_argument(at(source), expr);
            scalar_ok || string_ok
        })
}

/// `Unit?` 的回退调用：直接声明或 `println`，实参只含标量读取、分支内自产自销的文本或
/// 转借的借用形参，因此跳过它不会在本函数内留下清理差异。
pub(super) fn unit_call_fallback(inputs: &RefineInputs<'_>, source: ExpressionId) -> bool {
    use lang_frontend::type_checking::{CallableResultSource, UnitCallTarget};
    let at = |expr| UnitExpressionId::new(inputs.source_unit, expr);
    let Ok(Expression::Call { arguments, .. }) = inputs
        .parsed
        .ast()
        .expressions()
        .get(source)
        .map(|node| node.payload())
    else {
        return false;
    };
    let Some(call) = inputs.typed.call(at(source)) else {
        return false;
    };
    call.receiver().is_none()
        && call.result_source() == CallableResultSource::Owned
        && (call.prints_line()
            || matches!(call.target(), UnitCallTarget::Declaration(_))
                && inputs.owned.call_may_dispatch(at(source)) == Some(true))
        && arguments.len() == call.arguments().len()
        && arguments
            .iter()
            .zip(call.arguments())
            .enumerate()
            .all(|(index, (actual, argument))| {
                branch_local_argument(inputs, actual, argument, index)
            })
}

/// 只由文本片段、标量名称和借用 `String` 形参拼成的字面量：临时文本在求值它的分支内
/// 产生并释放，不移动也不退役任何外部绑定。
fn branch_local_text(inputs: &RefineInputs<'_>, expression: ExpressionId) -> bool {
    use lang_frontend::type_checking::UnitInterpolationPart;
    let id = UnitExpressionId::new(inputs.source_unit, expression);
    let ast = inputs.parsed.ast();
    if !ast
        .expressions()
        .get(expression)
        .is_ok_and(|node| matches!(node.payload(), Expression::String { .. }))
    {
        return false;
    }
    let Some(parts) = inputs.typed.interpolation_plan(id) else {
        return true;
    };
    parts.iter().all(|part| match *part {
        UnitInterpolationPart::Text(_) => true,
        UnitInterpolationPart::Exit(_) => false,
        UnitInterpolationPart::Format { operand, .. } => {
            let scalar = inputs
                .typed
                .expression_type(operand)
                .and_then(|ty| inputs.concrete(ty))
                .is_some_and(|ty| {
                    matches!(inputs.typed.types().get(ty), Some(UnitTypeKind::Builtin(_)))
                        && inputs.typed.copyability(ty) == Copyability::Copyable
                })
                && ast
                    .expressions()
                    .get(operand.expression())
                    .is_ok_and(|node| matches!(node.payload(), Expression::Name));
            operand.source_unit() == inputs.source_unit
                && (scalar || borrowed_parameter_name(inputs, operand.expression()))
        }
    })
}

/// Every actual of the call at `source` is a positional, Copyable scalar literal, name,
/// field read or arithmetic over them: evaluating it cannot mutate caller storage or retire a MoveOnly owner.
pub(super) fn scalar_call_arguments(inputs: &RefineInputs<'_>, source: ExpressionId) -> bool {
    let Ok(node) = inputs.parsed.ast().expressions().get(source) else {
        return false;
    };
    let (Expression::Call { arguments, .. }, Some(call)) = (
        node.payload(),
        inputs
            .typed
            .call(UnitExpressionId::new(inputs.source_unit, source)),
    ) else {
        return false;
    };
    arguments.len() == call.arguments().len()
        && arguments
            .iter()
            .zip(call.arguments())
            .enumerate()
            .all(|(index, (actual, argument))| scalar_argument(inputs, actual, argument, index))
}

fn scalar_argument(
    inputs: &RefineInputs<'_>,
    actual: &CallArgument,
    argument: &UnitCallArgumentDescriptor,
    index: usize,
) -> bool {
    let types = inputs.typed.types();
    let Some(ty) = inputs.concrete(argument.parameter_type()) else {
        return false;
    };
    let is_scalar = |t| {
        matches!(types.get(t), Some(UnitTypeKind::Builtin(b))
        if matches!(b, BuiltinType::Boolean | BuiltinType::Char)
            || crate::ssa::lowering_support::is_integer_builtin(*b)
            || crate::ssa::lowering_support::is_float_builtin(*b))
    };
    let expression = UnitExpressionId::new(inputs.source_unit, actual.value);
    let actual_ty = inputs
        .typed
        .expression_type(expression)
        .and_then(|a| inputs.concrete(a));
    let accepted = match types.get(ty) {
        Some(UnitTypeKind::Nullable(inner)) => {
            is_scalar(*inner)
                && actual_ty
                    .is_some_and(|a| a == ty || a == *inner || super::is_null_only(inputs, a))
        }
        _ => is_scalar(ty) && actual_ty == Some(ty),
    };
    accepted
        && positional(actual, argument, index)
        && matches!(
            argument.mode(),
            ParameterMode::Value | ParameterMode::Borrow
        )
        && inputs.typed.copyability(ty) == Copyability::Copyable
        && inputs.typed.expression_falls_through(expression) == Some(true)
        && inputs.owned.call_argument_completed(expression)
        && super::pure_read::pure_copyable_read(inputs, actual.value, 0)
}

/// SPEC-1328：独占借用具名位置的直接调用（`xs.removeFirstOrNull()`、`take(&xs)`）。独占借用在
/// 调用返回时结束且不移走所有者，其余实参只读标量，因此两条分支的清理相同。它会改写调用方
/// 存储，标量链因此只在无条件求值的左侧接受它；owned 链由出口平衡检查把关，惰性位置也可用。
pub(super) fn exclusive_place_call(
    inputs: &RefineInputs<'_>,
    source: ExpressionId,
    result: UnitTypeId,
) -> bool {
    let id = UnitExpressionId::new(inputs.source_unit, source);
    let Ok(Expression::Call { arguments, .. }) = inputs
        .parsed
        .ast()
        .expressions()
        .get(source)
        .map(|node| node.payload())
    else {
        return false;
    };
    let Some(call) = inputs.typed.call(id) else {
        return false;
    };
    let receiver = match call.receiver() {
        None => false,
        Some(_)
            if inputs.owned.receiver_fact(id).is_some_and(|fact| {
                fact.kind() == UnitReceiverOwnershipKind::ExclusiveLoan
                    && matches!(fact.target(), UnitReceiverOwnershipTarget::Place(_))
            }) =>
        {
            true
        }
        Some(_) => return false,
    };
    let exclusive = |argument: &UnitCallArgumentDescriptor, value| {
        argument.mode() == ParameterMode::Inout
            && inputs.owned.loans().iter().any(|loan| {
                loan.call() == id
                    && loan.argument() == UnitExpressionId::new(inputs.source_unit, value)
                    && loan.kind() == LoanKind::Exclusive
                    && matches!(loan.target(), UnitLoanTarget::Place(_))
            })
    };
    inputs.typed.expression_category(id) == Some(ExpressionCategory::Temporary)
        && inputs.typed.expression_falls_through(id) == Some(true)
        && matches!(
            call.target(),
            UnitCallTarget::Declaration(_) | UnitCallTarget::Symbol(_)
        )
        && !call.aborts()
        && call.result_source() == CallableResultSource::Owned
        && inputs.concrete(call.return_type()) == Some(result)
        && inputs.owned.call_may_dispatch(id) == Some(true)
        && (receiver
            || call
                .arguments()
                .iter()
                .any(|a| a.mode() == ParameterMode::Inout))
        && arguments.len() == call.arguments().len()
        && arguments
            .iter()
            .zip(call.arguments())
            .enumerate()
            .all(|(index, (actual, argument))| {
                exclusive(argument, actual.value)
                    || scalar_argument(inputs, actual, argument, index)
            })
}

/// 源码位置与形参位置一致、没有模式标记或具名前缀的同线程实参。
fn positional(actual: &CallArgument, argument: &UnitCallArgumentDescriptor, index: usize) -> bool {
    actual.mode_marker.is_none()
        && actual.named_prefix.is_none()
        && argument.argument_index() == index
        && argument.parameter_index() == index
        && !argument.crosses_thread()
}

/// 只在求值它的惰性分支里产生影响的实参：标量读取、转借的 `Borrow` 形参，或分支内
/// 自产自销的 `String` 文本。跳过该分支不会让本函数内任何所有者的清理出现差异。
pub(super) fn branch_local_argument(
    inputs: &RefineInputs<'_>,
    actual: &CallArgument,
    argument: &UnitCallArgumentDescriptor,
    index: usize,
) -> bool {
    if scalar_argument(inputs, actual, argument, index) {
        return true;
    }
    let operand = UnitExpressionId::new(inputs.source_unit, actual.value);
    let ty = inputs
        .typed
        .expression_type(operand)
        .and_then(|ty| inputs.concrete(ty));
    if ty.is_none()
        || ty != inputs.concrete(argument.parameter_type())
        || !positional(actual, argument, index)
        || argument.mode() != ParameterMode::Borrow
    {
        return false;
    }
    let Ok(root) =
        crate::ssa::borrow_result_support::ungroup(inputs.parsed, actual.value, inputs.span)
    else {
        return false;
    };
    branch_local_text(inputs, root)
        || borrowed_parameter_name(inputs, root) && inputs.owned.call_argument_completed(operand)
}

/// 未经判空收窄、直接写出的 `Borrow` 形参名；其所有者始终留在调用方。
fn borrowed_parameter_name(inputs: &RefineInputs<'_>, root: ExpressionId) -> bool {
    let Ok(node) = inputs.parsed.ast().expressions().get(root) else {
        return false;
    };
    let span = node.span();
    matches!(node.payload(), Expression::Name)
        && inputs
            .typed
            .non_null_use(UnitExpressionId::new(inputs.source_unit, root))
            .is_none()
        && inputs
            .references
            .get(&(span.start(), span.end()))
            .is_some_and(|symbol| {
                inputs
                    .parameters
                    .iter()
                    .zip(&inputs.modes)
                    .any(|(parameter, mode)| parameter == symbol && *mode == ParameterMode::Borrow)
                    && inputs.owned.binding_kind(*symbol) == Some(OwnershipBindingKind::Shared)
            })
}

/// The single named `String` / `String?` root is borrowed by the left call only.
pub(super) fn shared_string_argument(
    inputs: &RefineInputs<'_>,
    source: ExpressionId,
) -> Option<()> {
    let at = |expr| UnitExpressionId::new(inputs.source_unit, expr);
    let ast = inputs.parsed.ast();
    let types = inputs.typed.types();
    let Expression::Call { arguments, .. } = ast.expressions().get(source).ok()?.payload() else {
        return None;
    };
    let ([actual], [arg]) = (
        arguments.as_slice(),
        inputs.typed.call(at(source))?.arguments(),
    ) else {
        return None;
    };
    let operand = at(actual.value);
    let root = crate::ssa::borrow_result_support::ungroup(inputs.parsed, actual.value, inputs.span)
        .ok()?;
    let node = ast.expressions().get(root).ok()?;
    let span = node.span();
    let symbol = *inputs.references.get(&(span.start(), span.end()))?;
    let ty = inputs.concrete(arg.parameter_type())?;
    let is_string = |t: lang_frontend::type_checking::UnitTypeId| {
        types.get(t) == Some(&UnitTypeKind::Builtin(BuiltinType::String))
    };
    let string_param = is_string(ty)
        || matches!(types.get(ty), Some(UnitTypeKind::Nullable(inner)) if is_string(*inner));
    let actual_ty = inputs.concrete(inputs.typed.expression_type(operand)?)?;
    let actual_matches = actual_ty == ty
        || matches!(
            types.get(ty),
            Some(UnitTypeKind::Nullable(inner)) if actual_ty == *inner
        );
    (string_param
        && actual_matches
        && matches!(node.payload(), Expression::Name)
        && actual.mode_marker.is_none()
        && actual.named_prefix.is_none()
        && arg.argument_index() == 0
        && arg.parameter_index() == 0
        && arg.mode() == ParameterMode::Borrow
        && !arg.crosses_thread()
        && inputs.typed.expression_falls_through(operand) == Some(true)
        && inputs.owned.call_argument_completed(operand)
        && inputs.has_shared_call_place(at(source), operand, symbol, &[]))
    .then_some(())
}
