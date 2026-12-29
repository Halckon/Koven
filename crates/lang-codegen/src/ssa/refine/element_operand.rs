//! SPEC-1333：只读运算（比较、String 拼接、插值）借用的 MoveOnly 容器元素。
use lang_frontend::{
    ast::ExpressionId,
    ownership_checking::{BorrowSourceLoan, LoanKind, UnitLoanTarget},
    type_checking::{
        Copyability, UnitAggregateProjectionDescriptor, UnitAggregateProjectionKind,
        UnitAggregateProjectionReceiver, UnitElementPlaceDescriptor, UnitExpressionId,
    },
};

use super::{BorrowedElement, RefineInputs};

/// 一次元素读取的地址与前端发布的借用来源。
pub(super) struct ElementOperand<'a> {
    pub(super) element: BorrowedElement,
    pub(super) target: &'a UnitLoanTarget,
}

/// SPEC-1521：一处同步只读位置使用的借用结果，以及从结果到操作数的字段链（由内到外）。
pub(super) struct ResultRead {
    pub(super) call: ExpressionId,
    pub(super) source: BorrowSourceLoan<UnitExpressionId>,
    pub(super) fields: Vec<UnitAggregateProjectionDescriptor>,
    /// 具体类型可复制：读出后立即归还借用；否则借用保持到使用处完成。
    pub(super) copied: bool,
}

impl RefineInputs<'_> {
    /// 前端登记为只读使用的借用结果；分组括号透明，字段链的中间成员不单独算使用处。
    pub(super) fn result_read(&self, operand: ExpressionId) -> Option<ResultRead> {
        let reads = self.owned.borrow_results().reads();
        if reads.is_empty() {
            return None;
        }
        let ungroup = |expression| {
            crate::ssa::borrow_result_support::ungroup(self.parsed, expression, self.span).ok()
        };
        let root = ungroup(operand)?;
        let mut call = root;
        let mut fields = Vec::new();
        while let Some(field) = self
            .typed
            .aggregate_projection(UnitExpressionId::new(self.source_unit, call))
        {
            let UnitAggregateProjectionReceiver::Expression(receiver) = field.receiver() else {
                return None;
            };
            if field.kind() != UnitAggregateProjectionKind::Field
                || receiver.source_unit() != self.source_unit
            {
                return None;
            }
            fields.push(field);
            call = ungroup(receiver.expression())?;
        }
        fields.reverse();
        let fact = reads.get(&UnitExpressionId::new(self.source_unit, call))?;
        if ungroup(fact.operand().expression())? != root {
            return None;
        }
        let ty = self.concrete(
            self.typed
                .expression_type(UnitExpressionId::new(self.source_unit, root))?,
        )?;
        Some(ResultRead {
            call,
            source: fact.source_loan(),
            fields,
            copied: self.typed.copyability(ty) == Copyability::Copyable,
        })
    }

    /// 操作数表达式只属于一个运算，故按操作数即可唯一定位前端的 shared loan。
    /// 泛型模板的元素在具体化后可能是 Copyable，此时沿用普通按值读取。
    pub(super) fn element_operand(&self, operand: ExpressionId) -> Option<ElementOperand<'_>> {
        let element = self.move_only_element(operand)?;
        let argument = UnitExpressionId::new(self.source_unit, operand);
        let loan = self
            .owned
            .loans()
            .iter()
            .find(|loan| loan.argument() == argument && loan.kind() == LoanKind::Shared)?;
        Some(ElementOperand {
            element,
            target: loan.target(),
        })
    }

    /// 按值读取的元素及其 receiver 是否为 `View`。`View` 只有 Copyable 元素可以按值取得（SPEC-1336）；
    /// 顺序容器维持原有判断。
    pub(super) fn value_element(
        &self,
        id: UnitExpressionId,
    ) -> Option<(UnitElementPlaceDescriptor, bool)> {
        if let Some(place) = self.typed.element_place(id) {
            return Some((place, false));
        }
        let range = self.typed.range_element_place(id)?;
        let ty = self.concrete(range.element_type())?;
        (self.typed.copyability(ty) == Copyability::Copyable)
            .then(|| (range.as_list_element(), true))
    }

    /// 具体类型仍为 MoveOnly 的容器元素；分组括号透明。
    pub(super) fn move_only_element(&self, expression: ExpressionId) -> Option<BorrowedElement> {
        let root =
            crate::ssa::borrow_result_support::ungroup(self.parsed, expression, self.span).ok()?;
        let element = self.borrowed_element(UnitExpressionId::new(self.source_unit, root))?;
        let ty = self.concrete(element.element)?;
        (self.typed.copyability(ty) == Copyability::MoveOnly).then_some(element)
    }
}
