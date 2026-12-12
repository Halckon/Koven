//! 表达式投影：求值次序上的读取、移交与调用；控制流见 `control`。
use super::control::Rhs;
use super::{Builder, Val};
use crate::host::bytes;
use koven_offline_kernel::input::{
    Argument, BorrowId, Edge, Mode, Op, Parameter, Root, Span, TypeClass,
};
use lang_frontend::{
    ast::ExpressionId,
    name_resolution::UnitReferenceTarget,
    parser::{AssignmentOperator, BinaryOperator, Expression, ParameterModeMarker, StringPart},
    type_checking::{
        BuiltinType, CallableResultSource, Copyability, ParameterMode, UnitCallReceiverOrigin,
        UnitCallTarget, UnitExpressionId, UnitTypeId,
    },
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
        borrow_argument: None,
    }
}

pub(super) struct Operand {
    pub(super) value: ExpressionId,
    pub(super) mode: ParameterMode,
    /// 调用点显式 `&` 的起点；前端的独占借用诊断从这里开始。
    pub(super) marker: Option<usize>,
    /// 是否处于用户方法的 receiver 位置；内建容器的 Inout receiver 按 Guide 12 要求可变 place，
    /// 不适用 Guide 08 对普通 class 不可变 handle 的例外。
    pub(super) receiver: bool,
    /// 是否为方法调用（用户方法或内建操作）的 receiver：Inout 时按 Guide 10 两阶段借用投影。索引赋值
    /// `m[k] = v` 的 receiver 不是方法调用，不适用。
    pub(super) two_phase: bool,
    /// 无 receiver、指向源码声明的一般调用的实参：外层调用与形参类型。只有这里的借用调用
    /// 结果可作 Borrow 实参投影；内建操作与方法调用中的同类写法前端报 L0163/L0164。
    pub(super) borrow_argument: Option<(ExpressionId, UnitTypeId)>,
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
                    // 下标不逐项投影，其中的跳转与 lambda 体会被忽略。
                    // 语法跳转之外，Nothing 调用与各臂都跳转的控制表达式同样让下标离开（复审）。
                    if self.has_jump(*index)? || self.has_nothing(*index)? {
                        return Err("general: jump inside an index".into());
                    }
                    if self.has_lambda(*index)? {
                        return Err("general: lambda inside an index".into());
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

    /// 表达式子树中是否有 lambda。
    fn has_lambda(&self, expr: ExpressionId) -> Result<bool, String> {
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
        self.reject_deferred_call(expr)?;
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
            Expression::Lambda {
                move_span: Some(_), ..
            } if self.touches(expr)? => return self.form_move_lambda(expr).map(|()| Val::Other),
            Expression::Lambda { .. } => {
                if self.touches(expr)? {
                    return Err("general: lambda captures a tracked value".into());
                }
                self.reject_hidden_borrow_calls(expr)?;
                // 闭包捕获 L3：体作为独立的 callable 单独投影。
                self.project_lambda_body(expr, &[])?;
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
                    // 下标赋值的 receiver 在前端于右值求值之后才检查（`m[1] = return` 接受）。
                    self.call_operands(operands, span, true)?;
                } else if let Some(place) = self.src.typed.element_place(self.src.id(target)) {
                    self.element_assign(place.receiver().expression(), place.index(), value, span)?;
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

    /// 顺序容器元素赋值（含复合赋值），投影为 receiver Inout、index 与右值按值的一次调用。与 Map
    /// 下标赋值不同，前端在右值之前就检查 receiver 的可写性与可用性（`if (c) return else 1` 的
    /// return 路径上对 Borrow 形参仍报 L0134），所以 receiver 不晚检查。右值读取 receiver 的形状落在
    /// 同一调用保留根的闸门内。在下方两道闸门之后，晚检查与早检查给出相同判定（右值总有正常后继，
    /// 该路径上做完整检查）。
    fn element_assign(
        &mut self,
        receiver: ExpressionId,
        index: UnitExpressionId,
        value: ExpressionId,
        span: Span,
    ) -> Result<(), String> {
        // Guide 10 的 mutable place 只含 `var` 与 Inout 根；前端却接受 `val` 局部的元素赋值，规范
        // 未对此作规定，报告范围外而不是交给内核一个更严的判定。Borrow 形参（前端 L0134）照常交给内核。
        if let Some(Val::Place(local, _)) = self.name(receiver)?
            && self.locals[local].root == Root::Owned
            && !self.locals[local].mutable
        {
            return Err("general: element assignment through an immutable binding".into());
        }
        // 字段 receiver（`h.xs[0] = v`）：前端同样放宽 value class 不可变根的可写性，冲突诊断又标在
        // 整个元素 place 的起点，与字段实参的区间规则不同。只投影直接作用于名称的元素赋值。
        if !matches!(
            self.src.expression(self.ungroup(receiver)?)?.payload(),
            Expression::Name
        ) {
            return Err("general: element assignment through a member receiver".into());
        }
        // 前端在右值之前检查 receiver 的可写性与可用性，与存续借用的冲突却在右值之后（Guide 12 的
        // 替换顺序）。右值没有正常后继时（Nothing 类型）赋值不发生、冲突不报告，单次 Inout 无法同时
        // 表达，报告范围外。
        let nothing = self.src.builtin(BuiltinType::Nothing)?;
        if self.src.typed.expression_type(self.src.id(value)) == Some(nothing) {
            return Err("general: element assignment of a diverging value".into());
        }
        // 下标先于右值求值；其中可能离开时（Nothing 子表达式），前端同样不再检查冲突（复审）。
        if self.has_nothing(index.expression())? {
            return Err("general: element assignment with a diverging index".into());
        }
        let plain = |value, mode| Operand {
            value,
            ..operand(index, mode)
        };
        let operands = vec![
            plain(receiver, ParameterMode::Inout),
            plain(index.expression(), ParameterMode::Value),
            plain(value, ParameterMode::Value),
        ];
        self.call_operands(operands, span, false)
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
    pub(super) fn call(&mut self, expr: ExpressionId, span: Span) -> Result<(), String> {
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
    fn call_operands(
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
        // 成员折算成整根共享借用的根，以及按字段独占借用的根。两者同在一个根上时，折算会让内核
        // 把前端可证明不重叠的访问（`h.left.peek(&h.right)`）判为冲突；多级字段与字段 receiver
        // 建模前报告范围外。
        let mut folded = Vec::new();
        // 经字段折算的实参在 `taken` 中的位置：按整根保留会与兄弟字段的访问误冲突，被后续操作数触及时
        // 报告范围外。
        let mut folded_at = Vec::new();
        let mut exclusive_fields = Vec::new();
        // 第一个实参是跟踪槽的 Inout receiver（Guide 10 两阶段）：实参求值期间 Reserved，由内核按
        // 两阶段规则判定；后续操作数对其根的保留检查按 Shared 处理（只读访问先于激活，调换顺序不改变判定）。
        let mut reserved_receiver = false;
        for (index, operand) in operands.into_iter().enumerate() {
            self.release_reserved(std::mem::take(&mut held));
            // 本操作数中的跳转离开时，此前已求值的操作数仍须检查（前端逐个实参求值即检查）。
            if let Some(frame) = self.pending.last_mut() {
                if index == 1 && frame.late_receiver {
                    frame.skip = taken.len();
                }
                frame.parameters.clone_from(&parameters);
                frame.arguments.clone_from(&taken);
                frame.reserved_receiver = reserved_receiver;
            }
            // 本操作数求值期间的隐藏共享借用（见下方 `hold_reserved`）在跳转时先于部分调用结束。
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
                // 根本身的下标（`l[0]`）借元素即保留整个容器，按整根保留是精确的。
                let inner = self.ungroup(operand.value)?;
                let direct = matches!(self.src.expression(inner)?.payload(),
                    Expression::Index { receiver, .. }
                        if matches!(self.src.expression(self.ungroup(*receiver)?)?.payload(), Expression::Name));
                if !direct {
                    folded_at.push(taken.len() - 1);
                }
                continue;
            }
            // 前面的名称操作数在调用开始时即被保留，而投影在外层调用之前发出嵌套操作。前面对该根
            // 的保留都是 Shared（或两阶段 receiver）时，以隐藏共享借用覆盖本操作数的求值（见
            // `reservation`）；Own/Inout 保留之后再触及该根报告范围外。
            if self.name(operand.value)?.is_none() {
                let mut reserved: Vec<Argument> = Vec::new();
                // 先查每个被触及的保留的模式，再去重：同一根先 Shared、后 Own/Inout 保留时也要拒绝。
                for (index, (parameter, argument)) in parameters.iter().zip(&taken).enumerate() {
                    if !self.mentions(operand.value, &[argument.local])? {
                        continue;
                    }
                    if parameter.mode != Mode::Shared && !(reserved_receiver && index == 0)
                        || folded_at.contains(&index)
                    {
                        return Err(
                            "general: operand touches a root reserved by the same call".into()
                        );
                    }
                    // 同一根的重复保留各开一笔共享借用，互不冲突。
                    reserved.push(*argument);
                }
                let at = bytes(self.src.expression(operand.value)?.span());
                held = self.hold_reserved(&reserved, at);
                if let Some(frame) = self.pending.last_mut() {
                    frame.held.clone_from(&held);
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
        self.release_reserved(held);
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
