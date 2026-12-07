use super::*;

#[kani::proof]
fn verify_map_lease_access_priority() {
    let sl: bool = kani::any();
    let hc: bool = kani::any();
    let cp: bool = kani::any();
    let cl: bool = kani::any();
    let lm: bool = kani::any();
    let st = check_map_lease_access(sl, hc, cp, cl, lm);
    if !sl {
        assert_eq!(st, MapLeaseStatus::SourceLoanInactive);
    } else if !hc {
        assert_eq!(st, MapLeaseStatus::Ok);
    } else if !cp {
        assert_eq!(st, MapLeaseStatus::MissingCursor);
    } else {
        assert_eq!(st == MapLeaseStatus::Ok, cl && lm);
    }
}

#[kani::proof]
fn verify_entry_definition_availability() {
    let bp: bool = kani::any();
    let same: bool = kani::any();
    let dom: bool = kani::any();
    let ok = entry_definition_available(bp, same, dom);
    if !bp && same {
        assert!(!ok);
    }
    if ok {
        assert!(dom);
    }
}

#[kani::proof]
fn verify_provider_budget_lower_bound() {
    let blocks: usize = kani::any();
    let b = provider_fixed_point_budget(blocks);
    assert!(b >= 256);
    assert!(!budget_exceeded(256, blocks));
}
