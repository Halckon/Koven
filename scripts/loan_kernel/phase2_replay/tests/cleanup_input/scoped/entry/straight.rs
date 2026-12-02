//! 重放入口直接调用的同文件零参数 Unit 函数。
use super::super::super::{Block, Edge, Slots, normal_statements};
use super::Outputs;
use super::{Source, Span, zero_arg_unit_body};
use lang_frontend::{
    ast::ExpressionId,
    name_resolution::SymbolKind,
    parser::Expression,
    type_checking::{BuiltinType, CallableResultSource, UnitCallTarget},
};

/// 核实实际选中的零参数调用，逐条投影调用方的根槽和唯一返回边界。
pub(super) fn output(
    facts: &Source<'_>,
    expr: ExpressionId,
    source_len: usize,
) -> Result<Vec<Span>, String> {
    let Expression::Call {
        callee,
        type_arguments,
        arguments,
        ..
    } = facts.expression(expr)?.payload()
    else {
        return Err("expected a direct call".into());
    };
    let call = facts
        .typed
        .call(facts.id(expr))
        .ok_or("missing selected call")?;
    let UnitCallTarget::Declaration(id) = call.target() else {
        return Err("expected a source function".into());
    };
    if !matches!(facts.expression(*callee)?.payload(), Expression::Name)
        || !arguments.is_empty()
        || !type_arguments.is_empty()
        || !call.arguments().is_empty()
        || !call.instance().type_arguments().is_empty()
        || call.receiver().is_some()
        || call.aborts()
        || call.return_type() != facts.builtin(BuiltinType::Unit)?
        || call.result_source() != CallableResultSource::Owned
        || facts.typed.expression_type(facts.id(expr)) != Some(call.return_type())
    {
        return Err("expected a direct synchronous zero-argument Unit call".into());
    }
    let decl = facts
        .names
        .index()
        .declarations()
        .get(id.index())
        .filter(|d| {
            d.id() == id && d.source_unit() == facts.unit && d.kind() == SymbolKind::Function
        })
        .ok_or("expected a top-level function in the same source")?;
    let signature = facts
        .typed
        .signatures()
        .declaration(id)
        .and_then(|d| d.callable())
        .ok_or("missing callable signature")?;
    let body = zero_arg_unit_body(facts, decl, signature)?;
    let mut slots = Slots::default();
    let mut steps = Vec::new();
    let mut outputs = Outputs::default();
    let (statements, exit) = normal_statements(facts, body)?;
    for &statement in statements {
        facts.project_statement(statement, true, &mut slots, 0, &mut steps, &mut outputs)?;
    }
    let block = Block {
        statements: steps,
        edge: Edge::Return,
        span: exit,
    };
    outputs.straight(&slots.into_input(source_len, vec![block]))
}
