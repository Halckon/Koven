//! SPEC-0981：核对顺序容器 `when` 条件的描述符与实际源码位置、具体类型一致。
use super::*;
use lang_frontend::type_checking::{
    Copyability, UnitExpressionId, UnitSequentialWhenMembershipDescriptor,
};

impl RefineInputs<'_> {
    pub(in crate::ssa::refine) fn is_when_membership(
        &self,
        control: UnitExpressionId,
        entry: usize,
        alternative: usize,
    ) -> bool {
        self.typed
            .map_when_membership(control, entry, alternative)
            .is_some()
            || self
                .typed
                .sequential_when_membership(control, entry, alternative)
                .is_some()
    }

    pub(in crate::ssa::refine) fn sequential_when_selector(
        &self,
        (control, entry, alternative): (UnitExpressionId, usize, usize),
        subject: lang_frontend::ast::ExpressionId,
        condition: &lang_frontend::parser::WhenCondition,
    ) -> Option<UnitSequentialWhenMembershipDescriptor> {
        let lang_frontend::parser::WhenCondition::Contains {
            expression,
            negated,
            ..
        } = condition
        else {
            return None;
        };
        let fact = *self
            .typed
            .sequential_when_membership(control, entry, alternative)?;
        let id = |expression| UnitExpressionId::new(self.source_unit, expression);
        let template = self.typed.expression_type(fact.subject())?;
        let element = self.concrete(fact.element_type())?;
        // MoveOnly 主体只有 String / String? 的清理点覆盖比较期间；泛型主体的 MoveOnly 实例未接通。
        let subject_ok = self.typed.copyability(self.concrete(template)?) == Copyability::Copyable
            || self.typed.types().get(template)
                == Some(&UnitTypeKind::Builtin(BuiltinType::String))
            || self.is_nullable_string(template);
        (control.source_unit() == self.source_unit
            && fact.subject() == id(subject)
            && fact.receiver() == id(*expression)
            && fact.negated() == *negated
            && subject_ok
            && self.concrete(fact.container_type())
                == self
                    .typed
                    .expression_type(fact.receiver())
                    .and_then(|ty| self.concrete(ty))
            && self.typed.signatures().satisfies_equatable_bound(element))
        .then_some(fact)
    }
}
