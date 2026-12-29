//! SPEC-1380：`xs[i].f1...fn` 从容器到叶字段所在对象的路径。
use lang_frontend::{
    ast::ExpressionId,
    type_checking::{
        UnitAggregateProjectionDescriptor, UnitAggregateProjectionKind,
        UnitAggregateProjectionReceiver, UnitElementPlaceDescriptor, UnitExpressionId,
    },
};

use super::RefineInputs;

/// 从容器走向叶字段所在对象的一步。
#[derive(Clone, Copy)]
pub(super) enum ElementFieldStep {
    Element(UnitElementPlaceDescriptor),
    Field(UnitAggregateProjectionDescriptor),
}

/// 从容器走到元素之内某个对象的地址。`steps` 按求值顺序排列，首步总是下标。
pub(super) struct ElementPath {
    pub(super) container: ExpressionId,
    pub(super) steps: Vec<ElementFieldStep>,
}

impl ElementPath {
    /// 末端对象就是容器元素自身，而不是它的字段。
    pub(super) fn ends_at_element(&self) -> bool {
        matches!(self.steps.last(), Some(ElementFieldStep::Element(_)))
    }

    /// 从容器到末端对象只经过下标，如 `g[0][1]`。
    pub(super) fn only_elements(&self) -> bool {
        self.steps
            .iter()
            .all(|step| matches!(step, ElementFieldStep::Element(_)))
    }
}

/// 元素字段的地址：`leaf` 所在的对象，以及叶字段。
pub(super) struct ElementFieldPath {
    pub(super) object: ElementPath,
    pub(super) leaf: UnitAggregateProjectionDescriptor,
}

impl RefineInputs<'_> {
    /// `target` 不是容器元素里的字段时返回 `None`。`this.xs[i].f` 的容器是字段链 `this.xs`。
    pub(super) fn element_field_path(&self, target: ExpressionId) -> Option<ElementFieldPath> {
        let leaf = self.field_step(target)?;
        let object = self.element_path(self.field_owner(leaf)?)?;
        Some(ElementFieldPath { object, leaf })
    }

    /// `xs[i].f1...fn` 或 `xs[i]` 这个对象自身的地址；不在容器元素之内时返回 `None`。
    pub(super) fn element_path(&self, object: ExpressionId) -> Option<ElementPath> {
        let mut steps = Vec::new();
        let mut current = object;
        let mut elements = 0;
        loop {
            if let Some(element) = self.element_step(current) {
                steps.push(ElementFieldStep::Element(element));
                elements = steps.len();
                current = element.receiver().expression();
            } else if let Some(field) = self.field_step(current) {
                steps.push(ElementFieldStep::Field(field));
                let Some(owner) = self.field_owner(field) else {
                    break;
                };
                current = owner;
            } else {
                break;
            }
        }
        // 最外层下标之前的字段属于容器自身的地址。
        steps.truncate(elements);
        let ElementFieldStep::Element(outermost) = *steps.last()? else {
            return None;
        };
        steps.reverse();
        Some(ElementPath {
            container: outermost.receiver().expression(),
            steps,
        })
    }

    fn step_id(&self, expression: ExpressionId) -> Option<UnitExpressionId> {
        crate::ssa::borrow_result_support::ungroup(self.parsed, expression, self.span)
            .ok()
            .map(|root| UnitExpressionId::new(self.source_unit, root))
    }

    fn element_step(&self, expression: ExpressionId) -> Option<UnitElementPlaceDescriptor> {
        self.typed
            .element_place(self.step_id(expression)?)
            .filter(|element| {
                element.receiver().source_unit() == self.source_unit
                    && element.index().source_unit() == self.source_unit
            })
    }

    fn field_step(&self, expression: ExpressionId) -> Option<UnitAggregateProjectionDescriptor> {
        self.typed
            .aggregate_projection(self.step_id(expression)?)
            .filter(|field| field.kind() == UnitAggregateProjectionKind::Field)
    }

    fn field_owner(&self, field: UnitAggregateProjectionDescriptor) -> Option<ExpressionId> {
        match field.receiver() {
            UnitAggregateProjectionReceiver::Expression(owner)
                if owner.source_unit() == self.source_unit =>
            {
                Some(owner.expression())
            }
            _ => None,
        }
    }
}
