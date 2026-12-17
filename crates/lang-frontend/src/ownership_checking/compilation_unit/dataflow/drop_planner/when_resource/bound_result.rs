use super::*;

/// The receiver move dominates this read. Both arms must end normally without
/// entering another scope of ownership or observing the original resource.
pub(super) fn bound_result_test(
    checker: &Checker<'_>,
    test: ExpressionId,
    bound: UnitSymbolId,
    result: UnitTypeId,
) -> Option<UnitExpressionId> {
    use crate::type_checking::UnitTypeRefId;
    let ast = checker.parsed.ast();
    let Expression::If {
        condition,
        then_branch,
        else_branch: Some(other),
        ..
    } = ast.expressions().get(test).ok()?.payload()
    else {
        return None;
    };
    let Expression::TypeTest {
        expression,
        type_ref,
        negated: false,
        ..
    } = ast.expressions().get(*condition).ok()?.payload()
    else {
        return None;
    };
    let subject = ast.expressions().get(*expression).ok()?;
    let typed = checker.typed;
    let case = typed.type_ref_type(UnitTypeRefId::new(checker.source_unit, *type_ref))?;
    let id = checker.unit_expression(test);
    if !matches!(subject.payload(), Expression::Name)
        || checker.reference_symbol(subject.span())? != bound
        || typed.symbol_type(bound)? != result
        || typed.expression_type(checker.unit_expression(*expression))? != result
        || !matches!(typed.types().get(case)?, UnitTypeKind::EnumCase { root, .. } if *root == result)
        || typed.expression_type(id)? != typed.types().builtin(BuiltinType::Unit)?
        || typed.expression_falls_through(id) != Some(true)
    {
        return None;
    }
    for &arm in [then_branch, other] {
        let (Statement::Block { elements } | Statement::ControlBody { elements }) =
            ast.statements().get(arm).ok()?.payload()
        else {
            return None;
        };
        let [output] = elements.as_slice() else {
            return None;
        };
        let Statement::Expression { expression } = ast.statements().get(*output).ok()?.payload()
        else {
            return None;
        };
        super::super::partial_resource::static_output(checker, *expression)?;
        if typed.expression_falls_through(checker.unit_expression(*expression)) != Some(true) {
            return None;
        }
    }
    Some(id)
}
