//! Recheck the frontend-issued terminal identity against the actual AST.
use lang_frontend::{
    parser::{Expression, ParsedFile, Statement},
    type_checking::UnitExpressionId,
};

pub(super) fn exact_terminal_arm(
    file: &ParsedFile,
    control: UnitExpressionId,
    jump: UnitExpressionId,
    movement: Option<UnitExpressionId>,
) -> bool {
    if jump.source_unit() != control.source_unit()
        || movement.is_some_and(|call| call.source_unit() != control.source_unit())
    {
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
        .enumerate()
        .filter(|(index, arm)| {
            (|| {
                let Statement::ControlBody { elements } =
                    ast.statements().get(**arm).ok()?.payload()
                else {
                    return None;
                };
                let statement = match (movement, elements.as_slice()) {
                    (None, [statement]) => statement,
                    (Some(call), [prefix, terminal])
                        if *index == 0
                            && matches!(ast.statements().get(*prefix).ok()?.payload(),
                                Statement::Expression { expression } if *expression == call.expression())
                            && matches!(ast.expressions().get(call.expression()).ok()?.payload(),
                                Expression::Call { .. }) => terminal,
                    _ => return None,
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
