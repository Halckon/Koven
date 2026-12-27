//! 控制流投影：`if`/`when` 的建块与臂尾结果（前端 `control_result_usage`）、`?` 的传播出口、
//! `&&`/`||` 右操作数的执行（前端 `short_circuit_plan`），以及跳转离开时取走外层调用中已求值的
//! own 实参。
use super::Builder;
use super::source::bytes;
use super::source::constant_facts;
use crate::{
    ast::{ExpressionId, StatementId},
    parser::{Expression, LiteralKind, WhenCondition, WhenEntry},
    type_checking::{ConstValue, Copyability},
};
use lang_frontend_kernel::input::{
    Argument, BlockId, BorrowId, Edge, LocalId, Mode, Op, Parameter, Span,
};

/// `&&`/`||` 右操作数的执行（前端 `UnitShortCircuitRhs`）。
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Rhs {
    Always,
    Never,
    Conditional,
}

/// 发散调用借用的值不会在返回时释放。记录为图闭合补入的尾部步数，
/// 入口仍可能插入代理槽初始化，不能依赖构建中的绝对语句编号。
pub(super) struct DivergingReturn {
    pub(super) block: BlockId,
    pub(super) synthetic_steps: usize,
    pub(super) held: Vec<LocalId>,
    pub(super) arm_entry: bool,
}

