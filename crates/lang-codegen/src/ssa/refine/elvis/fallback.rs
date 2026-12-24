//! Pure scalar/boolean fallback admission helpers for Elvis expressions.
use super::super::RefineInputs;
use lang_frontend::{
    ast::ExpressionId,
    parser::Expression,
    type_checking::{UnitExpressionId, UnitTypeId, UnitTypeKind},
};

/// SPEC-1217 (L20): Allow pure Copyable scalar binary arithmetic fallbacks
/// (e.g. `a.checkedDiv(b) ?: (a + 1)` or `x ?: (y * 2 - 1)`) without moving caller storage.
pub(super) fn scalar_binary_fallback(
    inputs: &RefineInputs<'_>,
    expression: ExpressionId,
    payload: UnitTypeId,
) -> bool {
    fn is_scalar_ty(inputs: &RefineInputs<'_>, ty: UnitTypeId) -> bool {
        matches!(
            inputs.typed.types().get(ty),
            Some(UnitTypeKind::Builtin(builtin))
                if matches!(
                    builtin,
                    lang_frontend::type_checking::BuiltinType::Boolean
                        | lang_frontend::type_checking::BuiltinType::Char
                ) || crate::ssa::lowering_support::is_integer_builtin(*builtin)
                    || crate::ssa::lowering_support::is_float_builtin(*builtin)
        )
    }

    fn branch_ok(
        inputs: &RefineInputs<'_>,
        branch: lang_frontend::ast::StatementId,
        expected: UnitTypeId,
        depth: usize,
    ) -> bool {
        if depth > 16 {
            return false;
        }
        let ast = inputs.parsed.ast();
        match ast.statements().get(branch).ok().map(|n| n.payload()) {
            Some(lang_frontend::parser::Statement::Expression { expression }) => {
                operand_ok(inputs, *expression, expected, depth)
            }
            Some(
                lang_frontend::parser::Statement::ControlBody { elements }
                | lang_frontend::parser::Statement::Block { elements },
            ) if !elements.is_empty() => {
                let (last, leading) = elements.split_last().expect("non-empty");
                if leading.is_empty() {
                    return match ast.statements().get(*last).ok().map(|n| n.payload()) {
                        Some(lang_frontend::parser::Statement::Block { .. }) => {
                            branch_ok(inputs, *last, expected, depth + 1)
                        }
                        Some(lang_frontend::parser::Statement::Expression { expression }) => {
                            operand_ok(inputs, *expression, expected, depth)
                        }
                        _ => false,
                    };
                }
                let leading_ok = leading.iter().all(|stmt| {
                    let Some(lang_frontend::parser::Statement::LocalVariable { declaration }) =
                        ast.statements().get(*stmt).ok().map(|n| n.payload())
                    else {
                        return false;
                    };
                    let Some(lang_frontend::parser::Item::Variable {
                        kind: lang_frontend::parser::VariableKind::Val,
                        initializer,
                        ..
                    }) = ast.items().get(*declaration).ok().map(|n| n.payload())
                    else {
                        return false;
                    };
                    let init_id = UnitExpressionId::new(inputs.source_unit, *initializer);
                    let Some(init_ty) = inputs
                        .typed
                        .expression_type(init_id)
                        .and_then(|t| inputs.concrete(t))
                    else {
                        return false;
                    };
                    inputs.typed.copyability(init_ty)
                        == lang_frontend::type_checking::Copyability::Copyable
                        && operand_ok(inputs, *initializer, init_ty, depth + 1)
                });
                leading_ok
                    && matches!(
                        ast.statements().get(*last).ok().map(|n| n.payload()),
                        Some(lang_frontend::parser::Statement::Expression { expression })
                            if operand_ok(inputs, *expression, expected, depth)
                    )
            }
            _ => false,
        }
    }

    fn operand_ok(
        inputs: &RefineInputs<'_>,
        expression: ExpressionId,
        expected: UnitTypeId,
        depth: usize,
    ) -> bool {
        if depth > 16 {
            return false;
        }
        let ast = inputs.parsed.ast();
        let mut current = expression;
        for _ in 0..64 {
            match ast.expressions().get(current).ok().map(|n| n.payload()) {
                Some(Expression::Group { expression, .. }) => current = *expression,
                _ => break,
            }
        }
        let id = UnitExpressionId::new(inputs.source_unit, current);
        if inputs.concrete(match inputs.typed.expression_type(id) {
            Some(ty) => ty,
            None => return false,
        }) != Some(expected)
            || inputs.typed.expression_falls_through(id) != Some(true)
        {
            return false;
        }
        match ast.expressions().get(current).ok().map(|n| n.payload()) {
            Some(Expression::Literal(_) | Expression::Name) => true,
            Some(Expression::Member { .. }) => {
                super::position::copyable_construction_fallback(inputs, current, expected)
            }
            Some(Expression::Call { .. }) => {
                if super::position::copyable_construction_fallback(inputs, current, expected) {
                    return true;
                }
                if !is_scalar_ty(inputs, expected) {
                    return false;
                }
                if super::position::checked_scalar_conversion_fallback(inputs, current, expected) {
                    return true;
                }
                inputs.typed.call(id).is_some_and(|call| {
                    matches!(
                        call.target(),
                        lang_frontend::type_checking::UnitCallTarget::Declaration(_)
                    ) && call.receiver().is_none()
                        && (call.arguments().is_empty()
                            || super::scalar_call_arguments(inputs, current)
                            || match ast.expressions().get(current).ok().map(|n| n.payload()) {
                                Some(Expression::Call { arguments, .. }) => {
                                    arguments.len() == call.arguments().len()
                                        && call.arguments().iter().enumerate().all(|(index, arg)| {
                                            let Some(actual) = arguments.get(index) else {
                                                return false;
                                            };
                                            let Some(param_ty) =
                                                inputs.concrete(arg.parameter_type())
                                            else {
                                                return false;
                                            };
                                            let expr = UnitExpressionId::new(
                                                inputs.source_unit,
                                                actual.value,
                                            );
                                            if super::call_args::branch_local_argument(
                                                inputs, actual, arg, index,
                                            ) {
                                                return true;
                                            }
                                            actual.mode_marker.is_none()
                                                && actual.named_prefix.is_none()
                                                && arg.argument_index() == index
                                                && arg.parameter_index() == index
                                                && !arg.crosses_thread()
                                                && matches!(
                                                    arg.mode(),
                                                    lang_frontend::type_checking::ParameterMode::Value
                                                        | lang_frontend::type_checking::ParameterMode::Borrow
                                                )
                                                && inputs.typed.copyability(param_ty)
                                                    == lang_frontend::type_checking::Copyability::Copyable
                                                && is_scalar_ty(inputs, param_ty)
                                                && inputs.owned.call_argument_completed(expr)
                                                && operand_ok(
                                                    inputs,
                                                    actual.value,
                                                    param_ty,
                                                    depth + 1,
                                                )
                                        })
                                }
                                _ => false,
                            })
                        && inputs.concrete(call.return_type()) == Some(expected)
                        && call.result_source()
                            == lang_frontend::type_checking::CallableResultSource::Owned
                        && inputs.owned.call_may_dispatch(id) == Some(true)
                })
            }
            Some(Expression::Prefix {
                operator:
                    lang_frontend::parser::PrefixOperator::Minus
                    | lang_frontend::parser::PrefixOperator::Plus,
                operand,
                ..
            }) if is_scalar_ty(inputs, expected) => {
                super::position::signed_literal(inputs, current).is_some()
                    || operand_ok(inputs, *operand, expected, depth + 1)
            }
            Some(Expression::Binary {
                left,
                operator:
                    lang_frontend::parser::BinaryOperator::Add
                    | lang_frontend::parser::BinaryOperator::Subtract
                    | lang_frontend::parser::BinaryOperator::Multiply
                    | lang_frontend::parser::BinaryOperator::Divide
                    | lang_frontend::parser::BinaryOperator::Remainder
                    | lang_frontend::parser::BinaryOperator::Shl
                    | lang_frontend::parser::BinaryOperator::Shr
                    | lang_frontend::parser::BinaryOperator::Ushr
                    | lang_frontend::parser::BinaryOperator::BitwiseAnd
                    | lang_frontend::parser::BinaryOperator::BitwiseXor
                    | lang_frontend::parser::BinaryOperator::BitwiseOr,
                right,
                ..
            }) if is_scalar_ty(inputs, expected) => {
                operand_ok(inputs, *left, expected, depth + 1)
                    && operand_ok(inputs, *right, expected, depth + 1)
            }
            Some(Expression::Binary {
                left,
                operator: lang_frontend::parser::BinaryOperator::Elvis,
                right,
                ..
            }) if is_scalar_ty(inputs, expected)
                && inputs
                    .typed
                    .expression_falls_through(UnitExpressionId::new(inputs.source_unit, *left))
                    == Some(true)
                && inputs.typed.expression_falls_through(UnitExpressionId::new(
                    inputs.source_unit,
                    *right,
                )) == Some(true)
                && {
                    let mut root = *left;
                    for _ in 0..64 {
                        match ast.expressions().get(root).ok().map(|n| n.payload()) {
                            Some(Expression::Group { expression }) => root = *expression,
                            _ => break,
                        }
                    }
                    super::position::nested_scalar_source(inputs, root)
                } =>
            {
                operand_ok(inputs, *right, expected, depth + 1)
            }
            Some(Expression::If {
                condition,
                then_branch,
                else_branch: Some(else_branch),
                ..
            }) => {
                let cond_id = UnitExpressionId::new(inputs.source_unit, *condition);
                let Some(cond_ty) = inputs
                    .typed
                    .expression_type(cond_id)
                    .and_then(|ty| inputs.concrete(ty))
                else {
                    return false;
                };
                let cond_simple = {
                    let mut root = *condition;
                    for _ in 0..64 {
                        match ast.expressions().get(root).ok().map(|n| n.payload()) {
                            Some(Expression::Group { expression }) => root = *expression,
                            _ => break,
                        }
                    }
                    matches!(
                        ast.expressions().get(root).ok().map(|n| n.payload()),
                        Some(Expression::Literal(_) | Expression::Name)
                    ) || boolean_fallback(inputs, root, cond_ty)
                        || scalar_binary_fallback(inputs, root, cond_ty)
                        || super::position::copyable_construction_fallback(inputs, root, cond_ty)
                };
                matches!(
                    inputs.typed.types().get(cond_ty),
                    Some(UnitTypeKind::Builtin(
                        lang_frontend::type_checking::BuiltinType::Boolean
                    ))
                ) && inputs.typed.expression_falls_through(cond_id) == Some(true)
                    && cond_simple
                    && branch_ok(inputs, *then_branch, expected, depth + 1)
                    && branch_ok(inputs, *else_branch, expected, depth + 1)
            }
            Some(Expression::When {
                subject, entries, ..
            }) if !entries.is_empty() => {
                let unwrap = |mut expr: ExpressionId| {
                    for _ in 0..64 {
                        match ast.expressions().get(expr).ok().map(|n| n.payload()) {
                            Some(Expression::Group { expression }) => expr = *expression,
                            _ => break,
                        }
                    }
                    expr
                };
                let subject_ty = match subject {
                    Some(subj) => {
                        let root = unwrap(*subj);
                        let subj_id = UnitExpressionId::new(inputs.source_unit, root);
                        let Some(ty) = inputs
                            .typed
                            .expression_type(subj_id)
                            .and_then(|t| inputs.concrete(t))
                        else {
                            return false;
                        };
                        if inputs.typed.copyability(ty)
                            != lang_frontend::type_checking::Copyability::Copyable
                            || inputs.typed.expression_falls_through(subj_id) != Some(true)
                            || !operand_ok(inputs, root, ty, depth + 1)
                        {
                            return false;
                        }
                        Some(ty)
                    }
                    None => None,
                };
                let cond_ok = |cond: &lang_frontend::parser::WhenCondition| match cond {
                    lang_frontend::parser::WhenCondition::Expression(expr) => {
                        let root = unwrap(*expr);
                        let cid = UnitExpressionId::new(inputs.source_unit, root);
                        let Some(cty) = inputs
                            .typed
                            .expression_type(cid)
                            .and_then(|t| inputs.concrete(t))
                        else {
                            return false;
                        };
                        if inputs.typed.expression_falls_through(cid) != Some(true) {
                            return false;
                        }
                        match subject_ty {
                            Some(sty) => {
                                cty == sty
                                    && (matches!(
                                        ast.expressions().get(root).ok().map(|n| n.payload()),
                                        Some(Expression::Literal(_) | Expression::Name)
                                    ) || super::position::signed_literal(inputs, root)
                                        .is_some())
                            }
                            None => {
                                matches!(
                                    inputs.typed.types().get(cty),
                                    Some(UnitTypeKind::Builtin(
                                        lang_frontend::type_checking::BuiltinType::Boolean
                                    ))
                                ) && (matches!(
                                    ast.expressions().get(root).ok().map(|n| n.payload()),
                                    Some(Expression::Literal(_) | Expression::Name)
                                ) || boolean_fallback(inputs, root, cty))
                            }
                        }
                    }
                    _ => false,
                };
                entries.iter().all(|entry| {
                    (entry.else_span.is_some()
                        || (!entry.conditions.is_empty() && entry.conditions.iter().all(cond_ok)))
                        && branch_ok(inputs, entry.body, expected, depth + 1)
                })
            }
            _ => false,
        }
    }

    let ast = inputs.parsed.ast();
    let matches_root = matches!(
        ast.expressions().get(expression).ok().map(|n| n.payload()),
        Some(
            Expression::If {
                else_branch: Some(_),
                ..
            } | Expression::When { .. }
        )
    ) || (is_scalar_ty(inputs, payload)
        && matches!(
            ast.expressions().get(expression).ok().map(|n| n.payload()),
            Some(
                Expression::Binary {
                    operator: lang_frontend::parser::BinaryOperator::Add
                        | lang_frontend::parser::BinaryOperator::Subtract
                        | lang_frontend::parser::BinaryOperator::Multiply
                        | lang_frontend::parser::BinaryOperator::Divide
                        | lang_frontend::parser::BinaryOperator::Remainder
                        | lang_frontend::parser::BinaryOperator::Shl
                        | lang_frontend::parser::BinaryOperator::Shr
                        | lang_frontend::parser::BinaryOperator::Ushr
                        | lang_frontend::parser::BinaryOperator::BitwiseAnd
                        | lang_frontend::parser::BinaryOperator::BitwiseXor
                        | lang_frontend::parser::BinaryOperator::BitwiseOr,
                    ..
                } | Expression::Prefix {
                    operator: lang_frontend::parser::PrefixOperator::Minus
                        | lang_frontend::parser::PrefixOperator::Plus,
                    ..
                } | Expression::Call { .. }
            )
        ));
    matches_root && operand_ok(inputs, expression, payload, 0)
}

