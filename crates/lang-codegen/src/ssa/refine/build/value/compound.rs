//! Compound-assignment lowering (`+=`, `-=`, `*=`, `/=`, `%=`) in the refined CFG.
use lang_frontend::{
    ast::ExpressionId,
    ownership_checking::UnitDropPoint,
    parser::{AssignmentOperator, Expression},
    source::Span,
    type_checking::{UnitTypeId, UnitTypeKind},
};

use super::super::{Builder, IndexReceiver, Lowered};
use crate::ssa::{
    integer::assignment_operator,
    lowering_support::{LoweringError, LoweringErrorKind, error, is_float_builtin},
    model::EntityType,
    refine::body::{RAbort, ROp, RTerm, Slot},
};

impl Builder<'_, '_> {
    pub(in crate::ssa::refine::build) fn scalar_compound_arithmetic(
        &mut self,
        current: Slot,
        right: Slot,
        target_type: UnitTypeId,
        operator: AssignmentOperator,
        span: Span,
    ) -> Result<Slot, LoweringError> {
        let ty = self.ssa_type(target_type, span)?;
        let operator = assignment_operator(operator)
            .ok_or_else(|| error(LoweringErrorKind::UnsupportedNode, span))?;
        if matches!(
            self.inputs.typed.types().get(target_type),
            Some(UnitTypeKind::Builtin(builtin)) if is_float_builtin(*builtin)
        ) {
            self.value(
                ROp::FloatArithmetic {
                    operator: operator.into(),
                    left: current,
                    right: Some(right),
                },
                EntityType::Value(ty),
                span,
            )
        } else {
            let boolean = self
                .inputs
                .typed
                .types()
                .builtin(lang_frontend::type_checking::BuiltinType::Boolean)
                .ok_or_else(|| error(LoweringErrorKind::MissingFact, span))?;
            let boolean = self.ssa_type(boolean, span)?;
            let result = self.body.slot(EntityType::Value(ty));
            let failed = self.body.slot(EntityType::Value(boolean));
            self.push(
                ROp::CheckedArithmetic {
                    operator,
                    left: current,
                    right,
                },
                vec![result, failed],
                span,
            )?;
            let abort = self.body.block();
            let success = self.body.block();
            self.terminate(
                RTerm::Branch {
                    condition: failed,
                    when_true: abort,
                    when_false: success,
                },
                span,
            )?;
            self.block = Some(abort);
            self.terminate(
                RTerm::Abort(RAbort::CheckedArithmetic {
                    operator,
                    divisor: right,
                }),
                span,
            )?;
            self.block = Some(success);
            Ok(result)
        }
    }

    pub(in crate::ssa::refine::build) fn compound_assignment(
        &mut self,
        expression: ExpressionId,
        target: ExpressionId,
        operator: AssignmentOperator,
        value: ExpressionId,
        span: Span,
    ) -> Result<Lowered, LoweringError> {
        if self.is_field_target(target) {
            return self.field_compound_assignment(expression, target, operator, value, span);
        }
        if self.is_element_target(target) {
            return self.element_compound_assignment(expression, target, operator, value, span);
        }
        let symbol = self.reference(self.span(target))?;
        let target_type = self.expression_type(target)?;
        if let Some(loan) = self.inout_loan(symbol) {
            let ty = self.ssa_type(target_type, span)?;
            // Capture the current inout value before the RHS can read or mutate it.
            let current = self.value(ROp::ReadLoan { loan }, EntityType::Value(ty), span)?;
            let Some(right) = self.required(value)? else {
                return Ok(Lowered::Diverged);
            };
            let result =
                self.scalar_compound_arithmetic(current, right, target_type, operator, span)?;
            self.end_views_of(symbol, span)?;
            self.push(
                ROp::LoanMutate {
                    loan,
                    value: result,
                },
                Vec::new(),
                span,
            )?;
            self.forget_narrowing(symbol);
            return Ok(Lowered::Unit);
        }
        let binding = *self
            .bindings
            .get(&symbol)
            .ok_or_else(|| error(LoweringErrorKind::MissingFact, span))?;
        // Capture the local before the RHS can reassign it on a branch.
        let current = self.body.slot(self.body.slots[binding.0]);
        self.push(ROp::Alias { source: binding }, vec![current], span)?;
        let Some(right) = self.required(value)? else {
            return Ok(Lowered::Diverged);
        };
        let result =
            self.scalar_compound_arithmetic(current, right, target_type, operator, span)?;
        self.end_views_of(symbol, span)?;
        self.sync_dead();
        self.dead.remove(&symbol);
        self.push(ROp::Alias { source: result }, vec![binding], span)?;
        self.forget_narrowing(symbol);
        Ok(Lowered::Unit)
    }

