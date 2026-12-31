//! `for` 来源位置的准入：对象字段与容器元素，顺序容器和 Map 共用。
use lang_frontend::{
    ownership_checking::UnitOwnershipPlace, parser::StringPart, type_checking::UnitCallTarget,
};

use super::*;

impl Checker<'_, '_> {
    pub(in crate::ssa::refine::subset) fn is_projected_source(&self, source: ExpressionId) -> bool {
        self.inputs.is_field_projection(source)
            || self.inputs.rc_value_access(source).is_some()
            || self
                .inputs
                .typed
                .element_place(self.id(self.ungrouped(source)))
                .is_some()
    }

    /// 来源就地共享借用。`place` 是所有权检查登记的位置，末步须与表达式一致；`this.xs`
    /// 以字段自身为根，`borrow val` 别名的字段只登记到所借的根。下标里的跳转会越过容器借用，仍按未实现处理。
    pub(in crate::ssa::refine::subset) fn projected_source(
        &mut self,
        source: ExpressionId,
        container_ty: UnitTypeId,
        place: &UnitOwnershipPlace,
    ) -> bool {
        if let Some((rc_root, payload)) = self.inputs.rc_value_access(source) {
            return payload == container_ty
                && self.storage_type(payload)
                && self.rc_operation_on_owner(rc_root).is_some()
                && self
                    .inputs
                    .typed
                    .rc_operation(self.id(rc_root))
                    .is_some_and(|op| {
                        let mut root = self.ungrouped(op.receiver().expression());
                        let mut fields = Vec::new();
                        while let Some(proj) = self.inputs.typed.aggregate_projection(self.id(root))
                        {
                            fields.push(proj.field());
                            match proj.receiver() {
                                lang_frontend::type_checking::UnitAggregateProjectionReceiver::Expression(r) => {
                                    root = self.ungrouped(r.expression());
                                }
                                lang_frontend::type_checking::UnitAggregateProjectionReceiver::This(_) => {
                                    fields.reverse();
                                    return place.fields() == &fields[..fields.len().saturating_sub(1)]
                                        || place.fields().last() == fields.last();
                                }
                            }
                        }
                        fields.reverse();
                        place.elements().is_empty()
                            && ((self.reference(root) == Some(place.root())
                                && place.fields() == fields.as_slice())
                                || (matches!(
                                    self.inputs.parsed.ast().expressions().get(root).map(|n| n.payload()),
                                    Ok(Expression::This)
                                ) && fields.first() == Some(&place.root())
                                    && place.fields() == &fields[1..]))
                    });
        }
        let Some(field) = self
            .inputs
            .typed
            .aggregate_projection(self.id(self.ungrouped(source)))
        else {
            return place.element().is_some()
                && self.element_field_parent(source) == Some(container_ty);
        };
        // `ps[0].xs`：前端借用整个元素，构造端再从元素投影到字段。
        if self.inputs.element_field_path(source).is_some() {
            return place.element().is_some()
                && self.stable_index_field_type(source) == Some(container_ty);
        }
        let borrowed_case = self
            .inputs
            .borrowed_case_field(self.id(self.ungrouped(source)))
            .is_some();
        place.elements().is_empty()
            && place
                .fields()
                .last()
                .is_none_or(|&last| last == field.field())
            && (borrowed_case
                || self.borrowed_enum_payload(field) == Some(true)
                || self.shared_field_read_type(source, None) == Some(container_ty))
    }

    /// 来源是声明函数的调用结果，且所在函数含字符串插值或 lambda：旧路径两者都不能降级，
    /// 因此整个函数走 Refine 不会改变旧路径已接受的程序。
    pub(super) fn is_refine_only_call_source(&self, source: ExpressionId) -> bool {
        let is_call = self
            .inputs
            .typed
            .call(self.id(self.ungrouped(source)))
            .is_some_and(|call| matches!(call.target(), UnitCallTarget::Declaration(_)));
        let Some(scope) = self.inputs.scope_span().filter(|_| is_call) else {
            return false;
        };
        let expressions = self.inputs.parsed.ast().expressions();
        expressions.iter().any(|(_, node)| {
            let span = node.span();
            scope.source_id() == span.source_id()
                && scope.start() <= span.start()
                && span.end() <= scope.end()
                && match node.payload() {
                    Expression::Lambda { .. } => true,
                    Expression::String { parts } => parts
                        .iter()
                        .any(|part| matches!(part, StringPart::Interpolation { .. })),
                    _ => false,
                }
        })
    }
}
