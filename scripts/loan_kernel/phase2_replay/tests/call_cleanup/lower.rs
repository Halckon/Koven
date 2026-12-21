//! 按 B04 已核验的求值块放置语句和短路表达式的右侧交付，拒绝有隐藏效果的控制条件。
use super::Delivery;
use crate::{
    call_graph::{Graph, Guard, Kind, Step, Unit},
    cleanup_input::{SourceBlock, SourceEffect, from_blocks},
    host::{bytes, message},
    output_host::Source,
};
use lang_frontend::{
    name_resolution::{DeclarationId, SymbolKind, UnitSymbolId},
    ownership_checking::UnitDropPoint,
    parser::{BinaryOperator, Expression, Item, LiteralKind, NameMarker, Statement, VariableKind},
    source::Span as SourceSpan,
    type_checking::{
        BuiltinType, ParameterMode, UnitCallTarget, UnitExpressionId, UnitStatementId,
    },
};
use lang_frontend_kernel::input::{
    BlockId, Edge, Input, Mode, Op, Root, Span, Statement as Operation, TypeClass,
};
use std::{
    cmp::Reverse,
    collections::{BTreeMap, BTreeSet},
};

pub(crate) struct Lowered<'a> {
    pub(crate) input: Input,
    pub(crate) declarations: Vec<DeclarationId>,
    pub(super) span: SourceSpan,
    pub(super) origins: BTreeMap<Span, SourceSpan>,
    pub(super) overwrites: BTreeMap<Span, UnitDropPoint>,
    pub(super) exits: Vec<UnitDropPoint>,
    pub(super) iteration: Option<UnitDropPoint>,
    pub(super) branch: Option<UnitExpressionId>,
    pub(super) guarded: Option<crate::guarded::GuardedIf>,
    graph: Graph<'a>,
    facts: &'a Source<'a>,
    locals: BTreeMap<UnitExpressionId, (Span, UnitSymbolId, VariableKind)>,
}

