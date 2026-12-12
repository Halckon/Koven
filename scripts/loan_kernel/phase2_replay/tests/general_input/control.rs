//! 控制流投影：`if`/`when` 的建块与臂尾结果（前端 `control_result_usage`）、`?` 的传播出口、
//! `&&`/`||` 右操作数的执行（前端 `short_circuit_plan`），以及跳转离开时取走外层调用中已求值的
//! own 实参。
use super::Builder;
use crate::host::bytes;
use crate::host::constant_facts;
use koven_offline_kernel::input::{Argument, Edge, Op};
use lang_frontend::{
    ast::ExpressionId,
    parser::{Expression, LiteralKind, WhenCondition, WhenEntry},
    type_checking::{ConstValue, Copyability},
};

/// `&&`/`||` 右操作数的执行（前端 `UnitShortCircuitRhs`）。
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Rhs {
    Always,
    Never,
    Conditional,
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

    /// 语句级表达式：控制流在此建立块，其余表达式按读取处理。
    pub(super) fn expression_statement(&mut self, expr: ExpressionId) -> Result<(), String> {
        let node = self.src.expression(expr)?;
        if self.diverges(expr)? {
            // 语句级的 Nothing 调用照常求值，此后与 `return` 相同地离开（其后的代码不可达）。
            self.call(expr, bytes(node.span()))?;
            self.close_loans(0);
            self.close_storage_to(0);
            self.jump(Edge::Return);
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
                self.finish(Edge::Branch(then_block, else_block));
                self.current = then_block;
                self.result_arm(then_branch, result)?;
                self.finish(Edge::Goto(join));
                if let Some(otherwise) = else_branch {
                    self.current = else_block;
                    self.result_arm(otherwise, result)?;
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
                self.when(&entries, result)
            }
            Expression::Return { value, .. } => {
                self.abandon_pending(0);
                if let Some(value) = value {
                    self.returned(value)?;
                }
                // 借用局部（含函数根作用域的）在返回值交付之后结束。
                self.close_loans(0);
                self.close_storage_to(0);
                self.jump(Edge::Return);
                Ok(())
            }
            Expression::Break { .. } | Expression::Continue { .. } => {
                let is_break = matches!(node.payload(), Expression::Break { .. });
                let inside = self.loops.len();
                if inside == 0 {
                    return Err("general: jump outside a loop".into());
                }
                self.abandon_pending(inside);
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
        self.abandon_pending(0);
        self.close_loans(0);
        self.close_storage_to(0);
        self.finish(Edge::Return);
        self.current = ok;
    }

    /// 跳转离开时，循环层数不少于 `loops` 的调用中已求值的 own 实参被取走（`return` 传 0，取走全部）。
    fn abandon_pending(&mut self, loops: usize) {
        let taken: Vec<Argument> = self
            .pending
            .iter()
            .filter(|(depth, _)| *depth >= loops)
            .flat_map(|(_, owned)| owned.iter().copied())
            .collect();
        for argument in taken {
            self.push(Op::Move(argument.local), argument.span);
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

    /// Elvis `left ?: right`（Guide 09）：左操作数整体被消费（读取位置亦然，Copyable 为复制）；右操作数
    /// 只在 null 边求值并交出结果，其中的跳转离开当前路径，汇合后右侧的移动是“可能已移动”。
    pub(super) fn elvis(
        &mut self,
        expr: ExpressionId,
        left: ExpressionId,
        right: ExpressionId,
    ) -> Result<(), String> {
        // 与值位置的 `if`/`when` 相同，臂内的 `?` 传播出口未建模（保守边界：直接写在右侧的 `?` 由
        // `value` 照常投影，嵌套在控制表达式臂内的形状前端本身报内部错误，无法对照）。借用调用
        // 结果由调用投影报告范围外。
        if self.propagates(expr)? {
            return Err("general: propagation exit".into());
        }
        self.consume(left)?;
        let (null_arm, join) = (self.block(), self.block());
        self.finish(Edge::Branch(null_arm, join));
        self.current = null_arm;
        self.result_value(right)?;
        self.finish(Edge::Goto(join));
        self.current = join;
        Ok(())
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

    /// 逐个条件测试 `when` 的各臂；没有 else 臂时，最后一次测试失败直接汇合。
    fn when(&mut self, entries: &[WhenEntry], result: bool) -> Result<(), String> {
        let join = self.block();
        for entry in entries {
            if entry.else_span.is_some() {
                self.result_arm(entry.body, result)?;
                self.finish(Edge::Goto(join));
                self.current = join;
                return Ok(());
            }
            for condition in &entry.conditions {
                match condition {
                    WhenCondition::Expression(expression)
                    | WhenCondition::Contains { expression, .. } => self.read_expr(*expression)?,
                    WhenCondition::TypeTest { .. } => {}
                }
            }
            let (body, next) = (self.block(), self.block());
            self.finish(Edge::Branch(body, next));
            self.current = body;
            self.result_arm(entry.body, result)?;
            self.finish(Edge::Goto(join));
            self.current = next;
        }
        self.finish(Edge::Goto(join));
        self.current = join;
        Ok(())
    }
}
