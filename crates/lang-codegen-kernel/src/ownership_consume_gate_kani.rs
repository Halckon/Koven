use super::*;

#[kani::proof]
fn verify_consume_value_error_precedence() {
    let mo: bool = kani::any();
    let avail: bool = kani::any();
    let conflict: bool = kani::any();
    let st = check_consume_value(mo, avail, conflict);
    if !mo {
        assert_eq!(st, ConsumeValueStatus::AllowedCopyable);
    } else if !avail {
        assert_eq!(st, ConsumeValueStatus::ValueUnavailable);
    } else if conflict {
        assert_eq!(st, ConsumeValueStatus::OwnerLoanConflict);
    } else {
        assert_eq!(st, ConsumeValueStatus::ConsumedMoveOnly);
    }
}

#[kani::proof]
fn verify_hidden_linear_live_in_dominance() {
    let lin: bool = kani::any();
    let entry_loan: bool = kani::any();
    let same_blk: bool = kani::any();
    let hidden = is_hidden_linear_live_in(lin, entry_loan, same_blk);
    if same_blk || entry_loan || !lin {
        assert!(!hidden);
    }
}

#[kani::proof]
fn verify_retain_loan_at_exit_derived_priority() {
    let derived: bool = kani::any();
    let rooted: bool = kani::any();
    let retain = should_retain_loan_at_exit(derived, rooted);
    if derived {
        assert!(retain);
    }
}
