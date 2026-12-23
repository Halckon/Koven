//! Exact incoming Borrow formals for the narrow Map selector.
use super::*;

impl RefineInputs<'_> {
    pub(super) fn shared_map_when_formals(
        &self,
        fact: lang_frontend::type_checking::UnitMapWhenMembershipDescriptor,
        key: UnitTypeId,
        map: UnitTypeId,
    ) -> bool {
        let Some((key_symbol, map_symbol)) = fact.borrowed_formals() else {
            return false;
        };
        self.typed.types().get(key) == Some(&UnitTypeKind::Builtin(BuiltinType::String))
            && self.function_item.is_some()
            && [
                (fact.subject(), key_symbol, key),
                (fact.receiver(), map_symbol, map),
            ]
            .into_iter()
            .all(|(id, symbol, ty)| {
                let Ok(node) = self.parsed.ast().expressions().get(id.expression()) else {
                    return false;
                };
                id.source_unit() == self.source_unit
                    && symbol.source_unit() == self.source_unit
                    && matches!(node.payload(), lang_frontend::parser::Expression::Name)
                    && self
                        .references
                        .get(&(node.span().start(), node.span().end()))
                        == Some(&symbol)
                    && self
                        .parameters
                        .iter()
                        .position(|&formal| formal == symbol)
                        .is_some_and(|i| self.modes.get(i) == Some(&ParameterMode::Borrow))
                    && self
                        .typed
                        .symbol_type(symbol)
                        .and_then(|ty| self.concrete(ty))
                        == Some(ty)
            })
    }
}