/// SPEC-1219 (N03/L20)：允许纯布尔逻辑/比较表达式作为 `Boolean?` Elvis 右侧回退。
pub(super) fn boolean_fallback(
    inputs: &RefineInputs<'_>,
    expression: ExpressionId,
    payload: UnitTypeId,
) -> bool {
    if !matches!(
        inputs.typed.types().get(payload),
        Some(UnitTypeKind::Builtin(
            lang_frontend::type_checking::BuiltinType::Boolean
        ))
    ) {
        return false;
    }

    fn unwrap_group(inputs: &RefineInputs<'_>, mut expression: ExpressionId) -> ExpressionId {
        let ast = inputs.parsed.ast();
        for _ in 0..64 {
            match ast.expressions().get(expression).ok().map(|n| n.payload()) {
                Some(Expression::Group {
                    expression: inner, ..
                }) => expression = *inner,
                _ => break,
            }
        }
        expression
    }

    fn is_scalar_type(inputs: &RefineInputs<'_>, ty: UnitTypeId) -> bool {
        matches!(
            inputs.typed.types().get(ty),
            Some(UnitTypeKind::Builtin(builtin))
                if matches!(
                    builtin,
                    lang_frontend::type_checking::BuiltinType::Boolean
                        | lang_frontend::type_checking::BuiltinType::Char
                ) || crate::ssa::lowering_support::is_integer_builtin(*builtin)
                    || crate::ssa::lowering_support::is_float_builtin(*builtin)
        )
    }

    fn scalar_operand_ok(
        inputs: &RefineInputs<'_>,
        expression: ExpressionId,
        expected: UnitTypeId,
        depth: usize,
    ) -> bool {
        if depth > 16 || !is_scalar_type(inputs, expected) {
            return false;
        }
        let current = unwrap_group(inputs, expression);
        let id = UnitExpressionId::new(inputs.source_unit, current);
        if inputs.concrete(match inputs.typed.expression_type(id) {
            Some(ty) => ty,
            None => return false,
        }) != Some(expected)
            || inputs.typed.expression_falls_through(id) != Some(true)
        {
            return false;
        }
        match inputs
            .parsed
            .ast()
            .expressions()
            .get(current)
            .ok()
            .map(|n| n.payload())
        {
            Some(Expression::Literal(_) | Expression::Name) => true,
            Some(Expression::Member { .. }) => {
                super::position::copyable_construction_fallback(inputs, current, expected)
            }
            Some(Expression::Prefix {
                operator:
                    lang_frontend::parser::PrefixOperator::Minus
                    | lang_frontend::parser::PrefixOperator::Plus,
                operand,
                ..
            }) => scalar_operand_ok(inputs, *operand, expected, depth + 1),
            Some(Expression::Binary {
                left,
                operator:
                    lang_frontend::parser::BinaryOperator::Add
                    | lang_frontend::parser::BinaryOperator::Subtract
                    | lang_frontend::parser::BinaryOperator::Multiply
                    | lang_frontend::parser::BinaryOperator::Divide
                    | lang_frontend::parser::BinaryOperator::Remainder
                    | lang_frontend::parser::BinaryOperator::Shl
                    | lang_frontend::parser::BinaryOperator::Shr
                    | lang_frontend::parser::BinaryOperator::Ushr
                    | lang_frontend::parser::BinaryOperator::BitwiseAnd
                    | lang_frontend::parser::BinaryOperator::BitwiseXor
                    | lang_frontend::parser::BinaryOperator::BitwiseOr,
                right,
                ..
            }) => {
                scalar_operand_ok(inputs, *left, expected, depth + 1)
                    && scalar_operand_ok(inputs, *right, expected, depth + 1)
            }
            Some(Expression::Binary {
                left,
                operator: lang_frontend::parser::BinaryOperator::Elvis,
                right,
                ..
            }) => {
                let left_root = unwrap_group(inputs, *left);
                let right_root = unwrap_group(inputs, *right);
                inputs
                    .typed
                    .expression_falls_through(UnitExpressionId::new(inputs.source_unit, left_root))
                    == Some(true)
                    && inputs.typed.expression_falls_through(UnitExpressionId::new(
                        inputs.source_unit,
                        right_root,
                    )) == Some(true)
                    && super::position::nested_scalar_source(inputs, left_root)
                    && scalar_operand_ok(inputs, *right, expected, depth + 1)
            }
            Some(Expression::Call { .. } | Expression::If { .. }) => {
                scalar_binary_fallback(inputs, current, expected)
            }
            _ => false,
        }
    }

    /// 同型 Copyable 枚举/值类的纯读取，或 String 名称/无插值字面量之间的 `==` / `!=`。
    fn nominal_or_string_equality(
        inputs: &RefineInputs<'_>,
        left: ExpressionId,
        right: ExpressionId,
    ) -> bool {
        let operand = |expression: ExpressionId| {
            let root = unwrap_group(inputs, expression);
            let id = UnitExpressionId::new(inputs.source_unit, root);
            let ty = inputs.concrete(inputs.typed.expression_type(id)?)?;
            let pure = match inputs.typed.types().get(ty)? {
                UnitTypeKind::Builtin(lang_frontend::type_checking::BuiltinType::String) => {
                    match inputs.parsed.ast().expressions().get(root).ok()?.payload() {
                        Expression::Name => true,
                        Expression::String { parts } => parts
                            .iter()
                            .all(|part| matches!(part, lang_frontend::parser::StringPart::Text(_))),
                        _ => false,
                    }
                }
                UnitTypeKind::Nominal { .. } => {
                    super::pure_read::pure_copyable_read(inputs, root, 0)
                        || super::position::copyable_construction_fallback(inputs, root, ty)
                }
                _ => false,
            };
            (pure && inputs.typed.expression_falls_through(id) == Some(true)).then_some(ty)
        };
        operand(left).is_some_and(|ty| operand(right) == Some(ty))
    }

    fn bool_ok(
        inputs: &RefineInputs<'_>,
        expression: ExpressionId,
        bool_ty: UnitTypeId,
        depth: usize,
    ) -> bool {
        if depth > 16 {
            return false;
        }
        let current = unwrap_group(inputs, expression);
        let id = UnitExpressionId::new(inputs.source_unit, current);
        if inputs.concrete(match inputs.typed.expression_type(id) {
            Some(ty) => ty,
            None => return false,
        }) != Some(bool_ty)
            || inputs.typed.expression_falls_through(id) != Some(true)
        {
            return false;
        }
        match inputs
            .parsed
            .ast()
            .expressions()
            .get(current)
            .ok()
            .map(|n| n.payload())
        {
            Some(Expression::Literal(_) | Expression::Name) => true,
            Some(Expression::Member { .. }) => {
                super::position::copyable_construction_fallback(inputs, current, bool_ty)
            }
            Some(Expression::Prefix {
                operator: lang_frontend::parser::PrefixOperator::Not,
                operand,
                ..
            }) => bool_ok(inputs, *operand, bool_ty, depth + 1),
            Some(Expression::Binary {
                left,
                operator:
                    lang_frontend::parser::BinaryOperator::LogicalAnd
                    | lang_frontend::parser::BinaryOperator::LogicalOr,
                right,
                ..
            }) => {
                bool_ok(inputs, *left, bool_ty, depth + 1)
                    && bool_ok(inputs, *right, bool_ty, depth + 1)
            }
            Some(Expression::Call { .. } | Expression::If { .. }) => {
                scalar_binary_fallback(inputs, current, bool_ty)
            }
            Some(Expression::Binary {
                left,
                operator:
                    lang_frontend::parser::BinaryOperator::Equal
                    | lang_frontend::parser::BinaryOperator::NotEqual,
                right,
                ..
            }) if nominal_or_string_equality(inputs, *left, *right) => true,
            Some(Expression::Binary {
                left,
                operator:
                    lang_frontend::parser::BinaryOperator::Equal
                    | lang_frontend::parser::BinaryOperator::NotEqual
                    | lang_frontend::parser::BinaryOperator::Less
                    | lang_frontend::parser::BinaryOperator::Greater
                    | lang_frontend::parser::BinaryOperator::LessEqual
                    | lang_frontend::parser::BinaryOperator::GreaterEqual,
                right,
                ..
            }) => {
                let left_id =
                    UnitExpressionId::new(inputs.source_unit, unwrap_group(inputs, *left));
                let right_id =
                    UnitExpressionId::new(inputs.source_unit, unwrap_group(inputs, *right));
                let Some(left_ty) = inputs
                    .typed
                    .expression_type(left_id)
                    .and_then(|t| inputs.concrete(t))
                else {
                    return false;
                };
                let Some(right_ty) = inputs
                    .typed
                    .expression_type(right_id)
                    .and_then(|t| inputs.concrete(t))
                else {
                    return false;
                };
                left_ty == right_ty
                    && scalar_operand_ok(inputs, *left, left_ty, depth + 1)
                    && scalar_operand_ok(inputs, *right, right_ty, depth + 1)
            }
            _ => false,
        }
    }

    let current = unwrap_group(inputs, expression);
    let matches_root = matches!(
        inputs
            .parsed
            .ast()
            .expressions()
            .get(current)
            .ok()
            .map(|n| n.payload()),
        Some(
            Expression::Prefix {
                operator: lang_frontend::parser::PrefixOperator::Not,
                ..
            } | Expression::Binary {
                operator: lang_frontend::parser::BinaryOperator::LogicalAnd
                    | lang_frontend::parser::BinaryOperator::LogicalOr
                    | lang_frontend::parser::BinaryOperator::Equal
                    | lang_frontend::parser::BinaryOperator::NotEqual
                    | lang_frontend::parser::BinaryOperator::Less
                    | lang_frontend::parser::BinaryOperator::Greater
                    | lang_frontend::parser::BinaryOperator::LessEqual
                    | lang_frontend::parser::BinaryOperator::GreaterEqual,
                ..
            }
        )
    );
    matches_root && bool_ok(inputs, current, payload, 0)
}

