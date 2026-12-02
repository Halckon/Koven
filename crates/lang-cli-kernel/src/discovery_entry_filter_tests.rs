use crate::discovery_entry_filter::{
    DiscoveryEntryAction, classify_discovery_entry, source_confined_to_root,
};

#[test]
fn discovery_entry_filter_routes_entries_and_checks_confinement() {
    assert_eq!(
        classify_discovery_entry(true, true, true, true),
        DiscoveryEntryAction::Skip
    );
    assert_eq!(
        classify_discovery_entry(false, true, false, false),
        DiscoveryEntryAction::RecurseDirectory
    );
    assert_eq!(
        classify_discovery_entry(false, false, true, true),
        DiscoveryEntryAction::CollectSourceFile
    );
    assert_eq!(
        classify_discovery_entry(false, false, true, false),
        DiscoveryEntryAction::Skip
    );
    assert!(source_confined_to_root(true, true));
    assert!(!source_confined_to_root(true, false));
}
