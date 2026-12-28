use super::*;

impl Checker<'_, '_> {
    pub(super) fn staged_identity_worker_parameter(&mut self) -> Option<UnitSymbolId> {
        let (formal, physical) = self.inputs.staged_identity_worker()?;
        // Seed only this exact already-declared parameter, not a mapping from
        // every source Function type to one concrete layout.
        self.callable_ssa_types.insert(formal, physical);
        self.migrated = true;
        Some(formal)
    }
}
