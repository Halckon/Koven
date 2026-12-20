//! 参考侧只扫描原 AST 表、类型表与源码区间，不运行构图器。按源码读完一个子表达式时
//! 核销一次求值；分支进入两个不同后继分别核销，只有未 return 的路径才能合流或回边。
use super::{Body, Graph, Guard, Kind, Step};
use lang_frontend::{
    ast::ExpressionId,
    parser::{AssignmentOperator, BinaryOperator, Expression, Statement},
    source::Span,
    type_checking::{
        BuiltinType, UnitCallDescriptor, UnitCallReceiverOrigin, UnitCallTarget,
        UnitCallableTarget, UnitExpressionId, UnitTypeKind,
    },
};
use lang_frontend_kernel::input::{BlockId, Edge};
use std::{
    cmp::Reverse,
    collections::{BTreeMap, BTreeSet},
};

enum Event {
    Eval(ExpressionId),
    Null(ExpressionId),
    Branch(Guard),
    OtherArm,
    Join,
    Header,
    BackEdge,
    Return,
}

impl Body<'_> {
    // 支持的表达式都从左到右求值。相同终点先完成内层；相同起点的 receiver 先于 ?. 判别。
    // 调用的 callee 名不是一次值求值，显式 receiver、实参和嵌套调用则各有独立的记录。
    fn source_order(&self) -> Result<Vec<Event>, String> {
        let f = self.facts;
        let indexed = self.indexed_arguments()?;
        let mut events = vec![];
        let mut push = |owner: Span, at: usize, event| {
            events.push(((at, Reverse(owner.start()), owner.end()), event));
        };
        for (_, node) in f
            .ast
            .statements()
            .iter()
            .filter(|(_, n)| self.contains(n.span()))
        {
            let span = node.span();
            match *node.payload() {
                Statement::While { condition, .. } => {
                    push(span, span.start(), Event::Header);
                    push(
                        span,
                        f.expression(condition)?.span().end(),
                        Event::Branch(Guard::Truth(f.id(condition))),
                    );
                    push(span, span.end(), Event::BackEdge);
                }
                Statement::Block { .. }
                | Statement::ControlBody { .. }
                | Statement::Expression { .. }
                | Statement::LocalVariable { .. } => {}
                _ => return Err("unsupported source statement".into()),
            }
        }
        let mut callees = BTreeSet::new();
        for (id, node) in f
            .ast
            .expressions()
            .iter()
            .filter(|(_, n)| self.contains(n.span()))
        {
            if let Expression::Call { callee, .. } = *node.payload() {
                // 限定构造器中的类型名不是运行时接收者。
                if f.typed.construction(f.id(id)).is_some()
                    && !matches!(f.expression(callee)?.payload(), Expression::Name)
                {
                    return Err("unsupported qualified construction".into());
                }
                if !matches!(
                    f.expression(callee)?.payload(),
                    Expression::Name | Expression::Member { safe: false, .. }
                ) {
                    return Err("unsupported source callee".into());
                }
                callees.insert(callee.index());
            }
        }
        for (id, node) in f.ast.expressions().iter() {
            let span = node.span();
            if !self.contains(span) || callees.contains(&id.index()) {
                continue;
            }
            let end = span.end();
            match *node.payload() {
                Expression::If {
                    condition,
                    then_branch,
                    ..
                } => {
                    push(
                        span,
                        f.expression(condition)?.span().end(),
                        Event::Branch(Guard::Truth(f.id(condition))),
                    );
                    push(
                        span,
                        f.statement(then_branch)?.span().end(),
                        Event::OtherArm,
                    );
                    push(span, end, Event::Join);
                }
                Expression::Binary {
                    operator: BinaryOperator::Elvis,
                    left,
                    ..
                } => {
                    let test = f.expression(left)?.span().end();
                    push(span, test, Event::Branch(Guard::NonNull(f.id(left))));
                    push(span, test, Event::OtherArm);
                    push(span, end, Event::Join);
                }
                Expression::Binary {
                    operator: op @ (BinaryOperator::LogicalAnd | BinaryOperator::LogicalOr),
                    left,
                    ..
                } => {
                    let test = f.expression(left)?.span().end();
                    push(span, test, Event::Branch(Guard::Truth(f.id(left))));
                    // 按源码核销真臂再核销假臂。|| 在右侧之前换臂，&& 在右侧之后换臂。
                    let switch = if op == BinaryOperator::LogicalOr {
                        test
                    } else {
                        end
                    };
                    push(span, switch, Event::OtherArm);
                    push(span, end, Event::Join);
                }
                Expression::Member {
                    receiver,
                    safe: true,
                    ..
                } => {
                    if f.typed.call(f.id(id)).is_none() {
                        return Err("unsupported safe field".into());
                    }
                    let ty = f
                        .typed
                        .expression_type(f.id(receiver))
                        .ok_or("missing safe receiver type")?;
                    if let Some(UnitTypeKind::Nullable(_)) = f.typed.types().get(ty) {
                        push(
                            span,
                            f.expression(receiver)?.span().end(),
                            Event::Branch(Guard::NonNull(f.id(receiver))),
                        );
                        push(span, end, Event::Eval(id));
                        push(span, end, Event::OtherArm);
                        push(span, end, Event::Null(id));
                        push(span, end, Event::Join);
                        continue;
                    }
                }
                Expression::Name
                | Expression::This
                | Expression::Literal(_)
                | Expression::String { .. }
                | Expression::Prefix { .. }
                | Expression::Group { .. }
                | Expression::Call { .. }
                | Expression::Member { safe: false, .. }
                | Expression::Return { .. }
                | Expression::Binary {
                    operator: BinaryOperator::Equal | BinaryOperator::NotEqual,
                    ..
                } => {}
                Expression::Index { .. } if indexed.contains_key(&f.id(id)) => {}
                Expression::Assignment {
                    target,
                    operator: AssignmentOperator::Assign,
                    ..
                } if matches!(f.expression(target)?.payload(), Expression::Name) => {}
                _ => return Err("unsupported source expression".into()),
            }
            push(span, end, Event::Eval(id));
            if matches!(node.payload(), Expression::Return { .. }) {
                push(span, end, Event::Return);
            }
        }
        events.sort_by_key(|(key, _)| *key);
        Ok(events.into_iter().map(|(_, event)| event).collect())
    }

    pub(crate) fn verify(&self, graph: &Graph<'_>) -> Result<(), String> {
        let f = self.facts;
        if !graph.typed.is_same_analysis(f.typed)
            || graph.caller != self.signature.target()
            || graph.span != self.span
        {
            return Err("different Phase 2 analysis or callable".into());
        }
        let mut calls = BTreeMap::new();
        for selected in f.typed.calls() {
            let id = selected.expression();
            if id.source_unit() != f.unit || !self.contains(f.expression(id.expression())?.span()) {
                continue;
            }
            if selected.aborts()
                || f.typed.expression_type(id) == Some(f.builtin(BuiltinType::Nothing)?)
                || selected.target() == UnitCallTarget::FunctionValue
            {
                return Err("unsupported source call".into());
            }
            if calls.insert(id, selected).is_some() {
                return Err("duplicate Phase 2 call".into());
            }
        }
        let mut cursor = Cursor {
            graph,
            position: None,
            seen: BTreeSet::new(),
        };
        cursor.enter(graph.entry)?;
        let mut stack = vec![];
        for event in self.source_order()? {
            match event {
                Event::Eval(id)
                    if cursor.position.is_none()
                        && matches!(f.expression(id)?.payload(), Expression::If { .. }) => {}
                Event::Eval(id) => {
                    let step = cursor.next(f.id(id), f.expression(id)?.span())?;
                    self.check_step(step, calls.remove(&step.id))?;
                }
                Event::Null(id) => {
                    let step = cursor.next(f.id(id), f.expression(id)?.span())?;
                    if !matches!(step.kind, Kind::Null) {
                        return Err("getter must be skipped on the null path".into());
                    }
                }
                Event::Branch(guard) => {
                    let Edge::Branch(yes, no) = cursor.exit(Some(guard))? else {
                        return Err("missing branch".into());
                    };
                    stack.push(Pending::OtherArm(no));
                    cursor.enter(yes)?;
                }
                Event::OtherArm => {
                    let Some(Pending::OtherArm(no)) = stack.pop() else {
                        return Err("missing else".into());
                    };
                    stack.push(Pending::Join(cursor.jump()?));
                    cursor.enter(no)?;
                }
                Event::Join => {
                    let Some(Pending::Join(left)) = stack.pop() else {
                        return Err("missing join".into());
                    };
                    let right = cursor.jump()?;
                    if left.is_some() && right.is_some() && left != right {
                        return Err("arms do not join".into());
                    }
                    if let Some(next) = left.or(right) {
                        cursor.enter(next)?;
                    }
                }
                Event::Header => {
                    let header = cursor.jump()?.ok_or("missing loop header")?;
                    stack.push(Pending::Header(header));
                    cursor.enter(header)?;
                }
                Event::BackEdge => {
                    let (Some(Pending::OtherArm(after)), Some(Pending::Header(header))) =
                        (stack.pop(), stack.pop())
                    else {
                        return Err("missing loop test".into());
                    };
                    if cursor.jump()?.is_some_and(|target| target != header) {
                        return Err("backedge does not re-evaluate the loop condition".into());
                    }
                    cursor.enter(after)?;
                }
                Event::Return => cursor.finish()?,
            }
        }
        if cursor.position.is_some() {
            cursor.finish()?;
        }
        if !stack.is_empty() || !calls.is_empty() || cursor.seen.len() != graph.blocks.len() {
            return Err("incomplete control path, missing call or extra block".into());
        }
        Ok(())
    }

    // 候选侧从名称表提取声明名。此处从实际 receiver 的名义类型或所选顶层签名反查，
    // 防止把同名的其他 owner、另一个重载或调用位置当成声明。
    fn target_span(
        &self,
        selected: &UnitCallDescriptor,
        expression: &Expression,
    ) -> Result<Option<Span>, String> {
        let f = self.facts;
        let signatures = f.typed.signatures();
        let signature = match selected.target() {
            UnitCallTarget::External(_) => return Ok(None),
            UnitCallTarget::Declaration(id) => signatures
                .declaration(id)
                .and_then(|s| s.callable())
                .filter(|s| s.target() == UnitCallableTarget::Declaration(id)),
            UnitCallTarget::Symbol(symbol) => {
                let receiver = selected.receiver().ok_or("missing method receiver")?;
                let Some(UnitTypeKind::Nominal { declaration, .. }) =
                    f.typed.types().get(receiver.ty())
                else {
                    return Err("missing nominal receiver".into());
                };
                if let UnitCallReceiverOrigin::ImplicitThis(owner) = receiver.origin()
                    && (owner != *declaration
                        || owner != self.declaration.id()
                        || self.signature.receiver().is_none())
                {
                    return Err("implicit receiver belongs to another class".into());
                }
                signatures
                    .declaration(*declaration)
                    .and_then(|s| s.nominal())
                    .and_then(|class| {
                        class
                            .members()
                            .iter()
                            .find(|m| m.target() == UnitCallableTarget::Symbol(symbol))
                    })
            }
            UnitCallTarget::FunctionValue => return Err("missing static target".into()),
        }
        .ok_or("missing selected callable signature")?;
        if let Expression::Member { receiver, safe, .. } = *expression {
            let source = f.id(receiver);
            let ty = f
                .typed
                .expression_type(source)
                .ok_or("missing property receiver type")?;
            let inner = match f.typed.types().get(ty) {
                Some(UnitTypeKind::Nullable(inner)) if safe => *inner,
                _ => ty,
            };
            let getter = selected.receiver().ok_or("missing property receiver")?;
            if getter.origin() != UnitCallReceiverOrigin::Expression(source)
                || getter.ty() != inner
                || !signature.trusted_extension().is_some_and(|binding| {
                    binding.is_property()
                        && binding.callable() == signature.target()
                        && binding.receiver_mode() == getter.mode()
                        && (!signature.type_parameters().is_empty()
                            || binding.receiver_type() == inner)
                })
            {
                return Err("inconsistent property getter".into());
            }
        }
        Ok(Some(signature.name_span()))
    }

    fn check_step(&self, step: &Step, selected: Option<&UnitCallDescriptor>) -> Result<(), String> {
        let f = self.facts;
        let node = f.expression(step.id.expression())?;
        match (&step.kind, selected, f.typed.construction(step.id)) {
            (Kind::Construct(target), None, Some(ctor)) if ctor.target() == *target => Ok(()),
            (Kind::Eval, None, None) if !matches!(node.payload(), Expression::Call { .. }) => {
                Ok(())
            }
            (Kind::Call(actual), Some(expected), None) => {
                if actual.target != expected.target()
                    || actual.type_arguments != expected.instance().type_arguments()
                    || actual.receiver != expected.receiver()
                    || actual.target_span != self.target_span(expected, node.payload())?
                {
                    return Err(format!(
                        "different call target or receiver at {:?}",
                        step.span
                    ));
                }
                let args = match node.payload() {
                    Expression::Call {
                        callee, arguments, ..
                    } => {
                        let explicit = match f.expression(*callee)?.payload() {
                            Expression::Member { receiver, .. } => Some(f.id(*receiver)),
                            _ => None,
                        };
                        let chosen = match expected.receiver().map(|r| r.origin()) {
                            Some(UnitCallReceiverOrigin::Expression(id)) => Some(id),
                            _ => None,
                        };
                        if chosen != explicit {
                            return Err("receiver does not match source syntax".into());
                        }
                        arguments.as_slice()
                    }
                    Expression::Member { .. } => &[],
                    _ => return Err("missing source call".into()),
                };
                if args.len() != actual.arguments.len() || args.len() != expected.arguments().len()
                {
                    return Err("different argument count".into());
                }
                for (i, arg) in args.iter().enumerate() {
                    let a = &actual.arguments[i];
                    if a.id != f.id(arg.value)
                        || a.span != arg.span
                        || a.selected.argument_index() != i
                        || a.selected != expected.arguments()[i]
                    {
                        return Err(format!("different operand {i} at {:?}", step.span));
                    }
                    // 括号属于实参区间。元素描述符必须指向其中实际求值的下标节点。
                    let inner = f.ungroup(arg.value)?;
                    if let Expression::Index { receiver, index } = *f.expression(inner)?.payload() {
                        let place = a.element.ok_or("missing indexed argument")?;
                        if place.expression() != f.id(inner)
                            || place.receiver() != f.id(receiver)
                            || place.index() != f.id(index)
                            || place.element_type() != a.selected.parameter_type()
                            || !f.typed.element_places().contains(&place)
                        {
                            return Err("different indexed argument".into());
                        }
                    } else if a.element.is_some() {
                        return Err("unexpected indexed argument".into());
                    }
                }
                Ok(())
            }
            _ => Err(format!("unexpected operation at {:?}", step.span)),
        }
    }
}

