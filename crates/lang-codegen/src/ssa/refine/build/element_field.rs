//! SPEC-1380：容器元素字段的就地写入。
//!
//! 下标按源码顺序各求值一次并立即检查边界，随后求值右侧，最后才独占借用元素与字段。
use lang_frontend::{
    ast::ExpressionId, ownership_checking::UnitDropPoint, parser::AssignmentOperator, source::Span,
    type_checking::UnitTypeId,
};

use super::{
    Builder, IndexReceiver, Lowered, container::narrowed_owner::MutationOwner,
    value::field::OwnerLoan,
};
use crate::ssa::{
    lowering_support::{LoweringError, LoweringErrorKind, error},
    model::{EntityType, LoanKind},
    refine::{
        body::{ROp, Slot},
        element_field_path::{ElementFieldPath, ElementFieldStep},
    },
};

/// 叶字段所在对象的借用；`loans` 须逆序归还，随后放回判空后取出的容器。
struct ElementFieldAccess {
    object: Slot,
    object_type: UnitTypeId,
    loans: Vec<OwnerLoan>,
    narrowed: Option<MutationOwner>,
}

impl Builder<'_, '_> {
    pub(super) fn element_field_assignment(
        &mut self,
        assignment: ExpressionId,
        operator: AssignmentOperator,
        value: ExpressionId,
        path: &ElementFieldPath,
        span: Span,
    ) -> Result<Lowered, LoweringError> {
        let field_type = self.c(path.leaf.ty());
        let mut indices = Vec::new();
        let mut current = None;
        for (position, step) in path.steps.iter().enumerate() {
            let ElementFieldStep::Element(element) = step else {
                continue;
            };
            let index = element.index().expression();
            let Some(slot) = self.lower_index_with_receiver(index, &[], IndexReceiver::Other)?
            else {
                return self.diverged_replacement(assignment);
            };
            indices.push(self.snapshot_binding_if_name(index, slot)?);
            // 边界检查先于右侧与后续下标；复合赋值同时在这里取得旧值。
            let last = !path.steps[position + 1..]
                .iter()
                .any(|step| matches!(step, ElementFieldStep::Element(_)));
            let steps = if last { path.steps.len() } else { position + 1 };
            let access =
                self.element_field_access(path, steps, &indices, LoanKind::Shared, span)?;
            if last && operator != AssignmentOperator::Assign {
                current = Some(self.element_field_value(&access, path, span)?);
            }
            self.end_element_field_access(access, span)?;
        }
        let replacement = if let Some(current) = current {
            let Some(right) = self.required(value)? else {
                return self.diverged_replacement(assignment);
            };
            self.deliver(value);
            self.scalar_compound_arithmetic(current, right, field_type, operator, span)?
        } else {
            let Some(replacement) = self.required_element(value)? else {
                return self.diverged_replacement(assignment);
            };
            let replacement = self.adapt(replacement, value, field_type)?;
            self.deliver(value);
            replacement
        };
        let access =
            self.element_field_access(path, path.steps.len(), &indices, LoanKind::Exclusive, span)?;
        let field = self.element_leaf_field(&access, path, span)?;
        let receiver = access.object;
        let operation = if self.is_value_class(access.object_type) {
            ROp::InlineFieldReplace {
                receiver,
                field,
                value: replacement,
            }
        } else {
            ROp::HeapFieldReplace {
                receiver,
                field,
                value: replacement,
            }
        };
        self.push(operation, Vec::new(), span)?;
        self.end_element_field_access(access, span)?;
        let replaced = self.collect_drops(UnitDropPoint::BeforeReplacement(self.unit(assignment)));
        self.finish_drops(&replaced);
        self.drops(UnitDropPoint::AfterExpression(self.unit(path.container)))?;
        Ok(Lowered::Unit)
    }

    /// 地址或右侧提前退出，旧值保持不变。
    fn diverged_replacement(&mut self, assignment: ExpressionId) -> Result<Lowered, LoweringError> {
        let replaced = self.collect_drops(UnitDropPoint::BeforeReplacement(self.unit(assignment)));
        self.finish_drops(&replaced);
        Ok(Lowered::Diverged)
    }

