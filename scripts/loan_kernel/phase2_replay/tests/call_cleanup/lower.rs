//! 只把有资源效果的完整语句放到 B04 已核验的求值块中，拒绝有隐藏效果的控制条件。
use super::Delivery;
use crate::{
    call_graph::{Graph, Guard, Unit},
    cleanup_input::{SourceBlock, from_blocks},
    host::{bytes, message},
    output_host::Source,
};
use lang_frontend::{
    name_resolution::{SymbolKind, UnitSymbolId},
    ownership_checking::UnitDropPoint,
    parser::{Expression, Item, LiteralKind, NameMarker, Statement},
    source::Span as SourceSpan,
    type_checking::{BuiltinType, UnitCallTarget, UnitExpressionId, UnitStatementId},
};
use lang_frontend_kernel::input::{Edge, Input, Op, Span};
use std::collections::BTreeMap;

pub(crate) struct Lowered {
    pub(crate) input: Input,
    pub(super) span: SourceSpan,
    pub(super) roots: Vec<UnitSymbolId>,
    pub(super) origins: BTreeMap<Span, SourceSpan>,
    pub(super) overwrites: BTreeMap<Span, UnitDropPoint>,
    pub(super) exits: Vec<UnitDropPoint>,
    pub(super) iteration: Option<UnitDropPoint>,
    pub(super) branch: Option<UnitExpressionId>,
    pub(super) deliveries: Vec<Delivery>,
}

pub(crate) fn lower(unit: &Unit<'_>, name: &str) -> Result<Lowered, String> {
    let body = unit.function(name)?;
    let graph = body.project()?;
    body.verify(&graph)?;
    let f = body.facts();
    let boolean = f.builtin(BuiltinType::Boolean)?;
    if body.signature().return_type() != f.builtin(BuiltinType::Unit)?
        || body.signature().receiver().is_some()
        || body
            .signature()
            .parameters()
            .iter()
            .any(|p| p.ty() != boolean)
    {
        return Err("B06: requires a Unit block with only Boolean parameters".into());
    }
    let span = body.span();
    let source_len = unit
        .snapshot
        .sources()
        .source_text(span.source_id())
        .map_err(message)?
        .len();
    let (root, _) = f
        .ast
        .statements()
        .iter()
        .find(|(_, node)| node.span() == span && matches!(node.payload(), Statement::Block { .. }))
        .ok_or("B06: expected a block body")?;
    let outer = f.block(root)?;
    let after = |id| UnitDropPoint::AfterStatement(UnitStatementId::new(f.unit, id));
    let mut exits = vec![after(root); graph.blocks.len()];
    let mut blocks = Vec::new();
    let mut location = BTreeMap::new();
    for (index, block) in graph.blocks.iter().enumerate() {
        let at = match block.guard {
            Some(Guard::Truth(id)) => {
                f.named_symbol(id.expression())?;
                bytes(f.expression(id.expression())?.span())
            }
            Some(_) => return Err("B06: unsupported guard".into()),
            None => Span {
                start: span.end(),
                end: span.end(),
            },
        };
        for step in &block.steps {
            location.insert(step.id, index);
        }
        blocks.push(SourceBlock {
            edge: block.edge,
            span: at,
            statements: vec![],
            iteration_end: None,
        });
    }
    let mut iteration = None;
    let mut branch = None;
    let mut selected = BTreeMap::new();
    let mut origins = BTreeMap::new();
    let mut overwrites = BTreeMap::new();
    let mut locals = BTreeMap::new();
    let pure_boolean = |expr| -> Result<bool, String> {
        Ok(f.typed.expression_type(f.id(expr)) == Some(boolean)
            && matches!(
                f.expression(expr)?.payload(),
                Expression::Name | Expression::Literal(LiteralKind::Boolean(_))
            ))
    };
    for (id, node) in f.ast.statements().iter() {
        if node.span().start() < span.start() || node.span().end() > span.end() {
            continue;
        }
        let site = bytes(node.span());
        let effect = match *node.payload() {
            Statement::Block { .. } | Statement::ControlBody { .. } => continue,
            Statement::While {
                condition, body, ..
            } if outer.contains(&id) => {
                let header = location[&f.id(condition)];
                let Edge::Branch(round, _) = blocks[header].edge else {
                    return Err("B06: missing while guard".into());
                };
                if graph.blocks.len() != 4
                    || !matches!(blocks[round].edge, Edge::Goto(next) if next == header)
                {
                    return Err("B06: requires a single straight loop body".into());
                }
                let extent = bytes(f.statement(body)?.span());
                blocks[round].span = extent;
                blocks[round].iteration_end = Some(extent);
                iteration = Some(body);
                continue;
            }
            Statement::LocalVariable { declaration } => {
                let Item::Variable {
                    name: NameMarker::Present(name),
                    initializer,
                    ..
                } = *f.item(declaration)?
                else {
                    return Err("B06: requires a named local".into());
                };
                if pure_boolean(initializer)? {
                    continue;
                }
                if f.typed.construction(f.id(initializer)).is_none() {
                    return Err("B06: requires a directly constructed local".into());
                }
                locals.insert(site, f.symbol_at(name, SymbolKind::Variable)?);
                origins.insert(site, name);
                initializer
            }
            Statement::Expression { expression } => {
                match *f.expression(expression)?.payload() {
                    Expression::If { .. } if outer.contains(&id) && branch.is_none() => {
                        branch = Some(f.id(expression));
                        continue;
                    }
                    Expression::Return { value: None, .. } => {
                        let block = location[&f.id(expression)];
                        exits[block] = UnitDropPoint::ControlTransfer(f.id(expression));
                        blocks[block].span = site;
                        continue;
                    }
                    Expression::Assignment { target, value, .. } => {
                        if pure_boolean(target)? && pure_boolean(value)? {
                            continue;
                        }
                        if !matches!(f.expression(value)?.payload(), Expression::Call { arguments, .. }
                            if arguments.is_empty() || f.typed.construction(f.id(value)).is_some())
                        {
                            return Err("B06: only fresh replacements are supported".into());
                        }
                        overwrites.insert(site, UnitDropPoint::AfterExpression(f.id(value)));
                        origins.insert(site, f.expression(expression)?.span());
                    }
                    Expression::Call { .. } => {}
                    _ => return Err("B06: unsupported expression".into()),
                }
                expression
            }
            _ => return Err("B06: unsupported statement".into()),
        };
        selected.insert(f.id(effect), id);
    }
    // 语句所在的执行块和同块次序只来自核验过的求值图。
    for (block, source) in graph.blocks.iter().zip(&mut blocks) {
        for step in &block.steps {
            if let Some(id) = selected.remove(&step.id) {
                if matches!(f.statement(id)?.payload(), Statement::LocalVariable { .. })
                    && !outer.contains(&id)
                    && !iteration
                        .map(|scope| f.block(scope))
                        .transpose()?
                        .is_some_and(|ids| ids.contains(&id))
                {
                    return Err("B06: unsupported nested owner".into());
                }
                source.statements.push(id);
            }
        }
    }
    if !selected.is_empty() {
        return Err("B06: missing statement evaluation".into());
    }
    let input = from_blocks(f, source_len, blocks)?;
    let (roots, deliveries) = resolve_bindings(f, &graph, &input, &locals)?;
    Ok(Lowered {
        input,
        span,
        roots,
        origins,
        overwrites,
        exits,
        iteration: iteration.map(after),
        branch,
        deliveries,
    })
}

