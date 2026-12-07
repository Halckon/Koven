use crate::dominance_order_gate::{DominanceVerdict, check_entity_dominance};

#[test]
fn dominance_verdict_cases() {
    assert_eq!(
        check_entity_dominance(true, None, Some(0), false),
        DominanceVerdict::Valid
    );
    assert_eq!(
        check_entity_dominance(true, Some(3), None, false),
        DominanceVerdict::Valid
    );
    assert_eq!(
        check_entity_dominance(true, Some(2), Some(2), false),
        DominanceVerdict::UseBeforeDefinition
    );
    assert_eq!(
        check_entity_dominance(true, Some(1), Some(2), false),
        DominanceVerdict::Valid
    );
    assert_eq!(
        check_entity_dominance(false, Some(0), Some(0), true),
        DominanceVerdict::Valid
    );
    assert_eq!(
        check_entity_dominance(false, Some(0), Some(0), false),
        DominanceVerdict::NonDominatingUse
    );
}
