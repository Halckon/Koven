//! SPEC-1521：普通借用结果直接用在同步只读位置（插值、比较、只读成员）。
//!
//! 结果不取得 owner，也不成为局部绑定；来源借用从调用返回起由外围运算持有，运算完成时结束（Guide 10）。
use super::super::{ActiveLoanOwner, Checker, ExpressionUse, Flows, OwnershipCheckingError, State};
use crate::{
    ast::ExpressionId,
    diagnostic::codes,
    ownership_checking::{BorrowReadFact, BorrowSourceLoan, LoanKind},
    parser::{BinaryOperator, Expression},
    type_checking::{CallableResultSource, Copyability, UnitAggregateProjectionKind},
};

impl Checker<'_> {
    /// 操作数本身或其只读成员链的根是借用结果时返回该调用；分组括号透明。
    /// 来源没有稳定 place（临时值）或结果是 View 时返回 `None`，按现有规则拒绝。
    pub(in super::super) fn borrow_result_read(
        &self,
        operand: ExpressionId,
    ) -> Result<Option<ExpressionId>, OwnershipCheckingError> {
        let mut root = operand;
        loop {
            match self.parsed.ast().expressions().get(root)?.payload() {
                Expression::Group { expression } => root = *expression,
                Expression::Member {
                    receiver,
                    safe: false,
                    ..
                } if self
                    .typed
                    .aggregate_projection(self.unit_expression(root))
                    .is_some_and(|field| field.kind() == UnitAggregateProjectionKind::Field) =>
                {
                    root = *receiver;
                }
                Expression::Call { .. } => break,
                _ => return Ok(None),
            }
        }
        let id = self.unit_expression(root);
        let ordinary = self.typed.map_require_value(id).is_some()
            || self.typed.call(id).is_some_and(|call| {
                matches!(call.result_source(), CallableResultSource::Borrow(_))
            });
        let Some(source) = ordinary.then(|| self.borrowed_call_source(root)).flatten() else {
            return Ok(None);
        };
        Ok(self.place(source)?.map(|_| root))
    }

    /// 比较的任一侧是借用结果时，整个运算走两侧只读的路径。
    pub(in super::super) fn compares_borrow_result(
        &self,
        left: ExpressionId,
        operator: BinaryOperator,
        right: ExpressionId,
    ) -> Result<bool, OwnershipCheckingError> {
        Ok(operator.is_comparison()
            && (self.borrow_result_read(left)?.is_some()
                || self.borrow_result_read(right)?.is_some()))
    }

    /// `String` 拼接等其余运算仍按现有规则拒绝，只有比较接受借用结果操作数。
    pub(in super::super) fn compared_borrow_result(
        &self,
        binary: ExpressionId,
        operand: ExpressionId,
    ) -> Result<Option<ExpressionId>, OwnershipCheckingError> {
        match self.parsed.ast().expressions().get(binary)?.payload() {
            Expression::Binary { operator, .. } if operator.is_comparison() => {
                self.borrow_result_read(operand)
            }
            _ => Ok(None),
        }
    }

    /// 单独读取借用结果的 Copyable 字段：读完即复制，成员表达式自己就是使用处。
    pub(in super::super) fn copied_result_member(
        &self,
        member: ExpressionId,
    ) -> Result<Option<ExpressionId>, OwnershipCheckingError> {
        let copied = self
            .typed
            .expression_type(self.unit_expression(member))
            .is_some_and(|ty| self.typed.copyability(ty) == Copyability::Copyable);
        if !copied {
            return Ok(None);
        }
        Ok(self
            .borrow_result_read(member)?
            .filter(|&call| self.allowed_borrow_call != Some(call)))
    }

    /// 求值 `operand` 中的借用结果 `call`，并把来源借用交给 `consumer`；由调用方在其完成时结束。
    pub(in super::super) fn chain_borrow_result(
        &mut self,
        mut flows: Flows,
        consumer: ExpressionId,
        operand: ExpressionId,
        call: ExpressionId,
    ) -> Result<Flows, OwnershipCheckingError> {
        let Some(state) = flows.next.take() else {
            return Ok(flows);
        };
        let before = self.diagnostics.len();
        let previous = self.allowed_borrow_call.replace(call);
        let read = self.check_expression(operand, state, ExpressionUse::Read);
        self.allowed_borrow_call = previous;
        let mut read = read?;
        if let Some(next) = read.next.as_mut()
            && self.diagnostics.len() == before
        {
            self.hold_borrow_result(consumer, operand, call, next)?;
        }
        flows.merge(read);
        Ok(flows)
    }

    fn hold_borrow_result(
        &mut self,
        consumer: ExpressionId,
        operand: ExpressionId,
        call: ExpressionId,
        state: &mut State,
    ) -> Result<(), OwnershipCheckingError> {
        let inner = self.unit_expression(call);
        let source = self
            .borrowed_call_source(call)
            .map(|source| self.unit_expression(source));
        let owner = ActiveLoanOwner::BinaryRead(self.unit_expression(consumer));
        let source_loan = source.and_then(|argument| {
            self.loans
                .iter()
                .find(|loan| {
                    loan.call() == inner
                        && loan.argument() == argument
                        && loan.kind() == LoanKind::Shared
                })
                .map(|loan| (argument, loan.begin_span(), loan.target().clone()))
        });
        let mut held = false;
        if let Some((_, begin, _)) = &source_loan {
            for loan in &mut state.loans {
                if loan.owner == ActiveLoanOwner::Call(inner) && loan.origin == *begin {
                    loan.owner = owner;
                    held = true;
                }
            }
        }
        let Some((argument, _, origin)) = source_loan.filter(|_| held) else {
            return self.emit_borrow_binding_diagnostic(
                codes::UNSUPPORTED_BORROW_FLOW,
                "borrow result read has no proven stable source loan",
                self.parsed.ast().expressions().get(call)?.span(),
            );
        };
        self.borrow_results.reads.insert(
            inner,
            BorrowReadFact {
                consumer: self.unit_expression(consumer),
                operand: self.unit_expression(operand),
                source_loan: BorrowSourceLoan {
                    call: inner,
                    argument,
                },
                origin,
            },
        );
        Ok(())
    }

    /// 使用处已完成或提前离开：结束它持有的全部来源借用。
    pub(in super::super) fn end_held_reads(&self, consumer: ExpressionId, flows: &mut Flows) {
        let owner = ActiveLoanOwner::BinaryRead(self.unit_expression(consumer));
        for edge in flows.states_mut() {
            edge.loans.retain(|loan| loan.owner != owner);
        }
    }

    /// 已登记的只读使用；`operand` 是运算、字符串的操作数，或自行读取的成员表达式。
    pub(in super::super) fn borrow_read_fact(
        &self,
        operand: ExpressionId,
    ) -> Result<Option<&super::ResultRead>, OwnershipCheckingError> {
        Ok(self
            .borrow_result_read(operand)?
            .and_then(|call| self.borrow_results.reads.get(&self.unit_expression(call)))
            .filter(|fact| fact.operand() == self.unit_expression(operand)))
    }
}