/// 按槽还原具名 owner，并把每次交付绑定到本轮选中的声明和实参。
fn resolve_bindings(
    f: &Source<'_>,
    graph: &Graph<'_>,
    input: &Input,
    locals: &BTreeMap<Span, UnitSymbolId>,
) -> Result<(Vec<UnitSymbolId>, Vec<Delivery>), String> {
    let mut roots = Vec::new();
    let mut deliveries = Vec::new();
    for (index, block) in input.blocks.iter().enumerate() {
        for statement in &block.statements {
            match &statement.op {
                Op::Init(slot) if *slot == roots.len() => {
                    roots.push(*locals.get(&statement.span).ok_or("B06: unknown local")?)
                }
                Op::CallUnit { arguments, .. } => {
                    let step = graph.blocks[index]
                        .steps
                        .iter()
                        .find(|s| bytes(s.span) == statement.span)
                        .ok_or("B06: missing call in verified graph")?;
                    let (call, arg) = f.unary_call(step.id.expression())?;
                    let UnitCallTarget::Declaration(target) = call.target() else {
                        return Err("B06: expected a direct sink".into());
                    };
                    let signature = f
                        .typed
                        .signatures()
                        .declaration(target)
                        .and_then(|s| s.callable())
                        .ok_or("B06: missing selected signature")?;
                    let root = f.named_symbol(arg)?;
                    if roots.get(arguments[0].local) != Some(&root) {
                        return Err("B06: argument slot differs from its source root".into());
                    }
                    deliveries.push(Delivery {
                        call: step.id,
                        argument: f.id(arg),
                        root,
                        span: f.expression(arg)?.span(),
                        formal: signature.parameters()[call.arguments()[0].parameter_index()]
                            .span(),
                    });
                }
                Op::StorageLive(_) | Op::StorageDead(_) | Op::ReplaceFresh(_) => {}
                _ => return Err("B06: unsupported ownership effect".into()),
            }
        }
    }
    if roots.is_empty() || roots.len() != input.locals.len() {
        return Err("B06: missing lexical roots".into());
    }
    Ok((roots, deliveries))
}