/// 保留已核验的 B04 图，供清理候选生成后独立核销。负例可在核销前改写候选。
pub(crate) fn lower<'a>(unit: &'a Unit<'_>, name: &str) -> Result<Lowered<'a>, String> {
    let body = unit.function(name)?;
    let graph = body.project()?;
    body.verify(&graph)?;
    let guarded = crate::guarded::inspect(&body, &graph)?;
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
                if guarded.is_none_or(|g| g.condition != id) {
                    f.named_symbol(id.expression())?;
                }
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
        // 短路条件只略过已核验的那次初始化，不能把后续别名或赋值当成循环控制。
        Ok(guarded.is_none()
            && f.typed.expression_type(f.id(expr)) == Some(boolean)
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
        // 独立表达式与 val 初始化共用同一条短路边。延后位置属于整个表达式，
        // 只有右侧调用所在的求值块获得资源交付。
        let mut short_circuit = |expression| -> Result<bool, String> {
            let Expression::Binary {
                operator: BinaryOperator::LogicalAnd | BinaryOperator::LogicalOr,
                left,
                right,
                ..
            } = *f.expression(expression)?.payload()
            else {
                return Ok(false);
            };
            let [flag] = body.signature().parameters() else {
                return Err("B06: expected one Boolean parameter".into());
            };
            if branch.is_some()
                || !outer.contains(&id)
                || graph.blocks.len() != 4
                || flag.symbol() != Some(f.named_symbol(left)?)
                || graph.blocks[graph.entry].guard != Some(Guard::Truth(f.id(left)))
                || f.typed.expression_type(f.id(expression)) != Some(boolean)
            {
                return Err("B06: expected a direct short-circuit guard".into());
            }
            branch = Some(f.id(expression));
            selected.insert(f.id(right), SourceEffect::BooleanRhs(right));
            Ok(true)
        };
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
                    kind,
                    initializer,
                    ..
                } = *f.item(declaration)?
                else {
                    return Err("B06: requires a named local".into());
                };
                if pure_boolean(initializer)? {
                    continue;
                }
                // 已核验的布尔局部不占资源槽，右侧交付随对应的 if 登记一次。
                if guarded
                    .is_some_and(|g| g.test != g.condition && g.condition == f.id(initializer))
                {
                    continue;
                }
                let symbol = f.symbol_at(name, SymbolKind::Variable)?;
                if kind == VariableKind::Val
                    && f.typed.symbol_type(symbol) == Some(boolean)
                    && short_circuit(initializer)?
                {
                    continue;
                }
                if f.typed.construction(f.id(initializer)).is_none() {
                    return Err("B06: requires a directly constructed local".into());
                }
                locals.insert(f.id(initializer), (site, symbol, kind));
                origins.insert(site, name);
                initializer
            }
            Statement::Expression { expression } => {
                if short_circuit(expression)? {
                    continue;
                }
                match *f.expression(expression)?.payload() {
                    Expression::If { .. } if outer.contains(&id) && branch.is_none() => {
                        branch = Some(if let Some(g) = guarded {
                            if f.id(expression) != g.branch {
                                return Err("B06: different guarded if".into());
                            }
                            selected.insert(g.rhs, SourceEffect::BooleanRhs(g.rhs.expression()));
                            g.condition
                        } else {
                            f.id(expression)
                        });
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
        selected.insert(f.id(effect), SourceEffect::Statement(id));
    }
    // 语句所在的执行块和同块次序只来自核验过的求值图。
    for (block, source) in graph.blocks.iter().zip(&mut blocks) {
        for step in &block.steps {
            if let Some(effect) = selected.remove(&step.id) {
                if let SourceEffect::Statement(id) = effect
                    && matches!(f.statement(id)?.payload(), Statement::LocalVariable { .. })
                    && !outer.contains(&id)
                    && !iteration
                        .map(|scope| f.block(scope))
                        .transpose()?
                        .is_some_and(|ids| ids.contains(&id))
                {
                    return Err("B06: unsupported nested owner".into());
                }
                source.statements.push(effect);
            }
        }
    }
    if !selected.is_empty() {
        return Err("B06: missing statement evaluation".into());
    }
    let (input, declarations) = from_blocks(f, source_len, blocks)?;
    Ok(Lowered {
        input,
        declarations,
        span,
        origins,
        overwrites,
        exits,
        iteration: iteration.map(after),
        branch,
        guarded,
        graph,
        facts: f,
        locals,
    })
}

impl Source<'_> {
    /// 按已核验的求值图定位出口。合流后可以继续打印，只有显式 return 才改变出口位置。
    pub(crate) fn exit_span(&self, graph: &Graph<'_>, block: BlockId) -> Result<Span, String> {
        if let Some(last) = graph.blocks[block].steps.last()
            && matches!(
                self.expression(last.id.expression())?.payload(),
                Expression::Return { value: None, .. }
            )
        {
            return Ok(bytes(last.span));
        }
        let end = graph.span.end();
        Ok(Span { start: end, end })
    }
}

