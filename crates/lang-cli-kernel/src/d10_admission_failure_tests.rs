use crate::d10_admission_failure::{OwnershipAdmissionRoute, classify_ownership_admission_failure};

#[test]
fn ownership_admission_failure_routing() {
    assert_eq!(
        classify_ownership_admission_failure(true),
        OwnershipAdmissionRoute::OperationalDeferred
    );
    assert_eq!(
        classify_ownership_admission_failure(false),
        OwnershipAdmissionRoute::Diagnostics
    );
}
