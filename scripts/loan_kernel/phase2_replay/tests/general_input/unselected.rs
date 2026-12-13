//! 未选定目标的调用：不带标准源码的单元里 `x.toString()`、`println(..)` 等没有调用事实，前端照常
//! 按求值顺序读取 receiver 与实参。操作数本身是移动专属值时，交付方式（移动或借用）待最终目标，
//! 报告范围外；其余操作数（Copyable 值、类型待定的临时值）按读取投影，其中的跟踪值在求值中照常判定。
use super::{Builder, Val};
use lang_frontend::{ast::ExpressionId, parser::Expression, type_checking::Copyability};

impl Builder<'_> {
    /// 可按读取投影时，按求值顺序返回 receiver 与实参；其余情形返回 None。
    pub(super) fn unselected_reads(
        &self,
        expr: ExpressionId,
    ) -> Result<Option<Vec<ExpressionId>>, String> {
        if self.src.typed.call(self.src.id(expr)).is_some() {
            return Ok(None);
        }
        let Expression::Call {
            callee, arguments, ..
        } = self.src.expression(expr)?.payload()
        else {
            return Ok(None);
        };
        if arguments
            .iter()
            .any(|argument| argument.mode_marker.is_some())
        {
            return Ok(None);
        }
        let mut operands = Vec::new();
        match self.src.expression(*callee)?.payload() {
            Expression::Member { receiver, .. } => operands.push(*receiver),
            // 以名称调用跟踪槽中的函数值不在此列。
            Expression::Name
                if !matches!(self.name(*callee)?, Some(Val::Place(..) | Val::Loan(..))) => {}
            _ => return Ok(None),
        }
        operands.extend(arguments.iter().map(|argument| argument.value));
        for operand in &operands {
            let copyability = self
                .src
                .typed
                .expression_type(self.src.id(*operand))
                .map(|ty| self.src.typed.copyability(ty));
            if !matches!(
                copyability,
                Some(Copyability::Copyable | Copyability::Unknown)
            ) {
                return Ok(None);
            }
        }
        Ok(Some(operands))
    }
}
