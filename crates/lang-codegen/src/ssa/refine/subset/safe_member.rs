//! SPEC-0931：`r?.field` 的准入。接纳具名 owned 局部（非形参、非捕获）或共享 Borrow 形参作为
//! receiver（可空时仅限普通 class），字段为 Copyable 存储类型。
//! SPEC-0954：可空普通 class 的调用临时值也可作 receiver，由其已发布的临时值 drop 析构。
use lang_frontend::{
    ast::ExpressionId,
    ownership_checking::{UnitDropPoint, UnitDropTarget},
    parser::Expression,
    type_checking::{
        CallableResultSource, Copyability, ExpressionCategory, ParameterMode, UnitCallTarget,
        UnitExpressionId, UnitTypeKind,
    },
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
        let receiver_type = self.c(fact.receiver_type());
        let inner_type = self.c(fact.inner_type());
        let non_null = receiver_type == inner_type;
        let is_name = matches!(
            self.inputs
                .parsed
                .ast()
                .expressions()
                .get(receiver)
                .map(|node| node.payload()),
            Ok(Expression::Name)
        );
        // 具名 owned 局部直接使用；智能窄化过的 receiver 通过非空视图或窄化值读取；
        // 借用形参须为共享 Borrow，可空时只接纳判空 lowering 已支持的普通 class loan。
        let narrowed = is_name
            && non_null
            && self.reference(receiver).is_some_and(|symbol| {
                self.inputs
                    .typed
                    .non_null_use(self.id(receiver))
                    .is_some_and(|use_fact| {
                        use_fact.symbol() == symbol
                            && self.c(use_fact.narrowed_type()) == inner_type
                            && self.known.contains(&symbol)
                            && (self.copyability_of(receiver_type) == Copyability::Copyable
                                || self.view_symbols.contains(&symbol))
                    })
            });
        let named = is_name
            && !narrowed
            && self
                .reference(receiver)
                .is_some_and(|symbol| self.symbol_type(symbol) == Some(receiver_type));
        let borrowed = (!narrowed)
            .then(|| {
                // `own` 形参由本函数持有，与局部相同。
                self.reference(receiver).filter(|symbol| {
                    self.parameter_mode(*symbol).is_some_and(|mode| {
                        mode != ParameterMode::Value
                            || self.copyability_of(receiver_type) == Copyability::Copyable
                    })
                })
            })
            .flatten();
        let named = named
            && borrowed.is_none_or(|symbol| {
                let copyable_value_param = self.copyability_of(receiver_type)
                    == Copyability::Copyable
                    && self.value_class(inner_type)
                    && self.storage_type(receiver_type)
                    && matches!(
                        self.parameter_mode(symbol),
                        Some(ParameterMode::Borrow | ParameterMode::Value | ParameterMode::Inout)
                    );
                if non_null {
                    self.parameter_mode(symbol) == Some(ParameterMode::Borrow)
                        || copyable_value_param
                } else {
                    self.inputs.borrowed_nullable_class_inner(symbol) == Some(inner_type)
                        || self.inputs.borrowed_nullable_inline_inner(symbol) == Some(inner_type)
                        || copyable_value_param
                }
            });
        // 调用临时值（含非空调用、构造调用、方法调用与链式 `?.`）均可作 receiver：
        // 可空时判空后在非空边借用读取，汇合后按其临时值 drop 析构；非空时直接读取后析构。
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
        // Copyable 值类 receiver 可来自任意可求值表达式（如链式 `a?.b?.c`、`holder.inner?.x` 等）。
        let copyable_expr = !is_name
            && !temporary
            && self.copyability_of(receiver_type) == Copyability::Copyable
            && self.value_class(inner_type)
            && self.storage_type(receiver_type);
        // 与安全方法调用一致，普通类字段只需要共享借用，不把 receiver 当值移出。
        let projected = self
            .inputs
            .typed
            .aggregate_projection(self.id(receiver))
            .is_some()
            && self.class(inner_type)
            && (self.shared_field_read_type(receiver, self.safe_field_parent(fact.receiver()))
                == Some(receiver_type)
                || self.box_field_read_type(receiver) == Some(receiver_type));
        let rc_projected =
            self.inputs
                .rc_value_access(receiver)
                .is_some_and(|(rc_root, payload)| {
                    payload == receiver_type
                        && self.class(inner_type)
                        && self.rc_operation_on_owner(rc_root).is_some()
                });
        let field_type = self.c(fact.field_type());
        let shape = (narrowed || named || temporary || copyable_expr || projected || rc_projected)
            && matches!(self.kind(inner_type), Some(UnitTypeKind::Nominal { .. }))
            && self.copyability_of(field_type) == Copyability::Copyable
            && self.storage_type(field_type);
        if !shape {
            return false;
        }
        self.note_nullable(receiver_type);
        self.note_nullable(self.c(fact.result_type()));
        if projected || rc_projected {
            self.migrated |= rc_projected;
            return true;
        }
        if narrowed {
            return self.copyability_of(receiver_type) == Copyability::MoveOnly
                || self.expression(receiver);
        }
        match borrowed {
            // 借用形参只被判空与借用，不作为值读取；与条件判空一样只要求它已知。
            Some(symbol) => self.known.contains(&symbol),
            // 临时值与 Copyable 复合表达式连同外层分组一起求值，使分组上发布的临时值身份一致。
            None if temporary || copyable_expr => self.expression(fact.receiver().expression()),
            None => self.expression(receiver),
        }
    }

    /// SPEC-1405：顺序容器或 Map 的 `r?.size` 准入（支持具名 owned 局部或共享 Borrow 形参，含非空 receiver）。
    pub(super) fn safe_size(&mut self, expression: ExpressionId) -> bool {
        let Some(fact) = self.inputs.typed.safe_size(self.id(expression)) else {
            return false;
        };
        if fact.receiver().source_unit() != self.inputs.source_unit {
            return false;
        }
        let receiver = self.ungrouped(fact.receiver().expression());
        let receiver_type = self.c(fact.receiver_type());
        let inner_type = self.c(fact.inner_type());
        let kind_ok = match fact.kind() {
            lang_frontend::type_checking::UnitSafeSizeKind::Container(_) => {
                self.container_element(inner_type).is_some()
            }
            lang_frontend::type_checking::UnitSafeSizeKind::Map => {
                self.map_kv(inner_type).is_some()
            }
            lang_frontend::type_checking::UnitSafeSizeKind::StringLength
            | lang_frontend::type_checking::UnitSafeSizeKind::StringIsEmpty => {
                self.inputs
                    .typed
                    .types()
                    .builtin(lang_frontend::type_checking::BuiltinType::String)
                    == Some(inner_type)
            }
            lang_frontend::type_checking::UnitSafeSizeKind::IntegerRange(range_builtin) => {
                self.inputs.typed.types().builtin(range_builtin) == Some(inner_type)
            }
        };
        if !kind_ok {
            return false;
        }
        // SPEC-1525：MoveOnly 字段只在读取长度期间借用，不要求它能移出所有者。
        if self.inputs.is_field_projection(receiver)
            && self.copyability_of(receiver_type) == Copyability::MoveOnly
        {
            let admitted = self
                .shared_field_read_type(receiver, self.safe_field_parent(fact.receiver()))
                == Some(receiver_type);
            if admitted {
                self.note_nullable(receiver_type);
                self.note_nullable(self.c(fact.result_type()));
                self.migrated = true;
            }
            return admitted;
        }
        if let Some((rc_root, payload)) = self.inputs.rc_value_access(receiver)
            && self.copyability_of(receiver_type) == Copyability::MoveOnly
        {
            let admitted = payload == receiver_type
                && self.storage_type(payload)
                && self.rc_operation_on_owner(rc_root).is_some();
            if admitted {
                self.note_nullable(receiver_type);
                self.note_nullable(self.c(fact.result_type()));
                self.migrated = true;
            }
            return admitted;
        }
        let is_name = matches!(
            self.inputs
                .parsed
                .ast()
                .expressions()
                .get(receiver)
                .map(|node| node.payload()),
            Ok(Expression::Name)
        );
        if !is_name {
            // 调用得到的可空容器：判空后借用读取，汇合后按其临时值清理事实析构。
            let temporary = self.inputs.temporary_receiver(fact.receiver(), receiver)
                && self.copyability_of(receiver_type) == Copyability::MoveOnly
                && self.storage_type(receiver_type)
                && self.expression(fact.receiver().expression());
            if temporary {
                self.note_nullable(receiver_type);
                self.note_nullable(self.c(fact.result_type()));
                self.migrated = true;
            }
            return temporary;
        }
        let Some(symbol) = self.reference(receiver) else {
            return false;
        };
        if self.symbol_type(symbol) != Some(receiver_type) || !self.known.contains(&symbol) {
            return false;
        }
        // `inout` 形参判空前先只读重借（SPEC-1575）。
        if self.parameter_mode(symbol) == Some(ParameterMode::Inout) && receiver_type == inner_type
        {
            return false;
        }
        self.note_nullable(receiver_type);
        self.note_nullable(self.c(fact.result_type()));
        self.migrated = true;
        true
    }

    /// 临时根必须由本次读取的唯一清理事实指定；投影链再核对它确为当前字段的父对象。
    fn safe_field_parent(&self, receiver: UnitExpressionId) -> Option<UnitExpressionId> {
        let point = UnitDropPoint::AfterExpression(receiver);
        let drops = self.inputs.owned.drops();
        let (rows, fallback) = match self.inputs.drop_index {
            Some(index) => (index.emission_rows(point, drops), &[][..]),
            None => (&[][..], drops),
        };
        let mut cleanups = rows
            .iter()
            .filter_map(|&i| drops.get(i))
            .chain(fallback)
            .filter_map(|drop| {
                let UnitDropTarget::Temporary(parent) = drop.target() else {
                    return None;
                };
                (drop.point() == point).then_some((parent, drop))
            });
        let (parent, drop) = cleanups.next()?;
        let typed = self.inputs.typed;
        if cleanups.next().is_some()
            || drop.is_conditional_temporary()
            || parent.source_unit() != receiver.source_unit()
            || typed.expression_category(parent) != Some(ExpressionCategory::Temporary)
            || self
                .inputs
                .parsed
                .ast()
                .expressions()
                .get(parent.expression())
                .ok()?
                .span()
                != drop.value_origin()
            || !self
                .expression_type_of(parent)
                .is_some_and(|ty| self.class(ty) || self.move_value_class(ty))
        {
            return None;
        }
        (typed.construction(parent).is_some()
            || typed.call(parent).is_some_and(|call| {
                matches!(
                    call.target(),
                    UnitCallTarget::Declaration(_) | UnitCallTarget::Symbol(_)
                ) && call.result_source() == CallableResultSource::Owned
            })
            || self.inputs.is_joined_value(parent.expression()))
        .then_some(parent)
    }
}
