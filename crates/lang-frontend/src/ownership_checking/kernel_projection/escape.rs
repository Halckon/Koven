//! 闭包逃逸（剩余分组 7）。Guide 07：有捕获的普通 lambda 是 borrowed closure，捕获它的 move
//! closure 同样携带借用；二者都不得 return 或交给 Value 形参（L0137）。宿主识别携带借用的闭包值，
//! 在逃逸位置发出内核的 `Op::Escape`。
use super::source::bytes;
use super::{Builder, Val};
use crate::{
    ast::ExpressionId,
    name_resolution::{SymbolKind, UnitSymbolId},
    parser::Expression,
    source::Span as SourceSpan,
    type_checking::UnitTypeKind,
};
use lang_frontend_kernel::input::{Argument, Local, Op, Root, TypeClass};

impl Builder<'_> {
    /// 值交付到逃逸位置（return、Value 实参）之前调用：值若携带借用捕获，发出逃逸检查点。闭包
    /// 局部取其跟踪槽；立即 lambda 新建临时槽，在 lambda 处初始化后检查（前端在形成处即报告，先于
    /// 捕获读取）。能存放函数值的其余表达式（控制表达式、构造等）中提到携带借用的闭包、或闭包局部
    /// 没有跟踪槽时报告范围外。
    /// 返回 true 时（立即 lambda，或没有跟踪槽的闭包局部借用）调用方不再求值该表达式。
    /// `argument` 为 true 时是 Value 实参：前端把逃逸标在含括号的整个实参上；return 标在去括号后
    /// 的值上。
    pub(super) fn escape(&mut self, expr: ExpressionId, argument: bool) -> Result<bool, String> {
        let inner = self.ungroup(expr)?;
        let node = self.src.expression(inner)?;
        let span = bytes(node.span());
        let at = bytes(
            self.src
                .expression(if argument { expr } else { inner })?
                .span(),
        );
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
                self.push(Op::Escape(whole(local, at)), at);
                // 临时槽随交付移出，循环内再次形成时槽为空。
                self.push(Op::Move(local), span);
                // 逃逸在 lambda 起点必然拒绝（前端先于捕获读取报告），捕获与体不再投影。
                return Ok(true);
            }
            Expression::Name if self.carries_borrow(inner)? => match self.name(inner)? {
                Some(Val::Place(local, _)) => {
                    self.push(Op::Escape(whole(local, at)), at);
                }
                // 捕获跟踪值的闭包局部只表现为对捕获根的借用：先使用借用，再在根上检查逃逸（持有
                // 期间根的移动都与之冲突，根总是可用）。被拒绝的交付视为未发生。
                Some(Val::Loan(loan, _)) => {
                    self.push(Op::BorrowUse(loan), at);
                    let root = self.loans[loan].root;
                    self.push(Op::Escape(whole(root, at)), at);
                    return Ok(true);
                }
                _ => return Err("general: escape of an untracked borrowed closure".into()),
            },
            _ if self.hides_borrowed_closure(inner)? => {
                return Err("general: borrowed closure through a control expression".into());
            }
            _ => {}
        }
        Ok(false)
    }

    /// 值不是 lambda 或名称（控制表达式、构造等），类型能存放函数值（同前端
    /// `type_has_closure_storage`），且其中提到携带借用的闭包：交付、绑定或赋值都报告范围外。
    pub(super) fn hides_borrowed_closure(&self, expr: ExpressionId) -> Result<bool, String> {
        let expr = self.ungroup(expr)?;
        if matches!(
            self.src.expression(expr)?.payload(),
            Expression::Lambda { .. } | Expression::Name
        ) {
            return Ok(false);
        }
        Ok(self
            .src
            .typed
            .expression_type(self.src.id(expr))
            .is_some_and(|ty| self.closure_storage(ty))
            && self.mentions_borrowed_closure(expr)?)
    }

    /// 函数区间内以函数值为结果的 lambda，体内含有有捕获的普通 lambda 时报告范围外：体的结果是
    /// 逃逸位置（L0137），宿主不投影体的结果。只有处在逃逸位置（Value 实参、return、表达式体
    /// `body`）的有捕获普通 lambda 例外：`escape` 在其起点拒绝，前端也先报外层。
    pub(super) fn reject_lambda_results(
        &self,
        function: SourceSpan,
        body: Option<ExpressionId>,
    ) -> Result<(), String> {
        let mut escaping = self.escape_positions((function.start(), function.end()))?;
        if let Some(body) = body {
            escaping.push(self.ungroup(body)?);
        }
        for (id, node) in self.src.ast.expressions().iter() {
            let span = node.span();
            if span.start() < function.start() || function.end() < span.end() {
                continue;
            }
            let Expression::Lambda { move_span, .. } = node.payload() else {
                continue;
            };
            if move_span.is_none() && escaping.contains(&id) && self.captures_anything(id)? {
                continue;
            }
            let Some(ty) = self.src.typed.expression_type(self.src.id(id)) else {
                continue;
            };
            let Some(UnitTypeKind::Function { return_type, .. }) = self.src.typed.types().get(ty)
            else {
                continue;
            };
            if self.closure_storage(*return_type) && self.mentions_borrowed_closure(id)? {
                return Err("general: lambda result holds a borrowed closure".into());
            }
        }
        Ok(())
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

    /// Guide 07 的自由值引用。按名称解析后的声明身份排除体内绑定、顶层函数、常量与具名 object。
    pub(super) fn captured_symbol(
        &self,
        name: ExpressionId,
        lambda: SourceSpan,
    ) -> Result<Option<UnitSymbolId>, String> {
        let Some(symbol) = self.symbol_of(name)? else {
            return Ok(None);
        };
        if symbol.source_unit() != self.src.unit {
            return Ok(None);
        }
        let symbols = self.src.names.source_units()[self.src.unit.index()]
            .resolution()
            .symbols();
        let Some(declared) = symbols.get(symbol.symbol().index()) else {
            return Ok(None);
        };
        let outside =
            declared.span().start() < lambda.start() || lambda.end() <= declared.span().start();
        Ok((outside
            && matches!(
                declared.kind(),
                SymbolKind::Variable
                    | SymbolKind::ValueParameter
                    | SymbolKind::LambdaParameter
                    | SymbolKind::ForBinding
                    | SymbolKind::DestructuringBinding
            ))
        .then_some(symbol))
    }

    /// lambda 是否有捕获（Guide 07）：体内引用了在 lambda 之外声明的局部、形参或绑定，或 `this`。
    fn captures_anything(&self, lambda: ExpressionId) -> Result<bool, String> {
        self.captures_except(lambda, &[])
    }

    /// 二选一还须排除跟踪槽以外的捕获，例如只读的 Copyable 形参。
    pub(super) fn captures_except(
        &self,
        lambda: ExpressionId,
        known: &[UnitSymbolId],
    ) -> Result<bool, String> {
        let span = self.src.expression(lambda)?.span();
        for (id, node) in self.src.ast.expressions().iter() {
            let inner = node.span();
            if inner.start() < span.start() || span.end() < inner.end() {
                continue;
            }
            match node.payload() {
                Expression::This => return Ok(true),
                Expression::Name => {
                    if let Some(symbol) = self.captured_symbol(id, span)?
                        && !known.contains(&symbol)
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

pub(super) fn whole(local: usize, span: lang_frontend_kernel::input::Span) -> Argument {
    Argument {
        local,
        span,
        field: None,
        element: None,
        receiver: false,
        name: None,
    }
}