impl Builder<'_> {
    /// `&&`（`and` 为真）或 `||` 的右操作数如何执行，与前端 `short_circuit_plan` 相同：常量单元只看左操作数
    /// （可带括号）是否为 Boolean 常量读取或字面量；基础单元按 typed 的普通 Boolean 结果事实。
    pub(super) fn short_circuit_rhs(
        &self,
        expr: ExpressionId,
        left: ExpressionId,
        and: bool,
    ) -> Result<Rhs, String> {
        let typed = self.src.typed;
        let Some(constants) = constant_facts(typed) else {
            let (yes, no) = typed.ordinary_boolean_outcomes(self.src.id(left));
            let (reaches, skips) = if and { (yes, no) } else { (no, yes) };
            let id = self.src.id(expr);
            return Ok(if !reaches || typed.ordinary_rhs_bypassed(id) {
                Rhs::Never
            } else if !skips
                || typed.ordinary_rhs_required(id)
                || typed.expression_falls_through(id) == Some(false)
            {
                Rhs::Always
            } else {
                Rhs::Conditional
            });
        };
        let mut operand = left;
        let known = loop {
            let id = self.src.id(operand);
            if let Ok(at) = constants
                .uses()
                .binary_search_by_key(&id, |usage| usage.expression())
            {
                break match constants.uses()[at].value() {
                    ConstValue::Boolean(value) => Some(*value),
                    _ => None,
                };
            }
            match self.src.expression(operand)?.payload() {
                Expression::Literal(LiteralKind::Boolean(value)) => break Some(*value),
                Expression::Group { expression } => operand = *expression,
                _ => break None,
            }
        };
        Ok(match known {
            Some(value) if value == and => Rhs::Always,
            Some(_) => Rhs::Never,
            None => Rhs::Conditional,
        })
    }

    /// 常量单元沿用独立短路计划。有 subject 的 `when` 匹配的是比较结果，
    /// 不能用选择器本身的 Boolean 结果决定分支。
    pub(super) fn condition_outcomes(&self, condition: Option<ExpressionId>) -> (bool, bool) {
        let typed = self.src.typed;
        match condition {
            Some(condition) if constant_facts(typed).is_none() => {
                typed.ordinary_boolean_outcomes(self.src.id(condition))
            }
            _ => (true, true),
        }
    }

    /// 条件本身已求值，只连接可能的正常结果。
    fn finish_condition(&mut self, condition: Option<ExpressionId>, yes: BlockId, no: BlockId) {
        match self.condition_outcomes(condition) {
            (true, true) => self.finish(Edge::Branch(yes, no)),
            (true, false) => self.finish(Edge::Goto(yes)),
            (false, true) => self.finish(Edge::Goto(no)),
            // 内层控制流可能保守地留下汇合块，但条件已无正常后继。
            (false, false) => self.finish_return(),
        }
    }

    pub(super) fn while_loop(
        &mut self,
        condition: ExpressionId,
        body: StatementId,
    ) -> Result<(), String> {
        let header = self.block();
        self.finish(Edge::Goto(header));
        self.current = header;
        // 条件每轮都求值，属于循环内。此处不能提前压入循环，条件里的跳转仍指向外层。
        let outer = std::mem::replace(&mut self.enclosing_loop, true);
        let errors = self.return_errors.len();
        let lambdas = self.lambdas.len();
        self.read_expr(condition)?;
        self.enclosing_loop = outer;
        let (can_enter, can_skip) = self.condition_outcomes(Some(condition));
        if !can_enter {
            // 与前端 while 一致，保留求值条件后实际留下的路径。
            return Ok(());
        }
        // 条件中的来源错误和闭包体错误都阻止本循环的回边检查。投影完成后
        // 统一按实际可达性过滤，闭包的循环头仍按由内向外排列。
        for error in &mut self.return_errors[errors..] {
            error.loops.push(header);
        }
        for (_, lambda) in &mut self.lambdas[lambdas..] {
            lambda
                .loops
                .insert(lambda.loops.len() - self.loops.len(), header);
        }
        self.looped(header, body, can_skip, None)
    }

    // 发散点若就在进入分支的块中，不能假定这条臂有正常出口来结束外层根。
    pub(super) fn branch_arm(&mut self, body: StatementId, result: bool) -> Result<(), String> {
        let entry = self.current;
        let first = self.diverging_returns.len();
        self.result_arm(body, result)?;
        // 不可达语句也可能含发散调用，不能用最后一次调用代替分支入口。
        if let Some(exit) = self.diverging_returns[first..]
            .iter_mut()
            .find(|exit| exit.block == entry)
        {
            exit.arm_entry = true;
        }
        Ok(())
    }

    /// 语句级表达式：控制流在此建立块，其余表达式按读取处理。
    pub(super) fn expression_statement(&mut self, expr: ExpressionId) -> Result<(), String> {
        let node = self.src.expression(expr)?;
        if self.diverges(expr)? {
            // 语句级的 Nothing 调用照常求值，此后与 `return` 相同地离开（其后的代码不可达）。
            let span = bytes(node.span());
            self.call(expr, span)?;
            let block = self.current;
            let statements = &self.blocks[block].statements;
            let before = statements.len();
            let mut held: Vec<_> = self
                .loans
                .iter()
                .filter(|loan| loan.open)
                .map(|loan| loan.root)
                .collect();
            self.finish_return();
            let steps = &self.blocks[block].statements;
            // 当前调用和 abandon_pending 补入的外层部分调用都可能持有根。
            // 只看当前调用自己的区间，不能让已完成的上一条调用延长借用。
            let terminal = steps[..before].last().filter(|step| step.span == span);
            for step in terminal.into_iter().chain(&steps[before..]) {
                if let Op::CallUnit {
                    callee, arguments, ..
                } = &step.op
                {
                    for (arg, param) in arguments.iter().zip(&self.callees[*callee]) {
                        if param.mode != Mode::Own {
                            held.push(arg.local);
                        }
                    }
                }
            }
            self.diverging_returns.push(DivergingReturn {
                block,
                synthetic_steps: steps.len() - before,
                held,
                arm_entry: false,
            });
            self.current = self.block();
            return Ok(());
        }
        match node.payload().clone() {
            Expression::If {
                condition,
                then_branch,
                else_branch,
                ..
            } => {
                let result = self.moves_result(expr)?;
                self.read_expr(condition)?;
                let (then_block, join) = (self.block(), self.block());
                let else_block = if else_branch.is_some() {
                    self.block()
                } else {
                    join
                };
                self.finish_condition(Some(condition), then_block, else_block);
                self.current = then_block;
                self.branch_arm(then_branch, result)?;
                self.finish(Edge::Goto(join));
                if let Some(otherwise) = else_branch {
                    self.current = else_block;
                    self.branch_arm(otherwise, result)?;
                    self.finish(Edge::Goto(join));
                }
                self.current = join;
                Ok(())
            }
            Expression::When {
                subject, entries, ..
            } => {
                let result = self.moves_result(expr)?;
                if let Some(subject) = subject {
                    self.read_expr(subject)?;
                }
                self.when(expr, subject.is_some(), &entries, result)
            }
            Expression::Return { value, .. } => {
                // 返回值在外层调用的已求值操作数仍被保留时求值（前端 `lk2(r, return num(r))` 报
                // L0135），之后才交出这些操作数。
                if let Some(value) = value {
                    self.returned(value)?;
                }
                self.finish_return();
                self.current = self.block();
                Ok(())
            }
            Expression::Break { .. } | Expression::Continue { .. } => {
                let is_break = matches!(node.payload(), Expression::Break { .. });
                let inside = self.loops.len();
                if inside == 0 {
                    return Err("general: jump outside a loop".into());
                }
                let closed = self.abandon_pending(inside);
                let target = self.loops.last().ok_or("general: jump outside a loop")?;
                let (to, depth, provider) = (
                    if is_break { target.exit } else { target.header },
                    target.depth,
                    target.provider.filter(|_| is_break),
                );
                self.close_to(depth);
                // Guide 37.3：本轮作用域清理之后才结束 source 借用；continue 保留它。
                if let Some(provider) = provider {
                    self.push(Op::BorrowClose(provider), self.span);
                }
                self.jump(Edge::Goto(to));
                self.reopen(closed);
                Ok(())
            }
            // 独立丢弃 MoveOnly 元素与 borrow val 初值相同，读取后报 L0136。
            // 仅下标本身适用，`xs[0].n` 等外层成员仍按原读取路径处理。
            _ if self
                .src
                .typed
                .element_place(self.src.id(self.ungroup(expr)?))
                .is_some()
                && self.reject_borrow_element_move(expr)? =>
            {
                Ok(())
            }
            _ => self.read_expr(expr),
        }
    }

    /// postfix `?` 的出口：Err 路径与 `return` 语句相同，取走外层调用已求值的 own 实参、结束借用局部、
    /// 离开全部作用域后返回；Ok 路径在新块中以解包后的值继续。
    pub(super) fn propagation_exit(&mut self) {
        let (error, ok) = (self.block(), self.block());
        self.finish(Edge::Branch(error, ok));
        self.current = error;
        self.finish_return();
        self.current = ok;
    }

    /// 结束没有正常后继的路径。已求值实参仍参与检查，借用局部（含根作用域）
    /// 在返回值交付之后、所借槽离开之前结束。
    fn finish_return(&mut self) {
        let closed = self.abandon_pending(0);
        self.close_loans(0);
        self.close_storage_to(0);
        self.finish(Edge::Return);
        self.reopen(closed);
    }

    /// 跳转离开循环层数不少于 `loops` 的调用（`return` 传 0，全部）：外层调用节点不再可达，把各调用
    /// 已求值的操作数作为部分调用交给内核，借用、可写性与保留冲突照常检查，own 实参被取走
    /// （`continue` 后下一轮 L0131）。只发出 own 实参会丢失其余检查（复审）。
    ///
    /// 帧由内向外处理：每帧先结束本帧为当前操作数开启的隐藏借用，再发出本帧的部分调用，内层部分
    /// 调用因此仍与外层的保留冲突。部分调用不激活两阶段 receiver（前端只在调用时检查激活冲突）：
    /// receiver 单独作为不保留的 Inout 实参检查可用性与可写性，再以 Shared 保留留在其余实参中；下标赋值晚检查的 receiver 只检查
    /// 可用性（前端在跳转前报 L0131，可写性 L0134 在右值之后）。
    ///
    /// 返回在跳转路径上提前结束的隐藏借用；借用的开闭标记不分路径，跳转之后须由调用方经
    /// [`Self::reopen`] 恢复，其余路径照常关闭它们。
    fn abandon_pending(&mut self, loops: usize) -> Vec<BorrowId> {
        let mut closed = Vec::new();
        let frames: Vec<_> = self
            .pending
            .iter()
            .filter(|frame| frame.loops >= loops)
            .map(|frame| {
                let mut parameters = frame.parameters.clone();
                let mut arguments = frame.arguments.clone();
                if frame.skip > 0 {
                    parameters[0].mode = Mode::Shared;
                    arguments[0].receiver = false;
                }
                let receiver = frame.skip == 0 && frame.reserved_receiver;
                (
                    parameters,
                    arguments,
                    receiver,
                    frame.span,
                    frame.held.clone(),
                )
            })
            .collect();
        for (mut parameters, mut arguments, receiver, span, held) in frames.into_iter().rev() {
            closed.extend(
                held.iter()
                    .copied()
                    .filter(|borrow| self.loans[*borrow].open),
            );
            self.release_reserved(held);
            if receiver && !arguments.is_empty() {
                // receiver 先单独检查可用性与可写性，再作为 Shared 保留留在其余实参中：与同根的
                // Own/Inout 实参冲突（前端求值实参时即检查），与 Shared 实参不冲突，也不激活。
                self.partial_call(vec![parameters[0]], vec![arguments[0]], span);
                parameters[0].mode = Mode::Shared;
                arguments[0].receiver = false;
            }
            self.partial_call(parameters, arguments, span);
        }
        closed
    }

    /// 发出一次不激活两阶段 receiver 的部分调用；没有跟踪操作数时不发出。
    fn partial_call(&mut self, parameters: Vec<Parameter>, arguments: Vec<Argument>, span: Span) {
        if arguments.is_empty() {
            return;
        }
        self.callees.push(parameters);
        let callee = self.callees.len() - 1;
        self.push(
            Op::CallUnit {
                callee,
                arguments,
                reserved_receiver: false,
            },
            span,
        );
    }

    /// 恢复 [`Self::abandon_pending`] 在跳转路径上提前关闭的隐藏借用的开启标记。
    fn reopen(&mut self, closed: Vec<BorrowId>) {
        for borrow in closed {
            self.loans[borrow].open = true;
        }
    }

    /// 控制表达式的类型是否移动专属；是则各臂尾值被移出（前端 `control_result_usage`）。
    fn moves_result(&self, expr: ExpressionId) -> Result<bool, String> {
        let ty = self
            .src
            .typed
            .expression_type(self.src.id(expr))
            .ok_or("general: unresolved control result type")?;
        match self.src.typed.copyability(ty) {
            Copyability::MoveOnly => Ok(true),
            Copyability::Copyable => Ok(false),
            _ => Err("general: unresolved control result type".into()),
        }
    }

    /// `if`/`when` 臂交出的移动专属尾值。跳转仍是跳转；嵌套的控制表达式按自身类型处理臂尾。
    pub(super) fn result_value(&mut self, expr: ExpressionId) -> Result<(), String> {
        match self.src.expression(expr)?.payload() {
            Expression::Return { .. }
            | Expression::Break { .. }
            | Expression::Continue { .. }
            | Expression::If { .. }
            | Expression::When { .. } => self.expression_statement(expr),
            _ => self.consume(expr),
        }
    }

    /// 每个选择器匹配即可进入同一臂，只有失配路径继续求值。有限域耗尽时最后的
    /// 选择器没有失配边；正常完成的臂仍汇入后续语句。
    fn when(
        &mut self,
        expr: ExpressionId,
        has_subject: bool,
        entries: &[WhenEntry],
        result: bool,
    ) -> Result<(), String> {
        let control = self.src.id(expr);
        let closed_after = self.src.typed.when_closed_after(control);
        let join = self.block();
        for (index, entry) in entries.iter().enumerate() {
            if entry.else_span.is_some() {
                self.branch_arm(entry.body, result)?;
                break;
            }
            let body = self.block();
            let final_count = self.src.typed.when_final_selector_count(control, index);
            for (selector, condition) in entry.conditions.iter().enumerate() {
                let test = match condition {
                    WhenCondition::Expression(expression)
                    | WhenCondition::Contains { expression, .. } => {
                        self.read_expr(*expression)?;
                        (!has_subject).then_some(*expression)
                    }
                    WhenCondition::TypeTest { .. } => None,
                };
                if final_count == Some(selector + 1) {
                    self.finish(Edge::Goto(body));
                    break;
                }
                let next = self.block();
                self.finish_condition(test, body, next);
                self.current = next;
            }
            let next = self.current;
            self.current = body;
            self.branch_arm(entry.body, result)?;
            if closed_after == Some(index + 1) {
                break;
            }
            self.finish(Edge::Goto(join));
            self.current = next;
        }
        self.finish(Edge::Goto(join));
        self.current = join;
        Ok(())
    }
}
