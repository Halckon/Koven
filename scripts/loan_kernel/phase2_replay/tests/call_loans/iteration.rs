//! B05 的单层 while。布尔状态跨回边，词法资源在各轮重新构造。E2 仍按静态调用点核销。
use super::{Body, Bytes, Edge, Effect, Graph, Kind, Root, State, Trace, host, source};
use crate::call_graph::Guard;
use lang_frontend::{
    ast::ExpressionId,
    name_resolution::{SymbolKind, UnitSymbolId},
    parser::{Expression, Item, LiteralKind, NameMarker, Statement, VariableKind},
    type_checking::{BuiltinType, ParameterMode, UnitExpressionId, UnitTypeId},
};
use lang_frontend_kernel::input::BlockId;
use std::collections::{BTreeMap, BTreeSet};

pub(crate) struct Iteration<'a> {
    pub(crate) calls: Trace<'a>,
    pub(crate) sites: BTreeMap<UnitExpressionId, (UnitSymbolId, Bytes, UnitTypeId)>,
    pub(crate) scope: Bytes,
    pub(crate) paths: BTreeSet<Vec<BlockId>>,
}

type Write = (UnitSymbolId, ExpressionId);

/// 按声明和赋值顺序更新布尔变量。不能把有界图上形式合法的边当成源码可达路径。
fn apply(
    body: &Body<'_>,
    writes: &[Write],
    values: &mut BTreeMap<UnitSymbolId, bool>,
) -> Result<(), String> {
    let f = body.facts();
    for &(symbol, value) in writes {
        let next = match *f.expression(value)?.payload() {
            Expression::Literal(LiteralKind::Boolean(b)) => b,
            Expression::Name => *values
                .get(&f.named_symbol(value)?)
                .ok_or("B05: unknown Boolean source")?,
            _ => return Err("B05: expected a direct Boolean value".into()),
        };
        values.insert(symbol, next);
    }
    Ok(())
}

pub(crate) fn reference<'a>(body: &Body<'a>, graph: &Graph<'_>) -> Result<Iteration<'a>, String> {
    body.verify(graph)?;
    let f = body.facts();
    let boolean = f.builtin(BuiltinType::Boolean)?;
    let [first, second] = body.signature().parameters() else {
        return Err("B05: expected two Boolean parameters".into());
    };
    if [first, second]
        .iter()
        .any(|p| p.ty() != boolean || p.mode() == ParameterMode::Inout)
        || body.signature().return_type() != f.builtin(BuiltinType::Unit)?
    {
        return Err("B05: expected a Boolean-controlled Unit caller".into());
    }
    let [prefix @ .., last] = f.block(source::caller_block(body)?)? else {
        return Err("B05: missing loop".into());
    };
    let Statement::While {
        condition,
        body: inner,
        ..
    } = *f.statement(*last)?.payload()
    else {
        return Err("B05: expected a final while".into());
    };
    let Edge::Goto(header) = graph.blocks[graph.entry].edge else {
        return Err("B05: missing loop header".into());
    };
    let Edge::Branch(round, exit) = graph.blocks[header].edge else {
        return Err("B05: missing loop branch".into());
    };
    if graph.blocks.len() != 4
        || graph.blocks[header].guard != Some(Guard::Truth(f.id(condition)))
        || !matches!(graph.blocks[round].edge, Edge::Goto(next) if next == header)
    {
        return Err("B05: expected a single straight loop body".into());
    }
    let mut initial = vec![];
    let mut updates = vec![];
    let mut roots = BTreeMap::new();
    let mut sites = BTreeMap::new();
    for (local, statements) in [(false, prefix), (true, f.block(inner)?)] {
        for &id in statements {
            let node = f.statement(id)?;
            match *node.payload() {
                Statement::LocalVariable { declaration } => {
                    let Item::Variable {
                        name: NameMarker::Present(name),
                        kind,
                        initializer,
                        ..
                    } = *f.item(declaration)?
                    else {
                        return Err("B05: expected a named local".into());
                    };
                    let symbol = f.symbol_at(name, SymbolKind::Variable)?;
                    if !local
                        && kind == VariableKind::Var
                        && f.typed.symbol_type(symbol) == Some(boolean)
                    {
                        initial.push((symbol, initializer));
                        continue;
                    }
                    let (ty, _) = f.resource_constructor(initializer, |v| f.literal_text(v))?;
                    if kind != VariableKind::Val || f.typed.symbol_type(symbol) != Some(ty) {
                        return Err("B05: expected an immutable fresh resource".into());
                    }
                    sites.insert(f.id(initializer), (symbol, host::bytes(node.span()), ty));
                    // 只将本轮的根交给实参绑定。外层资源不随回边重新初始化。
                    if local {
                        roots.insert(
                            symbol,
                            Root {
                                name,
                                init: node.span(),
                                ty,
                                mode: ParameterMode::Value,
                                mutable: false,
                            },
                        );
                    }
                }
                Statement::Expression { expression } if local => {
                    match *f.expression(expression)?.payload() {
                        Expression::Assignment { target, value, .. } => {
                            let key = f.named_symbol(target)?;
                            if !initial.iter().any(|&(symbol, _)| symbol == key) {
                                return Err("B05: unsupported loop assignment".into());
                            }
                            updates.push((key, value));
                        }
                        Expression::Call { .. } => {
                            let (_, argument) = f.unary_call(expression)?;
                            f.named_symbol(argument)?;
                        }
                        _ => return Err("B05: unsupported loop effect".into()),
                    }
                }
                _ => return Err("B05: unsupported loop statement".into()),
            }
        }
    }

    let guard = f.named_symbol(condition)?;
    let a = first.symbol().ok_or("B05: missing first parameter")?;
    let b = second.symbol().ok_or("B05: missing second parameter")?;
    let mut paths = BTreeSet::new();
    for (x, y) in [(false, false), (false, true), (true, false), (true, true)] {
        let mut values = BTreeMap::from([(a, x), (b, y)]);
        apply(body, &initial, &mut values)?;
        let mut path = vec![graph.entry, header];
        let mut visits = 0;
        while *values.get(&guard).ok_or("B05: untracked condition")? {
            if visits == 2 {
                return Err("B05: loop exceeds two visits".into());
            }
            visits += 1;
            path.extend([round, header]);
            apply(body, &updates, &mut values)?;
        }
        path.push(exit);
        paths.insert(path);
    }
    if paths.len() != 3 || sites.len() == roots.len() {
        return Err("B05: expected zero, one and two visits with a retained outer root".into());
    }
    let steps = &graph.blocks[round].steps;
    let operands = source::operands(body, steps, &roots)?;
    let mut calls = BTreeSet::new();
    let mut state = State::default();
    for step in steps {
        if let Kind::Call(call) = &step.kind {
            let [value] = call.arguments.as_slice() else {
                return Err("B05: expected one direct argument".into());
            };
            let arg = operands[&value.id];
            if arg.effect != Effect::Move {
                return Err("B05: expected a whole-root handoff".into());
            }
            calls.insert(step.id);
            state.apply(arg, &roots)?;
        }
    }
    if calls.is_empty() {
        return Err("B05: missing loop handoff".into());
    }
    Ok(Iteration {
        calls: Trace {
            typed: f.typed,
            unit: f.unit,
            return_operand: None,
            roots,
            operands,
            calls,
            events: state.events,
            errors: state.errors,
        },
        sites,
        scope: host::bytes(f.statement(inner)?.span()),
        paths,
    })
}
