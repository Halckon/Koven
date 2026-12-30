//! SPEC-1380：容器元素字段与元素内容器的就地写入。
//!
//! 下标按源码顺序各求值一次并立即检查边界，随后求值右侧，最后才独占借用元素与字段。
use lang_frontend::{
    ast::ExpressionId,
    ownership_checking::UnitDropPoint,
    parser::{AssignmentOperator, Expression},
    source::Span,
    type_checking::{ParameterMode, UnitExpressionId, UnitTypeId},
};

use super::{
    Builder, IndexReceiver, Lowered, container::narrowed_owner::MutationOwner, inline_place::Reach,
    rc::receiver::Receiver, value::field::OwnerLoan,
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

/// 下标已求值、等其余实参就绪后才借出的元素实参。
pub(super) struct ReservedElement {
    parameter: usize,
    argument: ExpressionId,
    kind: LoanKind,
    address: (ElementPath, Vec<Slot>),
    span: Span,
}

/// 暂时换出的容器元素：`access` 借到元素所在的容器，改写后按同一下标放回。
pub(super) struct TakenElement {
    access: ElementAccess,
    index: Slot,
    target: SsaTypeId,
}

/// 路径末端对象的借用；`loans` 须逆序归还，随后放回判空后取出的容器。
struct ElementAccess {
    reach: Reach,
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
        let mut access = self.element_access(&path.object, &indices, LoanKind::Exclusive, span)?;
        let field = self.element_leaf_field(&access, path, span)?;
        let receiver = self.lend_element_access(&mut access, span)?;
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
    /// 后续下标为字面量或名字时没有可观察的求值动作，边界检查合并到同一次借用。
    fn element_indices(
        &mut self,
        path: &ElementPath,
        span: Span,
    ) -> Result<Option<Vec<Slot>>, LoweringError> {
        let mut indices = Vec::new();
        let subscripts: Vec<_> = path
            .steps
            .iter()
            .filter_map(|step| match step {
                ElementFieldStep::Element(element) => Some(element.index().expression()),
                ElementFieldStep::Field(_) => None,
            })
            .collect();
        for (position, &index) in subscripts.iter().enumerate() {
            let Some(slot) = self.lower_index_with_receiver(index, &[], IndexReceiver::Other)?
            else {
                return Ok(None);
            };
            indices.push(self.snapshot_binding_if_name(index, slot)?);
            if let Some(&next) = subscripts.get(position + 1)
                && matches!(
                    self.node(self.ungrouped_expr(next)?)?.0,
                    Expression::Literal(_) | Expression::Name
                )
            {
                continue;
            }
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

    /// 实参求值完成后借出元素之内的位置；末个借用即该位置自身，全部借用须逆序归还。
    pub(super) fn receiver_loans(
        &mut self,
        (path, indices): &(ElementPath, Vec<Slot>),
        kind: LoanKind,
        span: Span,
    ) -> Result<Vec<OwnerLoan>, LoweringError> {
        let mut access = self.element_access(path, indices, kind, span)?;
        self.lend_element_access(&mut access, span)?;
        self.element_access_loans(access)
    }

    /// 同上，但值类之内的容器由当前路径拥有时，末项是容器自身的值（SPEC-1575）。
    pub(super) fn receiver_container(
        &mut self,
        (path, indices): &(ElementPath, Vec<Slot>),
        span: Span,
    ) -> Result<Vec<OwnerLoan>, LoweringError> {
        let mut access = self.element_access(path, indices, LoanKind::Exclusive, span)?;
        if let Reach::Owned(slot) = access.reach {
            access.loans.push(OwnerLoan::unscoped(slot));
        }
        self.element_access_loans(access)
    }

    /// 独占元素之内的一个位置，供 `replace` 与 `swap` 交换其中的值。
    pub(super) fn element_place(
        &mut self,
        (path, indices): &(ElementPath, Vec<Slot>),
        span: Span,
    ) -> Result<(Vec<OwnerLoan>, Reach), LoweringError> {
        let access = self.element_access(path, indices, LoanKind::Exclusive, span)?;
        let reach = access.reach;
        Ok((self.element_access_loans(access)?, reach))
    }

    fn element_access_loans(
        &mut self,
        mut access: ElementAccess,
    ) -> Result<Vec<OwnerLoan>, LoweringError> {
        if let (Some(owner), Some(first)) = (access.narrowed, access.loans.first_mut()) {
            // 归还首个借用之后再把判空后取出的容器放回。
            first.narrowed = Some(owner);
        }
        Ok(access.loans)
    }

    /// 须推迟到其余实参就绪后才借出的元素实参：`inout` 形参的 `&xs[i]`，以及与它同处一个
    /// 字段容器的共享元素。返回借用的种类。
    pub(super) fn reserved_element(
        &self,
        call: UnitExpressionId,
        argument: ExpressionId,
        mode: ParameterMode,
        parameter: UnitTypeId,
    ) -> Option<LoanKind> {
        match mode {
            ParameterMode::Inout => (self.inputs.element_path(argument).is_some()
                && self
                    .inputs
                    .inout_array_element_argument(call, argument, parameter)
                    .is_none())
            .then_some(LoanKind::Exclusive),
            ParameterMode::Borrow => (self.move_only(self.c(parameter))
                && self.inputs.lends_beside(call, argument))
            .then_some(LoanKind::Shared),
            ParameterMode::Value => None,
        }
    }

    /// SPEC-1571：下标按实参次序求值一次，其余实参就绪后才借出元素。提前退出时返回 `None`。
    pub(super) fn reserve_element(
        &mut self,
        argument: ExpressionId,
        parameter: usize,
        kind: LoanKind,
        span: Span,
    ) -> Result<Option<ReservedElement>, LoweringError> {
        let Some(ReceiverAddress(Some(address))) = self.receiver_address(argument, span)? else {
            return Ok(None);
        };
        Ok(Some(ReservedElement {
            parameter,
            argument,
            kind,
            address,
            span,
        }))
    }

    /// 调用返回后按相反次序归还 [`Self::lend_elements`] 独占的字段容器。
    pub(super) fn end_lent_containers(
        &mut self,
        containers: Vec<OwnerLoan>,
        span: Span,
    ) -> Result<(), LoweringError> {
        for container in containers.into_iter().rev() {
            self.end_owner_loan(container, span)?;
        }
        Ok(())
    }

    /// SPEC-1571：其余实参就绪后借出各个元素实参。同一字段容器只独占一次，其中的元素（含
    /// 接收者）都从这一借用借出。返回元素的借用与容器的借用，调用后先后逆序归还。
    pub(super) fn lend_elements(
        &mut self,
        call: UnitExpressionId,
        elements: Vec<ReservedElement>,
        receiver: &mut Option<Receiver>,
        arguments: &mut [Option<Slot>],
    ) -> Result<(Vec<OwnerLoan>, Vec<OwnerLoan>), LoweringError> {
        let outer = self.held_containers.len();
        let mut containers = Vec::new();
        let mut owners = Vec::new();
        for element in elements {
            let span = element.span;
            if self.inputs.lends_beside(call, element.argument) {
                containers.extend(self.hold_call_container(element.address.0.container, span)?);
            }
            let path = self.receiver_loans(&element.address, element.kind, span)?;
            arguments[element.parameter] = path.last().map(|element| element.loan);
            owners.extend(path);
        }
        if let Some(Receiver::ReservedElement { element, address }) = receiver
            && self.inputs.lends_beside(call, *element)
        {
            let span = self.span(*element);
            containers.extend(self.hold_call_container(address.0.container, span)?);
            let path = self.receiver_loans(address, LoanKind::Exclusive, span)?;
            *receiver = Some(Receiver::Lent(path));
        }
        self.held_containers.truncate(outer);
        Ok((owners, containers))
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
        let loan = self.borrow_exclusive_element(
            element.access.reach.slot(),
            element.index,
            target,
            span,
        )?;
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
            Some(address) => self.receiver_container(address, span),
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
            let index = match step {
                ElementFieldStep::Element(_) => match indices.next() {
                    Some(&index) => Some(index),
                    None => break,
                },
                ElementFieldStep::Field(_) => None,
            };
            let owner_type = access.object_type;
            access.object_type = match step {
                ElementFieldStep::Element(element) => self.c(element.element_type()),
                ElementFieldStep::Field(field) => self.c(field.ty()),
            };
            if kind == LoanKind::Exclusive {
                access.reach = match (step, index) {
                    (ElementFieldStep::Field(field), _) => {
                        self.reach_field(&mut access.loans, access.reach, owner_type, *field, span)?
                    }
                    (ElementFieldStep::Element(_), Some(index)) => {
                        let target = self.ssa_type(access.object_type, span)?;
                        self.reach_element(&mut access.loans, access.reach, index, target, span)?
                    }
                    (ElementFieldStep::Element(_), None) => {
                        return Err(error(LoweringErrorKind::InvalidModel, span));
                    }
                };
                continue;
            }
            let target = self.ssa_type(access.object_type, span)?;
            let owner = access.reach.slot();
            let loan = match (step, index) {
                (ElementFieldStep::Field(field), _) => {
                    let field = *self
                        .types
                        .field_indices
                        .get(&(owner_type, field.field()))
                        .ok_or_else(|| error(LoweringErrorKind::MissingFact, span))?;
                    if self.is_value_class(owner_type) {
                        self.shared_inline_field(owner, field, target, span)?
                    } else {
                        self.value(
                            ROp::SharedHeapFieldLoan { base: owner, field },
                            EntityType::Loan { kind, target },
                            span,
                        )?
                    }
                }
                (ElementFieldStep::Element(_), index) => {
                    let index =
                        index.ok_or_else(|| error(LoweringErrorKind::InvalidModel, span))?;
                    let place = self.value(
                        ROp::ContainerElementPlace { owner, index },
                        EntityType::Place(target),
                        span,
                    )?;
                    self.value(
                        ROp::BorrowBegin { place, kind },
                        EntityType::Loan { kind, target },
                        span,
                    )?
                }
            };
            access.reach = Reach::Lent { loan, source: None };
            access.loans.push(OwnerLoan::scoped(loan));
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
            // 自有对象只借这个字段，同一调用仍可借用它的其他字段。
            loans = self.container_owner_loans(container, span)?;
            loans
                .last()
                .ok_or_else(|| error(LoweringErrorKind::MissingFact, span))?
                .loan
        } else if let Some(held) = self.held_container(container)? {
            held
        } else {
            let symbol = self.named_container_symbol(container, span)?;
            if let Some(loan) = self.writable_loan(container, symbol)? {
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
        let reach = match self.body.slots[object.0] {
            EntityType::Value(_) => Reach::Owned(object),
            _ => Reach::Lent {
                loan: object,
                source: None,
            },
        };
        Ok(ElementAccess {
            reach,
            object_type,
            loans,
            narrowed,
        })
    }

    /// 路径末端对象自身的独占借用。
    fn lend_element_access(
        &mut self,
        access: &mut ElementAccess,
        span: Span,
    ) -> Result<Slot, LoweringError> {
        self.lend_reach(&mut access.loans, access.reach, access.object_type, span)
    }

    fn end_element_access(
        &mut self,
        access: ElementAccess,
        span: Span,
    ) -> Result<(), LoweringError> {
        self.end_owner_loans(access.loans, span)?;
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
                    receiver: access.reach.slot(),
                    field,
                },
                EntityType::Value(target),
                span,
            );
        }
        self.shared_field_copy(access.reach.slot(), field, target, span)
    }
}
