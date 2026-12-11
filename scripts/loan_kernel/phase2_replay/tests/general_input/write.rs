//! 写入（字段级 place 提案 K5）：跟踪槽一级 Copyable 字段的赋值 `r.f = v` 与 Copyable 跟踪槽的整值赋值，
//! 投影为内核的 `Op::Write`，由内核按字段可写规则与根判定可写性（L0134）、与持有中借用局部的冲突
//! （L0135）和根的可用性（L0131）。右值先求值；它与 Copyable place 同类型，也是复制：跟踪槽初始化后
//! 始终可用，复制也不是独占访问，不发操作。
//!
//! 范围外：移动专属字段的写入（须回收旧值）；出现在调用实参求值之中的写入（内核的调用内活跃借用表
//! 看不到它）；根上有以字段链或借用调用开启的借用局部时的字段写入（持有表按根记录，会把不同字段的
//! 写入一并拒绝，前端接受）。
use super::{Builder, Val};
use crate::host::bytes;
use koven_offline_kernel::input::{Argument, FieldPlace, LocalId, Op, Span, TypeClass};
use lang_frontend::ast::ExpressionId;

impl Builder<'_> {
    /// `target` 为跟踪槽的一级字段时投影这次写入并返回 true；其余形状返回 false，由调用方沿用原有处理。
    pub(super) fn write_field(
        &mut self,
        target: ExpressionId,
        rhs: Val,
        span: Span,
    ) -> Result<bool, String> {
        let Some((local, place, _)) = self.field_argument(target)? else {
            return Ok(false);
        };
        if self.types[place.field.ty] != TypeClass::Copyable {
            return Err("general: writes a move-only field".into());
        }
        if self
            .loans
            .iter()
            .any(|loan| loan.root == local && !loan.whole)
        {
            return Err("general: writes a field of a root with a field borrow local".into());
        }
        self.write(target, local, Some(place), rhs, span)?;
        Ok(true)
    }

    /// 对 Copyable 跟踪槽 `to` 的整值写入。
    pub(super) fn write_whole(
        &mut self,
        target: ExpressionId,
        to: LocalId,
        rhs: Val,
        span: Span,
    ) -> Result<(), String> {
        self.write(target, to, None, rhs, span)
    }

    fn write(
        &mut self,
        target: ExpressionId,
        local: LocalId,
        field: Option<FieldPlace>,
        rhs: Val,
        span: Span,
    ) -> Result<(), String> {
        if !self.pending.is_empty() {
            return Err("general: writes inside a call argument".into());
        }
        // 读取借用局部须延续其持有，复制不表达。
        if let Val::Loan(..) = rhs {
            return Err("general: stores a borrow local".into());
        }
        let place = Argument {
            local,
            span: bytes(self.src.expression(target)?.span()),
            field,
            receiver: false,
        };
        self.push(Op::Write(place), span);
        Ok(())
    }
}
