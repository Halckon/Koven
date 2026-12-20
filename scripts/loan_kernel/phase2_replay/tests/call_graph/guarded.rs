//! 从已核验的 B04 图和同轮声明读取短路条件。这里不枚举路径，也不读取所有权事实。
use crate::call_graph::{Body, Graph, Guard};
use lang_frontend::{
    parser::{
        BinaryOperator, Expression, FunctionBody, FunctionForm, Item, LiteralKind, Statement,
    },
    type_checking::{BuiltinType, ParameterMode, UnitCallTarget, UnitExpressionId},
};
use lang_frontend_kernel::input::Edge;

#[derive(Clone, Copy)]
pub(crate) struct GuardedIf {
    pub(crate) condition: UnitExpressionId,
    pub(crate) branch: UnitExpressionId,
    pub(crate) rhs: UnitExpressionId,
    pub(crate) arm: UnitExpressionId,
    pub(crate) evaluate_when: bool,
    pub(crate) result: bool,
}

/// 只接受两个连续分支，第二个分支直接读取第一个短路表达式的值。
pub(crate) fn inspect(body: &Body<'_>, graph: &Graph<'_>) -> Result<Option<GuardedIf>, String> {
    if graph.blocks.iter().filter(|b| b.guard.is_some()).count() != 2 {
        return Ok(None);
    }
    let f = body.facts();
    let entry = &graph.blocks[graph.entry];
    let ([flag], Edge::Branch(yes, no)) = (body.signature().parameters(), entry.edge) else {
        return Err("expected one Boolean guard".into());
    };
    let Edge::Goto(join) = graph.blocks[yes].edge else {
        return Err("missing short-circuit join".into());
    };
    let Some(Guard::Truth(condition)) = graph.blocks[join].guard else {
        return Err("missing guarded if".into());
    };
    let Expression::Binary {
        operator: op @ (BinaryOperator::LogicalAnd | BinaryOperator::LogicalOr),
        left,
        right,
        ..
    } = *f.expression(condition.expression())?.payload()
    else {
        return Err("expected a direct short-circuit condition".into());
    };
    let boolean = f.builtin(BuiltinType::Boolean)?;
    if graph.blocks.len() != 7
        || !matches!(graph.blocks[no].edge, Edge::Goto(id) if id == join)
        || entry.guard != Some(Guard::Truth(f.id(left)))
        || flag.ty() != boolean
        || flag.mode() == ParameterMode::Inout
        || flag.symbol() != Some(f.named_symbol(left)?)
        || f.typed.expression_type(condition) != Some(boolean)
    {
        return Err("expected one direct Boolean parameter and a joined guard".into());
    }
    let (branch, arm) = f
        .ast
        .expressions()
        .iter()
        .find_map(|(id, node)| match *node.payload() {
            Expression::If {
                condition: test,
                then_branch,
                else_branch: None,
                ..
            } if f.id(test) == condition => Some((f.id(id), then_branch)),
            _ => None,
        })
        .ok_or("expected an if directly controlled by the short circuit")?;
    let arm = match f.statement(arm)?.payload() {
        Statement::ControlBody { elements } => {
            let [id] = elements.as_slice() else {
                return Err("expected a single then call".into());
            };
            *id
        }
        _ => arm,
    };
    let arm = f.expr_statement(arm)?;
    let (sink, given) = f.unary_call(arm)?;
    let (call, value) = f.unary_call_returning(right, BuiltinType::Boolean)?;
    if !matches!(sink.target(), UnitCallTarget::Declaration(_))
        || sink.arguments()[0].mode() != ParameterMode::Value
        || call.arguments()[0].mode() != ParameterMode::Value
        || f.named_symbol(given)? == f.named_symbol(value)?
    {
        return Err("expected two distinct whole-root handoffs".into());
    }
    let UnitCallTarget::Declaration(target) = call.target() else {
        return Err("expected a direct predicate".into());
    };
    let decl = f
        .names
        .index()
        .declarations()
        .iter()
        .find(|d| d.id() == target && d.source_unit() == f.unit)
        .ok_or("missing selected predicate in this unit")?;
    let Item::Function {
        form:
            FunctionForm::Explicit {
                body: FunctionBody::Expression { expression, .. },
                ..
            },
        ..
    } = *f.item(decl.root())?
    else {
        return Err("expected an expression-bodied predicate".into());
    };
    let Expression::Literal(LiteralKind::Boolean(result)) = *f.expression(expression)?.payload()
    else {
        return Err("unproved predicate result".into());
    };
    Ok(Some(GuardedIf {
        condition,
        branch,
        rhs: f.id(right),
        arm: f.id(arm),
        evaluate_when: op == BinaryOperator::LogicalAnd,
        result,
    }))
}
