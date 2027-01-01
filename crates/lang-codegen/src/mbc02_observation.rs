#![cfg(feature = "loan-observation-test-support")]
//! Borrow the exact existing admitted fixture products; never recreate the
//! TypeEnvironment or the SourceUnitInput identity.
use super::UnitSource;
use lang_frontend::ownership_checking::{
    Mbc02Observation, Mbc02Site, legacy_ownership_eq, observe_mbc02_private,
};

impl UnitSource {
    pub(crate) fn observe_mbc02(&self, sites: &[Mbc02Site]) -> Vec<Mbc02Observation> {
        let input = Self::input(
            self.logical_path.as_deref(),
            self.parsed.source_id(),
            &self.parsed,
        );
        let (product, rows) = observe_mbc02_private(
            &self.sources,
            std::slice::from_ref(&input),
            &self.names,
            &self.environment,
            self.basic_types(),
            sites,
        )
        .expect("same admitted ordinary FE analysis and original type environment");
        assert!(legacy_ownership_eq(self.ownership(), &product));
        rows
    }
}
