use lang_frontend::{ast::ExpressionId, type_checking::UnitTypeId};

use super::Checker;

impl Checker<'_, '_> {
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
        if self
            .inputs
            .class_nullable_place_borrow(self.id(call), self.id(value), symbol, parameter)
            && self.storage_type(parameter)
        {
            self.migrated = true;
            return true;
        }
        self.symbol_type(symbol).is_some_and(|ty| {
            self.string(ty)
                || (ty == parameter
                    && self.view_symbols.contains(&symbol)
                    && self
                        .inputs
                        .typed
                        .non_null_use(self.id(self.ungrouped(value)))
                        .is_some_and(|fact| fact.symbol() == symbol))
        }) && self.inputs.string_nullable_place_borrow(
            self.id(call),
            self.id(value),
            symbol,
            parameter,
        )
    }
}
