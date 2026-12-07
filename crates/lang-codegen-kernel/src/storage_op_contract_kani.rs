use super::*;

#[kani::proof]
fn verify_exchangeable_storage_excludes_closures() {
    let fc: bool = kani::any();
    let unit: bool = kani::any();
    let closure: bool = kani::any();
    let ok = is_exchangeable_storage_type(fc, unit, closure);
    if closure {
        assert!(!ok);
    }
    if unit && !closure {
        assert!(ok);
    }
}

#[kani::proof]
fn verify_element_swap_root_result_duality() {
    let loans_ok: bool = kani::any();
    let has_root: bool = kani::any();
    let root_ok: bool = kani::any();
    let res_ok: bool = kani::any();
    let empty: bool = kani::any();
    let ok = element_swap_result_matches(loans_ok, has_root, root_ok, res_ok, empty);
    if ok {
        assert!(loans_ok);
        if has_root {
            assert!(root_ok && res_ok);
        } else {
            assert!(empty);
        }
    }
}

#[kani::proof]
fn verify_nullable_loan_presence_and_field_exchange() {
    let tag: u8 = kani::any();
    kani::assume(tag < 6);
    let target = match tag {
        0 => NullableLoanTargetKind::NullableHandleToSharedOwner,
        1 => NullableLoanTargetKind::NullableHandleOther,
        2 => NullableLoanTargetKind::InlineNullable,
        3 => NullableLoanTargetKind::MapResult,
        4 => NullableLoanTargetKind::NullableString,
        _ => NullableLoanTargetKind::Other,
    };
    let rb: bool = kani::any();
    assert!(!nullable_loan_presence_allowed(
        false,
        true,
        NullableLoanTargetKind::InlineNullable,
        rb
    ));
    let ok = nullable_loan_presence_allowed(false, true, target, rb);
    if ok {
        assert!(
            rb && matches!(
                target,
                NullableLoanTargetKind::NullableHandleToSharedOwner
                    | NullableLoanTargetKind::NullableString
            )
        );
    }
    let fc: bool = kani::any();
    let unit: bool = kani::any();
    let closure: bool = kani::any();
    let repl_match: bool = kani::any();
    let loan_excl: bool = kani::any();
    let res_single: bool = kani::any();
    assert_eq!(
        field_exchange_contract_holds(fc, unit, closure, repl_match, loan_excl, res_single),
        is_exchangeable_storage_type(fc, unit, closure) && repl_match && loan_excl && res_single
    );
}