/// SPEC-1241 (N03): Allow pure Copyable nullable `if` (and `when`) expressions on the
/// Elvis LHS (e.g. `(if (flag) x else null) ?: 0`) whose branches evaluate to Copyable
/// values of `wrapper`, `payload`, or `Nothing?` without moving caller storage.
pub(super) fn copyable_control_lhs(
    inputs: &RefineInputs<'_>,
    expression: ExpressionId,
    wrapper: UnitTypeId,
    payload: UnitTypeId,
) -> bool {
    fn branch_tail(
        inputs: &RefineInputs<'_>,
        branch: lang_frontend::ast::StatementId,
    ) -> Option<ExpressionId> {
        let ast = inputs.parsed.ast();
        match ast.statements().get(branch).ok().map(|n| n.payload()) {
            Some(
                lang_frontend::parser::Statement::ControlBody { elements }
                | lang_frontend::parser::Statement::Block { elements },
            ) if elements.len() == 1 => {
                match ast.statements().get(elements[0]).ok().map(|n| n.payload()) {
                    Some(lang_frontend::parser::Statement::Expression { expression }) => {
                        Some(*expression)
                    }
                    _ => None,
                }
            }
            Some(lang_frontend::parser::Statement::Expression { expression }) => Some(*expression),
            _ => None,
        }
    }

    fn arm_ok(
        inputs: &RefineInputs<'_>,
        expr: ExpressionId,
        wrapper: UnitTypeId,
        payload: UnitTypeId,
        depth: usize,
    ) -> bool {
        if depth > 16 {
            return false;
        }
        let ast = inputs.parsed.ast();
        let mut root = expr;
        for _ in 0..64 {
            match ast.expressions().get(root).ok().map(|n| n.payload()) {
                Some(Expression::Group { expression }) => root = *expression,
                _ => break,
            }
        }
        let id = UnitExpressionId::new(inputs.source_unit, root);
        let Some(ty) = inputs
            .typed
            .expression_type(id)
            .and_then(|t| inputs.concrete(t))
        else {
            return false;
        };
        if inputs.typed.expression_falls_through(id) != Some(true)
            || !(ty == wrapper || ty == payload || super::is_null_only(inputs, ty))
        {
            return false;
        }
        match ast.expressions().get(root).ok().map(|n| n.payload()) {
            Some(Expression::Literal(_) | Expression::Name) => true,
            Some(Expression::Member { .. } | Expression::Call { .. }) => {
                super::position::copyable_construction_fallback(inputs, root, ty)
            }
            Some(Expression::If { .. } | Expression::When { .. }) => {
                control_ok(inputs, root, wrapper, payload, depth + 1)
            }
            _ => false,
        }
    }

    fn cond_simple_bool(inputs: &RefineInputs<'_>, condition: ExpressionId) -> bool {
        let ast = inputs.parsed.ast();
        let mut root = condition;
        for _ in 0..64 {
            match ast.expressions().get(root).ok().map(|n| n.payload()) {
                Some(Expression::Group { expression }) => root = *expression,
                _ => break,
            }
        }
        let cid = UnitExpressionId::new(inputs.source_unit, root);
        let Some(cty) = inputs
            .typed
            .expression_type(cid)
            .and_then(|t| inputs.concrete(t))
        else {
            return false;
        };
        matches!(
            inputs.typed.types().get(cty),
            Some(UnitTypeKind::Builtin(
                lang_frontend::type_checking::BuiltinType::Boolean
            ))
        ) && inputs.typed.expression_falls_through(cid) == Some(true)
            && (matches!(
                ast.expressions().get(root).ok().map(|n| n.payload()),
                Some(Expression::Literal(_) | Expression::Name)
            ) || boolean_fallback(inputs, root, cty))
    }

    fn control_ok(
        inputs: &RefineInputs<'_>,
        expression: ExpressionId,
        wrapper: UnitTypeId,
        payload: UnitTypeId,
        depth: usize,
    ) -> bool {
        if depth > 16 {
            return false;
        }
        let ast = inputs.parsed.ast();
        match ast.expressions().get(expression).ok().map(|n| n.payload()) {
            Some(Expression::If {
                condition,
                then_branch,
                else_branch: Some(else_branch),
                ..
            }) => {
                cond_simple_bool(inputs, *condition)
                    && branch_tail(inputs, *then_branch)
                        .is_some_and(|e| arm_ok(inputs, e, wrapper, payload, depth + 1))
                    && branch_tail(inputs, *else_branch)
                        .is_some_and(|e| arm_ok(inputs, e, wrapper, payload, depth + 1))
            }
            Some(Expression::When {
                subject, entries, ..
            }) if !entries.is_empty() => {
                let subject_ty = match subject {
                    Some(subj) => {
                        let mut root = *subj;
                        for _ in 0..64 {
                            match ast.expressions().get(root).ok().map(|n| n.payload()) {
                                Some(Expression::Group { expression }) => root = *expression,
                                _ => break,
                            }
                        }
                        let sid = UnitExpressionId::new(inputs.source_unit, root);
                        let Some(ty) = inputs
                            .typed
                            .expression_type(sid)
                            .and_then(|t| inputs.concrete(t))
                        else {
                            return false;
                        };
                        if inputs.typed.copyability(ty)
                            != lang_frontend::type_checking::Copyability::Copyable
                            || inputs.typed.expression_falls_through(sid) != Some(true)
                            || !matches!(
                                ast.expressions().get(root).ok().map(|n| n.payload()),
                                Some(Expression::Literal(_) | Expression::Name)
                            )
                        {
                            return false;
                        }
                        Some(ty)
                    }
                    None => None,
                };
                entries.iter().all(|entry| {
                    let conds_ok = entry.else_span.is_some()
                        || (!entry.conditions.is_empty()
                            && entry.conditions.iter().all(|cond| match cond {
                                lang_frontend::parser::WhenCondition::Expression(expr) => {
                                    match subject_ty {
                                        Some(sty) => {
                                            let mut root = *expr;
                                            for _ in 0..64 {
                                                match ast
                                                    .expressions()
                                                    .get(root)
                                                    .ok()
                                                    .map(|n| n.payload())
                                                {
                                                    Some(Expression::Group { expression }) => {
                                                        root = *expression
                                                    }
                                                    _ => break,
                                                }
                                            }
                                            let cid =
                                                UnitExpressionId::new(inputs.source_unit, root);
                                            inputs.typed.expression_falls_through(cid) == Some(true)
                                                && inputs
                                                    .typed
                                                    .expression_type(cid)
                                                    .and_then(|t| inputs.concrete(t))
                                                    == Some(sty)
                                                && matches!(
                                                    ast.expressions()
                                                        .get(root)
                                                        .ok()
                                                        .map(|n| n.payload()),
                                                    Some(Expression::Literal(_) | Expression::Name)
                                                )
                                        }
                                        None => cond_simple_bool(inputs, *expr),
                                    }
                                }
                                _ => false,
                            }));
                    conds_ok
                        && branch_tail(inputs, entry.body)
                            .is_some_and(|e| arm_ok(inputs, e, wrapper, payload, depth + 1))
                })
            }
            _ => false,
        }
    }

    let id = UnitExpressionId::new(inputs.source_unit, expression);
    inputs.typed.expression_falls_through(id) == Some(true)
        && inputs
            .typed
            .expression_type(id)
            .and_then(|t| inputs.concrete(t))
            == Some(wrapper)
        && control_ok(inputs, expression, wrapper, payload, 0)
}
