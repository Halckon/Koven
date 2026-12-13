//! Admission of a named unused Result local with an exact ordinary drop fact.

use lang_frontend::{
    ast::StatementId,
    name_resolution::UnitSymbolId,
    ownership_checking::{UnitDropFact, UnitDropPoint, UnitDropTarget},
    source::Span,
    type_checking::{
        CallableResultSource, Copyability, UnitCallTarget, UnitExpressionId, UnitStatementId,
        UnitTypeId, UnitTypeKind,
    },
};

use super::Checker;

impl Checker<'_, '_> {
    /// This only selects Refine: normal local lowering binds the actual call
    /// result, and existing AfterStatement emission consumes the exact drop.
    pub(super) fn unused_owned_result_val(
        &self,
        statement: StatementId,
        symbol: UnitSymbolId,
        name_span: Span,
        initializer: UnitExpressionId,
        result: UnitTypeId,
    ) -> bool {
        let Some(UnitTypeKind::Nominal {
            declaration,
            arguments,
        }) = self.kind(result)
        else {
            return false;
        };
        let [success, error] = arguments.as_slice() else {
            return false;
        };
        if Some(*declaration) != self.inputs.names.builtin_result_declaration()
            || !self.unit(*success)
            || self.copyability_of(*error) != Copyability::MoveOnly
            || !self.box_enum_type(result)
            || symbol.source_unit() != self.inputs.source_unit
            || self
                .inputs
                .owned
                .formed_owned_locals()
                .binary_search(&symbol)
                .is_err()
        {
            return false;
        }
        let typed = self.inputs.typed;
        let Some(call) = typed.call(initializer) else {
            return false;
        };
        if call.expression() != initializer
            || call.receiver().is_some()
            || !matches!(
                call.target(),
                UnitCallTarget::Declaration(_) | UnitCallTarget::Symbol(_)
            )
            || call.result_source() != CallableResultSource::Owned
            || self.c(call.return_type()) != result
            || self.expression_type_of(initializer) != Some(result)
            || typed.expression_falls_through(initializer) != Some(true)
            || self.inputs.owned.call_may_dispatch(initializer) != Some(true)
        {
            return false;
        }
        let point =
            UnitDropPoint::AfterStatement(UnitStatementId::new(self.inputs.source_unit, statement));
        let drops = self.inputs.owned.drops();
        let owns_binding = |fact: &&UnitDropFact| {
            fact.point() == point && fact.target() == UnitDropTarget::Named(symbol)
        };
        fn exactly_one<'a>(
            mut facts: impl Iterator<Item = &'a UnitDropFact>,
            name_span: Span,
        ) -> bool {
            let Some(fact) = facts.next() else {
                return false;
            };
            !fact.is_conditional_temporary()
                && fact.value_origin() == name_span
                && facts.next().is_none()
        }
        if let Some(index) = self.inputs.drop_index {
            return exactly_one(
                index
                    .emission_rows(point, drops)
                    .iter()
                    .filter_map(|&row| drops.get(row))
                    .filter(owns_binding),
                name_span,
            );
        }
        exactly_one(drops.iter().filter(owns_binding), name_span)
    }
}
