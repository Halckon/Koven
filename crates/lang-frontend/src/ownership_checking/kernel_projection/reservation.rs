//! 同一调用中已保留的根（Guide 10）：前面的 Shared 实参与两阶段 Inout receiver 在后续操作数求值
//! 期间保持保留，只允许读取。投影在外层调用之前发出嵌套操作，因此在后续操作数求值期间以隐藏
//! 共享借用表达这一保留：移出、独占借用与写入由内核在嵌套处判定（前端 L0135 同样标在嵌套处），
//! 读取与操作数内的分支照常投影。隐藏借用在该操作数求值后、外层调用之前关闭；操作数内的跳转
//! 按借用局部的规则随作用域关闭。
use super::{Builder, borrow_local::Loan};
use lang_frontend_kernel::input::{Argument, BorrowId, Op, Span};

impl Builder<'_> {
    /// 在 `reserved` 的各根（或一级字段）上开启隐藏共享借用，返回其编号。`at` 是后续操作数的
    /// 区间；开启语句的区间从保留它的实参起到该操作数止（内核要求来源落在语句区间内）。
    pub(super) fn hold_reserved(&mut self, reserved: &[Argument], at: Span) -> Vec<BorrowId> {
        let mut held = Vec::new();
        for argument in reserved {
            let borrow = self.loans.len();
            self.loans.push(Loan {
                symbol: None,
                root: argument.local,
                parent: None,
                scope: self.scopes.len() - 1,
                open: true,
                field: argument.field,
                // 调用期间的保留：调用实参求值之中的写入报告范围外，多级写入不会与它同时发生。
                deep: false,
                closure: None,
            });
            self.push(
                Op::BorrowOpen {
                    borrow,
                    source: Argument {
                        receiver: false,
                        ..*argument
                    },
                    exclusive: false,
                },
                Span {
                    start: argument.span.start.min(at.start),
                    end: argument.span.end.max(at.end),
                },
            );
            held.push(borrow);
        }
        held
    }

    /// 后续操作数求值结束：关闭仍持有的隐藏借用（操作数内的跳转路径已各自关闭）。
    pub(super) fn release_reserved(&mut self, held: Vec<BorrowId>) {
        for borrow in held.into_iter().rev() {
            if self.loans[borrow].open {
                self.loans[borrow].open = false;
                self.push(Op::BorrowClose(borrow), self.span);
            }
        }
    }
}
