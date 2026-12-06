//! 从真实入口选择路径。输出保留原字面量位置，转义由语言本身解释。
use super::{Edge, Replay, Span, bytes, sink};
use crate::{
    field_input::{Source, body, main_output},
    host::{function_in_source, with_source_at},
};
use lang_frontend::{
    ast::ExpressionId,
    parser::{Expression, Statement},
    type_checking::{BuiltinType, StringOperationKind},
};
use std::{collections::BTreeMap, path::Path};

fn label(source: &Source<'_>, value: ExpressionId) -> Result<Span, String> {
    let id = source.id(value);
    let Some(operation) = source.typed.string_operation(id) else {
        return source.literal_text(value);
    };
    let string = source.builtin(BuiltinType::String)?;
    if operation.kind() != StringOperationKind::Clone
        || operation.expression() != id
        || operation.receiver().source_unit() != source.unit
        || operation.receiver_type() != string
        || source.typed.expression_type(operation.receiver()) != Some(string)
    {
        return Err("expected a built-in String clone".into());
    }
    source.literal_text(operation.receiver().expression())
}

// 解构投影已经核对零参工厂的签名。这里再检查实际选中的函数体及返回值的析构体。
fn factory(
    replay: &Replay<'_>,
    expr: ExpressionId,
    prints: &mut Vec<Span>,
) -> Result<Span, String> {
    let source = replay.source();
    let Expression::Call { callee, .. } = source.expression(expr)?.payload() else {
        return Err("expected a factory call".into());
    };
    let (call, decl) = replay.direct_call(expr, *callee)?;
    let [prefix @ .., last] = body(source.ast, decl.root())? else {
        return Err("expected a returned resource".into());
    };
    for &statement in prefix {
        let value = source.print_operand(source.expr_statement(statement)?)?;
        prints.push(source.literal_text(value)?);
    }
    let Expression::Return {
        value: Some(value), ..
    } = source.expression(source.expr_statement(*last)?)?.payload()
    else {
        return Err("expected a final returned construction".into());
    };
    let (ty, literal) = source.resource_constructor(*value, |v| label(&source, v))?;
    if ty != call.return_type() {
        return Err("expected the exact factory result type".into());
    }
    Ok(literal)
}

pub(crate) fn main_literals(text: &str, path: &Path, selected: &str) -> Result<Vec<Span>, String> {
    with_source_at(text, Some(path), |ast, names, typed| {
        let decl = function_in_source(names, ast.source_id(), selected)?;
        let (replay, signature, statements) = Replay::open_decl(ast, names, typed, decl)?;
        let source = replay.source();
        let main = main_output::main_body(&source)?;
        let (edge, routes) = sink::project(&replay, signature, statements, text.len())?;
        let Edge::Branch(yes, no) = edge else {
            return Err("expected a guarded split".into());
        };
        let Statement::LocalDestructuring { initializer, .. } =
            source.statement(statements[0])?.payload()
        else {
            return Err("expected a split".into());
        };
        // initializer_origins 已按 evaluation_index 核对这份实参列表。
        // 工厂按求值顺序打印，析构按构造位置回查，二者都不按字段名排序。
        let mut prefix = Vec::new();
        let mut labels = BTreeMap::new();
        for arg in replay.constructor_arguments(*initializer)? {
            let origin = bytes(source.expression(arg.value)?.span());
            labels.insert(origin, factory(&replay, arg.value, &mut prefix)?);
        }
        let mut branches = BTreeMap::new();
        for (path, events) in routes {
            let guard = match path[1] {
                arm if arm == yes => true,
                arm if arm == no => false,
                _ => return Err("unexpected branch".into()),
            };
            let mut prints = prefix.clone();
            for event in events {
                prints.push(match event {
                    sink::Event::Print(span) => span,
                    sink::Event::Drop { origin, .. } => {
                        *labels.get(&origin).ok_or("missing resource label")?
                    }
                });
            }
            branches.insert(guard, prints);
        }
        let mut output = Vec::new();
        for &statement in source.block(main)? {
            main_output::append(&source, decl.id(), &branches, statement, &mut output)?;
        }
        Ok(output)
    })
}
