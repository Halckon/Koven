//! SPEC-1333：只读运算（比较、String 拼接、字符串插值）按共享借用读取 MoveOnly 容器元素。
//!
//! 元素不移动也不复制，因此借用必须从操作数求值起保持到整个运算完成（Guide 12）。

use super::{
    AccessKind, ActiveLoan, ActiveLoanOwner, ActiveLoanTarget, Checker, ExpressionUse, Flows,
    OwnershipCheckingError, State,
};
use crate::{
    ast::ExpressionId,
    diagnostic::codes,
    ownership_checking::{
        LoanKind, UnitClosureCaptureDescriptor, UnitClosureCaptureSource, UnitLoanFact,
        UnitLoanTarget, UnitOwnershipPlace,
    },
    parser::{BinaryOperator, Expression},
    type_checking::{
        BuiltinType, Copyability, IntrinsicTypeConstructor, UnitExpressionId, UnitTypeKind,
    },
};

impl Checker<'_> {
    /// 操作数是否为按借用读取的元素；分组括号透明，Copyable 元素仍按值读取。
    pub(super) fn is_element_read(
        &self,
        operand: ExpressionId,
    ) -> Result<bool, OwnershipCheckingError> {
        let root = self.element_read_root(operand)?;
        let id = self.unit_expression(root);
        let element = self
            .typed
            .element_place(id)
            .map(|place| place.element_type())
            .or_else(|| {
                self.typed
                    .range_element_place(id)
                    .map(|place| place.element_type())
            });
        let ty = match element {
            Some(ty) => Some(ty),
            // SPEC-1380：具名容器元素的 MoveOnly 字段（`xs[0].name`）借用同一个元素。
            None if self.element_field_place(root)?.is_some() => self.typed.expression_type(id),
            None => None,
        };
        Ok(ty.is_some_and(|ty| self.typed.copyability(ty) == Copyability::MoveOnly))
    }

    /// 临时容器的 String 字段也要按地址求值，借出时再诊断缺少具名来源。
    pub(super) fn is_binary_element_read(
        &self,
        operand: ExpressionId,
    ) -> Result<bool, OwnershipCheckingError> {
        Ok(self.is_element_read(operand)?
            || (self
                .typed
                .types()
                .builtin(BuiltinType::String)
                .is_some_and(|string| {
                    self.typed.expression_type(self.unit_expression(operand)) == Some(string)
                })
                && self.is_element_field_projection(operand)?))
    }

    /// 比较或 `+` 的任一侧读取 MoveOnly 元素时，整个运算须走两侧只读的路径。
    pub(super) fn reads_element_operand(
        &self,
        left: ExpressionId,
        operator: BinaryOperator,
        right: ExpressionId,
    ) -> Result<bool, OwnershipCheckingError> {
        Ok(operator.reads_operands_in_place()
            && (self.is_element_read(left)? || self.is_element_read(right)?))
    }

    /// 在前一操作数的正常出口上借出元素。`consumer` 是运算本身或整个字符串，
    /// 借用由调用方在该表达式完成时统一结束。
    pub(super) fn chain_element_read(
        &mut self,
        mut flows: Flows,
        consumer: ExpressionId,
        operand: ExpressionId,
    ) -> Result<Flows, OwnershipCheckingError> {
        let Some(state) = flows.next.take() else {
            return Ok(flows);
        };
        let before = self.diagnostics.len();
        // 先求 receiver，再求 index，各一次；地址求值本身不读取元素。
        let mut read = self.check_expression(
            operand,
            state,
            ExpressionUse::Place {
                parameter_span: None,
            },
        )?;
        if let Some(next) = read.next.as_mut()
            && self.diagnostics.len() == before
        {
            self.lend_element(consumer, operand, next)?;
        }
        flows.merge(read);
        Ok(flows)
    }

    fn lend_element(
        &mut self,
        consumer: ExpressionId,
        operand: ExpressionId,
        state: &mut State,
    ) -> Result<(), OwnershipCheckingError> {
        let span = self.parsed.ast().expressions().get(operand)?.span();
        let target = if let Some(place) = self.element_read_place(operand)? {
            if !self.access_place(&place, AccessKind::SharedLoan, span, None, state)? {
                return Ok(());
            }
            let place = self.canonical_borrow_place(&place, state);
            state.loans.push(ActiveLoan {
                owner: ActiveLoanOwner::BinaryRead(self.unit_expression(consumer)),
                target: ActiveLoanTarget::Place(place.clone()),
                kind: LoanKind::Shared,
                reserved: false,
                origin: span,
            });
            UnitLoanTarget::Place(place)
        } else if !self.is_element_field_projection(operand)?
            && let Some(owner) = self.element_read_temporary(operand)?
        {
            UnitLoanTarget::Temporary(owner)
        } else {
            // 元素之后再投影字段（`xs[0].names[1]`）没有可表示的来源，与 Borrow 实参同样拒绝。
            return self.emit_borrow_binding_diagnostic(
                codes::UNSUPPORTED_BORROW_FLOW,
                "borrowing this container element is not yet supported",
                span,
            );
        };
        self.push_loan(UnitLoanFact::new(
            self.unit_expression(consumer),
            self.unit_expression(operand),
            target,
            LoanKind::Shared,
            span,
            self.parsed.ast().expressions().get(consumer)?.span(),
            None,
        ))?;
        Ok(())
    }

    /// 元素借用的具名来源。`View` 的下标没有通用元素 place，只在此处按其绑定构造。
    pub(super) fn element_read_place(
        &self,
        operand: ExpressionId,
    ) -> Result<Option<UnitOwnershipPlace>, OwnershipCheckingError> {
        let root = self.element_read_root(operand)?;
        if let Some(place) = self.loan_place(root)? {
            return Ok(Some(place));
        }
        let Some(range) = self.typed.range_element_place(self.unit_expression(root)) else {
            return Ok(None);
        };
        let Some(mut place) = self.place(range.receiver().expression())? else {
            return Ok(None);
        };
        place.push_element(
            crate::ownership_checking::element_index::element_index_identity(
                self.sources,
                self.parsed,
                range.index().expression(),
            )?,
        );
        Ok(Some(place))
    }

    /// 元素所在的临时容器；其 owner 须存活到整个运算完成。
    pub(super) fn element_read_temporary(
        &self,
        operand: ExpressionId,
    ) -> Result<Option<UnitExpressionId>, OwnershipCheckingError> {
        self.temporary_projection_owner(self.element_read_root(operand)?)
    }

    /// 原生闭包环境不能保存 `View` 描述符的借用，具名形参的捕获须在检查阶段拒绝（SPEC-1336）。
    /// 可信扩展的接收者 `this` 只供标准库的列表初始化器使用，由专门的同步路径承载。
    pub(super) fn captures_view_parameter(
        &self,
        capture: &UnitClosureCaptureDescriptor,
    ) -> Result<bool, OwnershipCheckingError> {
        let UnitClosureCaptureSource::Symbol(symbol) = capture.source() else {
            return Ok(false);
        };
        let is_view = self
            .typed
            .symbol_type(symbol)
            .and_then(|ty| self.typed.types().get(ty))
            .is_some_and(|ty| {
                matches!(
                    ty,
                    UnitTypeKind::Intrinsic {
                        constructor: IntrinsicTypeConstructor::View,
                        ..
                    }
                )
            });
        Ok(is_view && self.sources.slice(capture.reference_span())? != "this")
    }

    fn element_read_root(
        &self,
        mut operand: ExpressionId,
    ) -> Result<ExpressionId, OwnershipCheckingError> {
        while let Expression::Group { expression } =
            self.parsed.ast().expressions().get(operand)?.payload()
        {
            operand = *expression;
        }
        Ok(operand)
    }
}
