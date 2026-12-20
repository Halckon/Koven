//! 表达式投影：求值次序上的读取、移交与调用；控制流见 `control`。
use super::control::Rhs;
use super::element::ElementOperand;
use super::field_arg::BorrowOperand;
use super::source::bytes;
use super::{Builder, Val};
use crate::{
    ast::ExpressionId,
    name_resolution::UnitReferenceTarget,
    parser::{AssignmentOperator, BinaryOperator, Expression, ParameterModeMarker, StringPart},
    type_checking::{
        CallableResultSource, Copyability, ParameterMode, UnitCallReceiverOrigin, UnitCallTarget,
        UnitExpressionId,
    },
};
use lang_frontend_kernel::input::{
    Argument, BorrowId, Edge, Mode, Op, Parameter, Root, Span, TypeClass,
};

/// 一个调用操作数：表达式及 Phase 2 选中的传递模式。
/// 由 Phase 2 表达式与模式构造无调用点标记的操作数。
pub(super) fn operand(value: UnitExpressionId, mode: ParameterMode) -> Operand {
    Operand {
        value: value.expression(),
        mode,
        marker: None,
        receiver: false,
        two_phase: false,
        crosses_thread: false,
        borrow_argument: None,
    }
}

pub(super) struct Operand {
    pub(super) value: ExpressionId,
    pub(super) mode: ParameterMode,
    /// 调用点显式 `&` 的完整区间；前端的独占借用诊断标在 `&` 标记上。
    pub(super) marker: Option<Span>,
    /// 是否处于用户方法的 receiver 位置；内建容器的 Inout receiver 按 Guide 12 要求可变 place，
    /// 不适用 Guide 08 对普通 class 不可变 handle 的例外。
    pub(super) receiver: bool,
    /// 是否为方法调用（用户方法或内建操作）的 receiver：Inout 时按 Guide 10 两阶段借用投影。索引赋值
    /// `m[k] = v` 的 receiver 不是方法调用，不适用。
    pub(super) two_phase: bool,
    /// 只有 Phase 2 选定的跨线程实参才需要检查交付，不能凭 move 语法推断。
    pub(super) crosses_thread: bool,
    /// 同轮证明的可空字段复制，或允许核对内层借用调用来源的普通调用。
    pub(super) borrow_argument: Option<BorrowOperand>,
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

