//! SPEC-1333：为只读运算就地借用 MoveOnly 元素，receiver 与 index 各求值一次。
use lang_frontend::parser::BinaryOperator;

use super::*;
use crate::ssa::{
    borrow_result_support::ordinary_local::Policy,
    refine::{BorrowedElement, element_operand::ResultRead},
};

/// 已准入的元素操作数：地址求值可能在 index 处离开当前路径。
pub(in crate::ssa::refine::build) enum ElementRead {
    Loan(ProjectionLoan),
    Diverged,
}

impl Builder<'_, '_> {
    /// `None` 表示不是借用读取的元素。返回的 loans 由调用方在运算完成时逆序结束。
    pub(in crate::ssa::refine::build) fn element_operand_loan(
        &mut self,
        operand: ExpressionId,
    ) -> Result<Option<ElementRead>, LoweringError> {
        if let Some(read) = self.inputs.result_read(operand)
            && !read.copied
        {
            return Ok(Some(
                match self.result_read_loan(&read, self.span(operand))? {
                    Some((loan, created)) => ElementRead::Loan((loan, created, vec![operand])),
                    None => ElementRead::Diverged,
                },
            ));
        }
        let Some(read) = self.inputs.element_operand(operand) else {
            return Ok(None);
        };
        let element = read.element;
        Ok(Some(
            match self.element_loan(&element, self.span(operand))? {
                Some((loan, created, mut reads)) => {
                    reads.push(operand);
                    ElementRead::Loan((loan, created, reads))
                }
                None => ElementRead::Diverged,
            },
        ))
    }

    /// SPEC-1521：读出可复制的结果或字段，随即逆序归还结果与来源的借用。
    pub(in crate::ssa::refine::build) fn copied_result_read(
        &mut self,
        expression: ExpressionId,
        mut read: ResultRead,
        span: Span,
    ) -> Result<Lowered, LoweringError> {
        if !read.copied {
            return Err(error(LoweringErrorKind::UnsupportedNode, span));
        }
        // 普通类的可复制叶字段直接从所属对象读出，不单独借用。
        let leaf = read.fields.last().copied();
        let owner = match read.fields.len() {
            0 | 1 => self.expression_type(read.call)?,
            count => self.c(read.fields[count - 2].ty()),
        };
        let heap_leaf = leaf.filter(|_| !self.is_value_class(owner));
        if heap_leaf.is_some() {
            read.fields.pop();
        }
        let Some((loan, created)) = self.result_read_loan(&read, span)? else {
            return Ok(Lowered::Diverged);
        };
        let op = match heap_leaf {
            Some(leaf) => ROp::HeapFieldRead {
                receiver: loan,
                field: *self
                    .types
                    .field_indices
                    .get(&(owner, leaf.field()))
                    .ok_or_else(|| error(LoweringErrorKind::MissingFact, span))?,
            },
            None => ROp::ReadLoan { loan },
        };
        let value = self.typed_value(op, expression)?;
        for loan in created.into_iter().rev() {
            self.push(ROp::BorrowEnd { loan }, Vec::new(), span)?;
        }
        Ok(Lowered::Value(value))
    }

    /// 调用借用函数一次，再沿字段链借到操作数；返回的 loans 含来源借用，须逆序归还。
    fn result_read_loan(
        &mut self,
        read: &ResultRead,
        span: Span,
    ) -> Result<Option<(Slot, Vec<Slot>)>, LoweringError> {
        // 使用处紧跟调用，与受限局部绑定同样只检查实参形状。
        let Some((mut loan, mut created)) = self.lower_result_call(
            read.call,
            read.source,
            span,
            Some(Policy::Scoped),
            None,
            None,
        )?
        else {
            return Ok(None);
        };
        created.push(loan);
        let mut owner = self.expression_type(read.call)?;
        for projection in &read.fields {
            let field = *self
                .types
                .field_indices
                .get(&(owner, projection.field()))
                .ok_or_else(|| error(LoweringErrorKind::MissingFact, span))?;
            let op = if self.is_value_class(owner) {
                ROp::SharedFieldLoan { base: loan, field }
            } else {
                ROp::SharedHeapFieldLoan { base: loan, field }
            };
            owner = self.c(projection.ty());
            let target = self.ssa_type(owner, span)?;
            loan = self.value(
                op,
                EntityType::Loan {
                    kind: LoanKind::Shared,
                    target,
                },
                span,
            )?;
            created.push(loan);
        }
        Ok(Some((loan, created)))
    }

    /// 把元素借用登记到运算完成为止，右侧提前退出时由同一清理归还。
    pub(in crate::ssa::refine::build) fn hold_element_loan(
        &mut self,
        (loan, created, reads): ProjectionLoan,
        view_reads: &mut Vec<ExpressionId>,
    ) -> Slot {
        self.pending_call_loans.extend(created);
        view_reads.extend(reads);
        loan
    }

