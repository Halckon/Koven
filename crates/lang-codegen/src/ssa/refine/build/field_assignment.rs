//! Field assignment evaluates the replacement before acquiring exclusive access.
use super::{
    Builder, Lowered,
    inline_place::Reach,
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
        UnitAggregateProjectionReceiver, UnitTypeId,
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
        if let Some(owner) = direct {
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
        } else if nested.is_none()
            && let Some(parent) = self.held_field_parent(owner, owner_type)?
        {
            let field_type = self.c(projection.ty());
            self.replace_held_sibling(parent, field, replacement, field_type, span)?;
        } else {
            // SPEC-0952：接收者为字段链时逐层独占到它自身。
            let loans = self.assigned_owner_loans(owner, owner_type, nested, span)?;
            self.replace_field(&loans, owner_type, field, replacement, span)?;
            self.end_owner_loans(loans, span)?;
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
        let current = if let Some(owner_slot) = direct {
            let loan = self.borrow_owned_heap_field(owner_slot, field, ssa_field_ty, span)?;
            let current = self.value(
                ROp::ReadLoan { loan },
                EntityType::Value(ssa_field_ty),
                span,
            )?;
            self.push(ROp::BorrowEnd { loan }, Vec::new(), span)?;
            current
        } else if nested.is_some() || self.is_value_class(owner_type) {
            let loans = self.assigned_owner_loans(owner, owner_type, nested, span)?;
            let leaf = loans
                .last()
                .ok_or_else(|| error(LoweringErrorKind::MissingFact, span))?
                .loan;
            let current = if self.is_value_class(owner_type) {
                self.inline_field_copy(leaf, field, ssa_field_ty, span)?
            } else {
                self.value(
                    ROp::HeapFieldRead {
                        receiver: leaf,
                        field,
                    },
                    EntityType::Value(ssa_field_ty),
                    span,
                )?
            };
            self.end_owner_loans(loans, span)?;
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
        if let Some(owner_slot) = direct {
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
        } else if nested.is_none()
            && let Some(parent) = self.held_field_parent(owner, owner_type)?
        {
            self.replace_held_sibling(parent, field, result, field_type, span)?;
        } else {
            // SPEC-0952：接收者为字段链时逐层独占到它自身。
            let loans = self.assigned_owner_loans(owner, owner_type, nested, span)?;
            self.replace_field(&loans, owner_type, field, result, span)?;
            self.end_owner_loans(loans, span)?;
        }
        let replaced = self.collect_drops(UnitDropPoint::BeforeReplacement(self.unit(assignment)));
        self.finish_drops(&replaced);
        Ok(Lowered::Unit)
    }

    /// 经末项借用替换 `owner_type` 的一个字段，旧值随之析构。
    fn replace_field(
        &mut self,
        loans: &[OwnerLoan],
        owner_type: UnitTypeId,
        field: usize,
        value: Slot,
        span: Span,
    ) -> Result<(), LoweringError> {
        let receiver = loans
            .last()
            .ok_or_else(|| error(LoweringErrorKind::MissingFact, span))?
            .loan;
        let op = if self.is_value_class(owner_type) {
            ROp::InlineFieldReplace {
                receiver,
                field,
                value,
            }
        } else {
            ROp::HeapFieldReplace {
                receiver,
                field,
                value,
            }
        };
        self.push(op, Vec::new(), span)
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
            return Ok(vec![OwnerLoan::unscoped(loan)]);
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
        let (mut loans, reach) = self.reach_chain(receiver, true, span)?;
        let ty = self.expression_type(receiver)?;
        self.lend_reach(&mut loans, reach, ty, span)?;
        Ok(loans)
    }

    /// 元素或内层容器所在的字段容器：值类之内的容器由当前路径拥有时，直接返回该值而不借出。
    pub(in crate::ssa::refine::build) fn container_owner_loans(
        &mut self,
        container: ExpressionId,
        span: Span,
    ) -> Result<Vec<OwnerLoan>, LoweringError> {
        if self.held_container(container)?.is_some() {
            return self.nested_owner_loans(container, span);
        }
        self.chain_owner_loans(container, true, span)
    }

    /// `leaf_only`：根为自有的类局部时不借整个对象，只借链上首个字段，兄弟字段仍可读写。
    /// 末项是字段自身：通常是独占借用；值类之内由当前路径拥有的字段则是值本身。
    pub(in crate::ssa::refine::build) fn chain_owner_loans(
        &mut self,
        receiver: ExpressionId,
        leaf_only: bool,
        span: Span,
    ) -> Result<Vec<OwnerLoan>, LoweringError> {
        let (mut loans, reach) = self.reach_chain(receiver, leaf_only, span)?;
        if let Reach::Owned(slot) = reach {
            loans.push(OwnerLoan::unscoped(slot));
        }
        Ok(loans)
    }

    /// 从根逐层走到字段 `receiver`，并返回它当前位于何处。
    pub(super) fn reach_chain(
        &mut self,
        receiver: ExpressionId,
        leaf_only: bool,
        span: Span,
    ) -> Result<(Vec<OwnerLoan>, Reach), LoweringError> {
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
        let (mut loans, reach, base_type) = match inner {
            Some(inner) => {
                let (loans, reach) = self.reach_chain(inner, leaf_only, span)?;
                (loans, reach, self.expression_type(inner)?)
            }
            None => {
                let (owner, owner_type, _) = self.projection_owner(projection.receiver(), span)?;
                let mut loans = Vec::new();
                let reach = if self.is_value_class(owner_type) {
                    self.inline_root(owner, &mut loans, span)?
                } else if let Some(owner) = self.direct_field_owner(owner, leaf_only, span)? {
                    Reach::Owned(owner)
                } else {
                    let base = self.owner_loan(owner, LoanKind::Exclusive, span)?;
                    loans.push(base);
                    Reach::Lent {
                        loan: base.loan,
                        source: None,
                    }
                };
                (loans, reach, owner_type)
            }
        };
        let reach = self.reach_field(&mut loans, reach, base_type, projection, span)?;
        Ok((loans, reach))
    }

    /// 只借首个字段、不借整个对象的自有类局部。
    fn direct_field_owner(
        &mut self,
        owner: OwnerRef,
        leaf_only: bool,
        span: Span,
    ) -> Result<Option<Slot>, LoweringError> {
        match owner {
            OwnerRef::Expression(expression) if self.iterates_root(expression)? => {
                self.argument_owned_class(expression, span)
            }
            OwnerRef::Expression(expression) if leaf_only => {
                match self.named_container_symbol(expression, span) {
                    Ok(symbol) => self.owned_class(expression, symbol),
                    Err(_) => Ok(None),
                }
            }
            _ => Ok(None),
        }
    }

    /// 赋值目标 `owner.f` 的 `owner`：末项是它的独占借用。
    fn assigned_owner_loans(
        &mut self,
        owner: OwnerRef,
        owner_type: UnitTypeId,
        nested: Option<ExpressionId>,
        span: Span,
    ) -> Result<Vec<OwnerLoan>, LoweringError> {
        match nested {
            Some(receiver) => {
                if self.held_container(receiver)?.is_some() {
                    return self.nested_owner_loans(receiver, span);
                }
                let (mut loans, reach) = self.reach_chain(receiver, false, span)?;
                self.lend_reach(&mut loans, reach, owner_type, span)?;
                Ok(loans)
            }
            None if self.is_value_class(owner_type) => {
                self.inline_owner_loans(owner, owner_type, span)
            }
            None => Ok(vec![self.owner_loan(owner, LoanKind::Exclusive, span)?]),
        }
    }
}
