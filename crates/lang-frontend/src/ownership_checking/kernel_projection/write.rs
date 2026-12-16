//! 写入（字段级 place 提案 K5）：跟踪槽一级 Copyable 字段的赋值 `r.f = v` 与 Copyable 跟踪槽的整值赋值，
//! 投影为内核的 `Op::Write`，由内核按字段可写规则与根判定可写性（L0134）、与持有中借用局部的冲突
//! （L0135）和根的可用性（L0131）。右值先求值；它与 Copyable place 同类型，也是复制：跟踪槽初始化后
//! 始终可用，复制也不是独占访问，不发操作。
//!
//! 移动专属的一级字段（SPEC-1007）：右值先移入字段（跟踪槽 `Op::Move`，从 Borrow 形参移出由内核报
//! L0133），再同样投影为 `Op::Write`。分量从不单独移出（L0132），字段不会单独不可用，旧值的回收不影响
//! 判定。
//!
//! 范围外：出现在调用实参求值之中的写入（内核的调用内活跃借用表看不到它）；移动专属字段的右值是
//! 借用值，或右值跨块、形成 lambda。持有中的借用局部按字段判定重叠。
use super::source::bytes;
use super::{Builder, Val};
use crate::ast::ExpressionId;
use lang_frontend_kernel::input::{Argument, FieldPlace, LocalId, Op, Span, TypeClass};

impl Builder<'_> {
    /// `target` 为跟踪槽的一级字段时投影这次写入并返回 true；其余形状返回 false，由调用方沿用原有处理。
    pub(super) fn write_field(
        &mut self,
        target: ExpressionId,
        rhs: Val,
        branched: bool,
        span: Span,
    ) -> Result<bool, String> {
        let Some((local, place, _)) = self.field_argument(target)? else {
            return Ok(false);
        };
        let rhs = if self.types[place.field.ty] == TypeClass::Copyable {
            rhs
        } else {
            // 前端在右值有诊断时不检查目标；内核只在同块中识别右值的拒绝（SPEC-1007），右值跨块或
            // 形成 lambda 时目标与右值都出错会区间不同，报告范围外。
            if branched {
                return Err("general: move-only field write with a branching value".into());
            }
            self.move_into_field(rhs)?
        };
        self.write(target, local, Some(place), rhs, span)?;
        Ok(true)
    }

    /// 移动专属字段写入的右值：跟踪槽被移入字段；新值、其余不跟踪的值不发操作。
    fn move_into_field(&mut self, rhs: Val) -> Result<Val, String> {
        match rhs {
            Val::Place(local, at) => {
                self.push(Op::Move(local), at);
                Ok(Val::Other)
            }
            Val::Borrowed => Err("general: stores a borrowed value into a field".into()),
            // 借用局部由 `write` 报告范围外。
            Val::Loan(..) | Val::Other => Ok(rhs),
        }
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
            name: None,
        };
        self.push(Op::Write(place), span);
        Ok(())
    }
}