    /// 可空元素与 `null` 比较只读取判空标记，读后立即归还借用。
    pub(in crate::ssa::refine::build) fn element_null_comparison(
        &mut self,
        expression: ExpressionId,
        operand: ExpressionId,
        operator: BinaryOperator,
        span: Span,
    ) -> Result<Option<Lowered>, LoweringError> {
        let (source, created, reads) = match self.element_operand_loan(operand)? {
            None => return Ok(None),
            Some(ElementRead::Diverged) => return Ok(Some(Lowered::Diverged)),
            Some(ElementRead::Loan(loan)) => loan,
        };
        let mut result = self.typed_value(ROp::NullableLoanIsNull { source }, expression)?;
        for loan in created.into_iter().rev() {
            self.push(ROp::BorrowEnd { loan }, Vec::new(), span)?;
        }
        for read in reads {
            self.drops(UnitDropPoint::AfterExpression(self.unit(read)))?;
        }
        self.drops(UnitDropPoint::AfterBinaryOperands(self.unit(expression)))?;
        if operator == BinaryOperator::NotEqual {
            result = self.typed_value(ROp::BooleanNot { operand: result }, expression)?;
        }
        Ok(Some(Lowered::Value(result)))
    }

    /// `inout` 形参的 `List` 元素只能经共享借用读取：下标求值完成后从独占借用取短暂的共享再借用，
    /// 由调用方随 `created` 归还。其他来源原样返回。
    pub(in crate::ssa::refine::build) fn list_read_owner(
        &mut self,
        owner: Slot,
        created: &mut Vec<Slot>,
        span: Span,
    ) -> Result<Slot, LoweringError> {
        let Some(&EntityType::Loan {
            kind: LoanKind::Exclusive,
            target,
        }) = self.body.slots.get(owner.0)
        else {
            return Ok(owner);
        };
        if !matches!(
            self.types.ssa_types.get(target.index()),
            Some(crate::ssa::model::SsaTypeKind::SequentialContainer {
                kind: crate::ssa::model::SequentialContainerKind::List,
                ..
            })
        ) {
            return Ok(owner);
        }
        let shared = self.value(
            ROp::SharedReborrow { source: owner },
            EntityType::Loan {
                kind: LoanKind::Shared,
                target,
            },
            span,
        )?;
        created.push(shared);
        Ok(shared)
    }

    pub(in crate::ssa::refine::build) fn element_loan(
        &mut self,
        element: &BorrowedElement,
        span: Span,
    ) -> Result<Option<ProjectionLoan>, LoweringError> {
        let receiver = element.receiver.expression();
        let root = self.ungrouped_expr(receiver)?;
        let parent = self.inputs.move_only_element(receiver);
        // 省略接收者的字段 `ms` 也写成名字，但它是 `this.ms`，不是局部。
        let projected = self
            .inputs
            .typed
            .aggregate_projection(self.unit(root))
            .is_some();
        let (owner, mut created, reads) = if element.range {
            let symbol = self.named_container_symbol(receiver, span)?;
            let (view, created) = self.view_descriptor_loan(symbol, span)?;
            (view, created, Vec::new())
        } else if let Some(held) = self.held_container(receiver)? {
            (held, Vec::new(), Vec::new())
        } else if let Some(view) = self.narrowed_view(receiver)? {
            (view, Vec::new(), Vec::new())
        } else if !projected && let Ok(symbol) = self.named_container_symbol(receiver, span) {
            let owner = self
                .borrowed
                .get(&symbol)
                .or_else(|| self.bindings.get(&symbol))
                .copied()
                .ok_or_else(|| error(LoweringErrorKind::MissingFact, span))?;
            (owner, Vec::new(), Vec::new())
        } else if let Some(parent) = parent {
            let Some(loan) = self.element_loan(&parent, self.span(receiver))? else {
                return Ok(None);
            };
            self.note_index_receiver(receiver, &loan.1)?;
            loan
        } else if let Some((rc_root, _)) = self.inputs.rc_value_access(receiver) {
            let (loan, created, mut reads) = self.rc_payload_loan(rc_root, self.span(receiver))?;
            self.note_index_receiver(receiver, &created)?;
            reads.push(receiver);
            (loan, created, reads)
        } else if projected {
            let container_ty = self.expression_type(receiver)?;
            let (loan, created, mut reads) = self
                .borrowed_string_field_loan(receiver, container_ty, span)?
                .ok_or_else(|| error(LoweringErrorKind::UnsupportedNode, span))?;
            self.note_index_receiver(receiver, &created)?;
            reads.push(receiver);
            (loan, created, reads)
        } else {
            let Some(owner) = self.required(receiver)? else {
                return Ok(None);
            };
            (owner, Vec::new(), Vec::new())
        };
        let Some(index) = self.lower_index_with_receiver(
            element.index.expression(),
            &created,
            IndexReceiver::Other,
        )?
        else {
            return Ok(None);
        };
        let owner = self.list_read_owner(owner, &mut created, span)?;
        let target = self.ssa_type(self.c(element.element), span)?;
        let place = self.value(
            if element.range {
                ROp::RangeElementPlace { view: owner, index }
            } else {
                ROp::ContainerElementPlace { owner, index }
            },
            EntityType::Place(target),
            span,
        )?;
        let loan = self.value(
            ROp::BorrowBegin {
                place,
                kind: LoanKind::Shared,
            },
            EntityType::Loan {
                kind: LoanKind::Shared,
                target,
            },
            span,
        )?;
        created.push(loan);
        Ok(Some((loan, created, reads)))
    }
}
