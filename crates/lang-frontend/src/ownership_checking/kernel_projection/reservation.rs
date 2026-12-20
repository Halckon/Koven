//! 同一调用中已保留的根（Guide 10）：前面的 Shared 实参与两阶段 Inout receiver 在后续操作数求值
//! 期间保持保留，只允许读取。投影在外层调用之前发出嵌套操作，因此在后续操作数求值期间以隐藏
//! 借用区分普通共享与两阶段接收者保留：移出、独占借用与写入由内核在嵌套处判定，
//! 读取与操作数内的分支照常投影。隐藏借用在该操作数求值后、外层调用之前关闭；操作数内的跳转
//! 按借用局部的规则随作用域关闭。
use super::{Builder, borrow_local::Loan};
use lang_frontend_kernel::input::{Argument, BorrowId, BorrowKind, Op};

impl Builder<'_> {
    /// 隐藏借用从被保留的完整实参开始。字段名只用于可用性诊断，不能缩短冲突来源。
    pub(super) fn hold_reserved(&mut self, reserved: &[(Argument, BorrowKind)]) -> Vec<BorrowId> {
        let mut held = Vec::new();
        for &(argument, kind) in reserved {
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
                        // 隐藏借用只持有整根。可分离的嵌套元素访问由 direct_element 排除。
                        element: None,
                        receiver: false,
                        // BorrowOpen 在 source.span 报不可用，冲突来源仍取语句的完整实参。
                        span: if argument.element.is_some() || self.return_call_root.is_some() {
                            argument.name.unwrap_or(argument.span)
                        } else {
                            argument.span
                        },
                        name: None,
                        ..argument
                    },
                    kind,
                },
                argument.span,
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