enum Pending {
    OtherArm(BlockId),
    Join(Option<BlockId>),
    Header(BlockId),
}

// 只沿候选的真实边读取，不假定块编号或路径长度。循环头的再次访问须由回边显式证明。
struct Cursor<'a> {
    graph: &'a Graph<'a>,
    position: Option<(BlockId, usize)>,
    seen: BTreeSet<BlockId>,
}

impl Cursor<'_> {
    fn enter(&mut self, block: BlockId) -> Result<(), String> {
        if block >= self.graph.blocks.len() || !self.seen.insert(block) {
            return Err("invalid or repeated block".into());
        }
        self.position = Some((block, 0));
        Ok(())
    }

    fn next(&mut self, id: UnitExpressionId, span: Span) -> Result<&Step, String> {
        let (block, index) = self.position.as_mut().ok_or("evaluation after return")?;
        let step = self.graph.blocks[*block]
            .steps
            .get(*index)
            .ok_or("missing evaluation")?;
        if step.id != id || step.span != span {
            return Err(format!("evaluation order or span mismatch at {span:?}"));
        }
        *index += 1;
        Ok(step)
    }

    fn exit(&mut self, guard: Option<Guard>) -> Result<Edge, String> {
        let (id, index) = self.position.take().ok_or("missing block")?;
        let block = &self.graph.blocks[id];
        if index != block.steps.len() || block.guard != guard {
            return Err(format!(
                "extra evaluation or wrong branch condition in block {id}"
            ));
        }
        Ok(block.edge)
    }

    fn jump(&mut self) -> Result<Option<BlockId>, String> {
        if self.position.is_none() {
            return Ok(None);
        }
        match self.exit(None)? {
            Edge::Goto(target) => Ok(Some(target)),
            _ => Err("expected unconditional successor".into()),
        }
    }

    fn finish(&mut self) -> Result<(), String> {
        match self.exit(None)? {
            Edge::Return => Ok(()),
            _ => Err("unexpected successor at return".into()),
        }
    }
}
