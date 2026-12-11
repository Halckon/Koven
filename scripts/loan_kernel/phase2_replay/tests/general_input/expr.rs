//! 表达式投影：求值次序上的读取、移交与调用；控制流见 `control`。
use super::{Builder, Val};
use crate::host::bytes;
use koven_offline_kernel::input::{Argument, Edge, Mode, Op, Parameter, Span, TypeClass};
use lang_frontend::{
    ast::ExpressionId,
    name_resolution::UnitReferenceTarget,
    parser::{AssignmentOperator, BinaryOperator, Expression, ParameterModeMarker, StringPart},
    type_checking::{
        CallableResultSource, Copyability, ParameterMode, RcOperationKind, UnitCallReceiverOrigin,
        UnitCallTarget, UnitExpressionId, UnitTypeId,
    },
};

/// 已共享保留的根被后续操作数再次触及：该操作数求值前的块位置与涉及的根。
struct SharedReuse {
    block: usize,
    blocks: usize,
    from: usize,
    roots: Vec<usize>,
}

/// 一个调用操作数：表达式及 Phase 2 选中的传递模式。
/// 由 Phase 2 表达式与模式构造无调用点标记的操作数。
fn operand(value: UnitExpressionId, mode: ParameterMode) -> Operand {
    Operand {
        value: value.expression(),
        mode,
        marker: None,
        receiver: false,
        two_phase: false,
        borrow_argument: None,
    }
}

struct Operand {
    value: ExpressionId,
    mode: ParameterMode,
    /// 调用点显式 `&` 的起点；前端的独占借用诊断从这里开始。
    marker: Option<usize>,
    /// 是否处于用户方法的 receiver 位置；内建容器的 Inout receiver 按 Guide 12 要求可变 place，
    /// 不适用 Guide 08 对普通 class 不可变 handle 的例外。
    receiver: bool,
    /// 是否为方法调用（用户方法或内建操作）的 receiver：Inout 时按 Guide 10 两阶段借用投影。索引赋值
    /// `m[k] = v` 的 receiver 不是方法调用，不适用。
    two_phase: bool,
    /// 无 receiver、指向源码声明的一般调用的实参：外层调用与形参类型。只有这里的借用调用
    /// 结果可作 Borrow 实参投影；内建操作与方法调用中的同类写法前端报 L0163/L0164。
    borrow_argument: Option<(ExpressionId, UnitTypeId)>,
}

