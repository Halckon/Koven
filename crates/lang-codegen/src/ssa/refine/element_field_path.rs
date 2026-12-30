//! SPEC-1380：`xs[i].f1...fn` 从容器到叶字段所在对象的路径。
use lang_frontend::{
    ast::ExpressionId,
    name_resolution::UnitSymbolId,
    parser::Expression,
    type_checking::{
        ParameterMode, UnitAggregateProjectionDescriptor, UnitAggregateProjectionKind,
        UnitAggregateProjectionReceiver, UnitCallReceiverOrigin, UnitElementPlaceDescriptor,
        UnitExpressionId,
    },
};

use super::RefineInputs;

/// 从容器走向叶字段所在对象的一步。
#[derive(Clone, Copy, Debug)]
pub(super) enum ElementFieldStep {
    Element(UnitElementPlaceDescriptor),
    Field(UnitAggregateProjectionDescriptor),
}

/// 从容器走到元素之内某个对象的地址。`steps` 按求值顺序排列，首步总是下标。
#[derive(Clone, Debug)]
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

    /// `operand` 是元素字段中容器的元素：`ps[1].rs[0]`、`ps[1].xss[0][0]`，不含 `g[0][1]`。
    pub(super) fn is_element_within_field(&self, operand: ExpressionId) -> bool {
        self.element_path(operand)
            .is_some_and(|path| path.ends_at_element() && !path.only_elements())
    }

    /// 字段容器 `k.g` 从根到容器的字段链；根不是具名位置或 `this` 时返回 `None`。判空后的具名容器
    /// 同样须整体取出，因此也计入，链上只有它自己。
    fn field_container(&self, container: ExpressionId) -> Option<Vec<UnitSymbolId>> {
        let mut fields = Vec::new();
        let mut current = container;
        while let Some(field) = self.field_step(current) {
            fields.push(field.field());
            let Some(owner) = self.field_owner(field) else {
                return Some(fields);
            };
            current = owner;
        }
        let root = self
            .parsed
            .ast()
            .expressions()
            .get(self.step_id(current)?.expression())
            .ok()?;
        match root.payload() {
            Expression::This => {}
            Expression::Name => fields.push(
                *self
                    .references
                    .get(&(root.span().start(), root.span().end()))?,
            ),
            _ => return None,
        }
        (fields.len() > 1
            || matches!(root.payload(), Expression::This)
            || self.is_narrowed_name(current))
        .then_some(fields)
    }

    /// 判空后的具名绑定。
    pub(super) fn is_narrowed_name(&self, expression: ExpressionId) -> bool {
        self.step_id(expression).is_some_and(|root| {
            self.typed.non_null_use(root).is_some()
                && self
                    .parsed
                    .ast()
                    .expressions()
                    .get(root.expression())
                    .is_ok_and(|node| matches!(node.payload(), Expression::Name))
        })
    }

    /// 两个位置是否位于同一字段容器的元素之内。
    pub(super) fn same_field_container(&self, left: ExpressionId, right: ExpressionId) -> bool {
        let container = |value| self.field_container(self.element_path(value)?.container);
        container(left).is_some_and(|left| container(right) == Some(left))
    }

    /// SPEC-1572：`operand` 位于字段容器的元素之内，且 `call` 还从同一容器借出另一个元素、
    /// 其中至少一个独占。此时整次调用只独占一次容器，各元素都从这一借用借出。
    pub(super) fn lends_beside(&self, call: UnitExpressionId, operand: ExpressionId) -> bool {
        let Some(descriptor) = self.typed.call(call) else {
            return false;
        };
        let Ok(node) = self.parsed.ast().expressions().get(call.expression()) else {
            return false;
        };
        let Expression::Call { arguments, .. } = node.payload() else {
            return false;
        };
        let receiver = descriptor
            .receiver()
            .and_then(|receiver| match receiver.origin() {
                UnitCallReceiverOrigin::Expression(origin)
                    if origin.source_unit() == self.source_unit =>
                {
                    Some((origin.expression(), receiver.mode()))
                }
                _ => None,
            });
        let operands = descriptor.arguments().iter().filter_map(|argument| {
            Some((
                arguments.get(argument.argument_index())?.value,
                argument.mode(),
            ))
        });
        let mut others = 0;
        let mut exclusive = false;
        for (other, mode) in receiver.into_iter().chain(operands) {
            if other != operand && !self.same_field_container(other, operand) {
                continue;
            }
            others += usize::from(other != operand);
            exclusive |= mode == ParameterMode::Inout;
        }
        others > 0 && exclusive && self.same_field_container(operand, operand)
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
