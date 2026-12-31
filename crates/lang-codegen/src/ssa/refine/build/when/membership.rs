//! `when` 条件 `in c` / `!in c`：Map 查询与顺序容器比较函数调用（SPEC-0981）。
use lang_frontend::{
    ast::ExpressionId,
    ownership_checking::UnitDropPoint,
    parser::WhenCondition,
    source::Span,
    type_checking::{ExpressionCategory, UnitExpressionId, UnitTypeId},
};

use super::{super::callable::ProjectionLoan, Builder, WhenSubject};
use crate::ssa::{
    lowering_support::{LoweringError, LoweringErrorKind, error},
    model::{EntityType, LoanKind},
    refine::body::{BlockRef, ROp, RTerm, Slot},
};

impl Builder<'_, '_> {
    /// 已求值的主体与只在本条件被尝试时求值的 `c` 都以 Borrow 参与；判定后进入两条出边之一。
    pub(super) fn when_membership(
        &mut self,
        site: (UnitExpressionId, usize, usize),
        (subject_expression, subject): (Option<ExpressionId>, Option<WhenSubject>),
        condition: &WhenCondition,
        (matched, next): (BlockRef, BlockRef),
        span: Span,
    ) -> Result<(), LoweringError> {
        let missing = || error(LoweringErrorKind::MissingFact, span);
        let subject_expression = subject_expression.ok_or_else(missing)?;
        let value = match subject {
            Some(WhenSubject::Value(value)) => value,
            Some(WhenSubject::CopyableNullable { owner, .. }) => owner,
            _ => return Err(error(LoweringErrorKind::InvalidModel, span)),
        };
        if let Some(fact) = self
            .inputs
            .map_when_selector(site, subject_expression, condition)
        {
            return self.map_when_contains(fact, value, subject_expression, (matched, next), span);
        }
        let fact = self
            .inputs
            .sequential_when_selector(site, subject_expression, condition)
            .ok_or_else(missing)?;
        let receiver = fact.receiver().expression();
        self.reject_early_map_selector_drops(receiver, span)?;
        let callee = self
            .inputs
            .source_plan
            .when_membership_key(self.inputs.source_token, fact.receiver())
            .and_then(|key| self.inputs.function_ids.get(key))
            .copied()
            .ok_or_else(missing)?;
        let Some((container, containers, reads)) =
            self.when_container_loan(receiver, self.c(fact.container_type()))?
        else {
            return Ok(());
        };
        let (element, elements) = self.when_subject_element(
            value,
            subject_expression,
            self.c(fact.element_type()),
            span,
        )?;
        let boolean = self.boolean_type(span)?;
        let found = self.value(
            ROp::DirectCall {
                callee,
                receiver: None,
                arguments: vec![container, element],
            },
            EntityType::Value(boolean),
            self.span(receiver),
        )?;
        for loan in elements.into_iter().rev() {
            self.push(ROp::BorrowEnd { loan }, Vec::new(), span)?;
        }
        for loan in containers.into_iter().rev() {
            self.push(ROp::BorrowEnd { loan }, Vec::new(), span)?;
        }
        for read in reads {
            self.drops(UnitDropPoint::AfterExpression(self.unit(read)))?;
        }
        let (control, entry, alternative) = site;
        self.drops(UnitDropPoint::WhenComparisonCompleted {
            control,
            entry,
            alternative,
        })?;
        let (when_true, when_false) = if fact.negated() {
            (next, matched)
        } else {
            (matched, next)
        };
        self.terminate(
            RTerm::Branch {
                condition: found,
                when_true,
                when_false,
            },
            span,
        )
    }

    /// 返回容器借用、判定后结束的借用与需要补清理点的读取；`c` 不能正常完成时为 `None`。
    fn when_container_loan(
        &mut self,
        receiver: ExpressionId,
        container: UnitTypeId,
    ) -> Result<Option<ProjectionLoan>, LoweringError> {
        let span = self.span(receiver);
        if self.inputs.is_field_projection(receiver) {
            let (loan, created, mut reads) = self.field_projection_loan(receiver, span)?;
            reads.push(receiver);
            return Ok(Some((loan, created, reads)));
        }
        let Some((loan, created, mut reads)) =
            self.shared_container_receiver(receiver, receiver, container, span)?
        else {
            return Ok(None);
        };
        // 临时容器在求值时已处理自身的清理点。
        if self.inputs.typed.expression_category(self.unit(receiver))
            != Some(ExpressionCategory::Temporary)
        {
            reads.push(receiver);
        }
        Ok(Some((loan, created, reads)))
    }

    /// 主体值作为 `element` 借用；主体为非空而元素可空时只放宽外层可空性。
    pub(in crate::ssa::refine::build) fn when_subject_element(
        &mut self,
        subject: Slot,
        expression: ExpressionId,
        element: UnitTypeId,
        span: Span,
    ) -> Result<(Slot, Vec<Slot>), LoweringError> {
        let actual = self.expression_type(expression)?;
        let mut created = Vec::new();
        let loan = match self.body.slots[subject.0] {
            EntityType::Loan {
                kind: LoanKind::Shared,
                ..
            } => subject,
            EntityType::Value(_) => {
                let value = if self.move_only(actual) {
                    subject
                } else {
                    self.adapt(subject, expression, element)?
                };
                let loan = self.lend(value, LoanKind::Shared, span)?.loan;
                created.push(loan);
                loan
            }
            EntityType::Loan { .. } => {
                let (loan, scoped) = self.text_comparison_operand(subject, span)?;
                created.extend(scoped);
                loan
            }
            EntityType::Place(_) => return Err(error(LoweringErrorKind::InvalidModel, span)),
        };
        if !self.move_only(actual) {
            return Ok((loan, created));
        }
        let loan = self.widen_lent_view(loan, actual, element, &mut created, span)?;
        Ok((loan, created))
    }
}