impl Builder<'_> {
    /// 名称解析到跟踪槽或借用形参时返回对应来源；其他表达式返回 None。
    pub(super) fn name(&self, expr: ExpressionId) -> Result<Option<Val>, String> {
        let node = self.src.expression(expr)?;
        if matches!(node.payload(), Expression::This) && self.borrowed_receiver {
            // `this` 是 Borrow receiver：MoveOnly 时与 Borrow 形参相同，Copyable 时是普通值。
            let ty = self
                .src
                .typed
                .expression_type(self.src.id(expr))
                .ok_or("general: unresolved receiver type")?;
            return match self.src.typed.copyability(ty) {
                Copyability::MoveOnly => Ok(Some(Val::Borrowed)),
                Copyability::Copyable => Ok(Some(Val::Other)),
                _ => Err("general: unresolved receiver type".into()),
            };
        }
        if !matches!(node.payload(), Expression::Name) {
            return Ok(None);
        }
        let refs = self.src.names.references_at(self.src.unit, node.span());
        let [reference] = refs else {
            return Ok(Some(Val::Other));
        };
        let UnitReferenceTarget::Symbol(symbol) = reference.target() else {
            return Ok(Some(Val::Other));
        };
        if let Some(&(_, local)) = self.symbols.iter().rev().find(|(s, _)| s == symbol) {
            return Ok(Some(Val::Place(local, bytes(node.span()))));
        }
        if let Some(loan) = self.loan_of(symbol) {
            return Ok(Some(Val::Loan(loan, bytes(node.span()))));
        }
        if self.borrowed.contains(symbol) {
            return Ok(Some(Val::Borrowed));
        }
        Ok(Some(Val::Other))
    }

    /// 子树中是否出现跟踪槽或借用形参的名称。只看名称，不判断其用途。
    pub(super) fn touches(&self, expr: ExpressionId) -> Result<bool, String> {
        let span = self.src.expression(expr)?.span();
        for (id, node) in self.src.ast.expressions().iter() {
            let inner = node.span();
            if span.start() <= inner.start()
                && inner.end() <= span.end()
                && matches!(
                    self.name(id)?,
                    Some(Val::Place(..) | Val::Borrowed | Val::Loan(..))
                )
            {
                return Ok(true);
            }
        }
        Ok(false)
    }

    /// 同 `touches`，但不计 Copyable 跟踪槽：对它们的移出是复制（K4），不改变可用性。
    fn touches_moved(&self, expr: ExpressionId) -> Result<bool, String> {
        let span = self.src.expression(expr)?.span();
        for (id, node) in self.src.ast.expressions().iter() {
            let inner = node.span();
            if span.start() <= inner.start()
                && inner.end() <= span.end()
                && match self.name(id)? {
                    Some(Val::Place(local, _)) => {
                        self.types[self.locals[local].ty] != TypeClass::Copyable
                    }
                    Some(Val::Borrowed | Val::Loan(..)) => true,
                    _ => false,
                }
            {
                return Ok(true);
            }
        }
        Ok(false)
    }

    /// 子树中是否有名称引用移动专属类型的符号（不论是否被跟踪）。
    fn names_move_only(&self, expr: ExpressionId) -> Result<bool, String> {
        let span = self.src.expression(expr)?.span();
        for (_, node) in self.src.ast.expressions().iter() {
            let inner = node.span();
            if span.start() <= inner.start()
                && inner.end() <= span.end()
                && matches!(node.payload(), Expression::Name)
            {
                for reference in self.src.names.references_at(self.src.unit, inner) {
                    if let UnitReferenceTarget::Symbol(symbol) = reference.target()
                        && self.move_only(*symbol)?.is_some()
                    {
                        return Ok(true);
                    }
                }
            }
        }
        Ok(false)
    }

    /// 子树中是否出现对给定跟踪槽的名称引用。
    fn mentions(&self, expr: ExpressionId, locals: &[usize]) -> Result<bool, String> {
        let span = self.src.expression(expr)?.span();
        for (id, node) in self.src.ast.expressions().iter() {
            let inner = node.span();
            if span.start() <= inner.start()
                && inner.end() <= span.end()
                && matches!(self.name(id)?, Some(Val::Place(local, _)) if locals.contains(&local))
            {
                return Ok(true);
            }
        }
        Ok(false)
    }

    /// 子树中是否出现 `?` 传播。
    fn propagates(&self, expr: ExpressionId) -> Result<bool, String> {
        let span = self.src.expression(expr)?.span();
        Ok(self.src.ast.expressions().iter().any(|(_, node)| {
            let inner = node.span();
            span.start() <= inner.start()
                && inner.end() <= span.end()
                && matches!(node.payload(), Expression::Propagate { .. })
        }))
    }

    /// 成员与下标链 `a.b[i].c` 的根若是跟踪槽，返回该槽和整个操作数的区间。
    fn member_root(&self, expr: ExpressionId) -> Result<Option<(usize, Span)>, String> {
        let span = bytes(self.src.expression(expr)?.span());
        let mut current = expr;
        loop {
            match self.src.expression(current)?.payload() {
                Expression::Group { expression } => current = *expression,
                Expression::Member { receiver, .. } => current = *receiver,
                // 元素下标同样借用整个容器根；下标表达式若触及跟踪值，求值顺序未建模。
                Expression::Index { receiver, index } => {
                    if self.touches(*index)? {
                        return Err("general: index touches a tracked value".into());
                    }
                    // 下标不逐项投影，其中的跳转会被忽略。
                    if self.has_jump(*index)? {
                        return Err("general: jump inside an index".into());
                    }
                    current = *receiver;
                }
                Expression::Name if current != expr => {
                    return Ok(match self.name(current)? {
                        Some(Val::Place(local, _)) => Some((local, span)),
                        _ => None,
                    });
                }
                _ => return Ok(None),
            }
        }
    }

    /// 被消费的表达式若是成员或元素且自身移动专属，即部分移出，属于范围外。
    pub(super) fn reject_component_move(&self, expr: ExpressionId) -> Result<(), String> {
        let mut current = expr;
        while let Expression::Group { expression } = self.src.expression(current)?.payload() {
            current = *expression;
        }
        // `!!` 与 `?:` 在值位置移出其左操作数；投影只把它们当作读取，触及移动专属的跟踪值时报告
        // 范围外（Copyable 跟踪槽的移出是复制）。
        if matches!(
            self.src.expression(current)?.payload(),
            Expression::NonNullAssert { .. }
                | Expression::Binary {
                    operator: BinaryOperator::Elvis,
                    ..
                }
        ) && self.touches_moved(current)?
        {
            return Err("general: non-null or elvis operand moves a tracked value".into());
        }
        // 不论根是跟踪值还是临时值（调用、构造、控制表达式的结果），前端对移出移动专属字段报
        // L0132、元素报 L0136。
        if self.component(current)? {
            return Err("general: moves a component of a value".into());
        }
        Ok(())
    }

    /// 表达式（括号透明）是否为移动专属的成员或元素。
    fn component(&self, expr: ExpressionId) -> Result<bool, String> {
        let expr = self.ungroup(expr)?;
        if !matches!(
            self.src.expression(expr)?.payload(),
            Expression::Member { .. } | Expression::Index { .. }
        ) {
            return Ok(false);
        }
        let ty = self
            .src
            .typed
            .expression_type(self.src.id(expr))
            .ok_or("general: unresolved component type")?;
        Ok(self.class_of(ty)? != koven_offline_kernel::input::TypeClass::Copyable)
    }

    /// 子树中是否出现 `return`、`break`、`continue` 或 `?` 传播。
    fn has_jump(&self, expr: ExpressionId) -> Result<bool, String> {
        let span = self.src.expression(expr)?.span();
        Ok(self.src.ast.expressions().iter().any(|(_, node)| {
            let inner = node.span();
            span.start() <= inner.start()
                && inner.end() <= span.end()
                && matches!(
                    node.payload(),
                    Expression::Return { .. }
                        | Expression::Break { .. }
                        | Expression::Continue { .. }
                        | Expression::Propagate { .. }
                )
        }))
    }

    /// 未解析调用的被调形状，仅用于归类范围外原因。
    fn callee_kind(&self, callee: ExpressionId) -> Result<&'static str, String> {
        Ok(match self.src.expression(callee)?.payload() {
            Expression::Name => "name",
            Expression::Member { .. } => "member",
            Expression::Call { .. } => "call",
            _ => "other",
        })
    }

    /// 求值后丢弃结果；跟踪槽按读取处理。
    pub(super) fn effects(&mut self, expr: ExpressionId) -> Result<(), String> {
        self.read_expr(expr)
    }

    pub(super) fn read_expr(&mut self, expr: ExpressionId) -> Result<(), String> {
        match self.value(expr)? {
            Val::Place(local, span) => self.read(local, span),
            Val::Loan(loan, span) => self.push(Op::BorrowUse(loan), span),
            Val::Borrowed | Val::Other => {}
        }
        Ok(())
    }

    /// 消费表达式的值：跟踪槽整值移出，借用形参属于范围外。
    pub(super) fn consume(&mut self, expr: ExpressionId) -> Result<(), String> {
        self.reject_component_move(expr)?;
        match self.value(expr)? {
            Val::Place(local, span) => self.push(Op::Move(local), span),
            Val::Borrowed => return Err("general: consumes a borrowed parameter".into()),
            Val::Loan(..) => return Err("general: consumes a borrow local".into()),
            Val::Other => {}
        }
        Ok(())
    }

    /// 按求值次序投影表达式的效果。直接名称不产生效果，由调用方决定读取或移出。
    pub(super) fn value(&mut self, expr: ExpressionId) -> Result<Val, String> {
        if let Some(val) = self.name(expr)? {
            return Ok(val);
        }
        let node = self.src.expression(expr)?;
        let span = bytes(node.span());
        match node.payload() {
            Expression::Name
            | Expression::This
            | Expression::Literal(_)
            | Expression::CallableReference { .. }
            | Expression::SuperMember { .. } => {}
            Expression::Group { expression } => return self.value(*expression),
            Expression::String { parts } => {
                for part in parts.clone() {
                    if let StringPart::Interpolation { expression, .. } = part {
                        self.read_expr(expression)?;
                    }
                }
            }
            Expression::Lambda { move_span, .. } => {
                if move_span.is_some() && self.touches(expr)? {
                    return self.form_move_lambda(expr).map(|()| Val::Other);
                }
                if self.touches(expr)? {
                    return Err("general: lambda captures a tracked value".into());
                }
                self.reject_hidden_borrow_calls(expr)?;
                // lambda 不逐项投影：体内自己的局部或形参若是移动专属值，其所有权错误会被整体跳过。
                if self.names_move_only(expr)? {
                    return Err("general: lambda owns move-only values".into());
                }
                // 可变捕获与同一调用中其他实参的别名冲突未建模；体内有写入的 lambda 一律范围外。
                let span = self.src.expression(expr)?.span();
                if self.src.ast.expressions().iter().any(|(_, node)| {
                    let inner = node.span();
                    span.start() <= inner.start()
                        && inner.end() <= span.end()
                        && matches!(node.payload(), Expression::Assignment { .. })
                }) {
                    return Err("general: lambda writes a captured place".into());
                }
                self.reject_opaque_lambda(expr)?;
            }
            Expression::Prefix { operand, .. } => self.read_expr(*operand)?,
            Expression::NonNullAssert { operand, .. } => {
                // 前端在读取位置（成员 receiver、Borrow 实参、条件）同样把 `!!` 的操作数移出。
                if self.touches_moved(*operand)? {
                    return Err("general: non-null or elvis operand moves a tracked value".into());
                }
                // 被包住的若是移动专属字段或元素（根可以是临时值），即部分移出（L0132、L0136）。
                if self.component(*operand)? {
                    return Err("general: moves a component of a value".into());
                }
                self.read_expr(*operand)?
            }
            // `as` / `as?` 的类型在现行 Guide 中延后，完整流水线以 L0165 拒绝，所有权语义也未定义；
            // 前端单独的所有权分析会把它当作读取而接受，对照没有意义。
            Expression::Cast { .. } => return Err("general: cast (rejected as L0165)".into()),
            Expression::TypeTest { expression, .. } => self.read_expr(*expression)?,
            Expression::Binary {
                left,
                operator,
                right,
                ..
            } => {
                let (left, right, operator) = (*left, *right, *operator);
                if operator == BinaryOperator::Elvis
                    && (self.touches_moved(left)? || self.touches_moved(right)?)
                {
                    // `?:` 即使在读取位置也会移出被选中的臂（前端 L0131），各臂交出的值去向未建模。
                    return Err("general: non-null or elvis operand moves a tracked value".into());
                }
                self.read_expr(left)?;
                if matches!(
                    operator,
                    BinaryOperator::LogicalAnd | BinaryOperator::LogicalOr
                ) {
                    // 右操作数只在部分路径上求值：投影为条件分支，汇合后由内核合流（前端同样按
                    // 路径合流，右操作数中的移动在汇合后是“可能已移动”）。结果是 Boolean，不跟踪。
                    let (evaluated, join) = (self.block(), self.block());
                    self.finish(Edge::Branch(evaluated, join));
                    self.current = evaluated;
                    self.read_expr(right)?;
                    self.finish(Edge::Goto(join));
                    self.current = join;
                } else {
                    self.read_expr(right)?;
                }
            }
            Expression::Member {
                receiver,
                name_span,
                ..
            } => {
                // 直接读取跟踪槽的字段时，前端把诊断标在字段名上；容器与 Map 的内建 `size`
                // 不是字段，诊断标在 receiver 上。
                let (receiver, name_span) = (*receiver, *name_span);
                let id = self.src.id(expr);
                let builtin_size = self.src.typed.map_size(id).is_some()
                    || self.src.typed.container_size(id).is_some();
                match self.name(receiver)? {
                    Some(Val::Place(local, _)) if !builtin_size => {
                        self.read(local, bytes(name_span))
                    }
                    _ => self.read_expr(receiver)?,
                }
            }
            Expression::Index { receiver, index } => {
                let (receiver, index) = (*receiver, *index);
                self.read_expr(receiver)?;
                self.read_expr(index)?;
            }
            Expression::Assignment {
                target,
                operator,
                value,
                ..
            } => {
                let (target, operator, value) = (*target, *operator, *value);
                if let Some(put) = self.src.typed.map_put(self.src.id(target)) {
                    // `map[key] = value` 是 `put(key, value)` 的下标语法糖；事实挂在下标 target 上。
                    if operator != AssignmentOperator::Assign
                        || !matches!(self.src.expression(target)?.payload(),
                            Expression::Index { receiver, index }
                                if *receiver == put.receiver().expression()
                                    && *index == put.key().expression())
                        || value != put.value().expression()
                    {
                        return Err("general: map assignment differs from its put fact".into());
                    }
                    let operands = vec![
                        operand(put.receiver(), ParameterMode::Inout),
                        operand(put.key(), ParameterMode::Value),
                        operand(put.value(), ParameterMode::Value),
                    ];
                    self.call_operands(operands, span)?;
                } else {
                    self.assign(target, operator, value, span)?;
                }
            }
            Expression::Call { .. } => self.call(expr, span)?,
            Expression::Return { .. } | Expression::Break { .. } | Expression::Continue { .. } => {
                return Err("general: jump inside an expression".into());
            }
            Expression::If { .. } | Expression::When { .. } => {
                // 值位置的跳转在外层调用只求值了部分实参时离开，由 `abandon_pending` 取走已求值的
                // own 实参；臂内的 `?` 传播出口仍未建模。
                if self.propagates(expr)? {
                    return Err("general: propagation exit".into());
                }
                // 控制表达式的值若来自借用调用，前端按其用途报 L0163/L0164，投影无法核对。
                self.reject_hidden_borrow_calls(expr)?;
                self.expression_statement(expr)?;
            }
            Expression::Propagate { value, .. } => {
                // 借用结果函数的 Err 出口不经过返回来源证明，未建模。
                if self.borrow_return.is_some() {
                    return Err("general: propagation in a borrowed-result function".into());
                }
                // `?` 消费操作数：跟踪槽被移出（前端 L0131），借用形参与借用局部报告范围外。
                self.consume(*value)?;
                self.propagation_exit();
            }
            Expression::Error => return Err("general: error expression".into()),
        }
        Ok(Val::Other)
    }

    fn assign(
        &mut self,
        target: ExpressionId,
        operator: AssignmentOperator,
        value: ExpressionId,
        span: Span,
    ) -> Result<(), String> {
        self.reject_component_move(value)?;
        let rhs = self.value(value)?;
        match self.name(target)? {
            // Copyable 跟踪槽的赋值与复合赋值都是一次整值写入（K5），可写性由内核判定。
            Some(Val::Place(to, _)) if self.types[self.locals[to].ty] == TypeClass::Copyable => {
                self.write_whole(target, to, rhs, span)?;
            }
            Some(Val::Place(to, _)) => {
                if operator != AssignmentOperator::Assign {
                    return Err("general: compound assignment to a tracked value".into());
                }
                // 内核只替换可变局部，且移交要求同类型；其余情形（前端多报 L0134 或接受可空
                // 目标）报告范围外，而不是交给内核一个非法输入。
                if !self.locals[to].mutable {
                    return Err("general: assigns to an immutable binding".into());
                }
                if let Val::Place(local, _) = rhs
                    && self.locals[local].ty != self.locals[to].ty
                {
                    return Err("general: moves into a local of another type".into());
                }
                match rhs {
                    Val::Place(local, at) => self.push(
                        Op::ReplaceFrom {
                            source: Argument {
                                local,
                                span: at,
                                field: None,
                                receiver: false,
                            },
                            to,
                        },
                        span,
                    ),
                    Val::Borrowed => {
                        return Err("general: assigns from a borrowed parameter".into());
                    }
                    Val::Loan(..) => return Err("general: assigns from a borrow local".into()),
                    Val::Other => self.push(Op::ReplaceFresh(to), span),
                }
            }
            Some(Val::Borrowed) => return Err("general: assigns to a borrowed parameter".into()),
            Some(Val::Loan(..)) => return Err("general: assigns to a borrow local".into()),
            _ => {
                // 跟踪槽的一级字段写入（K5）。
                if self.write_field(target, rhs, span)? {
                    return Ok(());
                }
                // 其余目标（多级字段、元素、移动专属值的成员等）需要的可写性与独占访问检查未建模，
                // 报告范围外。名称目标都是独占位置，已建槽（K5）。
                return Err("general: writes into an untracked place".into());
            }
        }
        Ok(())
    }

    /// 已解析调用或构造：先按源码次序求值非名称实参，再以一次 `CallUnit` 取得各名称实参的权限。
    fn call(&mut self, expr: ExpressionId, span: Span) -> Result<(), String> {
        let Expression::Call {
            callee, arguments, ..
        } = self.src.expression(expr)?.payload()
        else {
            unreachable!("调用方已匹配 Call");
        };
        let (callee, arguments) = (*callee, arguments.clone());
        let id = self.src.id(expr);
        let mut operands = Vec::new();
        if let Some(call) = self.src.typed.call(id) {
            // 借用结果的延续（绑定、交付、成员读取）由前端以 L0163/L0164 限制，根级内核不表达；
            // 只有已证明来源的返回调用与满足前端准入子集的 Borrow 实参可以投影。
            if !matches!(call.result_source(), CallableResultSource::Owned)
                && self.allowed_borrow_call != Some(expr)
            {
                return Err("general: borrowed call result outside a proven return".into());
            }
            if let Some(receiver) = call.receiver() {
                if let UnitCallReceiverOrigin::Expression(receiver_expr) = receiver.origin() {
                    operands.push(Operand {
                        value: receiver_expr.expression(),
                        mode: receiver.mode(),
                        marker: None,
                        receiver: true,
                        two_phase: true,
                        borrow_argument: None,
                    });
                }
            } else if !matches!(self.src.expression(callee)?.payload(), Expression::Name)
                || matches!(self.name(callee)?, Some(Val::Place(..) | Val::Loan(..)))
            {
                // 以名称调用跟踪槽或借用局部中的函数值（`g()`）同样读取它；声明名称不是值。
                self.read_expr(callee)?;
            }
            // 外层调用自身返回借用时，前端不放行其实参中的借用调用（L0164）。
            let free = call.receiver().is_none()
                && matches!(call.result_source(), CallableResultSource::Owned)
                && matches!(
                    call.target(),
                    UnitCallTarget::Declaration(_) | UnitCallTarget::Symbol(_)
                );
            let mut by_argument: Vec<_> = call.arguments().to_vec();
            by_argument.sort_by_key(|binding| binding.argument_index());
            if by_argument.len() != arguments.len() {
                return Err("general: call arguments differ from the selected binding".into());
            }
            for (syntax, binding) in arguments.iter().zip(&by_argument) {
                operands.push(Operand {
                    value: syntax.value,
                    mode: binding.mode(),
                    marker: match syntax.mode_marker {
                        Some(ParameterModeMarker::Inout(marker)) => Some(marker.start()),
                        _ => None,
                    },
                    receiver: false,
                    two_phase: false,
                    borrow_argument: free.then_some((expr, binding.parameter_type())),
                });
            }
        } else if let Some(construction) = self.src.typed.construction(id) {
            let mut ordered: Vec<_> = construction.arguments().to_vec();
            ordered.sort_by_key(|argument| argument.evaluation_index());
            for argument in ordered {
                operands.push(Operand {
                    value: argument.argument().expression(),
                    mode: argument.mode(),
                    marker: None,
                    receiver: false,
                    two_phase: false,
                    borrow_argument: None,
                });
            }
        } else if let Some(found) = self.intrinsic_operands(id, &arguments)? {
            operands = found;
        } else {
            return Err(format!(
                "general: call without a selected target {}",
                self.callee_kind(callee)?
            ));
        }
        self.call_operands(operands, span)
    }

    /// 内建容器、Map、整数、String 与 Rc 操作没有一般调用事实；按 Guide 第 04、12、13 章的参数契约
    /// 给出 receiver 与实参的模式。未覆盖的内建操作返回 None。
    fn intrinsic_operands(
        &self,
        id: UnitExpressionId,
        arguments: &[lang_frontend::parser::CallArgument],
    ) -> Result<Option<Vec<Operand>>, String> {
        use ParameterMode::{Borrow, Inout, Value};
        let typed = self.src.typed;
        let (receiver, rest): (Option<Operand>, Vec<Operand>) =
            if let Some(found) = typed.container_construction(id) {
                if found.parameter_modes().len() != arguments.len() {
                    return Err("general: construction arguments differ from its fact".into());
                }
                let rest = arguments
                    .iter()
                    .zip(found.parameter_modes())
                    .map(|(argument, mode)| Operand {
                        value: argument.value,
                        mode: *mode,
                        marker: None,
                        receiver: false,
                        two_phase: false,
                        borrow_argument: None,
                    })
                    .collect();
                (None, rest)
            } else if typed.map_construction(id).is_some() {
                (None, Vec::new())
            } else if let Some(found) = typed.map_put(id) {
                let rest = vec![operand(found.key(), Value), operand(found.value(), Value)];
                (Some(operand(found.receiver(), Inout)), rest)
            } else if let Some(found) = typed.map_get(id) {
                (
                    Some(operand(found.receiver(), Borrow)),
                    vec![operand(found.key(), Borrow)],
                )
            } else if let Some(found) = typed.map_require_value(id) {
                // Guide 12：`requireValue(key): borrow V from this` 交出借用结果，只在其延续已投影的
                // 位置（借用局部初值）放行；其余延续由前端以 L0163/L0164 限制，报告范围外。
                if self.allowed_borrow_call != Some(found.expression().expression()) {
                    return Err("general: borrowed call result outside a proven return".into());
                }
                (
                    Some(operand(found.receiver(), Borrow)),
                    vec![operand(found.key(), Borrow)],
                )
            } else if let Some(found) = typed.map_contains(id) {
                (
                    Some(operand(found.receiver(), Borrow)),
                    vec![operand(found.key(), Borrow)],
                )
            } else if let Some(found) = typed.map_remove(id) {
                (
                    Some(operand(found.receiver(), Inout)),
                    vec![operand(found.key(), Borrow)],
                )
            } else if let Some(found) = typed.container_append(id) {
                (
                    Some(operand(found.receiver(), Inout)),
                    vec![operand(found.element(), Value)],
                )
            } else if let Some(found) = typed.container_clear(id) {
                (Some(operand(found.receiver(), Inout)), Vec::new())
            } else if let Some(found) = typed.container_remove_at(id) {
                (
                    Some(operand(found.receiver(), Inout)),
                    vec![operand(found.index(), Borrow)],
                )
            } else if let Some(found) = typed.container_remove_last(id) {
                (Some(operand(found.receiver(), Inout)), Vec::new())
            } else if let Some(found) = typed.container_remove_first(id) {
                (Some(operand(found.receiver(), Inout)), Vec::new())
            } else if let Some(found) = typed.container_insert_at(id) {
                let rest = vec![
                    operand(found.index(), Borrow),
                    operand(found.element(), Value),
                ];
                (Some(operand(found.receiver(), Inout)), rest)
            } else if let Some(found) = typed.string_operation(id) {
                if found.result_mode() != Value {
                    return Err("general: string operation without an owned result".into());
                }
                (
                    Some(operand(found.receiver(), found.receiver_mode())),
                    Vec::new(),
                )
            } else if let Some(found) = typed.map_consume(id) {
                // Guide 12：`consume()` 整体移交 owned 本地根，源 binding 之后不可用；形参、
                // 字段、临时值等其他 receiver 由前端拒绝（L0130、L0132），报告范围外。
                let receiver = found.receiver().expression();
                if !matches!(self.name(receiver)?,
                    Some(Val::Place(local, _)) if local >= self.parameters)
                {
                    return Err("general: consume of a receiver other than an owned local".into());
                }
                (Some(operand(found.receiver(), Value)), Vec::new())
            } else if let Some(found) = typed.integer_operation(id) {
                // Guide 04：整数转换与按位取反对 Copyable 整数 receiver 求值一次，按值复制；
                // 字段 receiver 的读取沿用字段名上的诊断位置。
                (Some(operand(found.receiver(), Value)), Vec::new())
            } else if let Some(found) = typed.rc_operation(id) {
                if found.kind() != RcOperationKind::Share {
                    return Err("general: rc operation other than share".into());
                }
                (Some(operand(found.receiver(), Borrow)), Vec::new())
            } else {
                return Ok(None);
            };
        // 实参必须与语法实参逐一按源码顺序对应，不能有被事实遗漏而静默丢弃的实参。
        let syntax: Vec<ExpressionId> = arguments.iter().map(|argument| argument.value).collect();
        let covered: Vec<ExpressionId> = rest.iter().map(|operand| operand.value).collect();
        if syntax != covered
            || arguments
                .iter()
                .any(|argument| argument.mode_marker.is_some())
        {
            return Err("general: intrinsic arguments differ from its fact".into());
        }
        let receiver = receiver.map(|receiver| Operand {
            two_phase: true,
            ..receiver
        });
        Ok(Some(receiver.into_iter().chain(rest).collect()))
    }

    /// 后续操作数求值期间发出的操作对已共享保留的根只能是 Shared 实参；控制流分块或其他访问
    /// （移出、Inout、借用局部建立等）会因求值顺序调换而改变判定，报告范围外。
    fn verify_shared_reuse(&self, check: Option<SharedReuse>) -> Result<(), String> {
        let Some(check) = check else {
            return Ok(());
        };
        let reserved = "general: operand touches a root reserved by the same call";
        // 只扫描当前块；分支块里的访问看不到，所以操作数内部分块一律报告范围外（承重检查）。
        if self.current != check.block || self.blocks.len() != check.blocks {
            return Err(reserved.into());
        }
        for step in &self.blocks[check.block].statements[check.from..] {
            let shared_only = match &step.op {
                // 字段复制（带字段的 Own 实参）也是只读访问。
                Op::CallUnit {
                    callee, arguments, ..
                } => arguments
                    .iter()
                    .zip(&self.callees[*callee])
                    .all(|(argument, parameter)| {
                        !check.roots.contains(&argument.local)
                            || parameter.mode == Mode::Shared
                            || parameter.mode == Mode::Own && argument.field.is_some()
                    }),
                Op::BorrowUse(_) => true,
                // 以下两臂对根的放行与拒绝是防御性的：现有投影在这些操作触及根之前已由其他规则
                // 报告范围外（构造、赋值、lambda），尚无可构造的源码到达这里。
                Op::StorageLive(local)
                | Op::StorageDead(local)
                | Op::Init(local)
                | Op::ReplaceFresh(local)
                | Op::Move(local) => !check.roots.contains(local),
                _ => false,
            };
            if !shared_only {
                return Err(reserved.into());
            }
        }
        Ok(())
    }

    /// 按顺序求值操作数，并把直接引用跟踪槽的操作数汇成一次调用。
    fn call_operands(&mut self, operands: Vec<Operand>, span: Span) -> Result<(), String> {
        self.pending.push((self.loops.len(), Vec::new()));
        let result = self.call_operands_in_frame(operands, span);
        self.pending.pop();
        result
    }

    fn call_operands_in_frame(&mut self, operands: Vec<Operand>, span: Span) -> Result<(), String> {
        let mut parameters: Vec<Parameter> = Vec::new();
        let mut taken: Vec<Argument> = Vec::new();
        let mut shared_check: Option<SharedReuse> = None;
        // 成员折算成整根共享借用的根，以及按字段独占借用的根。两者同在一个根上时，折算会让内核
        // 把前端可证明不重叠的访问（`h.left.peek(&h.right)`）判为冲突；多级字段与字段 receiver
        // 建模前报告范围外。
        let mut folded = Vec::new();
        let mut exclusive_fields = Vec::new();
        // 第一个实参是跟踪槽的 Inout receiver（Guide 10 两阶段）：实参求值期间 Reserved，由内核按
        // 两阶段规则判定；后续操作数对其根的保留检查按 Shared 处理（只读访问先于激活，调换顺序不改变判定）。
        let mut reserved_receiver = false;
        for operand in operands {
            self.verify_shared_reuse(shared_check.take())?;
            // 有捕获的普通 lambda 作 Borrow 实参（闭包捕获 L1）：每个捕获是本次调用的一个操作数。
            if operand.mode == ParameterMode::Borrow
                && let Some(captures) = self.immediate_lambda(operand.value)?
            {
                for (mode, local, at) in captures {
                    parameters.push(Parameter {
                        ty: self.locals[local].ty,
                        mode,
                    });
                    taken.push(Argument {
                        local,
                        span: at,
                        field: None,
                        receiver: false,
                    });
                }
                continue;
            }
            let mode = match operand.mode {
                ParameterMode::Value => Mode::Own,
                ParameterMode::Borrow => Mode::Shared,
                ParameterMode::Inout => Mode::Inout,
            };
            // 跟踪槽的一级字段作为 Borrow 或 Inout 实参：按字段身份交给内核判定重叠（K1），Inout
            // 字段的可写性由内核按字段的可写规则判定（K2）。作为值实参的 Copyable 字段是复制，交给
            // 内核按同一调用中已生效的重叠 Inout 判定（`inown(&c.n, c.m)`）；移动专属字段沿用原有处理。
            // 字段 receiver（`h.p.step()`）首版不投影。
            if !operand.receiver
                && let Some((local, field, mut at)) = self.field_argument(operand.value)?
                && (operand.mode != ParameterMode::Value
                    || self.types[field.field.ty] == TypeClass::Copyable)
            {
                // 独占借用的诊断位于 `&`，与整根实参相同。内建容器的 Inout receiver 没有 `&`：前端
                // 把 L0134 标在 receiver 表达式起点、L0131 标在字段名，按字段是否可写择一。
                if let Some(start) = operand.marker {
                    at.start = start;
                } else if mode == Mode::Inout && !self.field_writable(local, field.access) {
                    at.start = bytes(self.src.expression(operand.value)?.span()).start;
                }
                if mode == Mode::Inout {
                    exclusive_fields.push(local);
                }
                parameters.push(Parameter {
                    ty: field.field.ty,
                    mode,
                });
                taken.push(Argument {
                    local,
                    span: at,
                    field: Some(field),
                    receiver: false,
                });
                continue;
            }
            if operand.mode == ParameterMode::Value {
                self.reject_component_move(operand.value)?;
            } else if operand.mode == ParameterMode::Inout
                && !matches!(self.name(operand.value)?, Some(Val::Place(..)))
            {
                // 跟踪槽以外的独占借用（字段、借用形参、Copyable 值）需要可变性与别名冲突检查，
                // 根级模型未表达。
                return Err("general: exclusive borrow of an untracked place".into());
            } else if let Some((local, at)) = self.member_root(operand.value)? {
                // 字段与下标链不逐项投影，下标中的借用调用须单独排除。
                self.reject_hidden_borrow_calls(operand.value)?;
                // 成员的共享借用投影成根的 Shared 借用：仍要求根可用，并与同一调用中
                // 整根的交付或独占借用冲突。
                parameters.push(Parameter {
                    ty: self.locals[local].ty,
                    mode,
                });
                taken.push(Argument {
                    local,
                    span: at,
                    field: None,
                    receiver: false,
                });
                folded.push(local);
                continue;
            }
            // 前面的名称操作数在调用开始时即被保留，而投影在外层调用之前发出嵌套操作。
            // 后续操作数再触及这些根时求值顺序会被调换。只有前面对该根的保留都是 Shared、且该操作数
            // 对它只作 Shared 实参时（`observe(view(s), view(s))`），调换不改变任何判定，照常投影；
            // 其余报告为范围外。
            if self.name(operand.value)?.is_none() {
                let mut roots = Vec::new();
                // 先查每个被触及的保留的模式，再去重：同一根先 Shared、后 Own/Inout 保留时也要拒绝。
                for (index, (parameter, argument)) in parameters.iter().zip(&taken).enumerate() {
                    if !self.mentions(operand.value, &[argument.local])? {
                        continue;
                    }
                    if parameter.mode != Mode::Shared && !(reserved_receiver && index == 0) {
                        return Err(
                            "general: operand touches a root reserved by the same call".into()
                        );
                    }
                    if !roots.contains(&argument.local) {
                        roots.push(argument.local);
                    }
                }
                if !roots.is_empty() {
                    shared_check = Some(SharedReuse {
                        block: self.current,
                        blocks: self.blocks.len(),
                        from: self.blocks[self.current].statements.len(),
                        roots,
                    });
                }
            }
            if operand.mode == ParameterMode::Borrow
                && let Some((outer, parameter)) = operand.borrow_argument
                && let Some(found) = self.borrow_argument(operand.value, outer, parameter)?
            {
                // 借用调用的结果作为 Borrow 实参：先求值该调用，再把来源根作为本次调用的共享借用
                // 保留到调用结束，与字段实参相同。
                self.allowed_borrow_call = Some(found.call);
                let inner = self.value(operand.value);
                self.allowed_borrow_call = None;
                inner?;
                // 可空转换在实参处复制，借用随即结束（前端 `copies`），外层调用不保留来源。
                if found.copies {
                    continue;
                }
                if let Some(Val::Place(local, at)) = self.name(found.root)? {
                    // 按来源链的一级字段保留，与借用局部、`for` 的持有粒度一致。
                    let field = self.first_field(found.chain)?;
                    parameters.push(Parameter {
                        ty: field.map_or(self.locals[local].ty, |place| place.field.ty),
                        mode,
                    });
                    taken.push(Argument {
                        local,
                        span: at,
                        field,
                        receiver: false,
                    });
                }
                continue;
            }
            match self.value(operand.value)? {
                Val::Place(local, mut at) => {
                    // Guide 08：普通 class 的不可变 handle 可在 owner 可独占时调用 Inout method，
                    // 由内核按根能力判定（K3）；其余 receiver 与显式 `&p` 按整根可变性判定。
                    if operand.two_phase && mode == Mode::Inout {
                        reserved_receiver = true;
                    }
                    let receiver = operand.receiver
                        && mode == Mode::Inout
                        && self.class_handle(operand.value)?;
                    if let Some(start) = operand.marker {
                        at.start = start;
                    }
                    parameters.push(Parameter {
                        ty: self.locals[local].ty,
                        mode,
                    });
                    taken.push(Argument {
                        local,
                        span: at,
                        field: None,
                        receiver,
                    });
                    if mode == Mode::Own
                        && let Some((_, owned)) = self.pending.last_mut()
                    {
                        owned.push(Argument {
                            local,
                            span: at,
                            field: None,
                            receiver: false,
                        });
                    }
                }
                Val::Borrowed if operand.mode == ParameterMode::Value => {
                    return Err("general: consumes a borrowed parameter".into());
                }
                // 借用局部已在整个持有期保留根，作为 Borrow 实参只是一次使用（前端 L0133 另行处理移出）。
                Val::Loan(loan, at) if operand.mode == ParameterMode::Borrow => {
                    self.push(Op::BorrowUse(loan), at);
                }
                Val::Loan(..) => return Err("general: consumes a borrow local".into()),
                Val::Borrowed | Val::Other => {}
            }
        }
        self.verify_shared_reuse(shared_check)?;
        if folded.iter().any(|root| exclusive_fields.contains(root)) {
            return Err("general: folded member and exclusive field on one root".into());
        }
        if !taken.is_empty() {
            self.callees.push(parameters);
            let callee = self.callees.len() - 1;
            self.push(
                Op::CallUnit {
                    callee,
                    arguments: taken,
                    reserved_receiver,
                },
                span,
            );
        }
        Ok(())
    }
}
