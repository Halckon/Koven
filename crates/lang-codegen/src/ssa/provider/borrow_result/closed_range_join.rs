//! Recheck the frontend-issued terminal identity against the actual AST.
use lang_frontend::{
    parser::{Expression, ParsedFile, Statement},
    type_checking::UnitExpressionId,
};

pub(super) fn exact_terminal_arm(
    file: &ParsedFile,
    control: UnitExpressionId,
    jump: UnitExpressionId,
) -> bool {
    if jump.source_unit() != control.source_unit() {
        return false;
    }
    let ast = file.ast();
    let Ok(node) = ast.expressions().get(control.expression()) else {
        return false;
    };
    let Expression::If {
        then_branch,
        else_branch: Some(other),
        ..
    } = node.payload()
    else {
        return false;
    };
    [*then_branch, *other]
        .iter()
        .filter(|arm| {
            (|| {
                let Statement::ControlBody { elements } =
                    ast.statements().get(**arm).ok()?.payload()
                else {
                    return None;
                };
                let [statement] = elements.as_slice() else {
                    return None;
                };
                let Statement::Expression { expression } =
                    ast.statements().get(*statement).ok()?.payload()
                else {
                    return None;
                };
                (*expression == jump.expression()
                    && matches!(
                        ast.expressions().get(*expression).ok()?.payload(),
                        Expression::Return { value: None, .. }
                    ))
                .then_some(())
            })()
            .is_some()
        })
        .count()
        == 1
}
