use crate::d10_admission_failure::{OwnershipAdmissionRoute, classify_ownership_admission_failure};

#[kani::proof]
fn verify_cli_d10_admission_empty_is_deferred_exhaustive() {
    assert!(
        classify_ownership_admission_failure(true) == OwnershipAdmissionRoute::OperationalDeferred
    );
}

#[kani::proof]
fn verify_cli_d10_admission_nonempty_is_diagnostics_exhaustive() {
    assert!(classify_ownership_admission_failure(false) == OwnershipAdmissionRoute::Diagnostics);
}

#[kani::proof]
fn verify_cli_d10_admission_partition_exhaustive() {
    let empty: bool = kani::any();
    let route = classify_ownership_admission_failure(empty);
    assert!(
        (route == OwnershipAdmissionRoute::OperationalDeferred) == empty
            && (route == OwnershipAdmissionRoute::Diagnostics) == !empty
    );
}