    fn element_compound_assignment(
        &mut self,
        assignment: ExpressionId,
        target: ExpressionId,
        operator: AssignmentOperator,
        value: ExpressionId,
        span: Span,
    ) -> Result<Lowered, LoweringError> {
        let mut root_target = target;
        while let (Expression::Group { expression: inner }, _) = self.node(root_target)? {
            root_target = inner;
        }
        let descriptor = self
            .inputs
            .typed
            .element_place(self.unit(root_target))
            .ok_or_else(|| error(LoweringErrorKind::MissingFact, span))?;
        let receiver = descriptor.receiver();
        let receiver_expr = receiver.expression();
        let Some(address) = self.receiver_address(receiver_expr, span)? else {
            let replaced =
                self.collect_drops(UnitDropPoint::AfterReplacement(self.unit(assignment)));
            self.finish_drops(&replaced);
            return Ok(Lowered::Diverged);
        };
        let is_field = address.0.is_some() || self.inputs.is_field_projection(receiver_expr);
        let (symbol, inout_array) = if is_field {
            (None, None)
        } else {
            let symbol = self.named_container_symbol(receiver_expr, span)?;
            let parent = if let Some(parent) = self.writable_loan(receiver_expr, symbol)? {
                if self
                    .inputs
                    .inout_mutable_element_formal(self.unit(root_target))
                    != Some(symbol)
                {
                    return Err(error(LoweringErrorKind::MissingFact, span));
                }
                Some(parent)
            } else {
                None
            };
            (Some(symbol), parent)
        };
        let Some(index) = self.lower_index_with_receiver(
            descriptor.index().expression(),
            &[],
            IndexReceiver::Other,
        )?
        else {
            let replaced =
                self.collect_drops(UnitDropPoint::AfterReplacement(self.unit(assignment)));
            self.finish_drops(&replaced);
            return Ok(Lowered::Diverged);
        };
        let index = self.snapshot_binding_if_name(descriptor.index().expression(), index)?;
        // 元素槽位定位与边界检查必须先于 RHS 求值，否则 RHS 副作用会在越界 abort 前生效。
        let element_ty = self.c(descriptor.element_type());
        let ssa_element_ty = self.ssa_type(element_ty, span)?;
        let current = if is_field {
            let field_loans = self.projected_receiver_loans(receiver_expr, &address, span)?;
            let parent = field_loans
                .last()
                .ok_or_else(|| error(LoweringErrorKind::MissingFact, span))?
                .loan;
            let read_loan = self.borrow_exclusive_element(parent, index, ssa_element_ty, span)?;
            let value = self.value(
                ROp::ReadLoan { loan: read_loan },
                EntityType::Value(ssa_element_ty),
                span,
            )?;
            self.push(ROp::BorrowEnd { loan: read_loan }, Vec::new(), span)?;
            for field_loan in field_loans.into_iter().rev() {
                self.end_owner_loan(field_loan, span)?;
            }
            value
        } else if let Some(parent) = inout_array {
            let read_loan = self.borrow_exclusive_element(parent, index, ssa_element_ty, span)?;
            let value = self.value(
                ROp::ReadLoan { loan: read_loan },
                EntityType::Value(ssa_element_ty),
                span,
            )?;
            self.push(ROp::BorrowEnd { loan: read_loan }, Vec::new(), span)?;
            value
        } else {
            let symbol = symbol.ok_or_else(|| error(LoweringErrorKind::MissingFact, span))?;
            let initial_owner = match self.narrowed_view(receiver_expr)? {
                Some(view) => view,
                None => *self
                    .bindings
                    .get(&symbol)
                    .ok_or_else(|| error(LoweringErrorKind::MissingFact, span))?,
            };
            let place = self.body.slot(EntityType::Place(ssa_element_ty));
            self.push(
                ROp::ContainerElementPlace {
                    owner: initial_owner,
                    index,
                },
                vec![place],
                span,
            )?;
            let value = self.body.slot(EntityType::Value(ssa_element_ty));
            self.push(ROp::ReadPlace { place }, vec![value], span)?;
            value
        };
        let Some(right) = self.required(value)? else {
            let replaced =
                self.collect_drops(UnitDropPoint::AfterReplacement(self.unit(assignment)));
            self.finish_drops(&replaced);
            return Ok(Lowered::Diverged);
        };
        self.deliver(value);
        let result = self.scalar_compound_arithmetic(current, right, element_ty, operator, span)?;
        if is_field {
            let field_loans = self.projected_receiver_loans(receiver_expr, &address, span)?;
            let parent = field_loans
                .last()
                .ok_or_else(|| error(LoweringErrorKind::MissingFact, span))?
                .loan;
            let loan = self.borrow_exclusive_element(parent, index, ssa_element_ty, span)?;
            self.push(
                ROp::LoanMutate {
                    loan,
                    value: result,
                },
                Vec::new(),
                span,
            )?;
            self.push(ROp::BorrowEnd { loan }, Vec::new(), span)?;
            for field_loan in field_loans.into_iter().rev() {
                self.end_owner_loan(field_loan, span)?;
            }
            self.drops(UnitDropPoint::AfterExpression(receiver))?;
        } else if let Some(parent) = inout_array {
            let loan = self.borrow_exclusive_element(parent, index, ssa_element_ty, span)?;
            self.push(
                ROp::LoanMutate {
                    loan,
                    value: result,
                },
                Vec::new(),
                span,
            )?;
            self.push(ROp::BorrowEnd { loan }, Vec::new(), span)?;
        } else {
            // RHS 可能重新绑定容器变量，写回必须使用 RHS 之后的绑定。
            let symbol = symbol.ok_or_else(|| error(LoweringErrorKind::MissingFact, span))?;
            let write_owner = self.mutation_owner(receiver_expr, symbol, span)?;
            self.push(
                ROp::ContainerReplace {
                    owner: write_owner.slot,
                    index,
                    value: result,
                },
                Vec::new(),
                span,
            )?;
            self.finish_mutation(write_owner, span)?;
        }
        let replaced = self.collect_drops(UnitDropPoint::AfterReplacement(self.unit(assignment)));
        self.finish_drops(&replaced);
        Ok(Lowered::Unit)
    }
}
