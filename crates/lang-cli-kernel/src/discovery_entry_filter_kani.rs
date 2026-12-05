use crate::discovery_entry_filter::{
    DiscoveryEntryAction, classify_discovery_entry, source_confined_to_root,
};

#[kani::proof]
fn verify_cli_discovery_entry_symlink_always_skipped_exhaustive() {
    let d: bool = kani::any();
    let f: bool = kani::any();
    let k: bool = kani::any();
    assert_eq!(
        classify_discovery_entry(true, d, f, k),
        DiscoveryEntryAction::Skip
    );
}

#[kani::proof]
fn verify_cli_discovery_entry_collect_iff_exhaustive() {
    let s: bool = kani::any();
    let d: bool = kani::any();
    let f: bool = kani::any();
    let k: bool = kani::any();
    let action = classify_discovery_entry(s, d, f, k);
    assert_eq!(
        action == DiscoveryEntryAction::CollectSourceFile,
        !s && !d && f && k
    );
}

#[kani::proof]
fn verify_cli_discovery_source_confined_exhaustive() {
    let p: bool = kani::any();
    let r: bool = kani::any();
    assert_eq!(source_confined_to_root(p, r), p && r);
}
