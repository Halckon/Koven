//! Field assignment evaluates the replacement before acquiring exclusive access.
use super::{
    Builder, Lowered,
    value::field::{OwnerLoan, OwnerRef},
};
use crate::ssa::{
    lowering_support::{LoweringError, LoweringErrorKind, error},
    model::{EntityType, LoanKind},
    refine::body::{ROp, Slot},
};
use lang_frontend::{
    ast::ExpressionId,
    ownership_checking::UnitDropPoint,
    parser::{AssignmentOperator, Expression},
    source::Span,
    type_checking::{
        UnitAggregateProjectionDescriptor, UnitAggregateProjectionKind,
        UnitAggregateProjectionReceiver,
    },
};

impl Builder<'_, '_> {
    pub(super) fn argument_owned_class(
        &mut self,
        expression: ExpressionId,
        span: Span,
    ) -> Result<Option<Slot>, LoweringError> {
        let Ok(symbol) = self.named_container_symbol(expression, span) else {
            return Ok(None);
        };
        // 它的某个字段正被遍历或由 `borrow val` 借着时，也只能独占借用另一个字段。
        let iterating = self.iterates_field_of(symbol);
        if self.pending_call_loans.is_empty() && !iterating {
            return Ok(None);
        }
        let narrowed = self.narrowed_view(expression)?.is_some();
        if iterating && (narrowed || self.is_value_class(self.expression_type(expression)?)) {
            // 写入须先从可空层取出整个对象，或整体替换值类，而遍历还借着它。
            return Err(error(LoweringErrorKind::UnsupportedNode, span));
        }
        self.owned_class(expression, symbol)
    }

    /// 未判空、由当前函数拥有的普通类局部；它的各字段可以分别借用。
    fn owned_class(
        &mut self,
        expression: ExpressionId,
        symbol: lang_frontend::name_resolution::UnitSymbolId,
    ) -> Result<Option<Slot>, LoweringError> {
        if self.borrowed.contains_key(&symbol)
            || self.narrowed_view(expression)?.is_some()
            || !self.is_class(self.expression_type(expression)?)
        {
            return Ok(None);
        }
        Ok(self.bindings.get(&symbol).copied().filter(|slot| {
            matches!(self.body.slots[slot.0], EntityType::Value(ty)
                if self.types.heap_payloads.contains_key(&ty))
        }))
    }