    /// 子树中是否出现对给定跟踪槽的名称引用。
    pub(super) fn mentions(&self, expr: ExpressionId, locals: &[usize]) -> Result<bool, String> {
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

    /// 成员与下标链 `a.b[i].c` 的根若是跟踪槽，返回该槽和整个操作数的区间。
    pub(super) fn member_root(&self, expr: ExpressionId) -> Result<Option<(usize, Span)>, String> {
        let span = bytes(self.src.expression(expr)?.span());
        let mut current = expr;
        loop {
            match self.src.expression(current)?.payload() {
                Expression::Group { expression } => current = *expression,
                Expression::Member { receiver, .. } => current = *receiver,
                Expression::Index { receiver, index } => {
                    self.check_index(*index)?;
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

    /// 子树中是否出现 `return`、`break`、`continue` 或 `?` 传播。
    pub(super) fn has_jump(&self, expr: ExpressionId) -> Result<bool, String> {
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

    /// 表达式子树中是否有 lambda。
    pub(super) fn has_lambda(&self, expr: ExpressionId) -> Result<bool, String> {
        let span = self.src.expression(expr)?.span();
        Ok(self.src.ast.expressions().iter().any(|(_, node)| {
            let inner = node.span();
            span.start() <= inner.start()
                && inner.end() <= span.end()
                && matches!(node.payload(), Expression::Lambda { .. })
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
        if self.reject_component_move(expr)? {
            return Ok(());
        }
        match self.value(expr)? {
            Val::Place(local, span) => self.push(Op::Move(local), span),
            Val::Borrowed => return Err("general: consumes a borrowed parameter".into()),
            Val::Loan(loan, span) => self.consume_loan(loan, expr, span)?,
            Val::Other => {}
        }
        Ok(())
    }

    /// 按求值次序投影表达式的效果。直接名称不产生效果，由调用方决定读取或移出。
    pub(super) fn value(&mut self, expr: ExpressionId) -> Result<Val, String> {
        self.operand_value(expr, None)
    }

    /// 交付点只穿过透明分组。内层其他表达式仍按自身的调用绑定求值。
    fn operand_value(&mut self, expr: ExpressionId, delivery: Option<Span>) -> Result<Val, String> {
        if let Some(val) = self.name(expr)? {
            return Ok(val);
        }
        let node = self.src.expression(expr)?;
        self.reject_deferred_call(expr)?;
        let span = bytes(node.span());
        match node.payload() {
            Expression::Name
            | Expression::This
            | Expression::Literal(_)
            | Expression::CallableReference { .. }
            | Expression::SuperMember { .. } => {}
            Expression::Group { expression } => return self.operand_value(*expression, delivery),
            Expression::String { parts } => {
                for part in parts.clone() {
                    if let StringPart::Interpolation { expression, .. } = part {
                        self.read_expr(expression)?;
                    }
                }
            }
            Expression::Lambda { move_span, .. } => {
                if self.touches(expr)? {
                    if move_span.is_none() {
                        return Err("general: lambda captures a tracked value".into());
                    }
                    self.form_move_lambda(expr)?;
                } else {
                    // 闭包捕获 L3：体作为独立的 callable 单独投影，体内借用调用由体自身校验（SPEC-1035）。
                    self.project_lambda_body(expr, &[])?;
                }
                if move_span.is_some()
                    && let Some(at) = delivery
                {
                    self.thread_captures(expr, at)?;
                }
            }
            Expression::Prefix { operand, .. } => self.read_expr(*operand)?,
            // Guide 09：`!!` 是 Value extraction，读取位置（成员 receiver、Borrow 实参、条件）同样
            // 整体消费操作数；Copyable 跟踪槽的移出是复制。移动专属字段或元素（L0132、L0136）与借用
            // 形参（L0133）不能整体交出，由 `consume` 报告范围外。
            Expression::NonNullAssert { operand, .. } => self.consume(*operand)?,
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
                if operator == BinaryOperator::Elvis {
                    self.elvis(expr, left, right)?;
                    return Ok(Val::Other);
                }
                self.read_expr(left)?;
                let and = operator == BinaryOperator::LogicalAnd;
                let rhs = if and || operator == BinaryOperator::LogicalOr {
                    self.short_circuit_rhs(expr, left, and)?
                } else {
                    Rhs::Always
                };
                if rhs == Rhs::Conditional {
                    // 右操作数只在部分路径上求值：投影为条件分支，汇合后由内核合流（前端同样按
                    // 路径合流，右操作数中的移动在汇合后是“可能已移动”）。结果是 Boolean，不跟踪。
                    let (evaluated, join) = (self.block(), self.block());
                    self.finish(Edge::Branch(evaluated, join));
                    self.current = evaluated;
                    self.read_expr(right)?;
                    self.finish(Edge::Goto(join));
                    self.current = join;
                } else if rhs == Rhs::Always {
                    self.read_expr(right)?;
                } else if self.mentions_closure_hold(right)? {
                    // 不求值的右操作数中提到的闭包局部：前端按实际访问结束持有，宿主按语法提及。
                    return Err("general: skipped operand mentions a closure local".into());
                }
            }
            Expression::Member {
                receiver,
                name_span,
                ..
            } => {
                // 读取跟踪槽的纯字段链时，前端把诊断标在末级字段名上；容器与 Map 的内建 `size`
                // 不是字段，诊断标在 receiver 上。
                let (receiver, name_span) = (*receiver, *name_span);
                let id = self.src.id(expr);
                let builtin_size = self.src.typed.map_size(id).is_some()
                    || self.src.typed.container_size(id).is_some();
                match self.name(self.chain_root(expr)?.unwrap_or(receiver))? {
                    Some(Val::Place(local, _)) if !builtin_size => {
                        self.read(local, bytes(name_span))
                    }
                    _ => self.read_member_receiver(id, receiver)?,
                }
            }
            Expression::Index { receiver, index } => {
                self.read_index(expr, *receiver, *index, span)?;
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
                    // 下标赋值的 receiver 在前端于右值求值之后才检查（`m[1] = return` 接受）。
                    self.call_operands(operands, span, true)?;
                } else if let Some(place) = self.src.typed.element_place(self.src.id(target)) {
                    self.element_assign(target, place, value, span)?;
                } else {
                    self.assign(target, operator, value, span)?;
                }
            }
            // Guide 06：值位置的跳转与 Nothing 调用没有正常后继，按语句级处理（外层调用已求值的
            // own 实参被取走）；此后的求值落在不可达块中。
            Expression::Call { .. } if self.diverges(expr)? => self.expression_statement(expr)?,
            Expression::Call { .. } => self.call(expr, span)?,
            Expression::Return { .. } | Expression::Break { .. } | Expression::Continue { .. } => {
                self.expression_statement(expr)?
            }
            Expression::If { .. } | Expression::When { .. } => {
                // 值位置的跳转与臂内的 `?` 传播出口在外层调用只求值了部分实参时离开，由
                // `abandon_pending` 把已求值的操作数作为部分调用交给内核。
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
        // 携带借用的闭包值赋给局部或字段（字段写入是逃逸，L0137）都不跟踪。
        if self.carries_borrow(value)? || self.hides_borrowed_closure(value)? {
            return Err("general: assigns a borrowed closure".into());
        }
        // 右值求值前的块与 lambda 数：右值跨块或形成 lambda 时，其中的拒绝不在写入所在的块（见
        // `write_field`）。
        let before = (self.current, self.lambdas.len());
        let rejected_component = self.reject_component_move(value)?;
        let rhs = if rejected_component {
            Val::Other
        } else {
            self.value(value)?
        };
        let branched = before != (self.current, self.lambdas.len());
        match self.name(target)? {
            // Copyable 跟踪槽的赋值与复合赋值都是一次整值写入（K5），可写性由内核判定。
            Some(Val::Place(to, _)) if self.types[self.locals[to].ty] == TypeClass::Copyable => {
                self.write_whole(target, to, rhs, span)?;
            }
            Some(Val::Place(to, target_name)) => {
                if operator != AssignmentOperator::Assign {
                    return Err("general: compound assignment to a tracked value".into());
                }
                // 捕获槽直接赋值先移出右值，同块右值无错才经代理发出写入。
                // 代理保留外层可写性，区分 L0134 与 L0135。
                if !self.locals[to].mutable
                    || matches!(self.locals[to].root, Root::Shared | Root::Captured)
                {
                    if matches!(self.locals[to].root, Root::Shared | Root::Captured) {
                        if branched {
                            return Err("general: immutable assign with a branching value".into());
                        }
                        match rhs {
                            Val::Place(local, at) => self.push(Op::Move(local), at),
                            Val::Borrowed => {
                                return Err("general: assigns from a borrowed parameter".into());
                            }
                            Val::Loan(loan, at) => self.consume_loan(loan, value, at)?,
                            Val::Other => {}
                        }
                        let proxy =
                            if self.locals[to].root == Root::Captured && self.locals[to].mutable {
                                self.copyable_capture_proxy()
                            } else {
                                self.copyable_shared_proxy()
                            };
                        self.write_whole(target, proxy, Val::Other, span)?;
                        return Ok(());
                    }
                    return Err("general: assigns to an immutable binding".into());
                }
                // 分量移出已确定失败，不能再用目标位置更早的整根替换掩盖右值首错。
                if rejected_component {
                    return Ok(());
                }
                let mut rhs = rhs;
                if let Val::Place(local, at) = rhs
                    && self.locals[local].ty != self.locals[to].ty
                {
                    self.push(Op::Move(local), at);
                    rhs = Val::Other;
                }
                match rhs {
                    Val::Place(local, at) => self.push(
                        Op::ReplaceFrom {
                            source: Argument {
                                local,
                                span: at,
                                field: None,
                                element: None,
                                receiver: false,
                                name: Some(target_name),
                            },
                            to,
                        },
                        span,
                    ),
                    Val::Borrowed => {
                        return Err("general: assigns from a borrowed parameter".into());
                    }
                    Val::Loan(loan, at) => {
                        self.consume_loan(loan, value, at)?;
                        if self.copyable_expr(value)? {
                            self.push(Op::ReplaceFresh(to), target_name);
                        }
                    }
                    Val::Other => self.replace_fresh(to, value, target_name)?,
                }
            }
            Some(Val::Borrowed) => return Err("general: assigns to a borrowed parameter".into()),
            Some(Val::Loan(..)) => return Err("general: assigns to a borrow local".into()),
            _ => {
                // 跟踪槽的一级字段写入（K5）与多级字段链（SPEC-1015）。
                if self.write_field(target, rhs, branched, span)? {
                    return Ok(());
                }
                if self.write_nested_field(target, rhs, branched, span)? {
                    return Ok(());
                }
                // 其余目标（元素、移动专属值的成员等）需要的可写性与独占访问检查未建模，
                // 报告范围外。名称目标都是独占位置，已建槽（K5）。
                return Err("general: writes into an untracked place".into());
            }
        }
        Ok(())
    }

    /// 已解析调用或构造：先按源码次序求值非名称实参，再以一次 `CallUnit` 取得各名称实参的权限。
    pub(super) fn call(&mut self, expr: ExpressionId, span: Span) -> Result<(), String> {
        let Expression::Call {
            callee, arguments, ..
        } = self.src.expression(expr)?.payload()
        else {
            return Err("general: expected a call expression".into());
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
                        crosses_thread: false,
                        borrow_argument: None,
                    });
                }
            } else if !matches!(self.src.expression(callee)?.payload(), Expression::Name)
                || matches!(self.name(callee)?, Some(Val::Place(..) | Val::Loan(..)))
            {
                // 以名称调用跟踪槽或借用局部中的函数值（`g()`）同样读取它；声明名称不是值。
                self.read_expr(callee)?;
            }
            // 外层调用自身返回借用时，前端不放行其实参中的借用调用（L0164）；`println` 同源码声明一样
            // 接受借用调用实参（前端 `borrow_call_use` 的 `outer.prints_line()`）。
            let free = call.receiver().is_none()
                && matches!(call.result_source(), CallableResultSource::Owned)
                && (matches!(
                    call.target(),
                    UnitCallTarget::Declaration(_) | UnitCallTarget::Symbol(_)
                ) || call.prints_line());
            let mut by_argument: Vec<_> = call.arguments().to_vec();
            by_argument.sort_by_key(|binding| binding.argument_index());
            if by_argument.len() != arguments.len() {
                return Err("general: call arguments differ from the selected binding".into());
            }
            for (syntax, binding) in arguments.iter().zip(&by_argument) {
                // 可空转换可能只复制实参，不能据原 place 假定借用持续到调用结束。
                let converted = self.src.typed.expression_type(self.src.id(syntax.value))
                    != Some(binding.parameter_type());
                if self
                    .return_call_root
                    .is_some_and(|root| root >= self.parameters)
                    && (syntax.mode_marker.is_some() || converted)
                {
                    return Err(super::borrow_return::UNPROVEN_RETURN.into());
                }
                if binding.mode() == ParameterMode::Borrow
                    && converted
                    && self
                        .src
                        .typed
                        .element_place(self.src.id(self.ungroup(syntax.value)?))
                        .is_some()
                {
                    return Err("general: borrowed element requiring a conversion".into());
                }
                operands.push(Operand {
                    value: syntax.value,
                    mode: binding.mode(),
                    marker: match syntax.mode_marker {
                        Some(ParameterModeMarker::Inout(marker)) => Some(bytes(marker)),
                        _ => None,
                    },
                    receiver: false,
                    two_phase: false,
                    crosses_thread: binding.crosses_thread(),
                    // Only the typed, trusted print can join this Map-specific path.
                    // Do not expose unrelated external consumers to borrow_argument.
                    borrow_argument: self.borrow_operand(
                        syntax.value,
                        *binding,
                        (free
                            || (call.prints_line()
                                && self
                                    .src
                                    .typed
                                    .map_require_value(self.src.id(syntax.value))
                                    .is_some()))
                        .then_some(expr),
                    )?,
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
                    crosses_thread: false,
                    borrow_argument: None,
                });
            }
        } else if let Some(found) = self.intrinsic_operands(id, &arguments)? {
            operands = found;
        } else if let Some(reads) = self.unselected_reads(expr)? {
            return reads.into_iter().try_for_each(|read| self.read_expr(read));
        } else {
            return Err(format!(
                "general: call without a selected target {}",
                self.callee_kind(callee)?
            ));
        }
        self.call_operands(operands, span, false)
    }

    /// 按顺序求值操作数，并把直接引用跟踪槽的操作数汇成一次调用。
    /// `late_receiver`：首个操作数（receiver）在全部实参之后才检查，实参中跳转离开时不检查它。
    pub(super) fn call_operands(
        &mut self,
        operands: Vec<Operand>,
        span: Span,
        late_receiver: bool,
    ) -> Result<(), String> {
        self.pending.push(super::PendingCall {
            loops: self.loops.len(),
            span,
            late_receiver,
            skip: 0,
            parameters: Vec::new(),
            arguments: Vec::new(),
            reserved_receiver: false,
            held: Vec::new(),
        });
        let result = self.call_operands_in_frame(operands, span);
        self.pending.pop();
        result
    }

    fn call_operands_in_frame(&mut self, operands: Vec<Operand>, span: Span) -> Result<(), String> {
        let mut parameters: Vec<Parameter> = Vec::new();
        let mut taken: Vec<Argument> = Vec::new();
        let mut held: Vec<BorrowId> = Vec::new();
        // 成员折算成整根共享借用的根，以及按字段或元素独占借用的根。两者同在一个根上时，折算会让内核
        // 把前端可证明不重叠的访问（`h.left.peek(&h.right)`）判为冲突，报告范围外。
        let mut folded = Vec::new();
        // 需要按前缀或整根保留的实参位置，供嵌套求值区分这两种精度。
        let mut folded_at = Vec::new();
        let mut exclusive_projections = Vec::new();
        // 第一个实参是跟踪槽的 Inout receiver（Guide 10 两阶段）：实参求值期间 Reserved，由内核按
        // 两阶段规则判定；后续操作数对其根的保留检查按 Shared 处理（只读访问先于激活，调换顺序不改变判定）。
        let mut reserved_receiver = false;
        // 本帧加入 `shared_only` 的根只在当前操作数求值期间生效；嵌套调用继承外层的约束。
        let guarded = self.shared_only.len();
        for (index, operand) in operands.iter().enumerate() {
            self.release_reserved(std::mem::take(&mut held));
            self.shared_only.truncate(guarded);
            // 本操作数中的跳转离开时，此前已求值的操作数仍须检查（前端逐个实参求值即检查）。
            if let Some(frame) = self.pending.last_mut() {
                if index == 1 && frame.late_receiver {
                    frame.skip = taken.len();
                }
                frame.parameters.clone_from(&parameters);
                frame.arguments.clone_from(&taken);
                frame.reserved_receiver = reserved_receiver;
            }
            let nested = self.last_nested_access(&operands, index)?;
            let operand = nested.as_ref().unwrap_or(operand);
            // 本操作数求值期间的隐藏借用（见下方 `hold_reserved`）在跳转时先于部分调用结束。
            if operand.mode == ParameterMode::Borrow
                && self.immediate_lambda(operand.value, &mut parameters, &mut taken)?
            {
                continue;
            }
            let mode = match operand.mode {
                ParameterMode::Value => Mode::Own,
                ParameterMode::Borrow => Mode::Shared,
                ParameterMode::Inout => Mode::Inout,
            };
            if let Some(element) = self.element_argument(operand, mode)? {
                // 局部来源旁的元素必须是已核对的辅助共享实参。下标求值失败不能
                // 当作成功借用，原有的非元素操作数（如按值复制）仍走下方路径。
                if self
                    .return_call_root
                    .is_some_and(|root| root >= self.parameters)
                    && !(mode == Mode::Shared
                        && self.borrow_return.is_some_and(|c| c.exact_call_arguments)
                        && matches!(element, ElementOperand::Access(_)))
                {
                    return Err(super::borrow_return::UNPROVEN_RETURN.into());
                }
                let ElementOperand::Access(argument) = element else {
                    continue;
                };
                if mode == Mode::Inout {
                    exclusive_projections.push(argument.local);
                }
                parameters.push(Parameter {
                    ty: self.locals[argument.local].ty,
                    mode,
                });
                taken.push(argument);
                continue;
            }
            // 前序实参和持有来源只按可证明的字段粒度判定重叠。
            let inner = self.ungroup(operand.value)?;
            if matches!(operand.borrow_argument, Some(BorrowOperand::NullableField))
                && self.read_nullable_field(inner, &mut parameters, &mut taken)?
            {
                continue;
            }
            if !operand.receiver
                && let Some((local, field, field_name)) =
                    self.prepare_field_operand(inner, mode, &folded_at, &mut held)?
                && (mode != Mode::Own
                    || self.types[field.field.ty] == TypeClass::Copyable
                    || !folded.contains(&local)
                        && (taken.iter().any(|arg| arg.local == local)
                            || self
                                .pending
                                .iter()
                                .flat_map(|frame| &frame.held)
                                .any(|&id| self.loans[id].open && self.loans[id].root == local)))
            {
                // 后续操作数再用此根时，先完成字段复制，避免把复制延后到嵌套调用之后。
                if mode == Mode::Own
                    && self.types[field.field.ty] == TypeClass::Copyable
                    && self.copy_before_reuse(local, &operands[index + 1..])?
                {
                    self.read(local, field_name);
                    continue;
                }
                if mode == Mode::Own
                    && self.types[field.field.ty] != TypeClass::Copyable
                    && self.escape(operand.value, true)?
                {
                    continue;
                }
                // 按值传递只标字段名，借用覆盖完整表达式，显式独占借用标在 &。
                // 不可用通常标在字段名，唯独不可写的隐式 receiver 先报整段的 L0134。
                let writable = self.field_writable(local, field.access);
                let name = (operand.marker.is_some() || mode != Mode::Inout || writable)
                    .then_some(field_name);
                let at = match (operand.marker, mode) {
                    (Some(marker), _) => marker,
                    (None, Mode::Own) => field_name,
                    _ => bytes(self.src.expression(operand.value)?.span()),
                };
                if mode == Mode::Inout && writable && self.mutating_captures.contains(&local) {
                    // mutating 捕获仅允许直接整值赋值，对其字段的独占借用交由不可变捕获代理槽报
                    // IMMUTABLE_CAPTURE（前端 L0135）（SPEC-1040）。
                    let proxy = self.capture_proxy(operand.value)?;
                    parameters.push(Parameter {
                        ty: self.locals[proxy].ty,
                        mode,
                    });
                    taken.push(Argument {
                        local: proxy,
                        span: at,
                        field: None,
                        element: None,
                        receiver: false,
                        name,
                    });
                    continue;
                }
                if mode == Mode::Inout {
                    exclusive_projections.push(local);
                }
                parameters.push(Parameter {
                    ty: field.field.ty,
                    mode,
                });
                taken.push(Argument {
                    local,
                    span: at,
                    field: Some(field),
                    element: None,
                    receiver: false,
                    name,
                });
                continue;
            }
            if operand.mode == ParameterMode::Value {
                if self.escape(operand.value, true)? {
                    continue;
                }
                if self.reject_component_move(operand.value)? {
                    continue;
                }
            } else if operand.mode == ParameterMode::Inout
                && !matches!(self.name(operand.value)?, Some(Val::Place(..)))
            {
                // 带显式 `&` 的借用局部或未跟踪借用绑定投影为不可变 `Root::Shared` 代理槽的
                // Inout 实参，由内核在 `&` 处报 `LOAN_IMMUTABLE`（L0134）（SPEC-1037）。
                if !operand.receiver
                    && let Some((local, at, name)) =
                        self.inout_borrowed_place(operand.value, operand.marker)?
                {
                    parameters.push(Parameter {
                        ty: self.locals[local].ty,
                        mode,
                    });
                    taken.push(Argument {
                        local,
                        span: at,
                        field: None,
                        element: None,
                        receiver: false,
                        name,
                    });
                    continue;
                }
                return Err("general: exclusive borrow of an untracked place".into());
            } else if let Some((local, at)) = self.member_root(operand.value)? {
                // 字段与下标链不逐项投影，下标中的借用调用须单独排除。
                self.reject_hidden_borrow_calls(operand.value)?;
                // 普通共享实参的纯字段链可按第一级保留。借用覆盖整个实参，根不可用仍标在末级名称。
                let prefix = if mode == Mode::Shared
                    && !operand.receiver
                    && self.chain_root(inner)?.is_some()
                {
                    self.first_field(inner)?
                } else {
                    None
                };
                let grouped_name =
                    matches!(self.src.expression(inner)?.payload(), Expression::Name);
                let name = match self.return_call_root {
                    _ if grouped_name => Some(bytes(self.src.expression(inner)?.span())),
                    _ if prefix.is_some() => Some(self.return_read_span(inner)?),
                    Some(_) if self.chain_root(operand.value)?.is_some() => {
                        Some(self.return_read_span(operand.value)?)
                    }
                    // 局部来源返回不能把下标的读取位置或 size 的临时值借用折算为整根。
                    Some(root) if root >= self.parameters => {
                        return Err(super::borrow_return::UNPROVEN_RETURN.into());
                    }
                    _ => None,
                };
                // 直接容器的 size 只在求值时读根，不为后续实参保留整根借用。
                // 先前共享借用允许读取。整根交付或独占访问仍须按原操作数次序处理。
                if let Some(size) = self.src.typed.container_size(self.src.id(inner))
                    && let Some(Val::Place(root, at)) =
                        self.name(self.ungroup(size.receiver().expression())?)?
                    && root == local
                    && taken
                        .iter()
                        .zip(&parameters)
                        .all(|(arg, param)| arg.local != local || param.mode == Mode::Shared)
                {
                    self.read(root, at);
                    continue;
                }
                parameters.push(Parameter {
                    ty: prefix.map_or(self.locals[local].ty, |place| place.field.ty),
                    mode,
                });
                taken.push(Argument {
                    local,
                    span: at,
                    field: prefix,
                    element: None,
                    receiver: false,
                    name,
                });
                // 括号包住的名称本身就是整根，保留完整借用区间，不会丢失字段身份。
                if grouped_name {
                    continue;
                }
                if prefix.is_none() {
                    folded.push(local);
                }
                // 其余直接下标（如 Map 查询）仍沿用原有的整根保留。
                let direct = matches!(self.src.expression(inner)?.payload(),
                    Expression::Index { receiver, .. }
                        if matches!(self.src.expression(self.ungroup(*receiver)?)?.payload(), Expression::Name));
                if !direct || operand.two_phase {
                    folded_at.push((taken.len() - 1, inner));
                }
                continue;
            }
            // 前面的名称操作数在调用开始时即被保留，而投影在外层调用之前发出嵌套操作。前面对该根
            // 的保留都是 Shared（或两阶段 receiver）时，以隐藏借用覆盖本操作数的求值（见
            // `reservation`）；Own/Inout 保留之后再触及该根报告范围外。
            if self.name(operand.value)?.is_none() {
                held = self.hold_reserved(
                    operand.value,
                    &parameters,
                    &taken,
                    &folded_at,
                    reserved_receiver,
                )?;
                if let Some(frame) = self.pending.last_mut() {
                    frame.held.clone_from(&held);
                }
            }
            if operand.mode == ParameterMode::Borrow
                && let Some(BorrowOperand::Call(outer, parameter)) = operand.borrow_argument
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
                if let Some(Val::Place(local, _)) = self.name(found.root)? {
                    // 嵌套求值或多级移出需要借用调用的实际来源路径。
                    let field = self.first_field(found.chain)?;
                    if self.folds_deeper(found.chain, field)? {
                        folded_at.push((taken.len(), found.chain));
                    }
                    parameters.push(Parameter {
                        ty: field.map_or(self.locals[local].ty, |place| place.field.ty),
                        mode,
                    });
                    taken.push(Argument {
                        local,
                        span: bytes(self.src.expression(found.chain)?.span()),
                        field,
                        element: None,
                        receiver: false,
                        name: Some(self.return_read_span(found.chain)?),
                    });
                }
                continue;
            }
            let delivery = if operand.crosses_thread {
                Some(bytes(self.src.expression(operand.value)?.span()))
            } else {
                None
            };
            match self.operand_value(operand.value, delivery)? {
                Val::Place(local, mut at) => {
                    // Guide 08：普通 class 的不可变 handle 可在 owner 可独占时调用 Inout method，
                    // 由内核按根能力判定（K3）；其余 receiver 与显式 `&p` 按整根可变性判定。
                    if operand.two_phase && mode == Mode::Inout {
                        reserved_receiver = true;
                    }
                    let receiver = operand.receiver
                        && mode == Mode::Inout
                        && self.class_handle(operand.value)?;
                    // 带 `&` 的实参：不可用报在名称处（SPEC-0976），不可变与冲突报在 `&`。
                    let name = operand.marker.map(|_| at);
                    if let Some(marker) = operand.marker {
                        at = marker;
                    }
                    let (target_local, target_receiver) = if mode == Mode::Inout
                        && !operand.receiver
                        && self.mutating_captures.contains(&local)
                    {
                        // mutating 捕获仅允许直接整值赋值，对其独占借用交由不可变
                        // 捕获代理槽报 IMMUTABLE_CAPTURE（前端 L0135）（SPEC-1040）。
                        (self.capture_proxy(operand.value)?, false)
                    } else {
                        (local, receiver)
                    };
                    parameters.push(Parameter {
                        ty: self.locals[target_local].ty,
                        mode,
                    });
                    taken.push(Argument {
                        local: target_local,
                        span: at,
                        field: None,
                        element: None,
                        receiver: target_receiver,
                        name,
                    });
                }
                Val::Borrowed if operand.mode == ParameterMode::Value => {
                    return Err("general: consumes a borrowed parameter".into());
                }
                // 借用局部已在整个持有期保留根，作为 Borrow 实参或 Copyable 按值实参只是一次使用。
                Val::Loan(loan, at)
                    if operand.mode == ParameterMode::Borrow
                        || operand.mode == ParameterMode::Value
                            && self.copyable_expr(operand.value)? =>
                {
                    self.push(Op::BorrowUse(loan), at);
                }
                // 移动专属借用局部按值传参：先发出 `BorrowUse` 维持底层 loan 活跃，再经不可变
                // `Root::Shared` 代理槽以 `Mode::Own` 交给内核报 `MOVE_BORROWED`（L0133）（SPEC-1037）。
                Val::Loan(loan, at) if operand.mode == ParameterMode::Value => {
                    self.push(Op::BorrowUse(loan), at);
                    let proxy = self.shared_proxy(operand.value)?;
                    parameters.push(Parameter {
                        ty: self.locals[proxy].ty,
                        mode,
                    });
                    taken.push(Argument {
                        local: proxy,
                        span: at,
                        field: None,
                        element: None,
                        receiver: false,
                        name: None,
                    });
                }
                Val::Loan(..) => return Err("general: consumes a borrow local".into()),
                Val::Borrowed | Val::Other => {}
            }
        }
        self.release_reserved(held);
        self.shared_only.truncate(guarded);
        if folded
            .iter()
            .any(|root| exclusive_projections.contains(root))
        {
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
