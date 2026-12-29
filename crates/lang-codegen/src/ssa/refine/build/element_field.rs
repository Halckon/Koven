//! SPEC-1380：容器元素字段与元素内容器的就地写入。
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
    model::{EntityType, LoanKind, SsaTypeId, SsaTypeKind},
    refine::{
        body::{ROp, Slot},
        element_field_path::{ElementFieldPath, ElementFieldStep, ElementPath},
    },
};

/// 容器写入的接收者地址：在元素之内时，记下已求值的下标。
pub(super) struct ReceiverAddress(pub(super) Option<(ElementPath, Vec<Slot>)>);

/// 暂时换出的容器元素：`access` 借到元素所在的容器，改写后按同一下标放回。
pub(super) struct TakenElement {
    access: ElementAccess,
    index: Slot,
    target: SsaTypeId,
}

/// 路径末端对象的借用；`loans` 须逆序归还，随后放回判空后取出的容器。
struct ElementAccess {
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
        let Some(indices) = self.element_indices(&path.object, span)? else {
            return self.diverged_replacement(assignment);
        };
        // 复合赋值在右侧求值之前取得旧值。
        let current = if operator == AssignmentOperator::Assign {
            None
        } else {
            let access = self.element_access(&path.object, &indices, LoanKind::Shared, span)?;
            let current = self.element_field_value(&access, path, span)?;
            self.end_element_access(access, span)?;
            Some(current)
        };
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
        let access = self.element_access(&path.object, &indices, LoanKind::Exclusive, span)?;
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
        self.end_element_access(access, span)?;
        let replaced = self.collect_drops(UnitDropPoint::BeforeReplacement(self.unit(assignment)));
        self.finish_drops(&replaced);
        self.drops(UnitDropPoint::AfterExpression(
            self.unit(path.object.container),
        ))?;
        Ok(Lowered::Unit)
    }

    /// 地址或右侧提前退出，旧值保持不变。
    fn diverged_replacement(&mut self, assignment: ExpressionId) -> Result<Lowered, LoweringError> {
        let replaced = self.collect_drops(UnitDropPoint::BeforeReplacement(self.unit(assignment)));
        self.finish_drops(&replaced);
        Ok(Lowered::Diverged)
    }

    /// 按源码顺序把各下标求值一次；每个下标的边界检查先于后续下标与右侧。提前退出时返回 `None`。
    fn element_indices(
        &mut self,
        path: &ElementPath,
        span: Span,
    ) -> Result<Option<Vec<Slot>>, LoweringError> {
        let mut indices = Vec::new();
        for step in &path.steps {
            let ElementFieldStep::Element(element) = step else {
                continue;
            };
            let index = element.index().expression();
            let Some(slot) = self.lower_index_with_receiver(index, &[], IndexReceiver::Other)?
            else {
                return Ok(None);
            };
            indices.push(self.snapshot_binding_if_name(index, slot)?);
            let access = self.element_access(path, &indices, LoanKind::Shared, span)?;
            self.end_element_access(access, span)?;
        }
        Ok(Some(indices))
    }

    /// 写入元素之内的容器时，接收者的下标先于实参求值；其他接收者没有求值动作。
    /// 提前退出时返回 `None`。
    pub(super) fn receiver_address(
        &mut self,
        receiver: ExpressionId,
        span: Span,
    ) -> Result<Option<ReceiverAddress>, LoweringError> {
        let Some(path) = self.inputs.element_path(receiver) else {
            return Ok(Some(ReceiverAddress(None)));
        };
        Ok(self
            .element_indices(&path, span)?
            .map(|indices| ReceiverAddress(Some((path, indices)))))
    }

    /// 实参求值完成后独占元素之内的容器；末个借用即容器自身，全部借用须逆序归还。
    pub(super) fn receiver_loans(
        &mut self,
        (path, indices): &(ElementPath, Vec<Slot>),
        span: Span,
    ) -> Result<Vec<OwnerLoan>, LoweringError> {
        let mut access = self.element_access(path, indices, LoanKind::Exclusive, span)?;
        if let (Some(owner), Some(first)) = (access.narrowed, access.loans.first_mut()) {
            // 归还首个借用之后再把判空后取出的容器放回。
            first.narrowed = Some(owner);
        }
        Ok(access.loans)
    }

    /// SPEC-1571：其余实参就绪后独占各个 `&xs[i]` 实参；返回的借用须在调用后逆序归还。
    pub(super) fn lend_elements(
        &mut self,
        elements: Vec<(usize, (ElementPath, Vec<Slot>), Span)>,
        arguments: &mut [Option<Slot>],
    ) -> Result<Vec<OwnerLoan>, LoweringError> {
        let mut owners = Vec::new();
        for (parameter, address, span) in elements {
            let path = self.receiver_loans(&address, span)?;
            arguments[parameter] = path.last().map(|element| element.loan);
            owners.extend(path);
        }
        Ok(owners)
    }

    /// 验证器只允许经形参或字段的独占借用增删内容，因此先用空容器换出元素，改写后再换回。
    /// 实参都已求值，两次交换之间没有用户代码。
    pub(super) fn take_element(
        &mut self,
        (path, indices): &(ElementPath, Vec<Slot>),
        span: Span,
    ) -> Result<(Slot, TakenElement), LoweringError> {
        let invalid = || error(LoweringErrorKind::InvalidModel, span);
        let Some(ElementFieldStep::Element(element)) = path.steps.last() else {
            return Err(invalid());
        };
        let (&index, parents) = indices.split_last().ok_or_else(invalid)?;
        let target = self.ssa_type(self.c(element.element_type()), span)?;
        let access = self.element_access(path, parents, LoanKind::Exclusive, span)?;
        let empty = match self.types.ssa_types.get(target.index()) {
            Some(SsaTypeKind::SequentialContainer { .. }) => ROp::ContainerConstruct {
                container: target,
                elements: Vec::new(),
            },
            Some(SsaTypeKind::MapContainer { .. }) => ROp::MapConstruct { map_type: target },
            _ => return Err(invalid()),
        };
        let empty = self.value(empty, EntityType::Value(target), span)?;
        let taken = TakenElement {
            access,
            index,
            target,
        };
        let slot = self.exchange_element(&taken, empty, span)?;
        Ok((slot, taken))
    }

    /// 换回改写后的元素，销毁占位的空容器，再归还全部借用。
    pub(super) fn restore_element(
        &mut self,
        element: TakenElement,
        slot: Slot,
        span: Span,
    ) -> Result<(), LoweringError> {
        let owner = self.exchange_element(&element, slot, span)?;
        self.push(ROp::Drop { owner }, Vec::new(), span)?;
        self.end_element_access(element.access, span)
    }

    fn exchange_element(
        &mut self,
        element: &TakenElement,
        replacement: Slot,
        span: Span,
    ) -> Result<Slot, LoweringError> {
        let target = element.target;
        let loan =
            self.borrow_exclusive_element(element.access.object, element.index, target, span)?;
        self.value(
            ROp::InoutExchange { loan, replacement },
            EntityType::Value(target),
            span,
        )
    }

    /// 写入对象字段或元素之内的容器时，从根到容器自身的独占借用。
    pub(super) fn projected_receiver_loans(
        &mut self,
        receiver: ExpressionId,
        address: &ReceiverAddress,
        span: Span,
    ) -> Result<Vec<OwnerLoan>, LoweringError> {
        match &address.0 {
            Some(address) => self.receiver_loans(address, span),
            None => self.nested_owner_loans(receiver, span),
        }
    }

    /// 沿路径借用到 `indices` 用尽为止；下标齐全时到达末端对象。
    fn element_access(
        &mut self,
        path: &ElementPath,
        indices: &[Slot],
        kind: LoanKind,
        span: Span,
    ) -> Result<ElementAccess, LoweringError> {
        let mut access = self.element_container_access(path.container, kind, span)?;
        let mut indices = indices.iter();
        for step in &path.steps {
            let (loan, ty) = match step {
                ElementFieldStep::Element(element) => {
                    let Some(&index) = indices.next() else {
                        break;
                    };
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
    ) -> Result<ElementAccess, LoweringError> {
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
        Ok(ElementAccess {
            object,
            object_type,
            loans,
            narrowed,
        })
    }

    fn end_element_access(
        &mut self,
        access: ElementAccess,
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
        access: &ElementAccess,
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
        access: &ElementAccess,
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
