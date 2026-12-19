//! 顺序容器元素 place 的写入与独占借用（剩余分组 5）。Guide 12 规定元素 place 绑定到 receiver
//! 有效期；根级模型把它们投影为容器根上的操作。
use super::Builder;
use super::Val;
use super::expr::{Operand, operand};
use super::source::bytes;
use crate::{
    ast::ExpressionId,
    parser::Expression,
    type_checking::{ParameterMode, UnitExpressionId},
};
use lang_frontend_kernel::input::{Root, Span};

impl Builder<'_> {
    /// 顺序容器元素赋值（含复合赋值），投影为 receiver Inout、index 与右值按值的一次调用。与 Map
    /// 下标赋值不同，前端在右值之前就检查 receiver 的可写性与可用性，所以 receiver 不晚检查。右值读取 receiver 的形状落在
    /// 同一调用保留根的闸门内。在下方两道闸门之后，晚检查与早检查给出相同判定（右值总有正常后继，
    /// 该路径上做完整检查）。
    pub(super) fn element_assign(
        &mut self,
        target: ExpressionId,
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
        // 替换顺序）。右值可能没有正常后继时（含 Nothing 子表达式，如 `ni(boom(), 0)`）赋值不发生、
        // 冲突不报告，单次 Inout 无法同时表达，保守地报告范围外。
        if self.has_nothing(value)? {
            return Err("general: element assignment of a diverging value".into());
        }
        // 下标先于右值求值；其中可能离开时（Nothing 子表达式），前端同样不再检查冲突（复审）。
        if self.has_nothing(index.expression())? {
            return Err("general: element assignment with a diverging index".into());
        }
        let target_span = bytes(self.src.expression(target)?.span());
        let plain = |value, mode| Operand {
            value,
            ..operand(index, mode)
        };
        // 前端将元素赋值的不可变（L0134）与借用冲突（L0135）标在整个元素 place（`xs[0]`），
        // 不可用（L0131）标在 receiver 根名（`xs`），与显式 `&` 实参的 marker/name 分工一致。
        let mut receiver_operand = plain(receiver, ParameterMode::Inout);
        receiver_operand.marker = Some(target_span);
        let operands = vec![
            receiver_operand,
            plain(index.expression(), ParameterMode::Value),
            plain(value, ParameterMode::Value),
        ];
        self.call_operands(operands, span, false)
    }

    /// 直接作用于具名跟踪槽的元素下标（`xs[i]`，可带括号）：返回容器根与表达式区间。
    pub(super) fn element_root(&self, expr: ExpressionId) -> Result<Option<(usize, Span)>, String> {
        let inner = self.ungroup(expr)?;
        let Expression::Index { receiver, .. } = self.src.expression(inner)?.payload() else {
            return Ok(None);
        };
        if !matches!(
            self.src.expression(self.ungroup(*receiver)?)?.payload(),
            Expression::Name
        ) {
            return Ok(None);
        }
        self.member_root(expr)
    }

    /// 下标表达式是否是未被活跃调用独占保留的 `Copyable` 跟踪槽名称（可带括号）（SPEC-1042）。
    pub(super) fn copyable_unreserved_index(&self, expr: ExpressionId) -> Result<bool, String> {
        let inner = self.ungroup(expr)?;
        let Some(Val::Place(local, _)) = self.name(inner)? else {
            return Ok(false);
        };
        if self.types[self.locals[local].ty] != lang_frontend_kernel::input::TypeClass::Copyable {
            return Ok(false);
        }
        let reserved = self.pending.iter().any(|frame| {
            frame
                .parameters
                .iter()
                .zip(&frame.arguments)
                .any(|(parameter, argument)| {
                    parameter.mode == lang_frontend_kernel::input::Mode::Inout
                        && argument.local == local
                })
        });
        Ok(!reserved)
    }
}