impl Lowered<'_> {
    /// 从 B04 的求值顺序取预期，逐块核销初始化和交付。不能仅从候选的调用反查，
    /// 否则缺失整个调用、同块重排或把一条臂的交付挪到另一条臂都可能被漏掉。
    pub(crate) fn resolve_bindings(&self) -> Result<(Vec<UnitSymbolId>, Vec<Delivery>), String> {
        let input = &self.input;
        if input.entry != self.graph.entry
            || input.blocks.len() != self.graph.blocks.len()
            || input.callees.len() != self.declarations.len()
        {
            return Err("B06: different entry, block count or callee table".into());
        }
        let unit = self.facts.builtin(BuiltinType::Unit)?;
        // 从源码独立定位短路表达式的右侧调用。不能放宽其他声明调用的 Unit 约束。
        let rhs = if let Some(branch) = self.branch
            && let Expression::Binary { right, .. } =
                *self.facts.expression(branch.expression())?.payload()
        {
            Some(self.facts.id(right))
        } else {
            None
        };
        let mut roots = Vec::new();
        let mut types = BTreeMap::new();
        let mut deliveries = Vec::new();
        let mut targets = BTreeSet::new();
        // 沿用 B04 核验过的首个求值点次序，确保入口先登记根，右侧交付先于真臂。
        // 只排序源码块。每块内的候选操作仍须原序核销，空块也不能夹带操作。
        let mut blocks: Vec<_> = self.graph.blocks.iter().enumerate().collect();
        blocks.sort_by_key(|(_, block)| {
            block
                .steps
                .first()
                .map(|s| (s.span.end(), Reverse(s.span.start())))
        });
        for (id, source) in blocks {
            let block = &input.blocks[id];
            let same_edge = match (block.edge, source.edge) {
                (Edge::Return, Edge::Return) => true,
                (Edge::Goto(a), Edge::Goto(b)) => a == b,
                (Edge::Branch(a, b), Edge::Branch(c, d)) => (a, b) == (c, d),
                _ => false,
            };
            if !same_edge {
                return Err("B06: different control edge".into());
            }
            if let Some(Guard::Truth(id)) = source.guard
                && block.span != bytes(self.facts.expression(id.expression())?.span())
            {
                return Err("B06: different guard".into());
            }
            if matches!(source.edge, Edge::Return)
                && block.span != self.facts.exit_span(&self.graph, id)?
            {
                return Err("B06: different return site".into());
            }
            // 字符串打印和返回新资源的工厂没有调用方的整根交付。
            let mut expected = source.steps.iter().filter(|step| match &step.kind {
                Kind::Construct(_) => self.locals.contains_key(&step.id),
                Kind::Eval => self.overwrites.contains_key(&bytes(step.span)),
                Kind::Call(call) => {
                    matches!(call.target, UnitCallTarget::Declaration(_))
                        && (Some(step.id) == rhs
                            || self.facts.typed.expression_type(step.id) == Some(unit))
                }
                Kind::Null => false,
            });
            for statement in &block.statements {
                if matches!(statement.op, Op::StorageLive(_) | Op::StorageDead(_)) {
                    continue;
                }
                let step = expected
                    .next()
                    .ok_or("B06: extra ownership effect in block")?;
                match &statement.op {
                    Op::Init(slot) if *slot == roots.len() => {
                        let &(site, symbol, kind) = self
                            .locals
                            .get(&step.id)
                            .ok_or("B06: different initializer")?;
                        let local = input.locals.get(*slot).ok_or("B06: missing local")?;
                        let ty = self
                            .facts
                            .typed
                            .symbol_type(symbol)
                            .ok_or("B06: missing root type")?;
                        let next = types.len();
                        if site != statement.span
                            || local.mutable != (kind == VariableKind::Var)
                            || (self.guarded.is_some() && kind != VariableKind::Val)
                            || local.root != Root::Owned
                            || local.ty != *types.entry(ty).or_insert(next)
                            || input.types.get(local.ty) != Some(&TypeClass::LexicalResource)
                        {
                            return Err("B06: different lexical root".into());
                        }
                        roots.push(symbol);
                    }
                    Op::CallUnit { callee, .. } => {
                        let result = if Some(step.id) == rhs {
                            BuiltinType::Boolean
                        } else {
                            BuiltinType::Unit
                        };
                        deliveries.push(self.delivery(step, statement, &roots, result)?);
                        targets.insert(self.declarations[*callee]);
                    }
                    Op::ReplaceFresh(slot) => {
                        let Expression::Assignment { target, .. } =
                            *self.facts.expression(step.id.expression())?.payload()
                        else {
                            return Err("B06: expected a replacement".into());
                        };
                        if bytes(step.span) != statement.span
                            || !self.overwrites.contains_key(&statement.span)
                            || roots.get(*slot) != Some(&self.facts.named_symbol(target)?)
                        {
                            return Err("B06: different replacement".into());
                        }
                    }
                    _ => return Err("B06: unsupported ownership effect".into()),
                }
            }
            if expected.next().is_some() {
                return Err("B06: missing ownership effect in block".into());
            }
        }
        if roots.is_empty() || roots.len() != input.locals.len() || roots.len() != self.locals.len()
        {
            return Err("B06: missing lexical roots".into());
        }
        if targets.len() != self.declarations.len() {
            return Err("B06: extra or duplicated callee declaration".into());
        }
        if let Some(g) = self.guarded
            && (roots.len() != 2
                || input.locals.iter().any(|l| l.scoped)
                || !deliveries.iter().map(|d| d.call).eq([g.rhs, g.arm]))
        {
            return Err("B06: expected two immutable roots and two direct handoffs".into());
        }
        Ok((roots, deliveries))
    }

    fn delivery(
        &self,
        step: &Step,
        statement: &Operation,
        roots: &[UnitSymbolId],
        result: BuiltinType,
    ) -> Result<Delivery, String> {
        let Op::CallUnit {
            callee,
            arguments,
            reserved_receiver: false,
        } = &statement.op
        else {
            return Err("B06: expected a direct sink".into());
        };
        let f = self.facts;
        let (call, arg) = f.unary_call_returning(step.id.expression(), result)?;
        let UnitCallTarget::Declaration(target) = call.target() else {
            return Err("B06: expected a direct sink".into());
        };
        if bytes(step.span) != statement.span || self.declarations.get(*callee) != Some(&target) {
            return Err("B06: different call site or declaration".into());
        }
        let signature = f
            .typed
            .signatures()
            .declaration(target)
            .and_then(|s| s.callable())
            .ok_or("B06: missing selected signature")?;
        let [formal] = signature.parameters() else {
            return Err("B06: expected a unary sink".into());
        };
        let root = f.named_symbol(arg)?;
        let span = f.expression(arg)?.span();
        let ([operand], [parameter]) =
            (arguments.as_slice(), self.input.callees[*callee].as_slice())
        else {
            return Err("B06: expected a single argument".into());
        };
        if signature.return_type() != call.return_type()
            || signature.result_source() != call.result_source()
            || signature.receiver().is_some()
            || !signature.type_parameters().is_empty()
            || roots.get(operand.local) != Some(&root)
            || operand.span != bytes(span)
            || operand.field.is_some()
            || operand.element.is_some()
            || operand.receiver
            || operand.name.is_some()
            || formal.mode() != ParameterMode::Value
            || f.typed.symbol_type(root) != Some(formal.ty())
            || parameter.mode != Mode::Own
            || parameter.ty != self.input.locals[operand.local].ty
        {
            return Err("B06: different whole-root argument or signature".into());
        }
        Ok(Delivery {
            call: step.id,
            argument: f.id(arg),
            root,
            span,
            formal: formal.span(),
        })
    }
}

impl<'a> Lowered<'a> {
    /// 在绑定核对前同步重编号，保留两张图各自的边。调用方随后重新验图。
    pub(crate) fn swap_blocks(&mut self, a: BlockId, b: BlockId) -> &Graph<'a> {
        let rename = |id| {
            if id == a {
                b
            } else if id == b {
                a
            } else {
                id
            }
        };
        let edge = |e| match e {
            Edge::Branch(x, y) => Edge::Branch(rename(x), rename(y)),
            Edge::Goto(next) => Edge::Goto(rename(next)),
            Edge::Return => Edge::Return,
        };
        self.graph.entry = rename(self.graph.entry);
        self.input.entry = rename(self.input.entry);
        self.graph.blocks.swap(a, b);
        self.input.blocks.swap(a, b);
        self.exits.swap(a, b);
        for (block, actual) in self.graph.blocks.iter_mut().zip(&mut self.input.blocks) {
            block.edge = edge(block.edge);
            actual.edge = edge(actual.edge);
        }
        &self.graph
    }
}
