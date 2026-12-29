use lang_frontend::{
    ast::ExpressionId,
    type_checking::{UnitTypeId, UnitTypeKind},
};

use super::Checker;

impl Checker<'_, '_> {
    /// 字段或元素借给调用；形参为 `T?` 时按 `T` 取得借用。
    pub(super) fn borrowed_projection_argument(
        &mut self,
        call: ExpressionId,
        value: ExpressionId,
        parameter: UnitTypeId,
    ) -> bool {
        let lent = self
            .inputs
            .lent_borrow_type(self.id(call), self.id(value), parameter);
        let admitted = (lent == parameter || self.storage_type(parameter))
            && (self.element_field_argument(call, value, lent)
                || self.borrowed_string_field(call, value, lent)
                || self.borrowed_container_element(call, value, lent));
        if admitted && lent != parameter {
            self.note_nullable(parameter);
        }
        admitted
    }

    pub(super) fn named_nullable_place_argument(
        &mut self,
        call: ExpressionId,
        value: ExpressionId,
        parameter: UnitTypeId,
    ) -> bool {
        let Some(symbol) = self
            .direct_place_symbol(value)
            .filter(|symbol| self.known.contains(symbol))
        else {
            return false;
        };
        let accepted = self.symbol_type(symbol).is_some_and(|ty| {
            matches!(self.inputs.typed.types().get(parameter), Some(UnitTypeKind::Nullable(inner)) if *inner == ty)
                || (ty == parameter
                    && self.view_symbols.contains(&symbol)
                    && self
                        .inputs
                        .typed
                        .non_null_use(self.id(self.ungrouped(value)))
                        .is_some_and(|fact| fact.symbol() == symbol))
        }) && self.inputs.nullable_place_borrow(
            self.id(call),
            self.id(value),
            symbol,
            parameter,
        ) && self.storage_type(parameter);
        self.migrated |= accepted;
        accepted
    }
}
