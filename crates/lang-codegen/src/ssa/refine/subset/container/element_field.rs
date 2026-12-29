//! SPEC-1380：准入容器元素字段的就地借用与写入。
use lang_frontend::{
    ast::ExpressionId,
    ownership_checking::{
        LoanKind, UnitLoanTarget, UnitReceiverOwnershipKind, UnitReceiverOwnershipTarget,
    },
    parser::AssignmentOperator,
    type_checking::{Copyability, ParameterMode, UnitCallReceiverOrigin, UnitTypeId},
};

use super::super::Checker;
use crate::ssa::refine::element_field_path::{ElementFieldPath, ElementFieldStep, ElementPath};

impl Checker<'_, '_> {
    /// `f(xs[i].name)`：前端登记整个元素的共享借用，构造端再从元素投影到字段。
    pub(in crate::ssa::refine::subset) fn element_field_argument(
        &mut self,
        call: ExpressionId,
        argument: ExpressionId,
        parameter: UnitTypeId,
    ) -> bool {
        if self.copyability_of(parameter) != Copyability::MoveOnly
            || self.inputs.element_field_path(argument).is_none()
        {
            return false;
        }
        let (call, operand, root) = (
            self.id(call),
            self.id(argument),
            self.id(self.ungrouped(argument)),
        );
        let is_operand = |id| id == operand || id == root;
        // 内建扩展（如 `xs[i].name.length`）的 receiver 也按实参准入，借用记在 receiver 事实上。
        let lent = self.inputs.owned.loans().iter().any(|loan| {
            loan.call() == call
                && is_operand(loan.argument())
                && loan.kind() == LoanKind::Shared
                && matches!(loan.target(), UnitLoanTarget::Place(_))
        }) || self.inputs.owned.receiver_fact(call).is_some_and(|fact| {
            fact.kind() == UnitReceiverOwnershipKind::SharedLoan
                && matches!(fact.source(), UnitCallReceiverOrigin::Expression(id) if is_operand(id))
                && matches!(fact.target(), UnitReceiverOwnershipTarget::Place(_))
        });
        let ok = lent && self.shared_field_read_type(argument, None) == Some(parameter);
        self.migrated |= ok;
        ok
    }

    /// `xs[i].f = v` 与 `xs[i].f op= v`。
    pub(in crate::ssa::refine::subset) fn element_field_assignment(
        &mut self,
        assignment: ExpressionId,
        target: ExpressionId,
        operator: AssignmentOperator,
        value: ExpressionId,
        path: &ElementFieldPath,
    ) -> bool {
        let assignment_id = self.id(assignment);
        let Some(descriptor) = self.inputs.typed.assignment(assignment_id) else {
            return false;
        };
        let field_ty = self.c(path.leaf.ty());
        if descriptor.target() != self.id(target)
            || descriptor.value() != self.id(value)
            || descriptor.operator() != operator
            || self.c(descriptor.target_type()) != field_ty
            || !self.storage_type(field_ty)
            || !self.element_field_owner(path)
        {
            return false;
        }
        let value_ok = if operator == AssignmentOperator::Assign {
            self.delivered(value)
        } else {
            self.numeric_type(field_ty)
                && self.compound_rhs_matches(value, field_ty)
                && self.expression(value)
        };
        if value_ok {
            self.replacements.insert(assignment_id);
            self.migrated = true;
        }
        value_ok
    }

    /// 叶字段属于可独占访问的元素对象。
    fn element_field_owner(&mut self, path: &ElementFieldPath) -> bool {
        self.exclusive_element(&path.object)
            .is_some_and(|(owner, inline)| {
                self.class_field(owner, path.leaf.field())
                    || (inline
                        && (self.value_class(owner) || self.move_value_class(owner))
                        && self
                            .value_signature(owner)
                            .is_some_and(|(nominal, arguments)| {
                                arguments.is_empty()
                                    && nominal
                                        .fields()
                                        .iter()
                                        .any(|field| field.symbol() == path.leaf.field())
                            }))
            })
    }

    /// `g[1].add(x)`、`ms[0].put(k, v)`、`hs[0].xs.clear()`：可独占访问的元素之内的容器。
    pub(in crate::ssa::refine::subset) fn mutable_element_container(
        &mut self,
        receiver: ExpressionId,
        container_ty: UnitTypeId,
    ) -> bool {
        self.inputs.element_path(receiver).is_some_and(|path| {
            self.exclusive_element(&path)
                .is_some_and(|(owner, _)| owner == container_ty)
        })
    }

    /// 逐步核对可独占访问的容器、下标与字段，返回末端对象的类型，以及它是否就是元素自身。
    fn exclusive_element(&mut self, path: &ElementPath) -> Option<(UnitTypeId, bool)> {
        let container_ty = self.expression_type_of(self.id(path.container))?;
        let inout = self
            .named_container_binding(path.container, container_ty)
            .is_some_and(|symbol| self.parameter_mode(symbol) == Some(ParameterMode::Inout));
        if !inout
            && self
                .named_container_owner(path.container, container_ty, false)
                .is_none()
            && !self.narrowed_owned_container(path.container, container_ty)
            && !self.mutable_field_projection(path.container, container_ty)
        {
            return None;
        }
        let mut owner = container_ty;
        let mut inline = false;
        for step in &path.steps {
            match step {
                ElementFieldStep::Element(element) => {
                    let element_ty = self.c(element.element_type());
                    let index = element.index().expression();
                    if !element.is_mutable()
                        || self.container_element(owner) != Some(element_ty)
                        || self.inputs.typed.expression_falls_through(element.index()) != Some(true)
                        || !self.is_int_index(index)
                        || !self.expression(index)
                    {
                        return None;
                    }
                    owner = element_ty;
                    inline = true;
                }
                ElementFieldStep::Field(field) => {
                    // 与 SPEC-0952 相同：中间层只接受普通 class 的直接字段。
                    if !self.class_field(owner, field.field()) {
                        return None;
                    }
                    owner = self.c(field.ty());
                    inline = false;
                }
            }
        }
        Some((owner, inline))
    }
}
