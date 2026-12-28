// SPEC-1471：使用同轮声明和 AST 确定静态位置，不从路径重放结果或前端析构表反推期望。
use super::*;
use UnitDropPoint::{AfterExpression, AfterStatement, CallReturn, ControlTransfer};
use UnitDropTarget::{Named, Temporary};
use lang_frontend::name_resolution::SymbolKind;

pub(super) type Row = (UnitDropPoint, UnitDropTarget, Span);

pub(super) fn expected(
    unit: &call_graph::Unit<'_>,
    source: &str,
    early: Option<&str>,
    deliver: bool,
) -> Result<Vec<Row>, String> {
    let body = unit.function("replace")?;
    let consume = unit.function("consume")?;
    let f = body.facts();
    let name = |text: &str| {
        let start = source.find(text).ok_or("missing declaration")?;
        unit.snapshot
            .sources()
            .span(f.ast.source_id(), start, start + text.len())
            .map_err(host::message)
    };
    let expression = |text: &str| {
        f.ast
            .expressions()
            .iter()
            .find(|(_, e)| {
                let s = e.span();
                &source[s.start()..s.end()] == text
            })
            .ok_or("missing K04 expression")
    };

    let item = consume.signature().parameters()[0]
        .symbol()
        .ok_or("missing own parameter")?;
    let old = name("current")?;
    let other = name("sibling")?;
    let current = Named(f.symbol_at(old, SymbolKind::Variable)?);
    let sibling = Named(f.symbol_at(other, SymbolKind::Variable)?);
    let rhs = expression(r#"Resource("overwritten")"#)?.0;
    let overwritten = expression(OVERWRITE)?.1.span();
    let reinitialized = expression(REINIT)?.1.span();

    // 同一张表还包含打印字面量的临时量，保留它们在具名析构之间的位置。
    let print = |text: &str| -> Result<Row, String> {
        let (arg, node) = expression(&format!(r#""{text}""#))?;
        let (call, _) = expression(&format!(r#"println("{text}")"#))?;
        Ok((CallReturn(f.id(call)), Temporary(f.id(arg)), node.span()))
    };
    let mut rows = vec![
        print("consume")?,
        (
            AfterStatement(consume.block_id()?),
            Named(item),
            name("item")?,
        ),
        (AfterExpression(f.id(rhs)), current, old),
    ];
    if let Some(assignment) = early {
        let exit = ControlTransfer(f.id(expression("return")?.0));
        rows.push((exit, sibling, other));
        rows.push((exit, current, expression(assignment)?.1.span()));
    }
    if !deliver {
        rows.push(print("join")?);
    }
    let exit = AfterStatement(body.block_id()?);
    rows.push((exit, sibling, other));
    if !deliver {
        // 正常合流按最早静态来源记账，提前返回时只有另一臂可到达函数末尾。
        let origin = if early == Some(OVERWRITE) {
            reinitialized
        } else {
            overwritten
        };
        rows.push((exit, current, origin));
    }
    rows.extend([print("true")?, print("false")?]);
    Ok(rows)
}