    /// 沿前 `count` 步借用；`indices` 是这些步骤里已求值的下标。
    fn element_field_access(
        &mut self,
        path: &ElementFieldPath,
        count: usize,
        indices: &[Slot],
        kind: LoanKind,
        span: Span,
    ) -> Result<ElementFieldAccess, LoweringError> {
        let mut access = self.element_container_access(path.container, kind, span)?;
        let mut indices = indices.iter();
        for step in &path.steps[..count] {
            let (loan, ty) = match step {
                ElementFieldStep::Element(element) => {
                    let index = *indices
                        .next()
                        .ok_or_else(|| error(LoweringErrorKind::InvalidModel, span))?;
                    let ty = self.c(element.element_type());
                    let target = self.ssa_type(ty, span)?;
                    let place = self.value(
                        ROp::ContainerElementPlace {
                            owner: access.object,
                            index,
                        },
                        EntityType::Place(target),
                        span,
                    )?;
                    let loan = self.value(
                        ROp::BorrowBegin { place, kind },
                        EntityType::Loan { kind, target },
                        span,
                    )?;
                    (loan, ty)
                }
                ElementFieldStep::Field(field) => {
                    let ty = self.c(field.ty());
                    let target = self.ssa_type(ty, span)?;
                    let loan = if kind == LoanKind::Exclusive {
                        self.borrow_exclusive_heap_field(
                            access.object,
                            access.object_type,
                            field.field(),
                            target,
                            span,
                        )?
                    } else {
                        let field = self
                            .types
                            .field_indices
                            .get(&(access.object_type, field.field()))
                            .copied()
                            .ok_or_else(|| error(LoweringErrorKind::MissingFact, span))?;
                        self.value(
                            ROp::SharedHeapFieldLoan {
                                base: access.object,
                                field,
                            },
                            EntityType::Loan { kind, target },
                            span,
                        )?
                    };
                    (loan, ty)
                }
            };
            access.object = loan;
            access.object_type = ty;
            access.loans.push(OwnerLoan {
                loan,
                scoped: true,
                narrowed: None,
            });
        }
        Ok(access)
    }

    /// 容器自身：具名绑定、`inout` 形参、判空后的可空绑定，或 `this.xs` 这样的字段链。
    fn element_container_access(
        &mut self,
        container: ExpressionId,
        kind: LoanKind,
        span: Span,
    ) -> Result<ElementFieldAccess, LoweringError> {
        // 验证器不能证明 `hs[1].n` 与下标接收者 `hs[0].xs` 不相交。
        if self.index_held_inside(container)? {
            return Err(error(LoweringErrorKind::UnsupportedNode, span));
        }
        let object_type = self.expression_type(container)?;
        let mut loans = Vec::new();
        let mut narrowed = None;
        let object = if self.field_projection(container).is_some() {
            loans = self.nested_owner_loans(container, span)?;
            loans
                .last()
                .ok_or_else(|| error(LoweringErrorKind::MissingFact, span))?
                .loan
        } else {
            let symbol = self.named_container_symbol(container, span)?;
            if let Some(loan) = self.inout_loan(symbol) {
                loan
            } else if kind == LoanKind::Shared
                && let Some(view) = self.narrowed_view(container)?
            {
                view
            } else {
                let owner = self.mutation_owner(container, symbol, span)?;
                narrowed = Some(owner);
                owner.slot
            }
        };
        Ok(ElementFieldAccess {
            object,
            object_type,
            loans,
            narrowed,
        })
    }

    fn end_element_field_access(
        &mut self,
        access: ElementFieldAccess,
        span: Span,
    ) -> Result<(), LoweringError> {
        for loan in access.loans.into_iter().rev() {
            self.end_owner_loan(loan, span)?;
        }
        access
            .narrowed
            .map_or(Ok(()), |owner| self.finish_mutation(owner, span))
    }

    fn element_leaf_field(
        &self,
        access: &ElementFieldAccess,
        path: &ElementFieldPath,
        span: Span,
    ) -> Result<usize, LoweringError> {
        self.types
            .field_indices
            .get(&(access.object_type, path.leaf.field()))
            .copied()
            .ok_or_else(|| error(LoweringErrorKind::MissingFact, span))
    }

    /// 复合赋值在右侧求值之前取得的字段旧值。
    fn element_field_value(
        &mut self,
        access: &ElementFieldAccess,
        path: &ElementFieldPath,
        span: Span,
    ) -> Result<Slot, LoweringError> {
        let field = self.element_leaf_field(access, path, span)?;
        let target = self.ssa_type(self.c(path.leaf.ty()), span)?;
        if !self.is_value_class(access.object_type) {
            return self.value(
                ROp::HeapFieldRead {
                    receiver: access.object,
                    field,
                },
                EntityType::Value(target),
                span,
            );
        }
        let loan = self.value(
            ROp::SharedFieldLoan {
                base: access.object,
                field,
            },
            EntityType::Loan {
                kind: LoanKind::Shared,
                target,
            },
            span,
        )?;
        let value = self.value(ROp::ReadLoan { loan }, EntityType::Value(target), span)?;
        self.push(ROp::BorrowEnd { loan }, Vec::new(), span)?;
        Ok(value)
    }
}
