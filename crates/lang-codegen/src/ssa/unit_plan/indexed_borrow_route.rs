//! Authenticate the prepared indexed transport against the real worklist
//! before handing evidence to SSA. Checking a route does not admit the Unit.
use super::*;
use lang_frontend::{
    ownership_checking::{IndexedBorrowPreparation, ValidatedCompilationUnitOwnership},
    type_checking::{UnitFinalTypeReceipt, UnitItemId},
};

#[derive(Debug)]
pub(in crate::ssa) struct IndexedBorrowRoute<'a> {
    pub(in crate::ssa) prepared: &'a IndexedBorrowPreparation,
    pub(in crate::ssa) caller: SourceToken,
    pub(in crate::ssa) callee: SourceToken,
}

impl UnitInstancePlan {
    /// The ordinary route never uses recovery replay or formal-root audit rows.
    pub(in crate::ssa) fn ordinary_local_indexed_borrow_route<'a>(
        &self,
        typed: &CompilationUnitTypes,
        final_types: &UnitFinalTypeReceipt,
        owned: &'a ValidatedCompilationUnitOwnership,
    ) -> Option<IndexedBorrowRoute<'a>> {
        let prepared = owned.checked_indexed_local_pair(typed, final_types)?;
        self.bind_indexed_borrow_route(final_types, prepared)
    }

    fn bind_indexed_borrow_route<'a>(
        &self,
        final_types: &UnitFinalTypeReceipt,
        prepared: &'a IndexedBorrowPreparation,
    ) -> Option<IndexedBorrowRoute<'a>> {
        if !self.body_analysis_identity.matches_final_types(final_types) {
            return None;
        }
        let find = |item: UnitItemId, declaration| {
            let key = UnitFunctionInstanceKey::for_entry(declaration);
            // The worklist emits rows in instance-key order.
            let index = self
                .instances
                .binary_search_by(|row| row.key().cmp(&key))
                .ok()?;
            let row = &self.instances[index];
            if row.source_unit() != item.source_unit()
                || row.item() != item.item()
                || row.owner().is_some()
                || self.callables.scoped_worker(row.key()).is_some()
                || self.callables.source(row.source_token()) != Some(row.key())
            {
                return None;
            }
            Some(row.source_token())
        };
        let caller = find(prepared.caller(), prepared.caller_declaration())?;
        let callee = find(prepared.producer(), prepared.callee())?;
        let call = prepared.transport().source_loan().call();
        if call.source_unit() != prepared.caller().source_unit()
            || self.callables.checked_registered_direct_source(
                prepared.caller_declaration(),
                caller,
                call,
                prepared.callee(),
            ) != Some(callee)
        {
            return None;
        }
        Some(IndexedBorrowRoute {
            prepared,
            caller,
            callee,
        })
    }
}
