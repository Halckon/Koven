//! 写入（字段级 place 提案 K5）：跟踪槽一级 Copyable 字段的赋值 `r.f = v` 与 Copyable 跟踪槽的整值赋值，
//! 投影为内核的 `Op::Write`，由内核按字段可写规则与根判定可写性（L0134）、与持有中借用局部的冲突
//! （L0135）和根的可用性（L0131）。右值先求值；它与 Copyable place 同类型，也是复制：跟踪槽初始化后
//! 始终可用，复制也不是独占访问，不发操作。
//!
//! 移动专属的一级字段（SPEC-1007）：右值先移入字段（跟踪槽 `Op::Move`，从 Borrow 形参移出由内核报
//! L0133），再同样投影为 `Op::Write`。分量从不单独移出（L0132），字段不会单独不可用，旧值的回收不影响
//! 判定。
//!
//! 多级字段链（SPEC-1015）在链的有效可写规则与一级字段自身的规则相同时，投影为对一级字段的写入。
//!
//! 范围外：出现在调用实参求值之中的写入（内核的调用内活跃借用表看不到它）；移动专属字段的右值是
//! 借用值，或右值跨块、形成 lambda。持有中的借用局部按字段判定重叠。
use super::source::bytes;
use super::{Builder, Val};
use crate::{ast::ExpressionId, parser::Expression};
use lang_frontend_kernel::input::{
    Argument, FieldAccess, FieldPlace, LocalId, Op, Span, TypeClass,
};

impl Builder<'_> {
    /// 右值先求值，成功后才替换整根。保留同调用内字段链实参仍持有目标时的嵌套写入边界。
    pub(super) fn replace_fresh(
        &mut self,
        to: LocalId,
        value: ExpressionId,
        name: Span,
    ) -> Result<(), String> {
        if self
            .pending
            .iter()
            .flat_map(|frame| &frame.held)
            .any(|&id| {
                let loan = &self.loans[id];
                loan.open && loan.root == to && loan.deep.is_some()
            })
            && self.touches(value)?
        {
            return Err("general: operand touches a root reserved by the same call".into());
        }
        // 仅目标仍被借用时可能报冲突。右值可能跨多个块，内核按其完整区间核对本次求值的拒绝。
        if self.loans.iter().any(|loan| loan.open && loan.root == to) {
            let rhs = bytes(self.src.expression(value)?.span());
            self.replacements.push((name, rhs));
        }
        self.push(Op::ReplaceFresh(to), name);
        Ok(())
    }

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
        if self.mutating_captures.contains(&local) && self.field_writable(local, place.access) {
            self.reject_mutating_capture_write(target, rhs, span)?;
        } else {
            self.write(target, local, Some(place), rhs, span)?;
        }
        Ok(true)
    }

    /// 多级字段链 `r.f1…fn = v`（SPEC-1015）。前端的可写性（`is_mutable_place`）自末级向上：字段须为
    /// `var`，容器为普通 class 时只要求根不是 Shared，否则容器本身须可写，直到一级字段 `r.f1`，其可写性
    /// 即 `f1` 自身的规则。内核以字段身份判定可写规则（同一声明只有一种），所以只在链的有效规则与
    /// `f1` 的规则相同时投影为对 `f1` 的写入，冲突与可用性同样按 `f1` 判定；规则不同报告范围外。
    /// 不是这种形状时返回 false。
    pub(super) fn write_nested_field(
        &mut self,
        target: ExpressionId,
        rhs: Val,
        branched: bool,
        span: Span,
    ) -> Result<bool, String> {
        // 自目标向下收集一级字段之外的成员，直到 receiver 是名称的一级字段 `r.f1`。
        let mut inner = Vec::new();
        let mut member = self.ungroup(target)?;
        loop {
            let Expression::Member {
                receiver,
                safe: false,
                ..
            } = self.src.expression(member)?.payload()
            else {
                return Ok(false);
            };
            let receiver = *receiver;
            if matches!(self.src.expression(receiver)?.payload(), Expression::Name) {
                break;
            }
            inner.push((member, receiver));
            member = self.ungroup(receiver)?;
        }
        if inner.is_empty() {
            return Ok(false);
        }
        let Some((local, first, _)) = self.field_argument(member)? else {
            return Ok(false);
        };
        let mut access = first.access;
        for &(member, receiver) in &inner {
            match self.member_field_access(member, receiver)? {
                None => return Ok(false),
                Some(FieldAccess::ReadOnly) => {
                    access = FieldAccess::ReadOnly;
                    break;
                }
                Some(_) if self.class_handle(receiver)? => {
                    access = FieldAccess::Payload;
                    break;
                }
                Some(_) => {}
            }
        }
        if access != first.access {
            return Err("general: nested field write with a different writability".into());
        }
        // 前端按完整路径判定重叠（`h.c.r` 与 `h.c.n` 不重叠），内核的粒度是一级字段。
        if self
            .loans
            .iter()
            .any(|loan| loan.open && loan.root == local && loan.deep.is_some())
        {
            return Err("general: nested field write under a deeper borrow".into());
        }
        let ty = self
            .src
            .typed
            .aggregate_projection(self.src.id(target))
            .ok_or("general: unresolved nested field type")?
            .ty();
        let rhs = if self.class_of(ty)? == TypeClass::Copyable {
            rhs
        } else {
            // 同一级移动专属字段（SPEC-1007）。
            if branched {
                return Err("general: move-only field write with a branching value".into());
            }
            self.move_into_field(rhs)?
        };
        if self.mutating_captures.contains(&local) && self.field_writable(local, first.access) {
            self.reject_mutating_capture_write(target, rhs, span)?;
        } else {
            self.write(target, local, Some(first), rhs, span)?;
        }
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
            element: None,
            receiver: false,
            name: None,
        };
        self.push(Op::Write(place), span);
        Ok(())
    }

    /// mutating 捕获仅允许直接整值赋值，对其字段的写入经 Copyable `Root::Captured` 代理槽以
    /// `Op::Write` 交给内核，在右值无错时于目标区间报 `IMMUTABLE_CAPTURE`（前端 L0135）（SPEC-1040、SPEC-1041）。
    fn reject_mutating_capture_write(
        &mut self,
        target: ExpressionId,
        rhs: Val,
        span: Span,
    ) -> Result<(), String> {
        let proxy = self.copyable_capture_proxy();
        self.write(target, proxy, None, rhs, span)
    }
}
