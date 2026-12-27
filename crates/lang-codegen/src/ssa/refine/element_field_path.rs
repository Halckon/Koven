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

/// 元素字段的地址。`steps` 按求值顺序排列，首步总是下标。
pub(super) struct ElementFieldPath {
    pub(super) container: ExpressionId,
    pub(super) steps: Vec<ElementFieldStep>,
    pub(super) leaf: UnitAggregateProjectionDescriptor,
}

impl RefineInputs<'_> {
    /// `target` 不是容器元素里的字段时返回 `None`。`this.xs[i].f` 的容器是字段链 `this.xs`。
    pub(super) fn element_field_path(&self, target: ExpressionId) -> Option<ElementFieldPath> {
        let leaf = self.field_step(target)?;
        let mut steps = Vec::new();
        let mut current = self.field_owner(leaf)?;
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
        Some(ElementFieldPath {
            container: outermost.receiver().expression(),
            steps,
            leaf,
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
