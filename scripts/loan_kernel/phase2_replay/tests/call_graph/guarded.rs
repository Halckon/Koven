//! 从已核验的 B04 图和同轮声明读取短路条件。这里不枚举路径，也不读取所有权事实。
use crate::call_graph::{Body, Graph, Guard};
use lang_frontend::{
    name_resolution::SymbolKind,
    parser::{
        BinaryOperator, Expression, FunctionBody, FunctionForm, Item, LiteralKind, NameMarker,
        Statement, VariableKind,
    },
    type_checking::{BuiltinType, ParameterMode, UnitCallTarget, UnitExpressionId, UnitTypeRefId},
};
use lang_frontend_kernel::input::Edge;

#[derive(Clone, Copy)]
pub(crate) struct GuardedIf {
    /// 短路表达式是第一处延后位置。经局部保存时，if 的条件读取有独立的身份。
    pub(crate) condition: UnitExpressionId,
    pub(crate) test: UnitExpressionId,
    pub(crate) branch: UnitExpressionId,
    pub(crate) rhs: UnitExpressionId,
    pub(crate) arm: UnitExpressionId,
    pub(crate) evaluate_when: bool,
    pub(crate) result: bool,
}

/// 只允许紧邻 if 的局部声明。即使同型，另一个局部或形参也不能替代这里读到的符号。
fn saved_condition(
    body: &Body<'_>,
    branch: UnitExpressionId,
    test: UnitExpressionId,
) -> Result<UnitExpressionId, String> {
    let f = body.facts();
    let statements = f
        .ast
        .statements()
        .iter()
        .find_map(|(_, node)| match node.payload() {
            Statement::Block { elements } if node.span() == body.span() => Some(elements),
            _ => None,
        })
        .ok_or("expected a block caller")?;
    let pair = statements
        .windows(2)
        .find(|pair| f.expr_statement(pair[1]) == Ok(branch.expression()))
        .ok_or("missing the statement before if")?;
    let Statement::LocalVariable { declaration } = *f.statement(pair[0])?.payload() else {
        return Err("expected a saved condition immediately before if".into());
    };
    let Item::Variable {
        name: NameMarker::Present(name),
        kind: VariableKind::Val,
        initializer,
        type_ref,
        ..
    } = *f.item(declaration)?
    else {
        return Err("expected an immutable named condition".into());
    };
    let symbol = f.symbol_at(name, SymbolKind::Variable)?;
    let boolean = f.builtin(BuiltinType::Boolean)?;
    if f.named_symbol(test.expression())? != symbol
        || f.typed.symbol_type(symbol) != Some(boolean)
        || f.typed.expression_type(test) != Some(boolean)
        || type_ref.is_some_and(|ty| {
            f.typed.type_ref_type(UnitTypeRefId::new(f.unit, ty)) != Some(boolean)
        })
    {
        return Err("different saved Boolean binding".into());
    }
    Ok(f.id(initializer))
}

/// 第二个分支只允许直接使用短路结果或读取保存该结果的不可变局部。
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
    let Some(Guard::Truth(test)) = graph.blocks[join].guard else {
        return Err("missing guarded if".into());
    };
    let (branch, arm) = f
        .ast
        .expressions()
        .iter()
        .find_map(|(id, node)| match *node.payload() {
            Expression::If {
                condition,
                then_branch,
                else_branch: None,
                ..
            } if f.id(condition) == test => Some((f.id(id), then_branch)),
            _ => None,
        })
        .ok_or("expected an if with no else")?;
    let condition = if matches!(f.expression(test.expression())?.payload(), Expression::Name) {
        let init = saved_condition(body, branch, test)?;
        if !graph.blocks[join]
            .steps
            .iter()
            .map(|s| s.id)
            .eq([init, test])
        {
            return Err("expected the saved value followed by its condition read".into());
        }
        init
    } else {
        test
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
        test,
        branch,
        rhs: f.id(right),
        arm: f.id(arm),
        evaluate_when: op == BinaryOperator::LogicalAnd,
        result,
    }))
}
