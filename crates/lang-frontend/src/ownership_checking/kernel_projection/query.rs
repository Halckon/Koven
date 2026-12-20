//! 表达式只读查询：名称解析、子树引用探测与跳转/lambda 检测。
use super::source::bytes;
use super::{Builder, Val};
use crate::{
    ast::ExpressionId, name_resolution::UnitReferenceTarget, parser::Expression,
    type_checking::Copyability,
};
use lang_frontend_kernel::input::Span;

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
    pub(super) fn callee_kind(&self, callee: ExpressionId) -> Result<&'static str, String> {
        Ok(match self.src.expression(callee)?.payload() {
            Expression::Name => "name",
            Expression::Member { .. } => "member",
            Expression::Call { .. } => "call",
            _ => "other",
        })
    }
}