    /// `owner.f = v` on a plain class owner: a local, an Inout parameter or the Inout
    /// receiver (explicit or implicit `this`).
    pub(in crate::ssa::refine::build) fn field_assignment(
        &mut self,
        assignment: ExpressionId,
        mut target: ExpressionId,
        value: ExpressionId,
        span: Span,
    ) -> Result<Lowered, LoweringError> {
        if let Some(path) = self.inputs.element_field_path(target) {
            let operator = AssignmentOperator::Assign;
            return self.element_field_assignment(assignment, operator, value, &path, span);
        }
        while let Ok(node) = self.inputs.parsed.ast().expressions().get(target)
            && let Expression::Group { expression } = node.payload()
        {
            target = *expression;
        }
        let projection = self
            .inputs
            .typed
            .aggregate_projection(self.unit(target))
            .ok_or_else(|| error(LoweringErrorKind::MissingFact, span))?;
        let (owner, owner_type, _) = self.projection_owner(projection.receiver(), span)?;
        let field = self
            .types
            .field_indices
            .get(&(owner_type, projection.field()))
            .copied()
            .ok_or_else(|| error(LoweringErrorKind::MissingFact, span))?;
        // Guide: the RHS is evaluated before the old value is dropped and replaced.
        let Some(replacement) = self.required_element(value)? else {
            let replaced =
                self.collect_drops(UnitDropPoint::BeforeReplacement(self.unit(assignment)));
            self.finish_drops(&replaced);
            return Ok(Lowered::Diverged);
        };
        let replacement = self.adapt(replacement, value, self.c(projection.ty()))?;
        self.deliver(value);
        let nested = match projection.receiver() {
            UnitAggregateProjectionReceiver::Expression(receiver)
                if self.field_projection(receiver.expression()).is_some() =>
            {
                Some(receiver.expression())
            }
            _ => None,
        };
        let direct = match owner {
            OwnerRef::Expression(expression) if nested.is_none() => {
                self.argument_owned_class(expression, span)?
            }
            OwnerRef::Expression(_) | OwnerRef::This(_) => None,
        };
        if let Some(receiver) = nested {
            // SPEC-0952：复用单层 HeapFieldReplace，只把接收者借用换成逐层独占字段借用。
            let loans = self.nested_owner_loans(receiver, span)?;
            let leaf = loans
                .last()
                .ok_or_else(|| error(LoweringErrorKind::MissingFact, span))?
                .loan;
            self.push(
                ROp::HeapFieldReplace {
                    receiver: leaf,
                    field,
                    value: replacement,
                },
                Vec::new(),
                span,
            )?;
            for loan in loans.into_iter().rev() {
                self.end_owner_loan(loan, span)?;
            }
        } else if let Some(owner) = direct {
            let field_type = self.c(projection.ty());
            let target = self.ssa_type(field_type, span)?;
            let loan = self.borrow_owned_heap_field(owner, field, target, span)?;
            let op = if self.move_only(field_type) {
                ROp::LoanReplace {
                    loan,
                    value: replacement,
                }
            } else {
                ROp::LoanMutate {
                    loan,
                    value: replacement,
                }
            };
            self.push(op, Vec::new(), span)?;
            self.push(ROp::BorrowEnd { loan }, Vec::new(), span)?;
        } else if let Some(parent) = self.held_field_parent(owner, owner_type)? {
            let field_type = self.c(projection.ty());
            self.replace_held_sibling(parent, field, replacement, field_type, span)?;
        } else {
            let loan = self.owner_loan(owner, LoanKind::Exclusive, span)?;
            let op = if self.is_value_class(owner_type) {
                ROp::InlineFieldReplace {
                    receiver: loan.loan,
                    field,
                    value: replacement,
                }
            } else {
                ROp::HeapFieldReplace {
                    receiver: loan.loan,
                    field,
                    value: replacement,
                }
            };
            self.push(op, Vec::new(), span)?;
            self.end_owner_loan(loan, span)?;
        }
        let replaced = self.collect_drops(UnitDropPoint::BeforeReplacement(self.unit(assignment)));
        self.finish_drops(&replaced);
        Ok(Lowered::Unit)
    }

