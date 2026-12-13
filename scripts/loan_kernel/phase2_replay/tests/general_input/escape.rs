//! 闭包逃逸（剩余分组 7）。Guide 07：有捕获的普通 lambda 是 borrowed closure，捕获它的 move
//! closure 同样携带借用；二者都不得 return 或交给 Value 形参（L0137）。宿主识别携带借用的闭包值，
//! 在逃逸位置发出内核的 `Op::Escape`。
use super::{Builder, Val};
use crate::host::bytes;
use koven_offline_kernel::input::{Argument, Local, Op, Root, TypeClass};
use lang_frontend::{ast::ExpressionId, name_resolution::SymbolKind, parser::Expression};

impl Builder<'_> {
    /// 值交付到逃逸位置（return、Value 实参）之前调用：值若携带借用捕获，发出逃逸检查点。闭包
    /// 局部取其跟踪槽；立即 lambda 新建临时槽，在 lambda 处初始化后检查（前端在形成处即报告，先于
    /// 捕获读取）。能存放函数值的其余表达式（控制表达式、构造等）中提到携带借用的闭包、或闭包局部
    /// 没有跟踪槽时报告范围外。
    /// 返回 true 时（立即 lambda，或没有跟踪槽的闭包局部借用）调用方不再求值该表达式。
    pub(super) fn escape(&mut self, expr: ExpressionId) -> Result<bool, String> {
        let inner = self.ungroup(expr)?;
        let node = self.src.expression(inner)?;
        let span = bytes(node.span());
        match node.payload() {
            Expression::Lambda { .. } if self.carries_borrow(inner)? => {
                let ty = self
                    .src
                    .typed
                    .expression_type(self.src.id(inner))
                    .ok_or("general: unresolved lambda type")?;
                let ty = self.type_index(ty, TypeClass::PureMoveOnly);
                self.locals.push(Local {
                    ty,
                    mutable: false,
                    scoped: false,
                    root: Root::Owned,
                });
                let local = self.locals.len() - 1;
                self.push(Op::Init(local), span);
                self.push(Op::Escape(whole(local, span)), span);
                // 临时槽随交付移出，循环内再次形成时槽为空。
                self.push(Op::Move(local), span);
                // 逃逸在 lambda 起点必然拒绝（前端先于捕获读取报告），捕获与体不再投影。
                return Ok(true);
            }
            // 前端把名称的逃逸标在含括号的整个实参上。
            Expression::Name if self.carries_borrow(inner)? => match self.name(inner)? {
                Some(Val::Place(local, _)) => {
                    let at = bytes(self.src.expression(expr)?.span());
                    self.push(Op::Escape(whole(local, at)), at);
                }
                // 捕获跟踪值的闭包局部只表现为对捕获根的借用：先使用借用，再在根上检查逃逸（持有
                // 期间根的移动都与之冲突，根总是可用）。被拒绝的交付视为未发生。
                Some(Val::Loan(loan, _)) => {
                    let at = bytes(self.src.expression(expr)?.span());
                    self.push(Op::BorrowUse(loan), at);
                    let root = self.loans[loan].root;
                    self.push(Op::Escape(whole(root, at)), at);
                    return Ok(true);
                }
                _ => return Err("general: escape of an untracked borrowed closure".into()),
            },
            Expression::Lambda { .. } | Expression::Name => {}
            // 其余形状只在值的类型能存放函数值时可能交出闭包（同前端 `type_has_closure_storage`）。
            _ if self
                .src
                .typed
                .expression_type(self.src.id(inner))
                .is_some_and(|ty| self.closure_storage(ty))
                && self.mentions_borrowed_closure(inner)? =>
            {
                return Err("general: borrowed closure through a control expression".into());
            }
            _ => {}
        }
        Ok(false)
    }

    /// 表达式（括号透明）的值是否携带借用：有捕获的普通 lambda、捕获携带借用的局部的 move
    /// lambda，或登记为携带借用的局部。
    pub(super) fn carries_borrow(&self, expr: ExpressionId) -> Result<bool, String> {
        let expr = self.ungroup(expr)?;
        match self.src.expression(expr)?.payload() {
            Expression::Lambda {
                move_span: None, ..
            } => self.captures_anything(expr),
            // move lambda 复制或移入捕获；体内有捕获的 lambda 借的是它自己的快照。
            Expression::Lambda { .. } => self.mentions_borrowed_local(expr),
            Expression::Name => Ok(self
                .symbol_of(expr)?
                .is_some_and(|symbol| self.borrowed_closures.contains(&symbol))),
            _ => Ok(false),
        }
    }

    /// 区间内是否提到携带借用的局部。
    fn mentions_borrowed_local(&self, expr: ExpressionId) -> Result<bool, String> {
        let span = self.src.expression(expr)?.span();
        for (id, node) in self.src.ast.expressions().iter() {
            let inner = node.span();
            if span.start() <= inner.start()
                && inner.end() <= span.end()
                && matches!(node.payload(), Expression::Name)
                && self
                    .symbol_of(id)?
                    .is_some_and(|symbol| self.borrowed_closures.contains(&symbol))
            {
                return Ok(true);
            }
        }
        Ok(false)
    }

    /// 区间内是否提到携带借用的局部，或含有有捕获的普通 lambda。
    fn mentions_borrowed_closure(&self, expr: ExpressionId) -> Result<bool, String> {
        let span = self.src.expression(expr)?.span();
        for (id, node) in self.src.ast.expressions().iter() {
            let inner = node.span();
            if inner.start() < span.start() || span.end() < inner.end() {
                continue;
            }
            match node.payload() {
                Expression::Name
                    if self
                        .symbol_of(id)?
                        .is_some_and(|symbol| self.borrowed_closures.contains(&symbol)) =>
                {
                    return Ok(true);
                }
                Expression::Lambda {
                    move_span: None, ..
                } if id != expr && self.captures_anything(id)? => return Ok(true),
                _ => {}
            }
        }
        Ok(false)
    }

    /// lambda 是否有捕获（Guide 07）：体内引用了在 lambda 之外声明的局部、形参或绑定，或 `this`。
    /// 顶层函数、常量与具名 object 是全局身份，不是捕获。
    fn captures_anything(&self, lambda: ExpressionId) -> Result<bool, String> {
        let span = self.src.expression(lambda)?.span();
        let symbols = self.src.names.source_units()[self.src.unit.index()]
            .resolution()
            .symbols();
        for (id, node) in self.src.ast.expressions().iter() {
            let inner = node.span();
            if inner.start() < span.start() || span.end() < inner.end() {
                continue;
            }
            match node.payload() {
                Expression::This => return Ok(true),
                Expression::Name => {
                    let Some(symbol) = self.symbol_of(id)? else {
                        continue;
                    };
                    if symbol.source_unit() != self.src.unit {
                        continue;
                    }
                    let Some(declared) = symbols.get(symbol.symbol().index()) else {
                        continue;
                    };
                    let outside = declared.span().start() < span.start()
                        || span.end() <= declared.span().start();
                    if outside
                        && matches!(
                            declared.kind(),
                            SymbolKind::Variable
                                | SymbolKind::ValueParameter
                                | SymbolKind::LambdaParameter
                                | SymbolKind::ForBinding
                                | SymbolKind::DestructuringBinding
                        )
                    {
                        return Ok(true);
                    }
                }
                _ => {}
            }
        }
        Ok(false)
    }
}

fn whole(local: usize, span: koven_offline_kernel::input::Span) -> Argument {
    Argument {
        local,
        span,
        field: None,
        receiver: false,
    }
}
