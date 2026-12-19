//! SPEC-0931：`r?.field` 的准入。接纳具名 owned 局部（非形参、非捕获）或共享 Borrow 形参作为
//! receiver（可空时仅限普通 class），字段为 Copyable 存储类型。
//! SPEC-0954：可空普通 class 的调用临时值也可作 receiver，由其已发布的临时值 drop 析构。
use lang_frontend::{
    ast::ExpressionId,
    ownership_checking::{UnitDropPoint, UnitDropTarget},
    parser::Expression,
    type_checking::{Copyability, ExpressionCategory, ParameterMode, UnitTypeKind},
};

use super::Checker;

impl Checker<'_, '_> {
    pub(super) fn safe_member(&mut self, expression: ExpressionId) -> bool {
        let Some(fact) = self.inputs.typed.safe_member(self.id(expression)) else {
            return false;
        };
        if fact.receiver().source_unit() != self.inputs.source_unit {
            return false;
        }
        let receiver = self.ungrouped(fact.receiver().expression());
        let inner_type = self.c(fact.inner_type());
        let non_null = self.c(fact.receiver_type()) == inner_type;
        // 具名 owned 局部直接使用；借用形参须为共享 Borrow，可空时只接纳判空 lowering 已支持的普通 class loan。
        let named = matches!(
            self.inputs
                .parsed
                .ast()
                .expressions()
                .get(receiver)
                .map(|node| node.payload()),
            Ok(Expression::Name)
        ) && self.reference(receiver).is_some_and(|symbol| {
            // 智能窄化过的 receiver（声明 `T?`、此处为 `T`）的绑定仍是可空表示，留后继。
            self.symbol_type(symbol) == Some(self.c(fact.receiver_type()))
        });
        let borrowed = self
            .reference(receiver)
            .filter(|symbol| self.parameter_mode(*symbol).is_some());
        let named = named
            && borrowed.is_none_or(|symbol| {
                if non_null {
                    self.parameter_mode(symbol) == Some(ParameterMode::Borrow)
                } else {
                    self.inputs.borrowed_nullable_class_inner(symbol) == Some(inner_type)
                }
            });
        // 调用临时值（含非空调用、构造调用、方法调用与链式 `?.`）均可作 receiver：
        // 可空时判空后在非空边借用读取，汇合后按其临时值 drop 析构；非空时直接读取后析构。
        let receiver_type = self.c(fact.receiver_type());
        let temporary = matches!(
            self.inputs
                .parsed
                .ast()
                .expressions()
                .get(receiver)
                .map(|node| node.payload()),
            Ok(Expression::Call { .. })
        ) && self.inputs.typed.expression_category(self.id(receiver))
            == Some(ExpressionCategory::Temporary)
            && (self.class(inner_type)
                || self.value_class(inner_type)
                || self.move_value_class(inner_type))
            && (self.copyability_of(receiver_type) == Copyability::Copyable
                || self.inputs.owned.drops().iter().any(|drop| {
                    drop.point() == UnitDropPoint::AfterExpression(fact.receiver())
                        && drop.target() == UnitDropTarget::Temporary(self.id(receiver))
                }));
        let field_type = self.c(fact.field_type());
        let shape = (named || temporary)
            && matches!(self.kind(inner_type), Some(UnitTypeKind::Nominal { .. }))
            && self.copyability_of(field_type) == Copyability::Copyable
            && self.storage_type(field_type);
        if !shape {
            return false;
        }
        self.note_nullable(self.c(fact.receiver_type()));
        self.note_nullable(self.c(fact.result_type()));
        match borrowed {
            // 借用形参只被判空与借用，不作为值读取；与条件判空一样只要求它已知。
            Some(symbol) => self.known.contains(&symbol),
            // 临时值连同外层分组一起求值，使分组上发布的临时值身份一致。
            None if temporary => self.expression(fact.receiver().expression()),
            None => self.expression(receiver),
        }
    }
}