    /// `owner.f op= v` on a numeric class or value-class field: snapshots the pre-RHS field
    /// value, evaluates RHS, computes checked/float arithmetic, and writes back through an
    /// exclusive field borrow.
    pub(in crate::ssa::refine::build) fn field_compound_assignment(
        &mut self,
        assignment: ExpressionId,
        mut target: ExpressionId,
        operator: AssignmentOperator,
        value: ExpressionId,
        span: Span,
    ) -> Result<Lowered, LoweringError> {
        if let Some(path) = self.inputs.element_field_path(target) {
            return self.element_field_assignment(assignment, operator, value, &path, span);
        }
        while let Ok(node) = self.inputs.parsed.ast().expressions().get(target)
            && let Expression::Group { expression } = node.payload()
        {
            target = *expression;
        }
        let projection = self
            .inputs
            .typed
            .aggregate_projection(self.unit(target))
            .ok_or_else(|| error(LoweringErrorKind::MissingFact, span))?;
        let (owner, owner_type, _) = self.projection_owner(projection.receiver(), span)?;
        let field = self
            .types
            .field_indices
            .get(&(owner_type, projection.field()))
            .copied()
            .ok_or_else(|| error(LoweringErrorKind::MissingFact, span))?;
        let field_type = self.c(projection.ty());
        let ssa_field_ty = self.ssa_type(field_type, span)?;
        let nested = match projection.receiver() {
            UnitAggregateProjectionReceiver::Expression(receiver)
                if self.field_projection(receiver.expression()).is_some() =>
            {
                Some(receiver.expression())
            }
            _ => None,
        };
        let direct = match owner {
            OwnerRef::Expression(expression) if nested.is_none() => {
                self.argument_owned_class(expression, span)?
            }
            OwnerRef::Expression(_) | OwnerRef::This(_) => None,
        };
        // Snapshot the current field value before RHS evaluation can read or mutate it.
        let current = if let Some(receiver) = nested {
            let loans = self.nested_owner_loans(receiver, span)?;
            let leaf = loans
                .last()
                .ok_or_else(|| error(LoweringErrorKind::MissingFact, span))?
                .loan;
            let current = self.value(
                ROp::HeapFieldRead {
                    receiver: leaf,
                    field,
                },
                EntityType::Value(ssa_field_ty),
                span,
            )?;
            for loan in loans.into_iter().rev() {
                self.end_owner_loan(loan, span)?;
            }
            current
        } else if let Some(owner_slot) = direct {
            let loan = self.borrow_owned_heap_field(owner_slot, field, ssa_field_ty, span)?;
            let current = self.value(
                ROp::ReadLoan { loan },
                EntityType::Value(ssa_field_ty),
                span,
            )?;
            self.push(ROp::BorrowEnd { loan }, Vec::new(), span)?;
            current
        } else if self.is_value_class(owner_type) {
            let loan = self.owner_loan(owner, LoanKind::Exclusive, span)?;
            let shared = self.shared_operand(loan, span)?;
            let field_loan = self.value(
                ROp::SharedFieldLoan {
                    base: shared.loan,
                    field,
                },
                EntityType::Loan {
                    kind: LoanKind::Shared,
                    target: ssa_field_ty,
                },
                span,
            )?;
            let current = self.value(
                ROp::ReadLoan { loan: field_loan },
                EntityType::Value(ssa_field_ty),
                span,
            )?;
            self.push(ROp::BorrowEnd { loan: field_loan }, Vec::new(), span)?;
            self.end_owner_loan(shared, span)?;
            self.end_owner_loan(loan, span)?;
            current
        } else {
            let loan = self.owner_loan(owner, LoanKind::Shared, span)?;
            // 循环独占着另一个字段时，只借出所读字段。
            let current = if let Some(parent) = self.held_field_parent(owner, owner_type)?
                && let EntityType::Loan { target, .. } = self.body.slots[parent.0]
            {
                self.read_field_through(parent, target, field, ssa_field_ty, span)?
            } else {
                self.value(
                    ROp::HeapFieldRead {
                        receiver: loan.loan,
                        field,
                    },
                    EntityType::Value(ssa_field_ty),
                    span,
                )?
            };
            self.end_owner_loan(loan, span)?;
            current
        };
        let Some(right) = self.required(value)? else {
            let replaced =
                self.collect_drops(UnitDropPoint::BeforeReplacement(self.unit(assignment)));
            self.finish_drops(&replaced);
            return Ok(Lowered::Diverged);
        };
        self.deliver(value);
        let result = self.scalar_compound_arithmetic(current, right, field_type, operator, span)?;
        if let Some(receiver) = nested {
            let loans = self.nested_owner_loans(receiver, span)?;
            let leaf = loans
                .last()
                .ok_or_else(|| error(LoweringErrorKind::MissingFact, span))?
                .loan;
            self.push(
                ROp::HeapFieldReplace {
                    receiver: leaf,
                    field,
                    value: result,
                },
                Vec::new(),
                span,
            )?;
            for loan in loans.into_iter().rev() {
                self.end_owner_loan(loan, span)?;
            }
        } else if let Some(owner_slot) = direct {
            let loan = self.borrow_owned_heap_field(owner_slot, field, ssa_field_ty, span)?;
            self.push(
                ROp::LoanMutate {
                    loan,
                    value: result,
                },
                Vec::new(),
                span,
            )?;
            self.push(ROp::BorrowEnd { loan }, Vec::new(), span)?;
        } else if let Some(parent) = self.held_field_parent(owner, owner_type)? {
            self.replace_held_sibling(parent, field, result, field_type, span)?;
        } else {
            let loan = self.owner_loan(owner, LoanKind::Exclusive, span)?;
            let op = if self.is_value_class(owner_type) {
                ROp::InlineFieldReplace {
                    receiver: loan.loan,
                    field,
                    value: result,
                }
            } else {
                ROp::HeapFieldReplace {
                    receiver: loan.loan,
                    field,
                    value: result,
                }
            };
            self.push(op, Vec::new(), span)?;
            self.end_owner_loan(loan, span)?;
        }
        let replaced = self.collect_drops(UnitDropPoint::BeforeReplacement(self.unit(assignment)));
        self.finish_drops(&replaced);
        Ok(Lowered::Unit)
    }

    /// `expression`（去括号后）是普通字段投影时返回其描述。
    pub(in crate::ssa::refine::build) fn field_projection(
        &self,
        mut expression: ExpressionId,
    ) -> Option<UnitAggregateProjectionDescriptor> {
        while let Ok((Expression::Group { expression: inner }, _)) = self.node(expression) {
            expression = inner;
        }
        self.inputs
            .typed
            .aggregate_projection(self.unit(expression))
            .filter(|projection| projection.kind() == UnitAggregateProjectionKind::Field)
    }

    /// SPEC-0952：为成员路径 `root.f1...fn` 从根开始逐层取得独占借用。
    /// 根沿用单层规则（局部借出、Inout 参数或 receiver 的既有借用），其后每层是
    /// `ExclusiveHeapFieldLoan`；返回顺序即获取顺序，调用方须逆序结束。
    pub(in crate::ssa::refine::build) fn nested_owner_loans(
        &mut self,
        receiver: ExpressionId,
        span: Span,
    ) -> Result<Vec<OwnerLoan>, LoweringError> {
        if let Some(loan) = self.held_container(receiver)? {
            return Ok(vec![OwnerLoan {
                loan,
                scoped: false,
                narrowed: None,
            }]);
        }
        self.chain_owner_loans(receiver, false, span)
    }

    /// 同上，但自有对象只借首个字段：同一次调用的实参仍可借用它的其他字段。
    pub(in crate::ssa::refine::build) fn field_owner_loans(
        &mut self,
        receiver: ExpressionId,
        span: Span,
    ) -> Result<Vec<OwnerLoan>, LoweringError> {
        if self.held_container(receiver)?.is_some() {
            return self.nested_owner_loans(receiver, span);
        }
        self.chain_owner_loans(receiver, true, span)
    }

    /// `leaf_only`：根为自有的类局部时不借整个对象，只借链上首个字段，兄弟字段仍可读写。
    pub(in crate::ssa::refine::build) fn chain_owner_loans(
        &mut self,
        receiver: ExpressionId,
        leaf_only: bool,
        span: Span,
    ) -> Result<Vec<OwnerLoan>, LoweringError> {
        let projection = self
            .field_projection(receiver)
            .ok_or_else(|| error(LoweringErrorKind::MissingFact, span))?;
        // 逐层独占借用会盖住正在遍历或借出的内层字段；字段自身的冲突已由前端拒绝。
        if self.iterates_inside(receiver)? {
            return Err(error(LoweringErrorKind::UnsupportedNode, span));
        }
        let inner = match projection.receiver() {
            UnitAggregateProjectionReceiver::Expression(inner)
                if self.field_projection(inner.expression()).is_some() =>
            {
                Some(inner.expression())
            }
            _ => None,
        };
        let (mut loans, base_type) = match inner {
            Some(inner) => {
                let loans = self.chain_owner_loans(inner, leaf_only, span)?;
                (loans, self.expression_type(inner)?)
            }
            None => {
                let (owner, owner_type, _) = self.projection_owner(projection.receiver(), span)?;
                let direct = match owner {
                    OwnerRef::Expression(expression) if self.iterates_root(expression)? => {
                        self.argument_owned_class(expression, span)?
                    }
                    OwnerRef::Expression(expression) if leaf_only => {
                        match self.named_container_symbol(expression, span) {
                            Ok(symbol) => self.owned_class(expression, symbol)?,
                            Err(_) => None,
                        }
                    }
                    _ => None,
                };
                if let Some(owner) = direct {
                    let field = *self
                        .types
                        .field_indices
                        .get(&(owner_type, projection.field()))
                        .ok_or_else(|| error(LoweringErrorKind::MissingFact, span))?;
                    let target = self.ssa_type(self.c(projection.ty()), span)?;
                    return Ok(vec![OwnerLoan {
                        loan: self.borrow_owned_heap_field(owner, field, target, span)?,
                        scoped: true,
                        narrowed: None,
                    }]);
                }
                (
                    vec![self.owner_loan(owner, LoanKind::Exclusive, span)?],
                    owner_type,
                )
            }
        };
        let base = loans
            .last()
            .ok_or_else(|| error(LoweringErrorKind::MissingFact, span))?
            .loan;
        let target = self.ssa_type(self.c(projection.ty()), span)?;
        let loan =
            self.borrow_exclusive_heap_field(base, base_type, projection.field(), target, span)?;
        loans.push(OwnerLoan {
            loan,
            scoped: true,
            narrowed: None,
        });
        Ok(loans)
    }
}
